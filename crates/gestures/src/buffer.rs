// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! Sensor timestamped buffering: short gaps interpolated, long gaps start a new segment.

use pods_motion::Vec3;
use std::collections::VecDeque;

/// Default period assumed before enough samples establish the nominal one.
const DEFAULT_PERIOD_S: f64 = 0.005;
/// Cap on remembered inter-sample periods.
const MAX_PERIODS: usize = 400;
/// Cap on remembered duplicate flags.
const MAX_DUP_FLAGS: usize = 1000;
/// Cap on remembered real timestamps.
const MAX_REAL_TIMES: usize = 2000;
/// Cap on remembered long gaps.
const MAX_GAPS: usize = 50;
/// Gaps longer than this many nominal periods are segments, not interpolations.
const DEFAULT_MAX_PERIODS: f64 = 2.5;
/// Seconds of samples kept for `window`.
const DEFAULT_KEEP_S: f64 = 8.0;
/// Long gaps reported by `stats`, most recent last.
const STATS_GAPS_SHOWN: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GestureSample {
    /// Sensor timestamp in seconds.
    pub t_s: f64,
    pub segment: u32,
    pub interpolated: bool,
    /// Body frame gyro in degrees per second.
    pub gyro_dps: Vec3,
    /// User acceleration in m/s^2, gravity removed.
    pub accel_ms2: Vec3,
    /// Gravity in raw units (~1000 = 1 g).
    pub gravity: Vec3,
    /// Calibrated yaw, pitch and roll rates in degrees per second.
    pub rates: Vec3,
}

