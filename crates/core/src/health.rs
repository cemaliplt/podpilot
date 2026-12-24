//! A light battery log kept across restarts, and the health estimate its discharge runs support.
//!
//! A run is a stretch of listening: linked, worn and unplugged. The estimate compares its drain with
//! the listening time Apple publishes for the model, so the slow drain of an idle pair never counts.

use std::fmt;

use pods_proto::battery::{Batteries, Charge, Component};
use pods_proto::model::Model;
use serde_json::{Value, json};

use crate::state::State;
use crate::status::in_ear;

/// Changes only when the file's shape changes.
pub const VERSION: u32 = 1;

/// Samples kept for each part; a full discharge is about a hundred.
const MAX_SAMPLES: usize = 200;

/// A qualifying run drops at least this much...
const MIN_DROP: u8 = 10;
/// ...over at least this long...
const MIN_SPAN_SECS: u64 = 3_600;
/// Time between two samples longer than this is time the daemon did not watch, so a new run starts.
const MAX_GAP_SECS: u64 = 3_600;
/// Slower drain than this, in percent per hour, is a pair wrongly reported as worn.
const MIN_RATE_PER_HOUR: u64 = 2;

/// The parts a discharge run measures; the case is not worn and does not drain with listening.
const PARTS: [Component; 3] = [Component::Left, Component::Right, Component::Headset];

const VERSION_KEY: &str = "version";
const SAMPLES_KEY: &str = "samples";
const AT_KEY: &str = "at";
const PART_KEY: &str = "part";
const MODEL_KEY: &str = "model";
const LEVEL_KEY: &str = "level";
const LISTENING_KEY: &str = "listening";

/// One reading of one part, at the Unix second it was seen, with the model it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub at: u64,
    pub part: Component,
    /// `Model::as_int`, so readings of two models never feed one run.
    pub model: i64,
    pub level: u8,
    /// False on the one sample that ends a run.
    pub listening: bool,
}

/// The readings kept for the health estimate, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatteryLog {
    samples: Vec<Sample>,
}

/// What the log says about a model, one percent per part; `None` until a run qualifies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Health {
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub headset: Option<u8>,
}

impl Health {
    /// The estimate for `part`; the case is never estimated.
    #[must_use]
    pub fn of(self, part: Component) -> Option<u8> {
        match part {
            Component::Left => self.left,
            Component::Right => self.right,
            Component::Headset => self.headset,
            Component::Case => None,
        }
    }
}

impl BatteryLog {
    /// Appends each level seen while listening and the edge that ends it; true when the log grew.
    pub fn observe(&mut self, state: &State, now: u64) -> bool {
        let before = self.samples.len();
        for part in PARTS {
            let last = self
                .samples
                .iter()
                .rev()
                .find(|sample| sample.part == part)
                .copied();
            let level = listening_level(state, part);
            let model = state.model.as_int();
            let sample = match (level, last) {
                (Some(level), Some(last))
                    if last.listening && last.level == level && last.model == model =>
                {
                    continue;
                }
                (Some(level), _) => Sample {
                    at: now,
                    part,
                    model,
                    level,
                    listening: true,
                },
                // A dropped link has already cleared the model and level, so the edge repeats the last ones.
                (None, Some(last)) if last.listening => Sample {
                    at: now,
                    listening: false,
                    ..last
                },
                (None, _) => continue,
            };
            // A clock that stepped back must not date a sample before the one it follows.
            let at = last.map_or(now, |last| now.max(last.at));
            self.samples.push(Sample { at, ..sample });
        }
        if self.samples.len() == before {
            return false;
        }
        self.prune();
        true
    }

    /// The estimate for a model, from the latest qualifying run of each part.
    #[must_use]
    pub fn health(&self, model: Model) -> Health {
        let Some(reference) = model.listening_minutes() else {
            return Health::default();
        };
        Health {
            left: self.estimate(Component::Left, model, reference),
            right: self.estimate(Component::Right, model, reference),
            headset: self.estimate(Component::Headset, model, reference),
        }
    }

    /// Drops the oldest samples of each part beyond `MAX_SAMPLES`.
    fn prune(&mut self) {
        for part in PARTS {
            let mut excess = self
                .samples
                .iter()
                .filter(|sample| sample.part == part)
                .count()
                .saturating_sub(MAX_SAMPLES);
            self.samples.retain(|sample| {
                if sample.part == part && excess > 0 {
                    excess = excess.saturating_sub(1);
                    return false;
                }
                true
            });
        }
    }

    /// Apple's rate over the rate of the latest qualifying run, in percent.
    fn estimate(&self, part: Component, model: Model, reference_minutes: u16) -> Option<u8> {
        let (drop, span) = self.run(part, model)?;
        // At this rate a full charge lasts 100 * span / drop seconds; Apple says `reference_minutes`.
        let numerator = 10_000_u64.checked_mul(span)?;
        let denominator = drop
            .checked_mul(u64::from(reference_minutes))?
            .checked_mul(60)?;
        let rounded = numerator
            .checked_add(denominator.checked_div(2)?)?
            .checked_div(denominator)?;
        u8::try_from(rounded.clamp(1, 100)).ok()
    }

