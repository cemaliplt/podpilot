// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! Teeth click detection with walk, chew and echo suppression, plus head gestures.

use crate::buffer::{GestureSample, count_f64};
use pods_motion::Vec3;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GestureKind {
    TeethClick,
    TeethDouble,
    Nod,
    Shake,
    TiltLeft,
    TiltRight,
    LookUp,
    LookDown,
}

impl GestureKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::TeethClick => "teeth_click",
            Self::TeethDouble => "teeth_double",
            Self::Nod => "nod",
            Self::Shake => "shake",
            Self::TiltLeft => "tilt_left",
            Self::TiltRight => "tilt_right",
            Self::LookUp => "look_up",
            Self::LookDown => "look_down",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GestureEvent {
    pub t_s: f64,
    pub kind: GestureKind,
    pub confidence: f64,
    pub peak: f64,
    pub axis: String,
    pub side: Option<String>,
    pub vec: Vec3,
    pub dur_ms: f64,
    pub gyro_mean_dps: f64,
    pub gyro_max_dps: f64,
    pub thr: f64,
    pub interval_s: Option<f64>,
    pub start: Option<String>,
    pub lobes: Option<usize>,
    pub action: Option<String>,
    pub blocked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RejectedCounts {
    pub walk: usize,
    pub chew: usize,
    pub motion: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LastSpike {
    pub t_s: f64,
    pub peak: f64,
    pub dur_ms: f64,
    pub vec: Vec3,
    pub gyro_max_dps: f64,
    pub thr: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GestureConfig {
    pub click_hp_hz: f64,
    pub click_thresh: f64,
    pub click_low_frac: f64,
    pub click_max_ms: f64,
    pub click_refractory_ms: f64,
    pub click_max_gyro_dps: f64,
    pub click_gyro_win_s: f64,
    pub click_quiet_s: f64,
    pub click_adaptive: bool,
    pub click_noise_k: f64,
    pub click_noise_pct: f64,
    pub click_noise_win_s: f64,
    pub click_noise_still_dps: f64,
    pub click_echo_s: f64,
    pub click_echo_frac: f64,
    pub chew_impulse_min: f64,
    pub click_end_frac: f64,
    pub double_min_s: f64,
    pub double_max_s: f64,
    pub click_side_axis: String,
    pub walk_rms: f64,
    pub walk_ratio: f64,
    pub walk_window_s: f64,
    pub walk_hold_s: f64,
    pub chew_count: usize,
    pub chew_window_s: f64,
    pub chew_hold_s: f64,
    pub chew_merge_s: f64,
    pub big_motion_dps: f64,
    pub big_motion_deg: f64,
    pub big_motion_hold_s: f64,
    pub base_tau_s: f64,
    pub look_deg: f64,
    pub tilt_deg: f64,
    pub lobe_dps: f64,
    pub nod_deg: f64,
    pub shake_deg: f64,
    pub nod_lobes: usize,
    pub shake_lobes: usize,
    pub osc_max_s: f64,
    pub lobe_gap_s: f64,
    pub dominance: f64,
    pub tilt_hold_s: f64,
    pub cross_axis_ratio: f64,
    pub look_hold_s: f64,
    pub hold_max_dps: f64,
    pub refractory_s: f64,
    pub require_activation: bool,
    pub activation: GestureKind,
    pub window_s: f64,
    pub freeze_after_s: f64,
    pub mapping: HashMap<GestureKind, String>,
}

impl Default for GestureConfig {
    fn default() -> Self {
        let mut mapping = HashMap::new();
        mapping.insert(GestureKind::TeethClick, "left_click".to_string());
        mapping.insert(GestureKind::TeethDouble, "right_click".to_string());
        mapping.insert(GestureKind::Nod, "left_click".to_string());
        mapping.insert(GestureKind::Shake, "right_click".to_string());
        mapping.insert(GestureKind::TiltLeft, "none".to_string());
        mapping.insert(GestureKind::TiltRight, "none".to_string());
        mapping.insert(GestureKind::LookUp, "none".to_string());
        mapping.insert(GestureKind::LookDown, "none".to_string());
        Self {
            click_hp_hz: 8.0,
            click_thresh: 0.45,
            click_low_frac: 0.5,
            click_max_ms: 120.0,
            click_refractory_ms: 120.0,
            click_max_gyro_dps: 20.0,
            click_gyro_win_s: 0.15,
            click_quiet_s: 0.5,
            click_adaptive: true,
            click_noise_k: 4.0,
            click_noise_pct: 0.9,
            click_noise_win_s: 2.0,
            click_noise_still_dps: 30.0,
            click_echo_s: 0.45,
            click_echo_frac: 0.3,
            chew_impulse_min: 0.3,
            click_end_frac: 0.25,
            double_min_s: 0.08,
            double_max_s: 0.45,
            click_side_axis: String::new(),
            walk_rms: 1.0,
            walk_ratio: 0.35,
            walk_window_s: 3.0,
            walk_hold_s: 1.5,
            chew_count: 4,
            chew_window_s: 3.0,
            chew_hold_s: 2.0,
            chew_merge_s: 0.35,
            big_motion_dps: 800.0,
            big_motion_deg: 90.0,
            big_motion_hold_s: 0.5,
            base_tau_s: 8.0,
            look_deg: 15.0,
            tilt_deg: 15.0,
            lobe_dps: 40.0,
            nod_deg: 8.0,
            shake_deg: 10.0,
            nod_lobes: 2,
            shake_lobes: 3,
            osc_max_s: 2.0,
            lobe_gap_s: 0.4,
            dominance: 2.0,
            tilt_hold_s: 0.25,
            cross_axis_ratio: 1.3,
            look_hold_s: 0.5,
            hold_max_dps: 30.0,
            refractory_s: 0.4,
            require_activation: true,
            activation: GestureKind::TeethDouble,
            window_s: 2.0,
            freeze_after_s: 0.6,
            mapping,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Spike {
    t0_s: f64,
    peak: f64,
    t_peak_s: f64,
    vec: Vec3,
    thr: f64,
    gyro_max_dps: f64,
}

#[derive(Debug, Clone, Copy)]
struct SeqEntry {
    t_s: f64,
    peak: f64,
    vec: Vec3,
    dur_s: f64,
    gyro_max_dps: f64,
    thr: f64,
}

#[derive(Debug, Clone, Copy)]
struct Lobe {
    t0_s: f64,
    t1_s: f64,
    sign: i32,
    angle_deg: f64,
}

#[derive(Debug, Clone, Copy)]
struct LobeRun {
    t0_s: f64,
    sign: i32,
    angle_deg: f64,
    peak_dps: f64,
}

#[derive(Debug, Clone)]
pub struct GestureDetector {
    config: GestureConfig,
    segment: Option<u32>,
    prev_t_s: Option<f64>,
    lp_accel: Option<Vec3>,
    hp_mag: f64,
    spike: Option<Spike>,
    seq: Vec<SeqEntry>,
    rhist: VecDeque<(f64, f64)>,
    last_click_t_s: f64,
    last_click_peak: f64,
    last_impulse_t_s: f64,
    last_spike: Option<LastSpike>,
    noise_buf: VecDeque<(f64, f64)>,
    noise_next_s: f64,
    noise: Option<f64>,
    impulses: VecDeque<f64>,
    chew_until_s: f64,
    walk_until_s: f64,
    big_until_s: f64,
    walk_buf: VecDeque<(f64, f64)>,
    walk_next_s: f64,
    walk_dec_s: f64,
    ang_deg: [f64; 3],
    base_deg: [f64; 3],
    lobes: [Vec<Lobe>; 3],
    last_lobe: [(f64, f64); 3],
    run: [Option<LobeRun>; 3],
    energy: VecDeque<(f64, f64, f64, f64)>,
    hold: HashMap<GestureKind, f64>,
    latched: HashSet<GestureKind>,
    last_event_t_s: f64,
    rejected: RejectedCounts,
}

impl GestureDetector {
    #[must_use]
    pub fn new(config: GestureConfig) -> Self {
        let mut detector = Self {
            config,
            segment: None,
            prev_t_s: None,
            lp_accel: None,
            hp_mag: 0.0,
            spike: None,
            seq: Vec::new(),
            rhist: VecDeque::new(),
            last_click_t_s: f64::NEG_INFINITY,
            last_click_peak: 0.0,
            last_impulse_t_s: f64::NEG_INFINITY,
            last_spike: None,
            noise_buf: VecDeque::new(),
            noise_next_s: f64::NEG_INFINITY,
            noise: None,
            impulses: VecDeque::new(),
            chew_until_s: f64::NEG_INFINITY,
            walk_until_s: f64::NEG_INFINITY,
            big_until_s: f64::NEG_INFINITY,
            walk_buf: VecDeque::new(),
            walk_next_s: f64::NEG_INFINITY,
            walk_dec_s: 0.0,
            ang_deg: [0.0; 3],
            base_deg: [0.0; 3],
            lobes: [Vec::new(), Vec::new(), Vec::new()],
            last_lobe: [(f64::NEG_INFINITY, 0.0); 3],
            run: [None, None, None],
            energy: VecDeque::new(),
            hold: HashMap::new(),
            latched: HashSet::new(),
            last_event_t_s: f64::NEG_INFINITY,
            rejected: RejectedCounts::default(),
        };
        detector.reset(None, true);
        detector
    }

    /// Clears gesture state; rejection context survives segment changes unless `context` is set.
    pub fn reset(&mut self, segment: Option<u32>, context: bool) {
        self.segment = segment;
        self.prev_t_s = None;
        self.lp_accel = None;
        self.hp_mag = 0.0;
        self.spike = None;
        self.seq.clear();
        self.rhist.clear();
        self.last_click_t_s = f64::NEG_INFINITY;
        self.last_click_peak = 0.0;
        self.last_impulse_t_s = f64::NEG_INFINITY;
        self.last_spike = None;
        self.noise_buf.clear();
        self.noise_next_s = f64::NEG_INFINITY;
        if context {
            self.noise = None;
            self.impulses.clear();
            self.chew_until_s = f64::NEG_INFINITY;
            self.walk_until_s = f64::NEG_INFINITY;
            self.big_until_s = f64::NEG_INFINITY;
            self.walk_buf.clear();
            self.walk_next_s = f64::NEG_INFINITY;
            self.walk_dec_s = 0.0;
        }
        self.ang_deg = [0.0; 3];
        self.base_deg = [0.0; 3];
        self.lobes = [Vec::new(), Vec::new(), Vec::new()];
        self.last_lobe = [(f64::NEG_INFINITY, 0.0); 3];
        self.run = [None, None, None];
        self.energy.clear();
        self.hold.clear();
        self.latched.clear();
        self.last_event_t_s = f64::NEG_INFINITY;
    }

    #[must_use]
    pub const fn rejected(&self) -> RejectedCounts {
        self.rejected
    }

    #[must_use]
    pub const fn config(&self) -> &GestureConfig {
        &self.config
    }

    pub fn set_click_thresh(&mut self, click_thresh: f64) {
        self.config.click_thresh = click_thresh;
    }

    #[must_use]
    pub const fn last_spike(&self) -> Option<LastSpike> {
        self.last_spike
    }

    #[must_use]
    pub fn flags(&self) -> (bool, bool, bool) {
        match self.prev_t_s {
            None => (false, false, false),
            Some(t_s) => (
                t_s < self.walk_until_s,
                t_s < self.chew_until_s,
                t_s < self.big_until_s,
            ),
        }
    }

    #[must_use]
    pub fn click_threshold(&self) -> f64 {
        let mut thr = self.config.click_thresh;
        if self.config.click_adaptive
            && let Some(noise) = self.noise
        {
            thr = thr.max(self.config.click_noise_k * noise);
        }
        thr
    }

    pub fn feed(&mut self, sample: GestureSample) -> Vec<GestureEvent> {
        if self.segment != Some(sample.segment) {
            self.reset(Some(sample.segment), false);
        }
        let t_s = sample.t_s;
        let dt_s = self.prev_t_s.map_or(0.0, |prev| t_s - prev);
        self.prev_t_s = Some(t_s);
        let rates = sample.rates;
        let rmag = rates.len();
        let hp = self.high_pass(sample.accel_ms2, dt_s);
        let hmag = hp.len();
        self.hp_mag = hmag;
        self.update_walk(sample, t_s, dt_s);
        let deviation = self
            .ang_deg
            .iter()
            .zip(self.base_deg.iter())
            .map(|(angle, base)| (angle - base).abs())
            .fold(0.0_f64, f64::max);
        if rmag > self.config.big_motion_dps || deviation > self.config.big_motion_deg {
            if t_s >= self.big_until_s {
                self.rejected.motion += 1;
            }
            self.big_until_s = t_s + self.config.big_motion_hold_s;
        }
        let suppressed = t_s < self.walk_until_s || t_s < self.big_until_s;
        let mut out = self.clicks(t_s, hp, hmag, rmag, suppressed);
        if dt_s > 0.0 {
            out.extend(self.head(t_s, dt_s, rates, suppressed));
        }
        out
    }

    fn high_pass(&mut self, accel: Vec3, dt_s: f64) -> Vec3 {
        match self.lp_accel {
            None => {
                self.lp_accel = Some(accel);
                Vec3::ZERO
            }
            Some(lp) => {
                let tau = 1.0 / (2.0 * std::f64::consts::PI * self.config.click_hp_hz);
                let alpha = if dt_s > 0.0 { dt_s / (tau + dt_s) } else { 1.0 };
                let updated = lp + (accel - lp).scale(alpha);
                self.lp_accel = Some(updated);
                accel - updated
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one head gesture pass transcribed from the MousePods detector"
    )]
    fn head(&mut self, t_s: f64, dt_s: f64, rates: Vec3, suppressed: bool) -> Vec<GestureEvent> {
        let mut out = Vec::new();
        self.energy.push_back((
            t_s,
            rates.x * rates.x * dt_s,
            rates.y * rates.y * dt_s,
            rates.z * rates.z * dt_s,
        ));
        while self.energy.front().is_some_and(|front| front.0 < t_s - 2.0) {
            let _ = self.energy.pop_front();
        }
        let [_, mut base_pitch, mut base_roll] = self.base_deg;
        let [mut ang_yaw, mut ang_pitch, mut ang_roll] = self.ang_deg;
        ang_yaw += rates.x * dt_s;
        ang_pitch += rates.y * dt_s;
        ang_roll += rates.z * dt_s;
        let still = rates.x.abs().max(rates.y.abs()).max(rates.z.abs()) < 15.0;
        if still {
            let pitch_deviation = (ang_pitch - base_pitch).abs();
            let pitch_cross = self.cross_axis(1, t_s, pitch_deviation);
            base_pitch = follow_base(
                ang_pitch,
                base_pitch,
                self.base_tau(pitch_deviation, self.config.look_deg, pitch_cross),
                dt_s,
            );
            let roll_deviation = (ang_roll - base_roll).abs();
            let roll_cross = self.cross_axis(2, t_s, roll_deviation);
            base_roll = follow_base(
                ang_roll,
                base_roll,
                self.base_tau(roll_deviation, self.config.tilt_deg, roll_cross),
                dt_s,
            );
        }
        self.ang_deg = [ang_yaw, ang_pitch, ang_roll];
        self.base_deg = [ang_yaw, base_pitch, base_roll];
        for axis in 0..3 {
            let finished = self.lobe(axis, t_s, dt_s, rate_component(rates, axis));
            if finished
                && axis < 2
                && !suppressed
                && let Some(event) = self.oscillation(axis, t_s)
            {
                out.push(event);
            }
        }
        let rel_pitch = ang_pitch - base_pitch;
        let rel_roll = ang_roll - base_roll;
        let holds = [
            (
                GestureKind::LookUp,
                rel_pitch,
                self.config.look_deg,
                self.config.look_hold_s,
                rel_pitch.abs() > rel_roll.abs(),
                1_usize,
            ),
            (
                GestureKind::LookDown,
                -rel_pitch,
                self.config.look_deg,
                self.config.look_hold_s,
                rel_pitch.abs() > rel_roll.abs(),
                1,
            ),
            (
                GestureKind::TiltRight,
                rel_roll,
                self.config.tilt_deg,
                self.config.tilt_hold_s,
                rel_roll.abs() > rel_pitch.abs(),
                2,
            ),
            (
                GestureKind::TiltLeft,
                -rel_roll,
                self.config.tilt_deg,
                self.config.tilt_hold_s,
                rel_roll.abs() > rel_pitch.abs(),
                2,
            ),
        ];
        for (kind, value, threshold, needed_s, mut dominant, axis) in holds {
            let relative = if axis == 1 {
                rel_pitch.abs()
            } else {
                rel_roll.abs()
            };
            if self.cross_axis(axis, t_s, relative) {
                dominant = false;
            }
            if self.latched.contains(&kind) {
                if value < 0.5 * threshold {
                    self.latched.remove(&kind);
                }
                continue;
            }
            let rate_axis = rate_component(rates, axis).abs();
            if value >= threshold && dominant && rate_axis < self.config.hold_max_dps && !suppressed
            {
                let started = *self.hold.entry(kind).or_insert(t_s);
                if t_s - started >= needed_s {
                    self.latched.insert(kind);
                    self.hold.remove(&kind);
                    out.push(head_event(
                        kind,
                        t_s,
                        value / (2.0 * threshold),
                        value,
                        None,
                        None,
                    ));
                }
            } else if value < threshold || !dominant || suppressed {
                self.hold.remove(&kind);
            }
        }
        out
    }

    fn cross_axis(&self, axis: usize, t_s: f64, deviation: f64) -> bool {
        for other in 0..3 {
            if other == axis {
                continue;
            }
            if let Some((end_s, angle)) = self.last_lobe.get(other)
                && t_s - end_s < 1.0
                && *angle > self.config.cross_axis_ratio * deviation
            {
                return true;
            }
        }
        false
    }

    fn base_tau(&self, deviation: f64, threshold: f64, cross: bool) -> f64 {
        if cross {
            0.3
        } else if deviation < 0.5 * threshold {
            1.0
        } else {
            self.config.base_tau_s
        }
    }

    fn lobe(&mut self, axis: usize, t_s: f64, dt_s: f64, rate: f64) -> bool {
        let low = 0.25 * self.config.lobe_dps;
        let sign = if rate > 0.0 { 1 } else { -1 };
        let current = self.run.get(axis).copied().flatten();
        match current {
            Some(run) if rate.abs() < low || sign != run.sign => {
                self.set_run(axis, None);
                let mut done = false;
                if run.peak_dps >= self.config.lobe_dps {
                    if let Some(lobes) = self.lobes.get_mut(axis) {
                        lobes.push(Lobe {
                            t0_s: run.t0_s,
                            t1_s: t_s,
                            sign: run.sign,
                            angle_deg: run.angle_deg.abs(),
                        });
                        let cutoff = t_s - self.config.osc_max_s - 0.5;
                        lobes.retain(|lobe| lobe.t1_s > cutoff);
                        while lobes.len() > 6 {
                            lobes.remove(0);
                        }
                    }
                    if let Some(slot) = self.last_lobe.get_mut(axis) {
                        *slot = (t_s, run.angle_deg.abs());
                    }
                    done = true;
                }
                if rate.abs() >= low {
                    self.set_run(
                        axis,
                        Some(LobeRun {
                            t0_s: t_s,
                            sign,
                            angle_deg: rate * dt_s,
                            peak_dps: rate.abs(),
                        }),
                    );
                }
                done
            }
            Some(mut run) => {
                run.angle_deg += rate * dt_s;
                run.peak_dps = run.peak_dps.max(rate.abs());
                self.set_run(axis, Some(run));
                false
            }
            None => {
                if rate.abs() >= low {
                    self.set_run(
                        axis,
                        Some(LobeRun {
                            t0_s: t_s,
                            sign,
                            angle_deg: rate * dt_s,
                            peak_dps: rate.abs(),
                        }),
                    );
                }
                false
            }
        }
    }

    fn set_run(&mut self, axis: usize, run: Option<LobeRun>) {
        if let Some(slot) = self.run.get_mut(axis) {
            *slot = run;
        }
    }

    fn oscillation(&mut self, axis: usize, t_s: f64) -> Option<GestureEvent> {
        let (kind, needed, min_deg) = if axis == 0 {
            (
                GestureKind::Shake,
                self.config.shake_lobes,
                self.config.shake_deg,
            )
        } else {
            (GestureKind::Nod, self.config.nod_lobes, self.config.nod_deg)
        };
        let lobes = self.lobes.get(axis)?;
        if lobes.len() < needed || t_s - self.last_event_t_s < self.config.refractory_s {
            return None;
        }
        let seq: Vec<Lobe> = lobes.iter().skip(lobes.len() - needed).copied().collect();
        for pair in seq.windows(2) {
            if let [first, second] = pair
                && (first.sign == second.sign || second.t0_s - first.t1_s > self.config.lobe_gap_s)
            {
                return None;
            }
        }
        if seq.iter().any(|lobe| lobe.angle_deg < min_deg) {
            return None;
        }
        let (first, last) = (seq.first()?, seq.last()?);
        if last.t1_s - first.t0_s > self.config.osc_max_s {
            return None;
        }
        let mut energy = [0.0_f64; 3];
        for entry in &self.energy {
            if entry.0 >= first.t0_s {
                energy[0] += entry.1;
                energy[1] += entry.2;
                energy[2] += entry.3;
            }
        }
        let own = match axis {
            0 => energy[0],
            1 => energy[1],
            _ => energy[2],
        };
        let others = [energy[0], energy[1], energy[2]]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != axis)
            .map(|(_, value)| *value)
            .fold(0.0_f64, f64::max);
        if own < self.config.dominance * others {
            return None;
        }
        self.lobes = [Vec::new(), Vec::new(), Vec::new()];
        self.last_event_t_s = t_s;
        let amp = seq
            .iter()
            .map(|lobe| lobe.angle_deg)
            .fold(f64::INFINITY, f64::min);
        let conf = (amp / (2.0 * min_deg)).min(1.0)
            * (own / (2.0 * self.config.dominance * others.max(1.0e-9))).min(1.0);
        let start = if axis == 1 {
            if first.sign < 0 { "bas" } else { "haut" }
        } else if first.sign < 0 {
            "gauche"
        } else {
            "droite"
        };
        Some(head_event(
            kind,
            t_s,
            conf,
            amp,
            Some(start.to_string()),
            Some(needed),
        ))
    }

    fn update_walk(&mut self, sample: GestureSample, t_s: f64, dt_s: f64) {
        let gravity_len = sample.gravity.len();
        let vertical = if gravity_len > 1.0e-6 {
            sample.accel_ms2.dot(sample.gravity) / gravity_len
        } else {
            sample.accel_ms2.len()
        };
        self.walk_dec_s += dt_s;
        if self.walk_dec_s >= 0.04 || self.walk_buf.is_empty() {
            self.walk_dec_s = 0.0;
            self.walk_buf.push_back((t_s, vertical));
        }
        while self
            .walk_buf
            .front()
            .is_some_and(|front| front.0 < t_s - self.config.walk_window_s)
        {
            let _ = self.walk_buf.pop_front();
        }
        if t_s >= self.walk_next_s && self.walk_buf.len() > 40 {
            self.walk_next_s = t_s + 0.25;
            if let (Some(first), Some(last)) = (self.walk_buf.front(), self.walk_buf.back()) {
                let span = last.0 - first.0;
                if span > 0.8 * self.config.walk_window_s {
                    let values: Vec<f64> = self.walk_buf.iter().map(|entry| entry.1).collect();
                    let fs = count_f64(values.len() - 1) / span;
                    let (frac, rms) = band_fraction(&values, fs, 1.4, 2.6);
                    if rms > self.config.walk_rms && frac > self.config.walk_ratio {
                        if t_s >= self.walk_until_s {
                            self.rejected.walk += 1;
                        }
                        self.walk_until_s = t_s + self.config.walk_hold_s;
                    }
                }
            }
        }
    }

    fn gyro_mean_dps(&self, center_s: f64) -> f64 {
        let half_win = self.config.click_gyro_win_s;
        let mut sum = 0.0;
        let mut count = 0_usize;
        for (time, magnitude) in &self.rhist {
            if center_s - half_win <= *time && *time <= center_s + half_win {
                sum += *magnitude;
                count += 1;
            }
        }
        if count > 0 {
            sum / count_f64(count)
        } else {
            0.0
        }
    }

    fn noise_update(&mut self, t_s: f64, hmag: f64, rmag: f64) {
        if rmag < self.config.click_noise_still_dps
            && self.spike.is_none()
            && t_s - self.last_click_t_s > self.config.click_echo_s
        {
            self.noise_buf.push_back((t_s, hmag));
        }
        while self
            .noise_buf
            .front()
            .is_some_and(|front| front.0 < t_s - self.config.click_noise_win_s)
        {
            let _ = self.noise_buf.pop_front();
        }
        if t_s >= self.noise_next_s {
            self.noise_next_s = t_s + 0.1;
            let count = self.noise_buf.len();
            let span_ok = self.noise_buf.back().is_some_and(|back| {
                back.0 - self.noise_buf.front().map_or(0.0, |front| front.0)
                    > 0.5 * self.config.click_noise_win_s
            });
            if count >= 40 && span_ok {
                let mut values: Vec<f64> = self.noise_buf.iter().map(|entry| entry.1).collect();
                values.sort_by(|left, right| {
                    left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal)
                });
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    clippy::cast_precision_loss,
                    clippy::as_conversions,
                    reason = "the percentile product is bounded by the buffer length"
                )]
                let index = ((self.config.click_noise_pct * count as f64) as usize).min(count - 1);
                self.noise = values.get(index).copied();
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one state machine transcribed from the MousePods click detector"
    )]
    fn clicks(
        &mut self,
        t_s: f64,
        hp: Vec3,
        hmag: f64,
        rmag: f64,
        suppressed: bool,
    ) -> Vec<GestureEvent> {
        let mut out = Vec::new();
        self.noise_update(t_s, hmag, rmag);
        let thr = self.click_threshold();
        let imp_min = self.config.chew_impulse_min;
        let lo = (thr * self.config.click_low_frac).min(imp_min);
        self.rhist.push_back((t_s, rmag));
        while self.rhist.front().is_some_and(|front| front.0 < t_s - 1.5) {
            let _ = self.rhist.pop_front();
        }
        let mut finished: Option<(Spike, f64)> = None;
        if let Some(spike) = &mut self.spike {
            if hmag > spike.peak {
                spike.peak = hmag;
                spike.t_peak_s = t_s;
                spike.vec = hp;
            }
            if rmag > spike.gyro_max_dps {
                spike.gyro_max_dps = rmag;
            }
            let dur_s = t_s - spike.t0_s;
            let end_level = (lo * 0.5).max(self.config.click_end_frac * spike.peak);
            if hmag < end_level || dur_s > 3.0 * self.config.click_max_ms / 1000.0 {
                finished = self.spike.take().map(|done| (done, dur_s));
            }
        } else if hmag > lo && t_s - self.last_click_t_s >= self.config.click_refractory_ms / 1000.0
        {
            self.spike = Some(Spike {
                t0_s: t_s,
                peak: hmag,
                t_peak_s: t_s,
                vec: hp,
                thr,
                gyro_max_dps: rmag,
            });
        }
        if let Some((spike, dur_s)) = finished {
            let spike_thr = spike.thr;
            let echo = spike.t_peak_s - self.last_click_t_s <= self.config.click_echo_s
                && spike.peak < self.config.click_echo_frac * self.last_click_peak;
            if dur_s > self.config.click_max_ms / 1000.0 && spike.peak >= imp_min {
                self.seq.clear();
                self.last_impulse_t_s = spike.t_peak_s;
            } else if dur_s <= self.config.click_max_ms / 1000.0
                && !echo
                && spike.peak >= spike_thr.min(imp_min)
            {
                self.last_spike = Some(LastSpike {
                    t_s: spike.t_peak_s,
                    peak: spike.peak,
                    dur_ms: dur_s * 1000.0,
                    vec: spike.vec,
                    gyro_max_dps: spike.gyro_max_dps,
                    thr: spike_thr,
                });
                if spike.peak >= imp_min {
                    let merged = self.impulses.is_empty()
                        || spike.t_peak_s - self.last_impulse_t_s > self.config.chew_merge_s;
                    if merged {
                        self.impulses.push_back(spike.t_peak_s);
                    }
                }
                self.last_impulse_t_s = spike.t_peak_s;
                while self
                    .impulses
                    .front()
                    .is_some_and(|front| *front < t_s - self.config.chew_window_s)
                {
                    let _ = self.impulses.pop_front();
                }
                if self.impulses.len() >= self.config.chew_count {
                    if t_s >= self.chew_until_s {
                        self.rejected.chew += 1;
                    }
                    self.chew_until_s = t_s + self.config.chew_hold_s;
                    self.seq.clear();
                } else if spike.peak >= spike_thr && !suppressed && t_s >= self.chew_until_s {
                    self.seq.push(SeqEntry {
                        t_s: spike.t_peak_s,
                        peak: spike.peak,
                        vec: spike.vec,
                        dur_s,
                        gyro_max_dps: spike.gyro_max_dps,
                        thr: spike_thr,
                    });
                    self.last_click_t_s = spike.t_peak_s;
                    self.last_click_peak = spike.peak;
                }
            }
        }
        if !self.seq.is_empty() && t_s - self.last_impulse_t_s > self.config.click_quiet_s {
            let seq = std::mem::take(&mut self.seq);
            if t_s < self.chew_until_s || suppressed {
                return out;
            }
            if seq
                .iter()
                .any(|entry| self.gyro_mean_dps(entry.t_s) > self.config.click_max_gyro_dps)
            {
                self.rejected.motion += 1;
                return out;
            }
            if let [entry] = seq.as_slice() {
                let entry = *entry;
                out.push(self.single_event(entry));
            } else if let [first, second] = seq.as_slice() {
                let (first, second) = (*first, *second);
                let interval = second.t_s - first.t_s;
                if (self.config.double_min_s..=self.config.double_max_s).contains(&interval) {
                    out.push(self.double_event(first, second, interval));
                }
            }
        }
        out
    }

    fn single_event(&self, entry: SeqEntry) -> GestureEvent {
        let (axis, side) = self.side_of(entry.vec);
        GestureEvent {
            t_s: entry.t_s,
            kind: GestureKind::TeethClick,
            confidence: (entry.peak / (2.0 * entry.thr)).clamp(0.0, 1.0),
            peak: entry.peak,
            axis,
            side,
            vec: entry.vec,
            dur_ms: entry.dur_s * 1000.0,
            gyro_mean_dps: self.gyro_mean_dps(entry.t_s),
            gyro_max_dps: entry.gyro_max_dps,
            thr: entry.thr,
            interval_s: None,
            start: None,
            lobes: None,
            action: None,
            blocked: false,
        }
    }

    fn double_event(&self, first: SeqEntry, second: SeqEntry, interval: f64) -> GestureEvent {
        let (axis, side) = self.side_of(first.vec);
        let thr = first.thr.max(second.thr);
        let peak = first.peak.min(second.peak);
        GestureEvent {
            t_s: second.t_s,
            kind: GestureKind::TeethDouble,
            confidence: (peak / (2.0 * thr)).clamp(0.0, 1.0),
            peak,
            axis,
            side,
            vec: first.vec,
            dur_ms: first.dur_s.max(second.dur_s) * 1000.0,
            gyro_mean_dps: self.gyro_mean_dps(first.t_s),
            gyro_max_dps: first.gyro_max_dps.max(second.gyro_max_dps),
            thr,
            interval_s: Some(interval),
            start: None,
            lobes: None,
            action: None,
            blocked: false,
        }
    }

    fn side_of(&self, vec: Vec3) -> (String, Option<String>) {
        let (dominant_value, axis_char) =
            if vec.x.abs() >= vec.y.abs() && vec.x.abs() >= vec.z.abs() {
                (vec.x, "x")
            } else if vec.y.abs() >= vec.z.abs() {
                (vec.y, "y")
            } else {
                (vec.z, "z")
            };
        let sign = if dominant_value >= 0.0 { "+" } else { "-" };
        let axis = format!("{sign}{axis_char}");
        let spec = self.config.click_side_axis.trim().to_ascii_lowercase();
        let side = spec.chars().last().and_then(|last| {
            let component = match last {
                'x' => vec.x,
                'y' => vec.y,
                'z' => vec.z,
                _ => return None,
            };
            if component.abs() > 0.5 * dominant_value.abs() {
                let spec_sign = if spec.starts_with('-') { -1.0 } else { 1.0 };
                Some(
                    if component * spec_sign > 0.0 {
                        "gauche"
                    } else {
                        "droite"
                    }
                    .to_string(),
                )
            } else {
                None
            }
        });
        (axis, side)
    }
}

fn band_fraction(values: &[f64], fs: f64, lo: f64, hi: f64) -> (f64, f64) {
    let count = values.len();
    if count < 8 {
        return (0.0, 0.0);
    }
    let mean = values.iter().sum::<f64>() / count_f64(count);
    let centered: Vec<f64> = values.iter().map(|value| value - mean).collect();
    let rms = (centered.iter().map(|value| value * value).sum::<f64>() / count_f64(count)).sqrt();
    let mut band = 0.0;
    let mut total = 0.0;
    let mut freq = 0.5;
    while freq <= 8.0 + 1.0e-9 {
        let omega = 2.0 * std::f64::consts::PI * freq / fs;
        let mut real = 0.0;
        let mut imag = 0.0;
        for (index, value) in centered.iter().enumerate() {
            let phase = omega * count_f64(index);
            real += value * phase.cos();
            imag += value * phase.sin();
        }
        let power = real * real + imag * imag;
        total += power;
        if (lo..=hi).contains(&freq) {
            band += power;
        }
        freq += 0.25;
    }
    (if total > 0.0 { band / total } else { 0.0 }, rms)
}

fn follow_base(angle: f64, base: f64, tau_s: f64, dt_s: f64) -> f64 {
    let follow = (dt_s / tau_s).min(1.0);
    base + (angle - base) * follow
}

fn rate_component(rates: Vec3, axis: usize) -> f64 {
    match axis {
        0 => rates.x,
        1 => rates.y,
        _ => rates.z,
    }
}

fn head_event(
    kind: GestureKind,
    t_s: f64,
    confidence: f64,
    peak: f64,
    start: Option<String>,
    lobes: Option<usize>,
) -> GestureEvent {
    GestureEvent {
        t_s,
        kind,
        confidence: confidence.clamp(0.0, 1.0),
        peak,
        axis: String::new(),
        side: None,
        vec: Vec3::ZERO,
        dur_ms: 0.0,
        gyro_mean_dps: 0.0,
        gyro_max_dps: 0.0,
        thr: 0.0,
        interval_s: None,
        start,
        lobes,
        action: None,
        blocked: false,
    }
}

#[cfg(test)]
#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "synthetic 200 Hz signal generation in tests"
)]
mod tests {
    use super::{GestureConfig, GestureDetector, GestureEvent, GestureKind, RejectedCounts};
    use crate::buffer::{BufferStats, GestureSample, SensorBuffer};
    use crate::router::GestureRouter;
    use pods_motion::Vec3;

    const FS: f64 = 200.0;
    const DT_S: f64 = 1.0 / FS;

    struct Rng(u64);

    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn uniform(&mut self) -> f64 {
            let top = u32::try_from(self.next_u64() >> 32).unwrap_or(u32::MAX);
            f64::from(top) / 4_294_967_296.0
        }

        fn gauss(&mut self) -> f64 {
            let u1 = self.uniform().max(1.0e-12);
            let u2 = self.uniform();
            (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
        }
    }

    struct Synth {
        t_s: f64,
        rows: Vec<GestureSample>,
        rng: Rng,
    }

    impl Synth {
        fn new() -> Self {
            Self {
                t_s: 1.0,
                rows: Vec::new(),
                rng: Rng(1),
            }
        }

        fn add(&mut self, secs: f64, rate: impl Fn(f64) -> Vec3, acc: impl Fn(f64) -> Vec3) {
            let steps = (secs * FS).round() as usize;
            for index in 0..steps {
                let local = index as f64 / FS;
                let accel = acc(local);
                let rates = rate(local);
                self.rows.push(GestureSample::new(
                    self.t_s,
                    rates,
                    accel,
                    Vec3::new(0.0, 0.0, 1000.0),
                    rates,
                ));
                self.t_s += DT_S;
            }
        }

        fn add_skip(&mut self, secs: f64, skip: impl Fn(f64) -> bool) {
            let steps = (secs * FS).round() as usize;
            for index in 0..steps {
                let local = index as f64 / FS;
                if !skip(local) {
                    let zero = Vec3::ZERO;
                    self.rows.push(GestureSample::new(
                        self.t_s,
                        zero,
                        zero,
                        Vec3::new(0.0, 0.0, 1000.0),
                        zero,
                    ));
                }
                self.t_s += DT_S;
            }
        }

        fn add_noise(&mut self, secs: f64, sigma: f64) {
            let steps = (secs * FS).round() as usize;
            for _ in 0..steps {
                let accel = Vec3::new(
                    self.rng.gauss() * sigma,
                    self.rng.gauss() * sigma,
                    self.rng.gauss() * sigma,
                );
                self.rows.push(GestureSample::new(
                    self.t_s,
                    Vec3::ZERO,
                    accel,
                    Vec3::new(0.0, 0.0, 1000.0),
                    Vec3::ZERO,
                ));
                self.t_s += DT_S;
            }
        }

        fn still(&mut self, secs: f64) {
            self.add(secs, |_| Vec3::ZERO, |_| Vec3::ZERO);
        }

        fn click(&mut self, amp: f64) {
            self.add(
                0.01,
                |_| Vec3::ZERO,
                move |_| Vec3::new(amp, 0.3 * amp, 0.0),
            );
        }

        fn events(&self) -> (Vec<GestureEvent>, BufferStats, RejectedCounts) {
            self.events_with(&GestureConfig {
                require_activation: false,
                ..GestureConfig::default()
            })
        }

        fn events_with(
            &self,
            config: &GestureConfig,
        ) -> (Vec<GestureEvent>, BufferStats, RejectedCounts) {
            replay(&self.rows, config)
        }
    }

    fn replay(
        rows: &[GestureSample],
        config: &GestureConfig,
    ) -> (Vec<GestureEvent>, BufferStats, RejectedCounts) {
        let mut buffer = SensorBuffer::with_keep_s(0.03, 1.0e9);
        let mut detector = GestureDetector::new(config.clone());
        let mut router = GestureRouter::new();
        let mut events = Vec::new();
        for row in rows {
            for sample in buffer.push(*row) {
                for mut event in detector.feed(sample) {
                    drop(router.route(&mut event, config));
                    events.push(event);
                }
            }
        }
        let stats = buffer.stats();
        let rejected = detector.rejected();
        (events, stats, rejected)
    }

    fn types(events: &[GestureEvent]) -> Vec<&'static str> {
        events.iter().map(|event| event.kind.name()).collect()
    }

    fn ringing(amp: f64) -> impl Fn(f64) -> Vec3 {
        move |t_s| {
            let decay = amp * (-t_s / 0.05).exp();
            Vec3::new(
                decay * (2.0 * std::f64::consts::PI * 40.0 * t_s).cos(),
                0.3 * decay,
                0.0,
            )
        }
    }

    #[test]
    fn single_click() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(3.0);
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(types(&events), ["teeth_click"]);
        assert!(events[0].confidence > 0.5);
        assert_eq!(events[0].axis, "+x");
        assert_eq!(events[0].side, None);
    }

    #[test]
    fn side_when_axis_configured() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(3.0);
        synth.still(1.0);
        let config = GestureConfig {
            require_activation: false,
            click_side_axis: "-x".to_string(),
            ..GestureConfig::default()
        };
        let (events, _, _) = synth.events_with(&config);
        assert_eq!(events[0].side.as_deref(), Some("droite"));
    }

    #[test]
    fn double_click() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(3.0);
        synth.still(0.2);
        synth.click(3.0);
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(types(&events), ["teeth_double"]);
        let interval = events[0].interval_s.unwrap_or(0.0);
        assert!((interval - 0.21).abs() < 0.02, "interval {interval}");
    }

    #[test]
    fn too_slow_is_two_singles() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(3.0);
        synth.still(0.9);
        synth.click(3.0);
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(types(&events), ["teeth_click", "teeth_click"]);
    }

    #[test]
    fn small_bump_ignored() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(0.5);
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn chewing_rejected() {
        let mut synth = Synth::new();
        synth.still(1.0);
        for _ in 0..8 {
            synth.click(2.5);
            synth.still(0.37);
        }
        synth.still(1.0);
        let (events, _, rejected) = synth.events();
        assert_eq!(events.len(), 0, "events {:?}", types(&events));
        assert!(rejected.chew >= 1);
    }

    #[test]
    fn click_during_head_rotation_ignored() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(0.15, |_| Vec3::new(120.0, 0.0, 0.0), |_| Vec3::ZERO);
        synth.add(
            0.01,
            |_| Vec3::new(120.0, 0.0, 0.0),
            |_| Vec3::new(3.0, 1.0, 0.0),
        );
        synth.add(0.15, |_| Vec3::new(120.0, 0.0, 0.0), |_| Vec3::ZERO);
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert!(!types(&events).contains(&GestureKind::TeethClick.name()));
    }

    #[test]
    fn click_gyro_jolt_accepted() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(
            0.01,
            |_| Vec3::new(80.0, 0.0, 0.0),
            |_| Vec3::new(3.0, 1.0, 0.0),
        );
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(types(&events), ["teeth_click"]);
    }

    #[test]
    fn no_double_across_gap() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(3.0);
        synth.add_skip(0.2, |t_s| (0.05..0.15).contains(&t_s));
        synth.click(3.0);
        synth.still(1.0);
        let (events, stats, _) = synth.events();
        assert!(!types(&events).contains(&GestureKind::TeethDouble.name()));
        assert_eq!(stats.gaps, 1);
    }

    #[test]
    fn walking_suppresses_clicks() {
        let mut synth = Synth::new();
        synth.still(1.0);
        let walk = |t_s: f64| {
            Vec3::new(
                0.0,
                0.0,
                2.0 * (2.0 * std::f64::consts::PI * 1.8 * t_s).sin(),
            )
        };
        synth.add(4.0, |_| Vec3::ZERO, walk);
        for _ in 0..3 {
            synth.add(0.01, |_| Vec3::ZERO, |_| Vec3::new(3.0, 1.0, 0.0));
            synth.add(0.2, |_| Vec3::ZERO, walk);
            synth.add(0.01, |_| Vec3::ZERO, |_| Vec3::new(3.0, 1.0, 0.0));
            synth.add(1.0, |_| Vec3::ZERO, walk);
        }
        let (events, _, rejected) = synth.events();
        assert_eq!(events.len(), 0, "events {:?}", types(&events));
        assert!(rejected.walk >= 1);
    }

    #[test]
    fn still_is_not_walking() {
        let mut synth = Synth::new();
        synth.still(5.0);
        let (_, _, rejected) = synth.events();
        assert_eq!(rejected, RejectedCounts::default());
    }

    #[test]
    fn large_motion_suppresses() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(0.3, |_| Vec3::new(500.0, 0.0, 0.0), |_| Vec3::ZERO);
        synth.click(3.0);
        synth.still(1.0);
        let (events, _, rejected) = synth.events();
        assert!(!types(&events).contains(&GestureKind::TeethClick.name()));
        assert!(rejected.motion >= 1);
    }

    #[test]
    fn nod() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(
            0.5,
            |t_s| {
                Vec3::new(
                    0.0,
                    -120.0 * (2.0 * std::f64::consts::PI * t_s / 0.5).sin(),
                    0.0,
                )
            },
            |_| Vec3::ZERO,
        );
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(types(&events), ["nod"]);
        assert_eq!(events[0].start.as_deref(), Some("bas"));
        let expected = 120.0 * 0.25 * 2.0 / std::f64::consts::PI;
        assert!(
            (events[0].peak - expected).abs() < 1.5,
            "peak {} expected {expected}",
            events[0].peak
        );
    }

    #[test]
    fn shake() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(
            0.6,
            |t_s| {
                Vec3::new(
                    150.0 * (2.0 * std::f64::consts::PI * 2.5 * t_s).sin(),
                    0.0,
                    0.0,
                )
            },
            |_| Vec3::ZERO,
        );
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(types(&events), ["shake"]);
    }

    #[test]
    fn shake_needs_three_lobes() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(
            0.4,
            |t_s| {
                Vec3::new(
                    150.0 * (2.0 * std::f64::consts::PI * 2.5 * t_s).sin(),
                    0.0,
                    0.0,
                )
            },
            |_| Vec3::ZERO,
        );
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn diagonal_motion_not_nod() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(
            0.5,
            |t_s| {
                let wave = (2.0 * std::f64::consts::PI * t_s / 0.5).sin();
                Vec3::new(110.0 * wave, -120.0 * wave, 0.0)
            },
            |_| Vec3::ZERO,
        );
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert!(!types(&events).contains(&GestureKind::Nod.name()));
    }

    #[test]
    fn tilt_left_and_right() {
        for (sign, name) in [(60.0, "tilt_right"), (-60.0, "tilt_left")] {
            let mut synth = Synth::new();
            synth.still(1.0);
            synth.add(0.4, move |_| Vec3::new(0.0, 0.0, sign), |_| Vec3::ZERO);
            synth.still(0.5);
            synth.add(0.4, move |_| Vec3::new(0.0, 0.0, -sign), |_| Vec3::ZERO);
            synth.still(1.0);
            let (events, _, _) = synth.events();
            assert_eq!(types(&events), [name], "sign {sign}");
        }
    }

    #[test]
    fn look_up_held() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(0.4, |_| Vec3::new(0.0, 60.0, 0.0), |_| Vec3::ZERO);
        synth.still(0.8);
        synth.add(0.4, |_| Vec3::new(0.0, -60.0, 0.0), |_| Vec3::ZERO);
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(types(&events), ["look_up"]);
        assert!(events[0].peak > 20.0, "peak {}", events[0].peak);
    }

    #[test]
    fn look_down_not_held_long_enough() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(0.4, |_| Vec3::new(0.0, -60.0, 0.0), |_| Vec3::ZERO);
        synth.still(0.45);
        synth.add(0.4, |_| Vec3::new(0.0, 60.0, 0.0), |_| Vec3::ZERO);
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn look_down_held() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(0.4, |_| Vec3::new(0.0, -60.0, 0.0), |_| Vec3::ZERO);
        synth.still(0.8);
        synth.add(0.4, |_| Vec3::new(0.0, 60.0, 0.0), |_| Vec3::ZERO);
        synth.still(1.0);
        let (events, _, _) = synth.events();
        assert_eq!(types(&events), ["look_down"]);
    }

    fn nod_synth() -> Synth {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.add(
            0.5,
            |t_s| {
                Vec3::new(
                    0.0,
                    -120.0 * (2.0 * std::f64::consts::PI * t_s / 0.5).sin(),
                    0.0,
                )
            },
            |_| Vec3::ZERO,
        );
        synth.still(1.0);
        synth
    }

    #[test]
    fn nod_blocked_without_activation() {
        let synth = nod_synth();
        let (events, _, _) = synth.events_with(&GestureConfig::default());
        assert_eq!(types(&events), ["nod"]);
        assert_eq!(events[0].action, None);
        assert!(events[0].blocked);
    }

    #[test]
    fn double_click_opens_window_for_nod() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(3.0);
        synth.still(0.2);
        synth.click(3.0);
        synth.still(0.7);
        synth.add(
            0.5,
            |t_s| {
                Vec3::new(
                    0.0,
                    -120.0 * (2.0 * std::f64::consts::PI * t_s / 0.5).sin(),
                    0.0,
                )
            },
            |_| Vec3::ZERO,
        );
        synth.still(1.0);
        let (events, _, _) = synth.events_with(&GestureConfig::default());
        assert_eq!(types(&events), ["teeth_double", "nod"]);
        assert_eq!(events[0].action.as_deref(), Some("activation"));
        assert_eq!(events[1].action.as_deref(), Some("left_click"));
    }

    #[test]
    fn activation_window_expires() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(3.0);
        synth.still(0.2);
        synth.click(3.0);
        synth.still(2.5);
        synth.add(
            0.5,
            |t_s| {
                Vec3::new(
                    0.0,
                    -120.0 * (2.0 * std::f64::consts::PI * t_s / 0.5).sin(),
                    0.0,
                )
            },
            |_| Vec3::ZERO,
        );
        synth.still(1.0);
        let (events, _, _) = synth.events_with(&GestureConfig::default());
        assert_eq!(types(&events), ["teeth_double", "nod"]);
        assert_eq!(events[1].action, None);
        assert!(events[1].blocked);
    }

    #[test]
    fn strong_ringing_click_kept_at_low_threshold() {
        for thr in [0.3, 0.6] {
            let mut synth = Synth::new();
            synth.still(1.0);
            synth.add(0.2, |_| Vec3::ZERO, ringing(3.0));
            synth.still(1.0);
            let config = GestureConfig {
                require_activation: false,
                click_thresh: thr,
                ..GestureConfig::default()
            };
            let (events, _, _) = synth.events_with(&config);
            assert_eq!(types(&events), ["teeth_click"], "thr {thr}");
        }
    }

    #[test]
    fn soft_click_needs_low_threshold() {
        let mut synth = Synth::new();
        synth.still(2.0);
        synth.click(0.45);
        synth.still(1.0);
        let high = GestureConfig {
            require_activation: false,
            click_thresh: 0.6,
            ..GestureConfig::default()
        };
        assert_eq!(synth.events_with(&high).0.len(), 0);
        let low = GestureConfig {
            require_activation: false,
            click_thresh: 0.25,
            ..GestureConfig::default()
        };
        assert_eq!(types(&synth.events_with(&low).0), ["teeth_click"]);
    }

    #[test]
    fn jaw_release_echo_ignored() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(3.0);
        synth.still(0.3);
        synth.click(0.5);
        synth.still(1.0);
        let config = GestureConfig {
            require_activation: false,
            click_thresh: 0.3,
            ..GestureConfig::default()
        };
        let (events, _, rejected) = synth.events_with(&config);
        assert_eq!(types(&events), ["teeth_click"]);
        assert_eq!(rejected.chew, 0);
    }

    #[test]
    fn clicks_with_echoes_are_not_chewing() {
        let mut synth = Synth::new();
        synth.still(1.0);
        for _ in 0..3 {
            synth.click(2.0);
            synth.still(0.3);
            synth.click(0.4);
            synth.still(0.7);
        }
        synth.still(1.0);
        let config = GestureConfig {
            require_activation: false,
            click_thresh: 0.3,
            ..GestureConfig::default()
        };
        let (events, _, rejected) = synth.events_with(&config);
        assert_eq!(
            types(&events),
            ["teeth_click", "teeth_click", "teeth_click"]
        );
        assert_eq!(rejected.chew, 0);
    }

    #[test]
    fn small_pulse_does_not_mask_second_click() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(1.0);
        synth.still(0.06);
        synth.click(0.32);
        synth.still(0.12);
        synth.click(1.0);
        synth.still(1.0);
        let config = GestureConfig {
            require_activation: false,
            click_thresh: 0.6,
            ..GestureConfig::default()
        };
        assert_eq!(types(&synth.events_with(&config).0), ["teeth_double"]);
    }

    #[test]
    fn long_jolt_cancels_pending_click() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(1.5);
        synth.still(0.15);
        synth.add(
            0.3,
            |_| Vec3::ZERO,
            |t_s| {
                Vec3::new(
                    2.5 * (2.0 * std::f64::consts::PI * 6.0 * t_s).sin(),
                    0.0,
                    2.0,
                )
            },
        );
        synth.still(1.0);
        let config = GestureConfig {
            require_activation: false,
            click_thresh: 0.6,
            ..GestureConfig::default()
        };
        assert!(!types(&synth.events_with(&config).0).contains(&GestureKind::TeethClick.name()));
    }

    #[test]
    fn adaptive_threshold_rises_with_noise() {
        let mut talky = Synth::new();
        talky.still(1.0);
        talky.add_noise(3.0, 0.06);
        talky.click(0.45);
        talky.add_noise(1.0, 0.06);
        let config = GestureConfig {
            require_activation: false,
            click_thresh: 0.25,
            ..GestureConfig::default()
        };
        assert!(!types(&talky.events_with(&config).0).contains(&GestureKind::TeethClick.name()));

        let mut strong = Synth::new();
        strong.still(1.0);
        strong.add_noise(3.0, 0.06);
        strong.click(3.0);
        strong.add_noise(1.0, 0.06);
        assert!(types(&strong.events_with(&config).0).contains(&GestureKind::TeethClick.name()));

        let mut detector = GestureDetector::new(config);
        let mut buffer = SensorBuffer::new(0.03);
        for row in talky.rows.iter().take(800) {
            for sample in buffer.push(*row) {
                drop(detector.feed(sample));
            }
        }
        assert!(
            detector.click_threshold() > 0.35,
            "thr {}",
            detector.click_threshold()
        );
    }

    #[test]
    fn click_event_carries_features() {
        let mut synth = Synth::new();
        synth.still(1.0);
        synth.click(2.0);
        synth.still(1.0);
        let (events, _, _) = synth.events();
        let event = &events[0];
        assert!(event.vec.x > 0.0);
        assert!(event.dur_ms <= 120.0);
        assert!(event.thr > 0.0);
    }
}