impl GestureSample {
    #[must_use]
    pub const fn new(
        t_s: f64,
        gyro_dps: Vec3,
        accel_ms2: Vec3,
        gravity: Vec3,
        rates: Vec3,
    ) -> Self {
        Self {
            t_s,
            segment: 0,
            interpolated: false,
            gyro_dps,
            accel_ms2,
            gravity,
            rates,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BufferStats {
    pub rate_hz: f64,
    pub nominal_hz: f64,
    pub samples: usize,
    pub interpolated: usize,
    pub short_gaps: usize,
    pub gaps: usize,
    pub gaps_ms: Vec<i64>,
    pub max_gap_ms: i64,
    pub dup_ratio: f64,
    pub dropped: usize,
    pub segment: u32,
    pub segment_s: f64,
    pub upsampled_suspect: bool,
}

#[derive(Debug, Clone)]
pub struct SensorBuffer {
    max_gap_s: f64,
    max_periods: f64,
    keep_s: f64,
    buf: VecDeque<GestureSample>,
    seg: u32,
    seg_t0_s: Option<f64>,
    last: Option<GestureSample>,
    dts_s: VecDeque<f64>,
    dup_flags: VecDeque<bool>,
    real_times_s: VecDeque<f64>,
    gaps: VecDeque<(f64, f64)>,
    n_real: usize,
    n_interp: usize,
    n_dup: usize,
    n_dropped: usize,
    n_gaps: usize,
    n_short_gaps: usize,
}

impl SensorBuffer {
    #[must_use]
    pub fn new(max_gap_s: f64) -> Self {
        Self {
            max_gap_s,
            max_periods: DEFAULT_MAX_PERIODS,
            keep_s: DEFAULT_KEEP_S,
            buf: VecDeque::new(),
            seg: 0,
            seg_t0_s: None,
            last: None,
            dts_s: VecDeque::new(),
            dup_flags: VecDeque::new(),
            real_times_s: VecDeque::new(),
            gaps: VecDeque::new(),
            n_real: 0,
            n_interp: 0,
            n_dup: 0,
            n_dropped: 0,
            n_gaps: 0,
            n_short_gaps: 0,
        }
    }

    #[must_use]
    pub fn with_keep_s(max_gap_s: f64, keep_s: f64) -> Self {
        let mut buffer = Self::new(max_gap_s);
        buffer.keep_s = keep_s;
        buffer
    }

    #[must_use]
    pub fn period_s(&self) -> f64 {
        if self.dts_s.len() >= 5 {
            median(&self.dts_s)
        } else {
            DEFAULT_PERIOD_S
        }
    }

    /// Adds one real sample, returning interpolated samples plus the real one.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "gap length is bounded by max_gap_s against the nominal period just measured"
    )]
    pub fn push(&mut self, input: GestureSample) -> Vec<GestureSample> {
        let t_s = input.t_s;
        let mut out = Vec::new();
        if let Some(last) = self.last {
            let dt_s = t_s - last.t_s;
            if dt_s <= 0.0 {
                if dt_s > -1.0 {
                    self.n_dropped += 1;
                    return out;
                }
                self.new_segment(t_s, None);
            } else {
                let dup = input.gyro_dps == last.gyro_dps
                    && input.accel_ms2 == last.accel_ms2
                    && input.gravity == last.gravity;
                push_capped(&mut self.dup_flags, dup, MAX_DUP_FLAGS);
                if dup {
                    self.n_dup += 1;
                }
                let gap_limit = self.max_gap_s.max(self.max_periods * self.period_s());
                if dt_s > gap_limit {
                    self.new_segment(t_s, Some(dt_s));
                } else {
                    let period = self.period_s();
                    push_capped(&mut self.dts_s, dt_s, MAX_PERIODS);
                    if dt_s > 1.5 * period {
                        self.n_short_gaps += 1;
                        let count = ((dt_s / period).round() as i64 - 1).max(1);
                        for step in 1..=count {
                            let fraction = step as f64 / (count + 1) as f64;
                            out.push(GestureSample {
                                t_s: last.t_s + dt_s * fraction,
                                segment: self.seg,
                                interpolated: true,
                                gyro_dps: lerp(last.gyro_dps, input.gyro_dps, fraction),
                                accel_ms2: lerp(last.accel_ms2, input.accel_ms2, fraction),
                                gravity: lerp(last.gravity, input.gravity, fraction),
                                rates: lerp(last.rates, input.rates, fraction),
                            });
                        }
                        self.n_interp += count as usize;
                    }
                }
            }
        } else {
            self.seg_t0_s = Some(t_s);
        }
        let sample = GestureSample {
            segment: self.seg,
            interpolated: false,
            ..input
        };
        out.push(sample);
        self.last = Some(sample);
        self.n_real += 1;
        push_capped(&mut self.real_times_s, t_s, MAX_REAL_TIMES);
        self.buf.extend(out.iter().copied());
        while self
            .buf
            .front()
            .is_some_and(|front| front.t_s < t_s - self.keep_s)
        {
            let _ = self.buf.pop_front();
        }
        out
    }

    /// Samples from the current segment within the last `seconds`.
    #[must_use]
    pub fn window(&self, seconds: f64) -> Vec<GestureSample> {
        let Some(last) = self.buf.back() else {
            return Vec::new();
        };
        let t_end = last.t_s;
        let mut out = Vec::new();
        for sample in self.buf.iter().rev() {
            if sample.t_s < t_end - seconds || sample.segment != self.seg {
                break;
            }
            out.push(*sample);
        }
        out.reverse();
        out
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "gap durations are small millisecond counts"
    )]
    #[must_use]
    pub fn stats(&self) -> BufferStats {
        let recent: Vec<f64> = self
            .real_times_s
            .iter()
            .copied()
            .filter(|time| {
                self.real_times_s
                    .back()
                    .is_some_and(|last| *time > last - 2.0)
            })
            .collect();
        let span = match (recent.first(), recent.last()) {
            (Some(first), Some(last)) if recent.len() > 1 => last - first,
            _ => 0.0,
        };
        let period = self.period_s();
        let gaps_ms = self
            .gaps
            .iter()
            .rev()
            .take(STATS_GAPS_SHOWN)
            .map(|(_, duration)| duration * 1000.0)
            .collect::<Vec<f64>>();
        let mut gaps_ms_int: Vec<i64> = gaps_ms.iter().map(|ms| ms.round() as i64).collect();
        gaps_ms_int.reverse();
        BufferStats {
            rate_hz: if span > 0.0 {
                count_f64(recent.len() - 1) / span
            } else {
                0.0
            },
            nominal_hz: if period > 0.0 { 1.0 / period } else { 0.0 },
            samples: self.n_real,
            interpolated: self.n_interp,
            short_gaps: self.n_short_gaps,
            gaps: self.n_gaps,
            gaps_ms: gaps_ms_int,
            max_gap_ms: self
                .gaps
                .iter()
                .map(|(_, duration)| (duration * 1000.0).round() as i64)
                .max()
                .unwrap_or(0),
            dup_ratio: count_f64(dup_count(&self.dup_flags))
                / count_f64(self.dup_flags.len().max(1)),
            dropped: self.n_dropped,
            segment: self.seg,
            segment_s: match (self.last, self.seg_t0_s) {
                (Some(last), Some(start)) => last.t_s - start,
                _ => 0.0,
            },
            upsampled_suspect: self.dup_flags.len() > 50
                && count_f64(dup_count(&self.dup_flags)) / count_f64(self.dup_flags.len()) > 0.25,
        }
    }

    fn new_segment(&mut self, t_s: f64, gap_s: Option<f64>) {
        self.seg += 1;
        self.seg_t0_s = Some(t_s);
        if let Some(gap) = gap_s {
            self.n_gaps += 1;
            push_capped(&mut self.gaps, (t_s, gap), MAX_GAPS);
        }
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "sample counts here are capped at a few thousand, exactly representable in f64"
)]
pub(crate) fn count_f64(count: usize) -> f64 {
    count as f64
}

