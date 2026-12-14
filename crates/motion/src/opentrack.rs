// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! OpenTrack UDP pose output from calibrated head rates.
#![expect(
    clippy::arithmetic_side_effects,
    reason = "angle integration on bounded sensor rates"
)]

use crate::filter::OneEuroFilter;
use crate::math::Vec3;
use std::io;
use std::net::UdpSocket;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Default UDP port OpenTrack listens on.
pub const DEFAULT_PORT: u16 = 4242;
/// Default pose rate in hertz.
pub const DEFAULT_RATE_HZ: f64 = 120.0;

#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the toggles mirror the OpenTrack output settings one to one"
)]
pub struct OpentrackConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub rate_hz: f64,
    pub invert_yaw: bool,
    pub invert_pitch: bool,
    pub invert_roll: bool,
    pub scale_yaw: f64,
    pub scale_pitch: f64,
    pub scale_roll: f64,
    pub smoothing: f64,
    pub pause_mouse_when_opentrack: bool,
    pub drift_correction: bool,
    pub drift_tau_s: f64,
    pub yaw_autocenter_s: f64,
}

impl Default for OpentrackConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "127.0.0.1".to_string(),
            port: DEFAULT_PORT,
            rate_hz: DEFAULT_RATE_HZ,
            invert_yaw: false,
            invert_pitch: false,
            invert_roll: false,
            scale_yaw: 1.0,
            scale_pitch: 1.0,
            scale_roll: 1.0,
            smoothing: 0.2,
            pause_mouse_when_opentrack: true,
            drift_correction: true,
            drift_tau_s: 2.0,
            yaw_autocenter_s: 0.0,
        }
    }
}

/// Profile signs for pitch, roll and yaw, in that order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeadSigns {
    pub pitch: f64,
    pub roll: f64,
    pub yaw: f64,
}

impl Default for HeadSigns {
    fn default() -> Self {
        Self {
            pitch: 1.0,
            roll: 1.0,
            yaw: 1.0,
        }
    }
}

/// Encodes one OpenTrack pose packet: x, y, z in cm, then yaw, pitch, roll in degrees.
// Sample output for all zeros is 48 zero bytes.
#[must_use]
pub fn encode_pose(pose: [f64; 6]) -> Option<[u8; 48]> {
    if pose.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let mut out = [0_u8; 48];
    let (slots, _) = out.as_chunks_mut::<8>();
    for (slot, value) in slots.iter_mut().zip(pose.iter()) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
    Some(out)
}

fn wrap180(angle_deg: f64) -> f64 {
    (angle_deg + 180.0).rem_euclid(360.0) - 180.0
}

#[derive(Debug)]
pub struct HeadTracker {
    config: OpentrackConfig,
    filters: Option<[OneEuroFilter; 3]>,
    yaw_deg: f64,
    pitch_deg: f64,
    roll_deg: f64,
    frame: Option<(Vec3, Vec3, Vec3)>,
    grav0: (f64, f64),
    yaw_off_deg: f64,
    yaw_continuous: Option<f64>,
    out: [f64; 6],
    head: [f64; 3],
    pub suspend_autocenter: bool,
}

impl HeadTracker {
    #[must_use]
    pub fn new(config: OpentrackConfig) -> Self {
        let filters = make_filters(config.smoothing);
        let mut tracker = Self {
            config,
            filters,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            frame: None,
            grav0: (0.0, 0.0),
            yaw_off_deg: 0.0,
            yaw_continuous: None,
            out: [0.0; 6],
            head: [0.0; 3],
            suspend_autocenter: false,
        };
        tracker.recenter();
        tracker
    }

    pub fn recenter(&mut self) {
        self.yaw_deg = 0.0;
        self.pitch_deg = 0.0;
        self.roll_deg = 0.0;
        self.frame = None;
        self.grav0 = (0.0, 0.0);
        self.yaw_off_deg = 0.0;
        self.yaw_continuous = None;
        if let Some(filters) = &mut self.filters {
            for filter in filters {
                filter.reset(0.0);
            }
        }
        self.out = [0.0; 6];
        self.head = [0.0; 3];
    }

    #[must_use]
    pub const fn pose(&self) -> [f64; 6] {
        self.out
    }

    /// Head angles before the global scale and invert, for other outputs.
    #[must_use]
    pub const fn head(&self) -> [f64; 3] {
        self.head
    }

