//! The log's sampling rules and the estimate a discharge run supports.

use pods_proto::battery::{Batteries, Charge, Component};
use pods_proto::ear::EarReport;
use pods_proto::model::Model;

use super::{BatteryLog, Health, MAX_SAMPLES, Sample, parse, render};
use crate::state::State;

const PRO3: Model = Model::AirPodsPro3;
/// Apple's 480 minutes, so a full discharge at 12.5% an hour is a healthy pair.
const PRO3_MINUTES: u16 = 480;

/// A linked pair with both buds worn.
fn worn(model: Model, left: u8) -> State {
    State {
        connected: true,
        model,
        batteries: Batteries {
            left: Some(Charge {
                level: left,
                charging: false,
            }),
            ..Batteries::default()
        },
        ear: EarReport::from_in_ear(true, true),
        primary: Some(Component::Left),
        ..State::default()
    }
}

fn sample(at: u64, part: Component, level: u8) -> Sample {
    Sample {
        at,
        part,
        model: PRO3.as_int(),
        level,
        listening: true,
    }
}

fn logged(samples: &[Sample]) -> BatteryLog {
    let mut log = BatteryLog::default();
    log.samples.extend_from_slice(samples);
    log
}

/// What `state` leaves in a log that was last listening at 80 percent.
fn ended_by(state: &State) -> Vec<(u8, bool)> {
    let mut log = BatteryLog::default();
    assert!(log.observe(&worn(PRO3, 80), 0));
    assert!(log.observe(state, 60), "the edge is kept");
    assert!(!log.observe(state, 120), "only one edge is kept");
    log.samples
        .iter()
        .map(|sample| (sample.level, sample.listening))
        .collect()
}

#[test]
fn a_level_is_kept_once() {
    let mut log = BatteryLog::default();
    assert!(log.observe(&worn(PRO3, 80), 1_000));
    assert!(!log.observe(&worn(PRO3, 80), 9_000));
    assert!(log.observe(&worn(PRO3, 79), 9_060));
    assert_eq!(log.samples.len(), 2);
}

#[test]
fn each_way_to_stop_listening_leaves_one_edge() {
    let mut out = worn(PRO3, 78);
    out.ear = EarReport::from_in_ear(false, false);
    assert_eq!(ended_by(&out), [(80, true), (80, false)], "out of the ear");

    let mut charging = worn(PRO3, 78);
    charging.batteries.left = Some(Charge {
        level: 78,
        charging: true,
    });
    assert_eq!(ended_by(&charging), [(80, true), (80, false)], "charging");

    let mut unlinked = worn(PRO3, 78);
    unlinked.connected = false;
    assert_eq!(ended_by(&unlinked), [(80, true), (80, false)], "unlinked");

    let reset = State::default();
    assert_eq!(ended_by(&reset), [(80, true), (80, false)], "reset");
}

#[test]
fn an_idle_pair_and_an_unlisted_model_are_not_logged() {
    let mut idle = worn(PRO3, 80);
    idle.ear = EarReport::from_in_ear(false, false);
    let mut log = BatteryLog::default();
    assert!(!log.observe(&idle, 0));
    assert!(!log.observe(&worn(Model::Unknown, 80), 0));
}

#[test]
fn idle_time_between_two_listens_is_not_counted() {
    // Half an hour of listening, half an hour on the desk, then half an hour more.
    let log = logged(&[
        sample(0, Component::Left, 100),
        sample(1_800, Component::Left, 90),
        Sample {
            listening: false,
            ..sample(1_810, Component::Left, 90)
        },
        sample(3_600, Component::Left, 89),
        sample(5_400, Component::Left, 80),
    ]);
    assert_eq!(log.health(PRO3).left, None);
}

