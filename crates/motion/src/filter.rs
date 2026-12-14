// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! One Euro smoothing for the yaw and pitch rates, plus the soft deadzone.

/// Derivative cutoff in hertz, as in the MousePods default.
const DEFAULT_DCUTOFF_HZ: f64 = 1.0;
/// Beta used for the rate filters built from a smoothing setting.
const RATE_BETA: f64 = 0.02;
/// Minimum cutoff at smoothing 0 (raw) and the top of its range.
const MINCUTOFF_RAW_HZ: f64 = 8.0;
/// Minimum cutoff at smoothing 1 (most smooth).
const MINCUTOFF_SMOOTH_HZ: f64 = 0.6;

#[derive(Debug, Clone)]
pub struct OneEuroFilter {
    mincutoff_hz: f64,
    beta: f64,
    x: Option<f64>,
    dx: f64,
}

impl OneEuroFilter {
    #[must_use]
    pub fn new(mincutoff_hz: f64, beta: f64) -> Self {
        Self {
            mincutoff_hz,
            beta,
            x: None,
            dx: 0.0,
        }
    }

    /// Builds a rate filter from MousePods `smoothing` (0 raw, 1 most smooth).
    #[must_use]
    pub fn for_smoothing(smoothing: f64) -> Self {
        let clamped = smoothing.clamp(0.0, 1.0);
        let mincutoff_hz = MINCUTOFF_RAW_HZ + (MINCUTOFF_SMOOTH_HZ - MINCUTOFF_RAW_HZ) * clamped;
        Self::new(mincutoff_hz, RATE_BETA)
    }

    pub fn reset(&mut self, value: f64) {
        self.x = Some(value);
        self.dx = 0.0;
    }

    pub fn filter(&mut self, value: f64, dt_s: f64) -> f64 {
        let Some(previous) = self.x else {
            self.reset(value);
            return value;
        };
        if dt_s <= 0.0 {
            self.reset(value);
            return value;
        }
        let derivative = (value - previous) / dt_s;
        self.dx += alpha(DEFAULT_DCUTOFF_HZ, dt_s) * (derivative - self.dx);
        let cutoff = self.mincutoff_hz + self.beta * self.dx.abs();
        let smoothed = previous + alpha(cutoff, dt_s) * (value - previous);
        self.x = Some(smoothed);
        smoothed
    }
}

fn alpha(cutoff_hz: f64, dt_s: f64) -> f64 {
    1.0 / (1.0 + 1.0 / (2.0 * std::f64::consts::PI * cutoff_hz * dt_s))
}

/// Zero inside the deadzone, linear past it.
#[must_use]
pub fn soft_deadzone(value: f64, deadzone: f64) -> f64 {
    let magnitude = value.abs();
    if magnitude <= deadzone {
        0.0
    } else {
        value.signum() * (magnitude - deadzone)
    }
}

#[cfg(test)]
mod tests {
    use super::{OneEuroFilter, soft_deadzone};

    #[test]
    fn first_sample_passes_through() {
        let mut filter = OneEuroFilter::new(8.0, 0.02);
        assert!((filter.filter(30.0, 0.01) - 30.0).abs() < 1.0e-9);
    }

    #[test]
    fn constant_input_stays_constant() {
        let mut filter = OneEuroFilter::new(8.0, 0.02);
        for _ in 0..50 {
            let out = filter.filter(12.5, 0.01);
            assert!((out - 12.5).abs() < 1.0e-9);
        }
    }

    #[test]
    fn step_converges_to_new_value() {
        let mut filter = OneEuroFilter::new(8.0, 0.02);
        filter.filter(0.0, 0.01);
        let mut out = 0.0;
        for _ in 0..100 {
            out = filter.filter(10.0, 0.01);
        }
        assert!((out - 10.0).abs() < 0.1);
    }

    #[test]
    fn soft_deadzone_removes_magnitude() {
        assert_eq!(soft_deadzone(1.5, 2.5), 0.0);
        assert_eq!(soft_deadzone(2.5, 2.5), 0.0);
        assert!((soft_deadzone(5.0, 2.5) - 2.5).abs() < 1.0e-9);
        assert!((soft_deadzone(-5.0, 2.5) + 2.5).abs() < 1.0e-9);
    }
}