    /// One sample from calibrated rates; `up` is gravity and `lat` the profile lateral axis.
    pub fn update(
        &mut self,
        rates: Vec3,
        dt_s: f64,
        up: Option<Vec3>,
        lat: Option<Vec3>,
        signs: HeadSigns,
    ) -> [f64; 6] {
        if !(0.0 < dt_s && dt_s < 0.5) {
            return self.out;
        }
        let angles = self.integrate_rates(rates, dt_s, up, lat, signs);
        self.finish(angles, dt_s, rates.x)
    }

    fn gravity_angles(&self, up: Vec3, signs: HeadSigns) -> (f64, f64) {
        let Some((up0, lat0, fwd0)) = self.frame else {
            return (0.0, 0.0);
        };
        let u = up.normalized();
        let cos = u.dot(up0).clamp(-1.0, 1.0);
        let pitch = u.dot(fwd0).atan2(cos).to_degrees() * signs.pitch;
        let roll = -u.dot(lat0).atan2(cos).to_degrees() * signs.roll;
        (pitch, roll)
    }

    fn integrate_rates(
        &mut self,
        rates: Vec3,
        dt_s: f64,
        up: Option<Vec3>,
        lat: Option<Vec3>,
        signs: HeadSigns,
    ) -> (f64, f64, f64) {
        self.yaw_deg = wrap180(self.yaw_deg + rates.x * dt_s);
        self.pitch_deg += rates.y * dt_s;
        self.roll_deg += rates.z * dt_s;
        if self.config.drift_correction
            && let (Some(up), Some(lat)) = (up, lat)
        {
            if self.frame.is_none() {
                let up0 = up.normalized();
                let sideways = lat - up0.scale(lat.dot(up0));
                if sideways.len() > 0.25 {
                    let lat0 = sideways.normalized();
                    self.frame = Some((up0, lat0, up0.cross(lat0)));
                    let (gravity_pitch, gravity_roll) = self.gravity_angles(up, signs);
                    self.grav0 = (gravity_pitch - self.pitch_deg, gravity_roll - self.roll_deg);
                }
            }
            if self.frame.is_some() {
                let (gravity_pitch, gravity_roll) = self.gravity_angles(up, signs);
                let gain = dt_s / (self.config.drift_tau_s.max(0.05) + dt_s);
                self.pitch_deg += gain * ((gravity_pitch - self.grav0.0) - self.pitch_deg);
                self.roll_deg += gain * ((gravity_roll - self.grav0.1) - self.roll_deg);
            }
        }
        (self.yaw_deg, self.pitch_deg, self.roll_deg)
    }

    fn finish(&mut self, angles: (f64, f64, f64), dt_s: f64, yaw_rate: f64) -> [f64; 6] {
        let (mut yaw, mut pitch, mut roll) = angles;
        let autocenter = self.config.yaw_autocenter_s;
        if autocenter > 0.0 && yaw_rate.abs() < 5.0 && !self.suspend_autocenter {
            self.yaw_off_deg +=
                wrap180(yaw - self.yaw_off_deg) * (1.0 - (-dt_s / autocenter).exp());
        }
        yaw = wrap180(yaw - self.yaw_off_deg);
        self.yaw_continuous = Some(match self.yaw_continuous {
            None => yaw,
            Some(previous) => previous + wrap180(yaw - previous),
        });
        yaw = self.yaw_continuous.unwrap_or(yaw);
        if let Some(filters) = &mut self.filters {
            let [yaw_filter, pitch_filter, roll_filter] = filters;
            yaw = yaw_filter.filter(yaw, dt_s);
            pitch = pitch_filter.filter(pitch, dt_s);
            roll = roll_filter.filter(roll, dt_s);
        }
        yaw = wrap180(yaw);
        self.head = [yaw, pitch, roll];
        yaw *= self.config.scale_yaw * invert_factor(self.config.invert_yaw);
        pitch *= self.config.scale_pitch * invert_factor(self.config.invert_pitch);
        roll *= self.config.scale_roll * invert_factor(self.config.invert_roll);
        self.out = [0.0, 0.0, 0.0, yaw, pitch, roll];
        self.out
    }
}

fn invert_factor(inverted: bool) -> f64 {
    if inverted { -1.0 } else { 1.0 }
}

fn make_filters(smoothing: f64) -> Option<[OneEuroFilter; 3]> {
    let clamped = smoothing.clamp(0.0, 1.0);
    if clamped <= 0.0 {
        return None;
    }
    let mincutoff = 8.0 + (0.6 - 8.0) * clamped;
    Some([
        OneEuroFilter::new(mincutoff, 0.05),
        OneEuroFilter::new(mincutoff, 0.05),
        OneEuroFilter::new(mincutoff, 0.05),
    ])
}