fn push_capped<T>(deque: &mut VecDeque<T>, item: T, max_len: usize) {
    while deque.len() >= max_len {
        drop(deque.pop_front());
    }
    deque.push_back(item);
}

fn median(values: &VecDeque<f64>) -> f64 {
    let mut sorted: Vec<f64> = values.iter().copied().collect();
    sorted.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));
    let len = sorted.len();
    if len == 0 {
        return 0.0;
    }
    if len % 2 == 1 {
        sorted.get(len / 2).copied().unwrap_or(0.0)
    } else {
        let lower = sorted.get(len / 2 - 1).copied().unwrap_or(0.0);
        let upper = sorted.get(len / 2).copied().unwrap_or(0.0);
        f64::midpoint(lower, upper)
    }
}

fn lerp(left: Vec3, right: Vec3, fraction: f64) -> Vec3 {
    left + (right - left).scale(fraction)
}

fn dup_count(flags: &VecDeque<bool>) -> usize {
    flags.iter().filter(|flag| **flag).count()
}

#[cfg(test)]
#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "test timestamps are small bounded counts"
)]
mod tests {
    use super::{GestureSample, SensorBuffer};
    use pods_motion::Vec3;

    fn push_seq(
        buffer: &mut SensorBuffer,
        times: &[f64],
        value: fn(usize) -> Vec3,
    ) -> Vec<GestureSample> {
        let mut out = Vec::new();
        for (index, time) in times.iter().enumerate() {
            out.extend(buffer.push(GestureSample::new(
                *time,
                value(index),
                Vec3::ZERO,
                Vec3::new(0.0, 0.0, 1000.0),
                Vec3::ZERO,
            )));
        }
        out
    }

    #[test]
    fn short_gap_is_interpolated() {
        let mut buffer = SensorBuffer::new(0.03);
        let mut times: Vec<f64> = (0..50).map(|index| f64::from(index) * 0.005).collect();
        times.extend((0..20).map(|index| 0.245 + 0.025 + f64::from(index) * 0.005));
        let out = push_seq(&mut buffer, &times, |index| {
            Vec3::new(index as f64, 0.0, 0.0)
        });
        let stats = buffer.stats();
        assert_eq!(stats.gaps, 0);
        assert_eq!(stats.interpolated, 4);
        assert!(out.iter().all(|sample| sample.segment == out[0].segment));
        let mids: Vec<&GestureSample> = out.iter().filter(|sample| sample.interpolated).collect();
        assert_eq!(mids.len(), 4);
        for mid in &mids {
            assert!(out[49].gyro_dps.x < mid.gyro_dps.x && mid.gyro_dps.x < out[54].gyro_dps.x);
        }
        assert!(
            (stats.nominal_hz - 200.0).abs() < 2.0,
            "nominal {}",
            stats.nominal_hz
        );
    }

    #[test]
    fn long_gap_starts_new_segment() {
        let mut buffer = SensorBuffer::new(0.03);
        let mut times: Vec<f64> = (0..50).map(|index| f64::from(index) * 0.005).collect();
        times.extend((0..20).map(|index| 0.245 + 0.130 + f64::from(index) * 0.005));
        let out = push_seq(&mut buffer, &times, |index| {
            Vec3::new(index as f64, 0.0, 0.0)
        });
        let stats = buffer.stats();
        assert_eq!(stats.gaps, 1);
        assert_eq!(stats.max_gap_ms, 130);
        assert_eq!(stats.interpolated, 0);
        assert_eq!(out[out.len() - 1].segment, out[0].segment + 1);
        assert_eq!(buffer.window(10.0).len(), 20);
    }

    #[test]
    fn duplicates_and_out_of_order() {
        let mut buffer = SensorBuffer::new(0.03);
        let times: Vec<f64> = (0..200).map(|index| f64::from(index) * 0.005).collect();
        push_seq(&mut buffer, &times, |index| {
            Vec3::new((index / 2) as f64, 0.0, 0.0)
        });
        buffer.push(GestureSample::new(
            0.5,
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, 1000.0),
            Vec3::ZERO,
        ));
        let stats = buffer.stats();
        assert!(
            (stats.dup_ratio - 0.5).abs() < 0.02,
            "dup {}",
            stats.dup_ratio
        );
        assert!(stats.upsampled_suspect);
        assert_eq!(stats.dropped, 1);
        assert!(
            (stats.rate_hz - 200.0).abs() < 2.0,
            "rate {}",
            stats.rate_hz
        );
    }
}