#[test]
fn a_slow_run_leaves_the_earlier_estimate_standing() {
    let log = logged(&[
        sample(0, Component::Left, 100),
        sample(3_600, Component::Left, 75),
        sample(7_200, Component::Left, 50),
        sample(20_000, Component::Left, 100),
        sample(23_600, Component::Left, 99),
        sample(27_200, Component::Left, 98),
        sample(30_800, Component::Left, 97),
        sample(34_400, Component::Left, 96),
        sample(38_000, Component::Left, 95),
        sample(41_600, Component::Left, 94),
        sample(45_200, Component::Left, 93),
        sample(48_800, Component::Left, 92),
        sample(52_400, Component::Left, 91),
        sample(56_000, Component::Left, 90),
    ]);
    assert_eq!(log.health(PRO3).left, Some(50));
}

#[test]
fn a_half_charge_drain_over_two_hours_reads_as_half_health() {
    let log = logged(&[
        sample(0, Component::Left, 100),
        sample(3_600, Component::Left, 75),
        sample(7_200, Component::Left, 50),
    ]);
    assert_eq!(log.health(PRO3).left, Some(50));
    assert_eq!(log.health(PRO3).right, None);
}

#[test]
fn a_run_under_an_hour_is_not_estimated() {
    let log = logged(&[
        sample(0, Component::Left, 100),
        sample(3_599, Component::Left, 60),
    ]);
    assert_eq!(log.health(PRO3).left, None);
}

#[test]
fn the_latest_qualifying_run_wins() {
    let log = logged(&[
        sample(0, Component::Left, 100),
        sample(7_200, Component::Left, 50),
        sample(7_400, Component::Left, 100),
        sample(11_000, Component::Left, 85),
        sample(14_600, Component::Left, 70),
    ]);
    // The second run drains 30 points in two hours: 15% an hour against Apple's 12.5%.
    assert_eq!(log.health(PRO3).left, Some(83));
}

#[test]
fn one_model_never_feeds_another_model_s_estimate() {
    let mut log = logged(&[
        sample(0, Component::Left, 100),
        sample(7_200, Component::Left, 50),
    ]);
    log.samples.push(Sample {
        model: Model::AirPodsPro2USBC.as_int(),
        ..sample(7_300, Component::Left, 50)
    });
    assert_eq!(log.health(Model::AirPodsPro2USBC).left, None);
}

#[test]
fn a_model_without_published_minutes_is_never_estimated() {
    let log = logged(&[
        sample(0, Component::Headset, 100),
        sample(7_200, Component::Headset, 50),
    ]);
    assert_eq!(log.health(Model::AirPods5WirelessCase), Health::default());
}

#[test]
fn an_estimate_is_rendered_and_read_back() {
    let log = logged(&[
        sample(1_795_000_000, Component::Left, 100),
        Sample {
            at: 1_795_003_600,
            part: Component::Right,
            model: PRO3.as_int(),
            level: 90,
            listening: false,
        },
    ]);
    assert_eq!(parse(&render(&log)), Ok(log));
}

#[test]
fn a_bad_entry_is_dropped_and_the_rest_survives() {
    let text = r#"{"version":1,"samples":[
        {"at":10,"part":"left","model":11,"level":90,"listening":true},
        {"at":20,"part":"middle","model":11,"level":80,"listening":true},
        {"at":30,"part":"right","model":11,"level":101,"listening":true},
        {"at":40,"part":"right","model":11,"level":70,"listening":true}
    ]}"#;
    let Ok(log) = parse(text) else {
        panic!("a readable log");
    };
    assert_eq!(log.samples.len(), 2);
}

#[test]
fn the_log_keeps_the_newest_samples_of_each_part() {
    let mut log = BatteryLog::default();
    let total = u64::try_from(MAX_SAMPLES).unwrap_or(0).saturating_add(5);
    for at in 0..total {
        let level = u8::try_from(at.checked_rem(100).unwrap_or(0)).unwrap_or(0);
        log.observe(&worn(PRO3, level), at);
    }
    assert_eq!(log.samples.len(), MAX_SAMPLES);
}

#[test]
fn the_published_minutes_are_the_reference_the_estimate_divides_by() {
    assert_eq!(PRO3.listening_minutes(), Some(PRO3_MINUTES));
}