#[derive(Debug)]
struct Shared {
    pose: [f64; 6],
    stopped: bool,
}

/// Sends the latest pose at a fixed rate from its own thread.
#[derive(Debug)]
pub struct UdpSender {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl UdpSender {
    pub fn spawn(config: &OpentrackConfig) -> io::Result<Self> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        socket.connect((config.host.as_str(), config.port))?;
        let rate = if config.rate_hz > 0.0 {
            config.rate_hz
        } else {
            DEFAULT_RATE_HZ
        };
        let period = Duration::from_secs_f64(1.0 / rate);
        let shared = Arc::new((
            Mutex::new(Shared {
                pose: [0.0; 6],
                stopped: false,
            }),
            Condvar::new(),
        ));
        let thread_shared = Arc::clone(&shared);
        let handle = std::thread::Builder::new()
            .name("opentrack-udp".to_string())
            .spawn(move || {
                let (lock, ready) = &*thread_shared;
                loop {
                    let pose = {
                        let guard = lock
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if guard.stopped {
                            return;
                        }
                        guard.pose
                    };
                    if let Some(packet) = encode_pose(pose) {
                        drop(socket.send(&packet));
                    }
                    let guard = lock
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if guard.stopped {
                        return;
                    }
                    drop(ready.wait_timeout(guard, period));
                }
            })?;
        Ok(Self {
            shared,
            handle: Some(handle),
        })
    }

    pub fn set_pose(&self, pose: [f64; 6]) {
        let (lock, _) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.pose = pose;
        }
    }

    pub fn shutdown(mut self) {
        self.stop_flag();
        if let Some(handle) = self.handle.take() {
            drop(handle.join());
        }
    }

    fn stop_flag(&self) {
        let (lock, ready) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.stopped = true;
        }
        ready.notify_all();
    }
}