    /// The drop in percent and span in seconds of the latest run of `part` that qualifies.
    fn run(&self, part: Component, model: Model) -> Option<(u64, u64)> {
        let mut start: Option<Sample> = None;
        let mut previous: Option<Sample> = None;
        let mut chosen = None;
        for sample in self
            .samples
            .iter()
            .filter(|sample| sample.part == part && sample.model == model.as_int())
        {
            if !sample.listening {
                start = None;
                continue;
            }
            let continues = start.is_some()
                && previous.is_some_and(|previous| {
                    sample.level <= previous.level
                        && sample.at.saturating_sub(previous.at) <= MAX_GAP_SECS
                });
            if !continues {
                start = Some(*sample);
            }
            previous = Some(*sample);
            let Some(first) = start else {
                continue;
            };
            let drop = u64::from(first.level.saturating_sub(sample.level));
            let span = sample.at.saturating_sub(first.at);
            // The rate in percent per hour, compared without a float: drop * 3600 / span.
            let fast_enough = drop.saturating_mul(3_600) >= MIN_RATE_PER_HOUR.saturating_mul(span);
            if drop >= u64::from(MIN_DROP) && span >= MIN_SPAN_SECS && fast_enough {
                chosen = Some((drop, span));
            }
        }
        chosen
    }
}

/// Reads the log beside the state file; a bad entry is dropped rather than losing the whole history.
pub fn parse(text: &str) -> Result<BatteryLog, LogError> {
    let document: Option<Value> = serde_json::from_str(text).ok();
    let object = document
        .as_ref()
        .and_then(Value::as_object)
        .ok_or(LogError::NotAnObject)?;
    if object.get(VERSION_KEY).and_then(Value::as_u64) != Some(u64::from(VERSION)) {
        return Err(LogError::Version);
    }
    let entries = object
        .get(SAMPLES_KEY)
        .and_then(Value::as_array)
        .ok_or(LogError::Samples)?;
    let mut log = BatteryLog::default();
    for entry in entries {
        let Some(sample) = sample_of(entry) else {
            continue;
        };
        log.samples.push(sample);
    }
    log.prune();
    Ok(log)
}

/// One line of JSON with its newline.
#[must_use]
pub fn render(log: &BatteryLog) -> String {
    let samples: Vec<Value> = log
        .samples
        .iter()
        .map(|sample| {
            json!({
                AT_KEY: sample.at,
                PART_KEY: part_name(sample.part),
                MODEL_KEY: sample.model,
                LEVEL_KEY: sample.level,
                LISTENING_KEY: sample.listening,
            })
        })
        .collect();
    let document = json!({
        VERSION_KEY: VERSION,
        SAMPLES_KEY: samples,
    });
    format!("{document}\n")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogError {
    NotAnObject,
    Version,
    Samples,
}

impl fmt::Display for LogError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotAnObject => "not a JSON object",
            Self::Version => "no version 1",
            Self::Samples => "no samples array",
        })
    }
}

/// The level of `part` while it is linked, worn and unplugged, on a model that can be estimated.
fn listening_level(state: &State, part: Component) -> Option<u8> {
    let worn = match part {
        Component::Headset => state.ear.primary_in_ear(),
        Component::Left | Component::Right | Component::Case => in_ear(state, part),
    };
    let estimated = state.model.listening_minutes().is_some();
    charge_of(state.batteries, part)
        .filter(|charge| state.connected && worn && estimated && !charge.charging)
        .map(|charge| charge.level)
}

fn charge_of(batteries: Batteries, part: Component) -> Option<Charge> {
    match part {
        Component::Left => batteries.left,
        Component::Right => batteries.right,
        Component::Headset => batteries.headset,
        Component::Case => None,
    }
}

fn sample_of(value: &Value) -> Option<Sample> {
    let object = value.as_object()?;
    let level = u8::try_from(object.get(LEVEL_KEY)?.as_u64()?)
        .ok()
        .filter(|level| *level <= 100)?;
    Some(Sample {
        at: object.get(AT_KEY)?.as_u64()?,
        part: part_of(object.get(PART_KEY)?.as_str()?)?,
        model: i64::try_from(object.get(MODEL_KEY)?.as_u64()?).ok()?,
        level,
        listening: object.get(LISTENING_KEY)?.as_bool()?,
    })
}

fn part_name(part: Component) -> &'static str {
    match part {
        Component::Left => "left",
        Component::Right => "right",
        Component::Case => "case",
        Component::Headset => "headset",
    }
}

fn part_of(text: &str) -> Option<Component> {
    match text {
        "left" => Some(Component::Left),
        "right" => Some(Component::Right),
        "case" => Some(Component::Case),
        "headset" => Some(Component::Headset),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
