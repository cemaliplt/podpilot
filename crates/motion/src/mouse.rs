// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! Relative (souris) head mouse mapping from yaw and pitch rates to pixels.
#![expect(
    clippy::cast_possible_truncation,
    clippy::as_conversions,
    reason = "fractional pixels truncate toward zero into a relative event value"
)]

use crate::filter::{OneEuroFilter, soft_deadzone};

/// Speed in degrees per second where the acceleration term reaches 1.
const ACCEL_SPEED_REF_DPS: f64 = 60.0;
/// Cap on the acceleration multiplier term.
const ACCEL_SPEED_CAP: f64 = 2.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MouseConfig {
    pub px_per_deg: f64,
    pub acceleration: f64,
    pub rate_deadzone_dps: f64,
    pub sensitivity_x: f64,
    pub sensitivity_y: f64,
    pub invert_x: bool,
    pub invert_y: bool,
    pub smoothing: f64,
}

impl Default for MouseConfig {
    fn default() -> Self {
        Self {
            px_per_deg: 20.0,
            acceleration: 1.0,
            rate_deadzone_dps: 2.5,
            sensitivity_x: 1.0,
            sensitivity_y: 1.0,
            invert_x: false,
            invert_y: false,
            smoothing: 0.35,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HeadMouse {
    config: MouseConfig,
    yaw_filter: OneEuroFilter,
    pitch_filter: OneEuroFilter,
    velocity_x_px_s: f64,
    velocity_y_px_s: f64,
    fraction_x_px: f64,
    fraction_y_px: f64,
}

impl HeadMouse {
    #[must_use]
    pub fn new(config: MouseConfig) -> Self {
        Self {
            yaw_filter: OneEuroFilter::for_smoothing(config.smoothing),
            pitch_filter: OneEuroFilter::for_smoothing(config.smoothing),
            velocity_x_px_s: 0.0,
            velocity_y_px_s: 0.0,
            fraction_x_px: 0.0,
            fraction_y_px: 0.0,
            config,
        }
    }

    pub fn set_config(&mut self, config: MouseConfig) {
        self.yaw_filter = OneEuroFilter::for_smoothing(config.smoothing);
        self.pitch_filter = OneEuroFilter::for_smoothing(config.smoothing);
        self.config = config;
    }

    /// Sets the cursor velocity from yaw and pitch rates; call `render` once per sample.
    pub fn on_rates(&mut self, yaw_deg_s: f64, pitch_deg_s: f64, dt_s: f64) {
        let yaw = self.yaw_filter.filter(yaw_deg_s, dt_s);
        let pitch = self.pitch_filter.filter(pitch_deg_s, dt_s);
        let dead_yaw = soft_deadzone(yaw, self.config.rate_deadzone_dps);
        let dead_pitch = soft_deadzone(pitch, self.config.rate_deadzone_dps);
        let speed = dead_yaw.hypot(dead_pitch);
        let gain = self.config.px_per_deg
            * (1.0 + self.config.acceleration * (speed / ACCEL_SPEED_REF_DPS).min(ACCEL_SPEED_CAP));
        let sign_x = if self.config.invert_x { -1.0 } else { 1.0 };
        let sign_y = if self.config.invert_y { -1.0 } else { 1.0 };
        self.velocity_x_px_s = sign_x * dead_yaw * gain * self.config.sensitivity_x;
        self.velocity_y_px_s = -sign_y * dead_pitch * gain * self.config.sensitivity_y;
    }

    /// Returns whole pixels for one sample, carrying the fraction to the next.
    pub fn render(&mut self, dt_s: f64) -> (i32, i32) {
        self.fraction_x_px += self.velocity_x_px_s * dt_s;
        self.fraction_y_px += self.velocity_y_px_s * dt_s;
        let whole_x = self.fraction_x_px.trunc() as i32;
        let whole_y = self.fraction_y_px.trunc() as i32;
        self.fraction_x_px -= f64::from(whole_x);
        self.fraction_y_px -= f64::from(whole_y);
        (whole_x, whole_y)
    }

    #[must_use]
    pub const fn velocity_px_s(&self) -> (f64, f64) {
        (self.velocity_x_px_s, self.velocity_y_px_s)
    }
}

impl Default for HeadMouse {
    fn default() -> Self {
        Self::new(MouseConfig::default())
    }
}

#[cfg(test)]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "test pixel totals are small bounded counts"
)]
mod tests {
    use super::{HeadMouse, MouseConfig};

    const DT_S: f64 = 0.01;

    fn feed(mouse: &mut HeadMouse, yaw: f64, pitch: f64, steps: usize) -> (i32, i32) {
        let mut total = (0_i32, 0_i32);
        for _ in 0..steps {
            mouse.on_rates(yaw, pitch, DT_S);
            let (dx, dy) = mouse.render(DT_S);
            total.0 += dx;
            total.1 += dy;
        }
        total
    }

    #[test]
    fn moves_right_and_up() {
        let mut right = HeadMouse::default();
        let (dx, dy) = feed(&mut right, 30.0, 0.0, 50);
        assert!(dx > 100, "dx {dx}");
        assert!(dy.abs() <= 2, "dy {dy}");
        let mut up = HeadMouse::default();
        let (_, dy) = feed(&mut up, 0.0, 30.0, 50);
        assert!(dy < -100, "dy {dy}");
    }

    #[test]
    fn deadzone_blocks_drift() {
        let mut mouse = HeadMouse::default();
        let (dx, dy) = feed(&mut mouse, 1.5, -1.5, 200);
        assert_eq!(dx.abs() + dy.abs(), 0);
    }

    #[test]
    fn acceleration_reaches_farther_at_speed() {
        let mut slow = HeadMouse::default();
        let (slow_dx, _) = feed(&mut slow, 20.0, 0.0, 100);
        let mut fast = HeadMouse::default();
        let (fast_dx, _) = feed(&mut fast, 100.0, 0.0, 20);
        assert!(
            f64::from(fast_dx) > f64::from(slow_dx) * 1.3,
            "slow {slow_dx} fast {fast_dx}"
        );
    }

    #[test]
    fn sensitivity_and_invert_scale_the_move() {
        let mut plain = HeadMouse::default();
        let (plain_dx, _) = feed(&mut plain, 30.0, 0.0, 50);
        let config = MouseConfig {
            sensitivity_x: 2.0,
            invert_x: true,
            ..MouseConfig::default()
        };
        let mut doubled = HeadMouse::new(config);
        let (doubled_dx, _) = feed(&mut doubled, 30.0, 0.0, 50);
        let tolerance = f64::from(plain_dx.abs()) * 0.05;
        assert!(
            (f64::from(doubled_dx) + 2.0 * f64::from(plain_dx)).abs() <= tolerance,
            "plain {plain_dx} doubled {doubled_dx}"
        );
    }

    #[test]
    fn fractional_pixels_accumulate() {
        let mut mouse = HeadMouse::default();
        // Just past the deadzone: a fraction of a pixel per sample, never a whole one at first.
        let (dx, _) = feed(&mut mouse, 3.0, 0.0, 100);
        assert!((5..=15).contains(&dx), "dx {dx}");
    }
}