impl Drop for UdpSender {
    fn drop(&mut self) {
        self.stop_flag();
        if let Some(handle) = self.handle.take() {
            drop(handle.join());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HeadSigns, HeadTracker, OpentrackConfig, UdpSender, encode_pose};
    use crate::math::Vec3;
    use std::time::Duration;

    fn raw() -> OpentrackConfig {
        OpentrackConfig {
            smoothing: 0.0,
            drift_correction: false,
            ..OpentrackConfig::default()
        }
    }

    fn feed(tracker: &mut HeadTracker, yaw: f64, pitch: f64, roll: f64, steps: usize) {
        for _ in 0..steps {
            tracker.update(
                Vec3::new(yaw, pitch, roll),
                0.01,
                None,
                None,
                HeadSigns::default(),
            );
        }
    }

    #[test]
    fn packet_size_roundtrip_and_non_finite_rejection() {
        let pose = [1.0, -2.0, 3.5, 30.0, -10.0, 5.0];
        let packet = encode_pose(pose).expect("finite pose encodes");
        assert_eq!(packet.len(), 48);
        for (index, value) in pose.iter().enumerate() {
            let start = index * 8;
            let bytes: [u8; 8] = packet[start..start + 8].try_into().expect("eight bytes");
            assert!((f64::from_le_bytes(bytes) - value).abs() < 1.0e-12);
        }
        assert!(encode_pose([f64::NAN, 0.0, 0.0, 0.0, 0.0, 0.0]).is_none());
        assert!(encode_pose([0.0, 0.0, 0.0, f64::INFINITY, 0.0, 0.0]).is_none());
    }

    #[test]
    fn integration_from_rates() {
        let mut tracker = HeadTracker::new(raw());
        feed(&mut tracker, 30.0, -10.0, 5.0, 100);
        let out = tracker.pose();
        assert_eq!(&out[..3], &[0.0, 0.0, 0.0]);
        assert!((out[3] - 30.0).abs() < 1.0e-6);
        assert!((out[4] + 10.0).abs() < 1.0e-6);
        assert!((out[5] - 5.0).abs() < 1.0e-6);
    }

    #[test]
    fn yaw_wraps() {
        let mut tracker = HeadTracker::new(raw());
        feed(&mut tracker, 200.0, 0.0, 0.0, 100);
        assert!((tracker.pose()[3] + 160.0).abs() < 1.0e-6);
    }

    #[test]
    fn recenter_zeroes_the_pose() {
        let mut tracker = HeadTracker::new(raw());
        feed(&mut tracker, 40.0, 20.0, 0.0, 50);
        tracker.recenter();
        assert_eq!(tracker.pose(), [0.0; 6]);
        feed(&mut tracker, 10.0, 0.0, 0.0, 1);
        assert!((tracker.pose()[3] - 0.1).abs() < 1.0e-6);
    }

    #[test]
    fn invert_and_scale() {
        let config = OpentrackConfig {
            invert_yaw: true,
            scale_pitch: 2.0,
            invert_roll: true,
            scale_roll: 0.5,
            ..raw()
        };
        let mut tracker = HeadTracker::new(config);
        feed(&mut tracker, 10.0, 10.0, 10.0, 100);
        let out = tracker.pose();
        assert!((out[3] + 10.0).abs() < 1.0e-6);
        assert!((out[4] - 20.0).abs() < 1.0e-6);
        assert!((out[5] + 5.0).abs() < 1.0e-6);
    }

    #[test]
    fn head_is_before_global_scale_and_invert() {
        let config = OpentrackConfig {
            scale_yaw: 3.0,
            invert_pitch: true,
            ..raw()
        };
        let mut tracker = HeadTracker::new(config);
        feed(&mut tracker, 10.0, 10.0, 0.0, 100);
        assert!((tracker.pose()[3] - 30.0).abs() < 1.0e-6);
        assert!((tracker.pose()[4] + 10.0).abs() < 1.0e-6);
        assert!((tracker.head()[0] - 10.0).abs() < 1.0e-6);
        assert!((tracker.head()[1] - 10.0).abs() < 1.0e-6);
        tracker.recenter();
        assert_eq!(tracker.head(), [0.0; 3]);
    }

    #[test]
    fn autocenter_suspended_holds_yaw() {
        let hold = |suspend: bool| {
            let config = OpentrackConfig {
                yaw_autocenter_s: 1.0,
                ..raw()
            };
            let mut tracker = HeadTracker::new(config);
            tracker.suspend_autocenter = suspend;
            feed(&mut tracker, 100.0, 0.0, 0.0, 30);
            feed(&mut tracker, 0.0, 0.0, 0.0, 200);
            tracker.head()[0]
        };
        assert!((hold(true) - 30.0).abs() < 1.0e-4);
        assert!(hold(false) < 10.0);
    }

    #[test]
    fn smoothing_converges() {
        let config = OpentrackConfig {
            smoothing: 0.8,
            drift_correction: false,
            ..OpentrackConfig::default()
        };
        let mut tracker = HeadTracker::new(config);
        feed(&mut tracker, 0.0, 0.0, 0.0, 1);
        feed(&mut tracker, 1000.0, 0.0, 0.0, 1);
        assert!(tracker.pose()[3] < 10.0);
        feed(&mut tracker, 0.0, 0.0, 0.0, 300);
        assert!((tracker.pose()[3] - 10.0).abs() < 0.01);
    }

    #[test]
    fn drift_correction_bounds_pitch_drift_at_fixed_gravity() {
        let up = Vec3::new(0.0, 0.0, 1000.0);
        let lat = Vec3::new(0.0, 1.0, 0.0);
        let run = |correction: bool| {
            let config = OpentrackConfig {
                drift_correction: correction,
                drift_tau_s: 1.0,
                ..raw()
            };
            let mut tracker = HeadTracker::new(config);
            for _ in 0..900 {
                tracker.update(
                    Vec3::new(0.0, 3.0, 0.0),
                    0.01,
                    Some(up),
                    Some(lat),
                    HeadSigns::default(),
                );
            }
            tracker.pose()[4]
        };
        assert!(run(false).abs() > 20.0, "uncorrected drift");
        assert!(run(true).abs() < 4.0, "corrected pitch {}", run(true));
    }

    #[test]
    fn udp_sender_delivers_the_latest_pose() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").expect("socket binds");
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("read timeout sets");
        let port = socket.local_addr().expect("local addr").port();
        let config = OpentrackConfig {
            host: "127.0.0.1".to_string(),
            port,
            rate_hz: 200.0,
            ..OpentrackConfig::default()
        };
        let sender = UdpSender::spawn(&config).expect("sender spawns");
        sender.set_pose([0.0, 0.0, 0.0, 12.0, -3.0, 1.5]);
        let mut buffer = [0_u8; 48];
        let received = socket.recv(&mut buffer).expect("one packet arrives");
        assert_eq!(received, 48);
        let yaw = f64::from_le_bytes(buffer[24..32].try_into().expect("yaw bytes"));
        assert!((yaw - 12.0).abs() < 1.0e-9);
        sender.shutdown();
    }
}
