// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! Orientation independent yaw, pitch and roll rates with gyro bias removal.
#![expect(
    clippy::arithmetic_side_effects,
    reason = "sensor float maths: inputs are bounded sensor readings and small fixed steps"
)]

use crate::math::Vec3;
use std::collections::VecDeque;

/// Samples kept for the stillness window.
const WINDOW_SAMPLES: usize = 40;
/// Minimum samples before stillness can be accepted.
const WINDOW_MIN_SAMPLES: usize = 8;
/// Gravity direction smoothing factor per sample.
const GRAVITY_SMOOTHING: f64 = 0.15;
/// Degrees of gravity drift allowed across the stillness window.
const STILL_GRAVITY_DRIFT_DEG: f64 = 1.5;
/// Largest bias jump accepted before the bias is known.
const BIAS_FIRST_JUMP_DPS: f64 = 20.0;
/// Largest bias jump accepted once the bias is known.
const BIAS_TRACK_JUMP_DPS: f64 = 5.0;
/// Minimum gravity length that counts as a reading, in raw units.
const GRAVITY_MIN_LEN: f64 = 1.0e-3;
/// Smallest usable horizontal component of the lateral axis before the previous one is kept.
const LAT_HORIZONTAL_MIN_LEN: f64 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiasConfig {
    pub still_range_dps: f64,
    pub still_time_s: f64,
    pub rate: f64,
}

impl Default for BiasConfig {
    fn default() -> Self {
        Self {
            still_range_dps: 3.0,
            still_time_s: 0.4,
            rate: 0.03,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Profile {
    pub yaw_sign: f64,
    pub lat: Vec3,
    pub pitch_sign: f64,
    pub roll_sign: f64,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            yaw_sign: 1.0,
            lat: Vec3::new(0.0, 0.0, 1.0),
            pitch_sign: 1.0,
            roll_sign: 1.0,
        }
    }
}

/// Angular rates in degrees per second.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rates {
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
}

/// Integrates one calibration movement in the body frame.
#[derive(Debug, Clone)]
pub struct CalibAccumulator {
    bias: Vec3,
    up: Vec3,
    yaw_deg: f64,
    horiz: Vec3,
}

impl CalibAccumulator {
    #[must_use]
    pub fn new(bias: Vec3, gravity_ref: Vec3) -> Self {
        Self {
            bias,
            up: gravity_ref.normalized(),
            yaw_deg: 0.0,
            horiz: Vec3::ZERO,
        }
    }

    pub fn add(&mut self, gyro_dps: Vec3, dt_s: f64) {
        let corrected = gyro_dps - self.bias;
        self.yaw_deg += corrected.dot(self.up) * dt_s;
        self.horiz = self.horiz + corrected.reject(self.up).scale(dt_s);
    }

    #[must_use]
    pub const fn yaw_deg(&self) -> f64 {
        self.yaw_deg
    }

    #[must_use]
    pub const fn horiz(&self) -> Vec3 {
        self.horiz
    }

    #[must_use]
    pub fn horiz_deg(&self) -> f64 {
        self.horiz.len()
    }
}

/// Builds a profile from the integrated left, up and right calibration movements.
#[must_use]
pub fn profile_from_calibration(
    up: Vec3,
    yaw_left_integral_deg: f64,
    up_horiz_integral: Vec3,
    roll_right_integral: Vec3,
) -> Profile {
    let up = up.normalized();
    let lat = up_horiz_integral.normalized();
    let fwd = up.cross(lat.reject(up).normalized());
    Profile {
        yaw_sign: if yaw_left_integral_deg > 0.0 {
            -1.0
        } else {
            1.0
        },
        lat,
        pitch_sign: 1.0,
        roll_sign: if roll_right_integral.dot(fwd) > 0.0 {
            1.0
        } else {
            -1.0
        },
    }
}

#[derive(Debug, Clone)]
pub struct MotionEngine {
    bias_config: BiasConfig,
    profile: Profile,
    lat: Vec3,
    bias: Vec3,
    bias_ok: bool,
    gravity: Option<Vec3>,
    lat_horizontal: Option<Vec3>,
    gyro_window: VecDeque<Vec3>,
    gravity_window: VecDeque<Vec3>,
    still_t_s: f64,
}

impl MotionEngine {
    #[must_use]
    pub fn new(bias_config: BiasConfig, profile: Profile) -> Self {
        let lat = profile.lat.normalized();
        Self {
            bias_config,
            profile,
            lat,
            bias: Vec3::ZERO,
            bias_ok: false,
            gravity: None,
            lat_horizontal: None,
            gyro_window: VecDeque::new(),
            gravity_window: VecDeque::new(),
            still_t_s: 0.0,
        }
    }

    pub fn set_profile(&mut self, profile: Profile) {
        self.lat = profile.lat.normalized();
        self.lat_horizontal = None;
        self.profile = profile;
    }

    #[must_use]
    pub const fn bias(&self) -> Vec3 {
        self.bias
    }

    #[must_use]
    pub const fn bias_ok(&self) -> bool {
        self.bias_ok
    }

    #[must_use]
    pub const fn gravity(&self) -> Option<Vec3> {
        self.gravity
    }

    #[must_use]
    pub const fn lat(&self) -> Vec3 {
        self.lat
    }

    /// `gyro_dps` is body frame, `gravity` is raw (~1000 = 1 g) in body frame.
    pub fn step(&mut self, gyro_dps: Vec3, gravity: Vec3, dt_s: f64) -> Rates {
        if gravity.len() > GRAVITY_MIN_LEN {
            let measured = gravity.normalized();
            self.gravity = Some(match self.gravity {
                None => measured,
                Some(previous) => {
                    { previous + (measured - previous).scale(GRAVITY_SMOOTHING) }.normalized()
                }
            });
        }
        let Some(up) = self.gravity else {
            return Rates::default();
        };
        self.update_bias(gyro_dps, up, dt_s);
        let corrected = gyro_dps - self.bias;
        let yaw = corrected.dot(up);
        let lat_horizontal = self.horizontal_lat(up);
        let horizontal_rate = corrected.reject(up);
        let pitch = horizontal_rate.dot(lat_horizontal);
        let roll = horizontal_rate.dot(up.cross(lat_horizontal));
        Rates {
            yaw: yaw * self.profile.yaw_sign,
            pitch: pitch * self.profile.pitch_sign,
            roll: roll * self.profile.roll_sign,
        }
    }

    fn horizontal_lat(&mut self, up: Vec3) -> Vec3 {
        let projected = self.lat.reject(up);
        let chosen = if projected.len() < LAT_HORIZONTAL_MIN_LEN {
            self.lat_horizontal.unwrap_or(projected)
        } else {
            projected
        };
        let normalized = chosen.normalized();
        self.lat_horizontal = Some(normalized);
        normalized
    }

    fn update_bias(&mut self, gyro_dps: Vec3, up: Vec3, dt_s: f64) {
        push_window(&mut self.gyro_window, gyro_dps);
        push_window(&mut self.gravity_window, up);
        let still = self.window_range_dps() < self.bias_config.still_range_dps
            && self.gravity_drift_deg() < STILL_GRAVITY_DRIFT_DEG
            && self.gyro_window.len() >= WINDOW_MIN_SAMPLES;
        if still {
            self.still_t_s += dt_s;
        } else {
            self.still_t_s = 0.0;
        }
        if self.still_t_s < self.bias_config.still_time_s {
            return;
        }
        let mean = window_mean(&self.gyro_window);
        let jump_limit = if self.bias_ok {
            BIAS_TRACK_JUMP_DPS
        } else {
            BIAS_FIRST_JUMP_DPS
        };
        if (mean - self.bias).len() >= jump_limit {
            return;
        }
        let rate = if self.bias_ok {
            self.bias_config.rate
        } else {
            1.0
        };
        self.bias = self.bias + (mean - self.bias).scale(rate);
        self.bias_ok = true;
    }

    fn window_range_dps(&self) -> f64 {
        let mut low: Option<Vec3> = None;
        let mut high: Option<Vec3> = None;
        for sample in &self.gyro_window {
            low = Some(match low {
                None => *sample,
                Some(current) => Vec3::new(
                    current.x.min(sample.x),
                    current.y.min(sample.y),
                    current.z.min(sample.z),
                ),
            });
            high = Some(match high {
                None => *sample,
                Some(current) => Vec3::new(
                    current.x.max(sample.x),
                    current.y.max(sample.y),
                    current.z.max(sample.z),
                ),
            });
        }
        let (Some(low), Some(high)) = (low, high) else {
            return 0.0;
        };
        (high.x - low.x).max(high.y - low.y).max(high.z - low.z)
    }

    fn gravity_drift_deg(&self) -> f64 {
        let (Some(first), Some(last)) = (self.gravity_window.front(), self.gravity_window.back())
        else {
            return 0.0;
        };
        first.dot(*last).clamp(-1.0, 1.0).acos().to_degrees()
    }
}

fn push_window(window: &mut VecDeque<Vec3>, sample: Vec3) {
    window.push_back(sample);
    if window.len() > WINDOW_SAMPLES {
        let _ = window.pop_front();
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "the window holds at most 40 samples, exactly representable in f64"
)]
fn window_mean(window: &VecDeque<Vec3>) -> Vec3 {
    let mut sum = Vec3::ZERO;
    for sample in window {
        sum = sum + *sample;
    }
    let count = window.len() as f64;
    if count > 0.0 {
        sum.scale(1.0 / count)
    } else {
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::{BiasConfig, MotionEngine, Profile, Rates};
    use crate::math::Vec3;

    const UP_W: Vec3 = Vec3::new(0.0, 0.0, 1.0);
    const LAT_W: Vec3 = Vec3::new(0.0, 1.0, 0.0);
    const FWD_W: Vec3 = Vec3::new(1.0, 0.0, 0.0);
    const DT_S: f64 = 0.01;

    // Deterministic PRNG so the ported MousePods simulations stay reproducible without a dev dependency.
    struct Rng(u64);

    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn uniform(&mut self, low: f64, high: f64) -> f64 {
            let top = u32::try_from(self.next_u64() >> 32).unwrap_or(u32::MAX);
            let unit = f64::from(top) / 4_294_967_296.0;
            low + (high - low) * unit
        }

        fn gauss(&mut self) -> f64 {
            let u1 = (self.uniform(0.0, 1.0)).max(1.0e-12);
            let u2 = self.uniform(0.0, 1.0);
            (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
        }
    }

    fn rot_matrix(axis: Vec3, angle_deg: f64) -> [[f64; 3]; 3] {
        let axis = axis.normalized();
        let (axis_x, axis_y, axis_z) = (axis.x, axis.y, axis.z);
        let angle = angle_deg.to_radians();
        let (sine, cosine) = angle.sin_cos();
        let one_minus_cosine = 1.0 - cosine;
        [
            [
                cosine + axis_x * axis_x * one_minus_cosine,
                axis_x * axis_y * one_minus_cosine - axis_z * sine,
                axis_x * axis_z * one_minus_cosine + axis_y * sine,
            ],
            [
                axis_y * axis_x * one_minus_cosine + axis_z * sine,
                cosine + axis_y * axis_y * one_minus_cosine,
                axis_y * axis_z * one_minus_cosine - axis_x * sine,
            ],
            [
                axis_z * axis_x * one_minus_cosine - axis_y * sine,
                axis_z * axis_y * one_minus_cosine + axis_x * sine,
                cosine + axis_z * axis_z * one_minus_cosine,
            ],
        ]
    }

    fn mat_t_vec(matrix: [[f64; 3]; 3], vector: Vec3) -> Vec3 {
        Vec3::new(
            matrix[0][0] * vector.x + matrix[1][0] * vector.y + matrix[2][0] * vector.z,
            matrix[0][1] * vector.x + matrix[1][1] * vector.y + matrix[2][1] * vector.z,
            matrix[0][2] * vector.x + matrix[1][2] * vector.y + matrix[2][2] * vector.z,
        )
    }

    fn mat_mul(left: [[f64; 3]; 3], right: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
        let mut out = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                out[i][j] =
                    left[i][0] * right[0][j] + left[i][1] * right[1][j] + left[i][2] * right[2][j];
            }
        }
        out
    }

    fn random_orientation(rng: &mut Rng) -> [[f64; 3]; 3] {
        rot_matrix(
            Vec3::new(
                rng.uniform(-1.0, 1.0),
                rng.uniform(-1.0, 1.0),
                rng.uniform(-1.0, 1.0),
            ),
            rng.uniform(0.0, 180.0),
        )
    }

    fn body_profile(matrix: [[f64; 3]; 3]) -> Profile {
        Profile {
            yaw_sign: 1.0,
            lat: mat_t_vec(matrix, LAT_W),
            pitch_sign: 1.0,
            roll_sign: 1.0,
        }
    }

    fn run(
        mut rotation: [[f64; 3]; 3],
        world_rate: Vec3,
        steps: usize,
        bias: Vec3,
        noise: f64,
        rng: &mut Rng,
    ) -> (MotionEngine, Rates) {
        let mut engine = MotionEngine::new(BiasConfig::default(), body_profile(rotation));
        let speed = world_rate.len();
        let mut out = Rates::default();
        for _ in 0..steps {
            let gravity_body = mat_t_vec(rotation, UP_W).scale(1000.0);
            let mut measured = mat_t_vec(rotation, world_rate) + bias;
            if noise > 0.0 {
                measured = Vec3::new(
                    measured.x + rng.gauss() * noise,
                    measured.y + rng.gauss() * noise,
                    measured.z + rng.gauss() * noise,
                );
            }
            out = engine.step(measured, gravity_body, DT_S);
            if speed > 0.0 {
                let delta = rot_matrix(world_rate, speed * DT_S);
                rotation = mat_mul(delta, rotation);
            }
        }
        (engine, out)
    }

    #[test]
    fn yaw_independent_of_orientation() {
        let mut rng = Rng(1);
        for _ in 0..25 {
            let rotation = random_orientation(&mut rng);
            let (_, out) = run(rotation, UP_W.scale(30.0), 50, Vec3::ZERO, 0.0, &mut rng);
            assert!((out.yaw - 30.0).abs() < 0.5, "yaw {}", out.yaw);
            assert!(out.pitch.abs() < 0.5, "pitch {}", out.pitch);
            assert!(out.roll.abs() < 0.5, "roll {}", out.roll);
        }
    }

    #[test]
    fn pitch_and_roll_independent_of_orientation() {
        let mut rng = Rng(2);
        for _ in 0..25 {
            let rotation = random_orientation(&mut rng);
            let (_, pitch_out) = run(rotation, LAT_W.scale(-20.0), 50, Vec3::ZERO, 0.0, &mut rng);
            assert!(
                (pitch_out.pitch + 20.0).abs() < 0.5,
                "pitch {}",
                pitch_out.pitch
            );
            assert!(pitch_out.yaw.abs() < 0.5, "yaw {}", pitch_out.yaw);
            let (_, roll_out) = run(rotation, FWD_W.scale(25.0), 50, Vec3::ZERO, 0.0, &mut rng);
            assert!(
                (roll_out.roll.abs() - 25.0).abs() < 0.5,
                "roll {}",
                roll_out.roll
            );
            assert!(roll_out.pitch.abs() < 0.5, "pitch {}", roll_out.pitch);
        }
    }

    #[test]
    fn bias_is_removed_when_still() {
        let mut rng = Rng(3);
        let rotation = random_orientation(&mut rng);
        let (engine, out) = run(
            rotation,
            Vec3::ZERO,
            300,
            Vec3::new(4.0, -6.0, 2.5),
            0.3,
            &mut rng,
        );
        assert!(engine.bias_ok());
        assert!(out.yaw.abs() < 1.0, "yaw {}", out.yaw);
        assert!(out.pitch.abs() < 1.0, "pitch {}", out.pitch);
        assert!(out.roll.abs() < 1.0, "roll {}", out.roll);
    }

    #[test]
    fn profile_from_simulated_calibration_gestures() {
        use super::{CalibAccumulator, profile_from_calibration};
        let mut rng = Rng(5);
        for _ in 0..20 {
            let rotation = random_orientation(&mut rng);
            let up_body = mat_t_vec(rotation, UP_W);
            let bias = Vec3::new(
                rng.uniform(-5.0, 5.0),
                rng.uniform(-5.0, 5.0),
                rng.uniform(-5.0, 5.0),
            );
            let integrate = |world_rate: Vec3| {
                let mut acc = CalibAccumulator::new(bias, up_body);
                for _ in 0..60 {
                    let measured = mat_t_vec(rotation, world_rate) + bias;
                    acc.add(measured, DT_S);
                }
                acc
            };
            let left = integrate(UP_W.scale(50.0));
            let up = integrate(LAT_W.scale(-40.0));
            let right_roll = integrate(FWD_W.scale(40.0));
            let profile =
                profile_from_calibration(up_body, left.yaw_deg(), up.horiz(), right_roll.horiz());
            let mut engine = MotionEngine::new(BiasConfig::default(), profile);
            let gravity_body = up_body.scale(1000.0);
            let mut rates = |world_rate: Vec3| {
                let mut out = Rates::default();
                for _ in 0..10 {
                    out = engine.step(mat_t_vec(rotation, world_rate), gravity_body, DT_S);
                }
                out
            };
            assert!(rates(UP_W.scale(30.0)).yaw < -25.0);
            assert!(rates(LAT_W.scale(-30.0)).pitch > 25.0);
            assert!(rates(FWD_W.scale(30.0)).roll > 25.0);
        }
    }

    #[test]
    fn motion_does_not_corrupt_bias() {
        let mut rng = Rng(4);
        let rotation = random_orientation(&mut rng);
        let mut engine = MotionEngine::new(BiasConfig::default(), body_profile(rotation));
        let gravity_body = mat_t_vec(rotation, UP_W).scale(1000.0);
        for step in 0..300_i32 {
            let rate = 60.0 * (f64::from(step) / 10.0).sin();
            let measured = mat_t_vec(rotation, UP_W.scale(rate));
            engine.step(measured, gravity_body, DT_S);
        }
        assert!(
            engine.bias().len() < 1.0,
            "bias length {}",
            engine.bias().len()
        );
    }
}
