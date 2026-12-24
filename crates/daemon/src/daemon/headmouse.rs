//! Head mouse session: sensor stream on the control channel, teeth clicks and relative moves out.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use pods_gestures::detector::{GestureConfig, GestureDetector, GestureKind};
use pods_gestures::router::GestureRouter;
use pods_gestures::{GestureSample, SensorBuffer};
use pods_motion::Vec3;
use pods_motion::engine::{BiasConfig, MotionEngine, Profile};
use pods_motion::mouse::{HeadMouse, MouseConfig};
use pods_motion::opentrack::{HeadSigns, HeadTracker, OpentrackConfig, UdpSender};
use pods_motion::wire::{
    DEFAULT_DPS_PER_LSB, SVC_ACTIVITY, SVC_DEVMOTION6, motion_blocks, parse_block, stream_request,
};
use pods_uinput::{MouseButton, ThreadedPointer, UinputDevice};

use super::{log, owner_file};

pub(super) const FILE_NAME: &str = "headmouse.json";
pub(super) const STATUS_FILE_NAME: &str = "headmouse-status.json";

const WAKE_DELAY: Duration = Duration::from_millis(250);
const WAKE_INTERVAL_US: u32 = 40_000;
const DEFAULT_INTERVAL_US: u32 = 10_000;
const MAX_DT_S: f64 = 0.15;
const DEFAULT_DT_S: f64 = 0.01;
const CONFIG_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Incoming MTU the sensor stream is announced at; the default MTU does not announce it.
pub(super) const IOS_MTU: u16 = 2582;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct HeadmouseConfig {
    pub(super) enabled: bool,
    pub(super) sensor_interval_us: u32,
    pub(super) click_thresh: f64,
    pub(super) require_activation: bool,
    pub(super) profile: Profile,
    pub(super) opentrack: OpentrackConfig,
    pub(super) mouse: MouseConfig,
    pub(super) pause_mouse_when_mic: bool,
    pub(super) gesture_actions: std::collections::HashMap<GestureKind, String>,
}

impl Default for HeadmouseConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sensor_interval_us: DEFAULT_INTERVAL_US,
            click_thresh: 0.45,
            require_activation: true,
            profile: Profile {
                yaw_sign: 1.0,
                lat: Vec3::new(0.0921, 0.522, -0.848),
                pitch_sign: -1.0,
                roll_sign: -1.0,
            },
            opentrack: OpentrackConfig::default(),
            mouse: MouseConfig::default(),
            pause_mouse_when_mic: true,
            gesture_actions: default_gesture_actions(),
        }
    }
}

fn default_gesture_actions() -> std::collections::HashMap<GestureKind, String> {
    let mut actions = std::collections::HashMap::new();
    actions.insert(GestureKind::Nod, "none".to_string());
    actions.insert(GestureKind::Shake, "none".to_string());
    actions
}

fn parse_gesture_actions(value: &serde_json::Value, config: &mut HeadmouseConfig) {
    let Some(actions) = value
        .get("gesture_actions")
        .and_then(serde_json::Value::as_object)
    else {
        return;
    };
    for (name, action) in actions {
        if let (Some(kind), Some(action)) = (
            gesture_kind_named(name),
            action.as_str().filter(|a| !a.is_empty() && a.len() <= 64),
        ) {
            config.gesture_actions.insert(kind, action.to_string());
        }
    }
}

fn gesture_kind_named(name: &str) -> Option<GestureKind> {
    match name {
        "teeth_click" => Some(GestureKind::TeethClick),
        "teeth_double" => Some(GestureKind::TeethDouble),
        "nod" => Some(GestureKind::Nod),
        "shake" => Some(GestureKind::Shake),
        "tilt_left" => Some(GestureKind::TiltLeft),
        "tilt_right" => Some(GestureKind::TiltRight),
        "look_up" => Some(GestureKind::LookUp),
        "look_down" => Some(GestureKind::LookDown),
        _ => None,
    }
}

fn build_gesture_config(config: &HeadmouseConfig) -> GestureConfig {
    let mut gesture_config = GestureConfig {
        click_thresh: config.click_thresh,
        require_activation: config.require_activation,
        ..GestureConfig::default()
    };
    let kinds = [
        GestureKind::TeethClick,
        GestureKind::TeethDouble,
        GestureKind::Nod,
        GestureKind::Shake,
        GestureKind::TiltLeft,
        GestureKind::TiltRight,
        GestureKind::LookUp,
        GestureKind::LookDown,
    ];
    for kind in kinds {
        if let Some(action) = config.gesture_actions.get(&kind) {
            gesture_config.mapping.insert(kind, action.clone());
        }
    }
    gesture_config
}

/// Loads `headmouse.json` beside the state file; a missing or unreadable file leaves the feature off.
pub(super) fn load(path: &Path) -> HeadmouseConfig {
    let Ok(Some(bytes)) = owner_file::read(path) else {
        return HeadmouseConfig::default();
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        log("headmouse: config unreadable, feature off");
        return HeadmouseConfig::default();
    };
    let mut config = HeadmouseConfig::default();
    if let Some(enabled) = value.get("enabled").and_then(serde_json::Value::as_bool) {
        config.enabled = enabled;
    }
    if let Some(interval) = value
        .get("sensor_interval_us")
        .and_then(serde_json::Value::as_u64)
    {
        config.sensor_interval_us = u32::try_from(interval).unwrap_or(DEFAULT_INTERVAL_US);
    }
    if let Some(thresh) = value
        .get("click_thresh")
        .and_then(serde_json::Value::as_f64)
    {
        config.click_thresh = thresh;
    }
    if let Some(require) = value
        .get("require_activation")
        .and_then(serde_json::Value::as_bool)
    {
        config.require_activation = require;
    }
    if let Some(pause) = value
        .get("pause_mouse_when_mic")
        .and_then(serde_json::Value::as_bool)
    {
        config.pause_mouse_when_mic = pause;
    }
    if let Some(profile) = value.get("profile") {
        if let Some(yaw_sign) = profile.get("yaw_sign").and_then(serde_json::Value::as_f64) {
            config.profile.yaw_sign = yaw_sign;
        }
        if let Some(pitch_sign) = profile
            .get("pitch_sign")
            .and_then(serde_json::Value::as_f64)
        {
            config.profile.pitch_sign = pitch_sign;
        }
        if let Some(roll_sign) = profile.get("roll_sign").and_then(serde_json::Value::as_f64) {
            config.profile.roll_sign = roll_sign;
        }
        if let Some(lat) = profile.get("lat").and_then(serde_json::Value::as_array) {
            let components: Vec<f64> = lat.iter().filter_map(serde_json::Value::as_f64).collect();
            if let [x, y, z] = components[..] {
                config.profile.lat = Vec3::new(x, y, z);
            }
        }
    }
    if let Some(opentrack) = value.get("opentrack") {
        config.opentrack = parse_opentrack(opentrack);
    }
    parse_gesture_actions(&value, &mut config);
    if let Some(mouse) = value.get("mouse") {
        let number = |name: &str| {
            mouse
                .get(name)
                .and_then(serde_json::Value::as_f64)
                .filter(|number| number.is_finite())
        };
        if let Some(v) = number("sensitivity_x") {
            config.mouse.sensitivity_x = v;
        }
        if let Some(v) = number("sensitivity_y") {
            config.mouse.sensitivity_y = v;
        }
        if let Some(v) = number("px_per_deg") {
            config.mouse.px_per_deg = v;
        }
        if let Some(v) = number("acceleration") {
            config.mouse.acceleration = v;
        }
        if let Some(v) = number("rate_deadzone_dps") {
            config.mouse.rate_deadzone_dps = v;
        }
        if let Some(v) = number("smoothing") {
            config.mouse.smoothing = v.clamp(0.0, 1.0);
        }
        if let Some(v) = mouse.get("invert_x").and_then(serde_json::Value::as_bool) {
            config.mouse.invert_x = v;
        }
        if let Some(v) = mouse.get("invert_y").and_then(serde_json::Value::as_bool) {
            config.mouse.invert_y = v;
        }
    }
    config
}

fn parse_opentrack(value: &serde_json::Value) -> OpentrackConfig {
    let mut config = OpentrackConfig::default();
    let bool_field = |name: &str| value.get(name).and_then(serde_json::Value::as_bool);
    if let Some(enabled) = bool_field("enabled") {
        config.enabled = enabled;
    }
    if let Some(invert) = bool_field("invert_yaw") {
        config.invert_yaw = invert;
    }
    if let Some(invert) = bool_field("invert_pitch") {
        config.invert_pitch = invert;
    }
    if let Some(invert) = bool_field("invert_roll") {
        config.invert_roll = invert;
    }
    if let Some(pause) = bool_field("pause_mouse_when_opentrack") {
        config.pause_mouse_when_opentrack = pause;
    }
    if let Some(drift) = bool_field("drift_correction") {
        config.drift_correction = drift;
    }
    if let Some(host) = value.get("host").and_then(serde_json::Value::as_str) {
        let host = host.trim();
        let valid = !host.is_empty()
            && host.len() <= 253
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_'));
        if valid {
            config.host = host.to_string();
        }
    }
    if let Some(port) = value.get("port").and_then(serde_json::Value::as_u64)
        && (1..=65535).contains(&port)
    {
        config.port = u16::try_from(port).unwrap_or(pods_motion::opentrack::DEFAULT_PORT);
    }
    let bounded = |name: &str, low: f64, high: f64| {
        value
            .get(name)
            .and_then(serde_json::Value::as_f64)
            .filter(|number| number.is_finite())
            .map(|number| number.clamp(low, high))
    };
    if let Some(rate) = bounded("rate_hz", 10.0, 500.0) {
        config.rate_hz = rate;
    }
    if let Some(scale) = bounded("scale_yaw", 0.0, 10.0) {
        config.scale_yaw = scale;
    }
    if let Some(scale) = bounded("scale_pitch", 0.0, 10.0) {
        config.scale_pitch = scale;
    }
    if let Some(scale) = bounded("scale_roll", 0.0, 10.0) {
        config.scale_roll = scale;
    }
    if let Some(smoothing) = bounded("smoothing", 0.0, 1.0) {
        config.smoothing = smoothing;
    }
    if let Some(tau) = bounded("drift_tau_s", 0.2, 60.0) {
        config.drift_tau_s = tau;
    }
    if let Some(autocenter) = bounded("yaw_autocenter_s", 0.0, 600.0) {
        config.yaw_autocenter_s = autocenter;
    }
    config
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct HeadmouseCounters {
    pub(super) samples: u64,
    pub(super) clicks: u64,
    pub(super) moves_px: u64,
}

#[derive(Debug)]
pub(super) struct HeadmouseSession {
    config: HeadmouseConfig,
    gesture_config: GestureConfig,
    config_path: PathBuf,
    config_mtime: Option<(i64, i64)>,
    status_path: PathBuf,
    pointer: Option<ThreadedPointer>,
    enabled_flag: Arc<AtomicBool>,
    engine: MotionEngine,
    buffer: SensorBuffer,
    detector: GestureDetector,
    router: GestureRouter,
    mouse: HeadMouse,
    seq: u8,
    wake_at: Option<Duration>,
    started: bool,
    channel_open: bool,
    last_ts_ns: Option<u64>,
    last_produced_t_s: Option<f64>,
    last_poll_at: Option<Duration>,
    counters: HeadmouseCounters,
    tracker: Option<HeadTracker>,
    sender: Option<UdpSender>,
    mic_active: bool,
}

fn file_stamp(path: &Path) -> Option<(i64, i64)> {
    std::fs::metadata(path)
        .ok()
        .map(|metadata| (metadata.mtime(), metadata.mtime_nsec()))
}

fn opentrack_parts(config: &HeadmouseConfig) -> (Option<HeadTracker>, Option<UdpSender>) {
    if !config.opentrack.enabled {
        return (None, None);
    }
    match UdpSender::spawn(&config.opentrack) {
        Ok(sender) => (
            Some(HeadTracker::new(config.opentrack.clone())),
            Some(sender),
        ),
        Err(error) => {
            log(&format!("headmouse: opentrack sender not started: {error}"));
            (None, None)
        }
    }
}

impl HeadmouseSession {
    pub(super) fn new(
        config: HeadmouseConfig,
        config_path: PathBuf,
        status_path: PathBuf,
        enabled_flag: Arc<AtomicBool>,
    ) -> Self {
        let mut session = Self::base(config, config_path, status_path, enabled_flag);
        if session.config.enabled {
            session.activate();
        }
        session
    }

    #[cfg(test)]
    pub(super) fn with_pointer(
        config: HeadmouseConfig,
        status_path: PathBuf,
        pointer: ThreadedPointer,
    ) -> Self {
        let enabled_flag = Arc::new(AtomicBool::new(config.enabled));
        let mut session = Self::base(config, PathBuf::new(), status_path, enabled_flag);
        let (tracker, sender) = opentrack_parts(&session.config);
        session.tracker = tracker;
        session.sender = sender;
        session.pointer = Some(pointer);
        session
    }

    fn base(
        config: HeadmouseConfig,
        config_path: PathBuf,
        status_path: PathBuf,
        enabled_flag: Arc<AtomicBool>,
    ) -> Self {
        let gesture_config = build_gesture_config(&config);
        let config_mtime = file_stamp(&config_path);
        Self {
            engine: MotionEngine::new(BiasConfig::default(), config.profile),
            detector: GestureDetector::new(gesture_config.clone()),
            mouse: HeadMouse::new(config.mouse),
            config_mtime,
            config,
            gesture_config,
            config_path,
            status_path,
            enabled_flag,
            pointer: None,
            buffer: SensorBuffer::new(0.03),
            router: GestureRouter::new(),
            seq: 0,
            wake_at: None,
            started: false,
            channel_open: false,
            last_ts_ns: None,
            last_produced_t_s: None,
            last_poll_at: None,
            counters: HeadmouseCounters::default(),
            tracker: None,
            sender: None,
            mic_active: false,
        }
    }

    fn activate(&mut self) -> bool {
        if self.pointer.is_some() {
            return true;
        }
        let device = match UinputDevice::new("PodPilot Mouse", 0x05AC, 0x2013) {
            Ok(device) => device,
            Err(error) => {
                log(&format!(
                    "headmouse: cannot open the virtual mouse: {error}"
                ));
                return false;
            }
        };
        self.pointer = Some(ThreadedPointer::spawn(device));
        let (tracker, sender) = opentrack_parts(&self.config);
        self.tracker = tracker;
        self.sender = sender;
        self.enabled_flag.store(true, Ordering::Relaxed);
        true
    }

    fn deactivate(&mut self) -> Option<Vec<u8>> {
        let stop = self.stop_stream();
        self.pointer = None;
        self.tracker = None;
        self.sender = None;
        self.enabled_flag.store(false, Ordering::Relaxed);
        stop
    }

    /// Stops the sensor stream while the microphone records, when the config asks for the pause.
    pub(super) fn set_mic_active(&mut self, active: bool, now: Duration) -> Vec<Vec<u8>> {
        if active == self.mic_active {
            return Vec::new();
        }
        self.mic_active = active;
        if !self.config.pause_mouse_when_mic || self.pointer.is_none() {
            return Vec::new();
        }
        if active {
            match self.stop_stream() {
                Some(stop) => vec![stop],
                None => Vec::new(),
            }
        } else if self.channel_open && !self.started && self.wake_at.is_none() {
            self.on_opened(now)
        } else {
            Vec::new()
        }
    }

    fn apply_live_config(&mut self) {
        self.engine.set_profile(self.config.profile);
        self.detector.set_click_thresh(self.config.click_thresh);
        self.gesture_config = build_gesture_config(&self.config);
        self.mouse.set_config(self.config.mouse);
    }

    /// When the driver should next wake just to poll the config file; never without a channel to stream on.
    pub(super) fn next_poll_at(&self, now: Duration) -> Option<Duration> {
        self.channel_open.then(|| {
            self.last_poll_at
                .map_or(now, |last| last.saturating_add(CONFIG_POLL_INTERVAL))
        })
    }

    /// Reloads the config file when it changed; returns packets to send for the transition.
    pub(super) fn poll_config(&mut self, now: Duration) -> Vec<Vec<u8>> {
        self.last_poll_at = Some(now);
        let mtime = file_stamp(&self.config_path);
        if mtime == self.config_mtime {
            return Vec::new();
        }
        self.config_mtime = mtime;
        let new_config = load(&self.config_path);
        let mut packets = Vec::new();
        if !new_config.enabled {
            if self.pointer.is_some()
                && let Some(stop) = self.deactivate()
            {
                packets.push(stop);
            }
            self.config = new_config;
            return packets;
        }
        self.config = new_config;
        if self.pointer.is_none() && !self.activate() {
            return packets;
        }
        self.apply_live_config();
        if self.channel_open && !self.started && self.wake_at.is_none() {
            packets.extend(self.on_opened(now));
        }
        packets
    }

    /// The wake packet for the sensor route, sent as the channel opens.
    pub(super) fn on_opened(&mut self, now: Duration) -> Vec<Vec<u8>> {
        self.channel_open = true;
        if self.pointer.is_none() || self.started || self.wake_at.is_some() {
            return Vec::new();
        }
        self.wake_at = Some(now);
        vec![self.request(SVC_ACTIVITY, WAKE_INTERVAL_US)]
    }

    pub(super) fn due_at(&self) -> Option<Duration> {
        self.wake_at.map(|wake| wake.saturating_add(WAKE_DELAY))
    }

    /// The devmotion6 start once the wake has had its quarter second.
    pub(super) fn due(&mut self, now: Duration) -> Vec<Vec<u8>> {
        let Some(at) = self.due_at() else {
            return Vec::new();
        };
        if now < at {
            return Vec::new();
        }
        self.wake_at = None;
        self.started = true;
        vec![
            self.request(SVC_DEVMOTION6, self.config.sensor_interval_us),
            self.request(SVC_ACTIVITY, 0),
        ]
    }

    pub(super) fn on_close(&mut self) -> Option<Vec<u8>> {
        self.channel_open = false;
        self.stop_stream()
    }

    fn stop_stream(&mut self) -> Option<Vec<u8>> {
        self.wake_at = None;
        if self.started {
            self.started = false;
            Some(self.request(SVC_DEVMOTION6, 0))
        } else {
            None
        }
    }

    pub(super) fn on_ended(&mut self) {
        self.channel_open = false;
        self.wake_at = None;
        self.started = false;
    }

    /// True when the packet was a sensor packet and the link machine should not see it.
    #[expect(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "sensor timestamps convert to seconds for the buffer clock"
    )]
    pub(super) fn on_packet(&mut self, sdu: &[u8]) -> bool {
        if self.pointer.is_none() {
            return false;
        }
        let blocks = motion_blocks(sdu);
        if blocks.is_empty() {
            return false;
        }
        for block in blocks {
            let Some(sample) = parse_block(block, DEFAULT_DPS_PER_LSB) else {
                continue;
            };
            let dt_s = self.block_dt(sample.ts_ns);
            self.last_ts_ns = Some(sample.ts_ns);
            let rates = self.engine.step(sample.gyro_dps, sample.gravity, dt_s);
            self.counters.samples = self.counters.samples.wrapping_add(1);
            if self.counters.samples.wrapping_rem(500) == 0 {
                self.flush_status();
            }
            let signs = HeadSigns {
                pitch: self.config.profile.pitch_sign,
                roll: self.config.profile.roll_sign,
                yaw: self.config.profile.yaw_sign,
            };
            let up = self.engine.gravity();
            let lat = self.config.profile.lat;
            if let Some(tracker) = &mut self.tracker {
                let pose = tracker.update(
                    Vec3::new(rates.yaw, rates.pitch, rates.roll),
                    dt_s,
                    up,
                    Some(lat),
                    signs,
                );
                if let Some(sender) = &self.sender {
                    sender.set_pose(pose);
                }
            }
            let produced = self.buffer.push(GestureSample::new(
                sample.ts_ns as f64 / 1.0e9,
                sample.gyro_dps,
                sample.accel_ms2,
                sample.gravity,
                Vec3::new(rates.yaw, rates.pitch, rates.roll),
            ));
            for frozen in produced {
                self.on_sample(frozen);
            }
        }
        true
    }

    fn on_sample(&mut self, sample: GestureSample) {
        let dt_s = match self.last_produced_t_s {
            Some(previous) if sample.t_s > previous => sample.t_s - previous,
            _ => DEFAULT_DT_S,
        };
        self.last_produced_t_s = Some(sample.t_s);
        for mut event in self.detector.feed(sample) {
            if let Some(action) = self.router.route(&mut event, &self.gesture_config) {
                self.counters.clicks = self.counters.clicks.wrapping_add(1);
                match action.as_str() {
                    "left_click" => {
                        if let Some(pointer) = &self.pointer {
                            pointer.click(MouseButton::Left);
                        }
                    }
                    "right_click" => {
                        if let Some(pointer) = &self.pointer {
                            pointer.click(MouseButton::Right);
                        }
                    }
                    _ => {}
                }
                log(&format!("headmouse: {} -> {action}", event.kind.name()));
                self.flush_status();
            }
        }
        let mouse_paused =
            self.sender.is_some() && self.config.opentrack.pause_mouse_when_opentrack;
        if !self.router.frozen(sample.t_s) && !mouse_paused {
            self.mouse.on_rates(sample.rates.x, sample.rates.y, dt_s);
            let (dx, dy) = self.mouse.render(dt_s);
            if (dx != 0 || dy != 0)
                && let Some(pointer) = &self.pointer
            {
                pointer.move_rel(dx, dy);
                let step =
                    u64::from(dx.unsigned_abs()).saturating_add(u64::from(dy.unsigned_abs()));
                self.counters.moves_px = self.counters.moves_px.wrapping_add(step);
            }
        }
    }

    fn block_dt(&self, ts_ns: u64) -> f64 {
        self.last_ts_ns
            .and_then(|last| ts_ns.checked_sub(last))
            .and_then(|diff| {
                #[expect(
                    clippy::cast_precision_loss,
                    clippy::as_conversions,
                    reason = "sensor timestamp differences are small steps"
                )]
                let seconds = diff as f64 / 1.0e9;
                if seconds > 0.0 && seconds < MAX_DT_S {
                    Some(seconds)
                } else {
                    None
                }
            })
            .unwrap_or(DEFAULT_DT_S)
    }

    fn request(&mut self, service: u8, interval_us: u32) -> Vec<u8> {
        self.seq = self.seq.wrapping_add(1) & 0x7F;
        stream_request(service, interval_us, self.seq)
    }

    fn flush_status(&self) {
        let text = format!(
            "{{\"samples\":{},\"clicks\":{},\"moves_px\":{},\"started\":{}}}\n",
            self.counters.samples, self.counters.clicks, self.counters.moves_px, self.started
        );
        if let Err(error) = owner_file::write(&self.status_path, text.as_bytes()) {
            log(&format!("headmouse: counters not written: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HeadmouseConfig, HeadmouseSession};
    use pods_uinput::{MouseButton, OutputEvent, PointerSink, ThreadedPointer, UinputError};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    struct SharedSink {
        recorded: Arc<Mutex<Vec<OutputEvent>>>,
    }

    impl PointerSink for SharedSink {
        fn emit(&mut self, events: &[OutputEvent]) -> Result<(), UinputError> {
            if let Ok(mut recorded) = self.recorded.lock() {
                recorded.extend_from_slice(events);
            }
            Ok(())
        }
    }

    fn session(recorded: Arc<Mutex<Vec<OutputEvent>>>) -> HeadmouseSession {
        let config = HeadmouseConfig {
            enabled: true,
            require_activation: false,
            ..HeadmouseConfig::default()
        };
        HeadmouseSession::with_pointer(
            config,
            std::env::temp_dir().join("podpilot-headmouse-status-test.json"),
            ThreadedPointer::spawn(SharedSink { recorded }),
        )
    }

    fn block(ts_ns: u64, gyro_z_raw: i16, accel_x_raw: i16) -> Vec<u8> {
        let input = pods_fake::motion::MotionBlockInput {
            ts_ns,
            attitude: [0, 0, 0],
            gyro_raw: [0, 0, gyro_z_raw],
            accel_raw: [accel_x_raw, 0, 0],
            gravity_raw: [0, 0, 1000],
        };
        pods_fake::motion::wx_packet(
            pods_motion::wire::SVC_DEVMOTION6,
            &pods_fake::motion::encode_block(&input),
        )
    }

    #[test]
    fn wake_then_start_packets_follow_the_mousepods_sequence() {
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let mut session = session(recorded);
        let wake = session.on_opened(Duration::ZERO);
        assert_eq!(wake.len(), 1);
        assert_eq!(
            wake[0],
            pods_motion::wire::stream_request(pods_motion::wire::SVC_ACTIVITY, 40_000, 1)
        );
        assert_eq!(session.due(Duration::from_millis(100)).len(), 0);
        let started = session.due(Duration::from_millis(250));
        assert_eq!(started.len(), 2);
        assert_eq!(
            started[0],
            pods_motion::wire::stream_request(pods_motion::wire::SVC_DEVMOTION6, 10_000, 2)
        );
        assert_eq!(
            started[1],
            pods_motion::wire::stream_request(pods_motion::wire::SVC_ACTIVITY, 0, 3)
        );
        let stop = session
            .on_close()
            .expect("started session stops the stream");
        assert_eq!(
            stop,
            pods_motion::wire::stream_request(pods_motion::wire::SVC_DEVMOTION6, 0, 4)
        );
        assert!(session.on_close().is_none());
    }

    #[test]
    fn microphone_starts_and_stops_the_sensor_stream() {
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let mut session = session(recorded);
        drop(session.on_opened(Duration::ZERO));
        drop(session.due(Duration::from_millis(250)));
        assert!(session.started);
        let stopped = session.set_mic_active(true, Duration::from_millis(300));
        assert_eq!(stopped.len(), 1);
        assert_eq!(
            stopped[0],
            pods_motion::wire::stream_request(pods_motion::wire::SVC_DEVMOTION6, 0, 4)
        );
        assert!(!session.started);
        assert_eq!(
            session
                .set_mic_active(true, Duration::from_millis(400))
                .len(),
            0
        );
        let woken = session.set_mic_active(false, Duration::from_secs(1));
        assert_eq!(woken.len(), 1);
        assert_eq!(
            woken[0],
            pods_motion::wire::stream_request(pods_motion::wire::SVC_ACTIVITY, 40_000, 5)
        );
        let restarted = session.due(Duration::from_millis(1250));
        assert_eq!(restarted.len(), 2);
        assert!(session.started);
    }

    #[test]
    fn config_file_changes_apply_on_poll() {
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let config_path = std::env::temp_dir().join("podpilot-headmouse-reload-test.json");
        std::fs::write(&config_path, "{\"enabled\":false}").expect("config writes");
        let config = HeadmouseConfig {
            enabled: false,
            ..HeadmouseConfig::default()
        };
        let mut session = HeadmouseSession::with_pointer(
            config,
            std::env::temp_dir().join("podpilot-headmouse-reload-status.json"),
            ThreadedPointer::spawn(SharedSink {
                recorded: Arc::clone(&recorded),
            }),
        );
        session.config_path = config_path.clone();
        session.config_mtime = super::file_stamp(&config_path);
        assert!(session.pointer.is_some());
        assert!(
            !session
                .enabled_flag
                .load(std::sync::atomic::Ordering::Relaxed)
        );

        std::fs::write(
            &config_path,
            "{\"enabled\":true,\"click_thresh\":0.9,\"mouse\":{\"sensitivity_x\":2.5}}",
        )
        .expect("config writes");
        assert_eq!(session.next_poll_at(Duration::ZERO), None, "no channel");
        let packets = session.poll_config(Duration::ZERO);
        assert_eq!(packets.len(), 0);
        assert!(session.config.enabled);
        assert!((session.detector.config().click_thresh - 0.9).abs() < 1.0e-9);
        assert!((session.config.mouse.sensitivity_x - 2.5).abs() < 1.0e-9);

        session.channel_open = true;
        assert_eq!(
            session.next_poll_at(Duration::ZERO),
            Some(Duration::from_secs(1))
        );
        std::fs::write(&config_path, "{\"enabled\":false}").expect("config writes");
        let packets = session.poll_config(Duration::ZERO);
        assert_eq!(packets.len(), 0);
        assert!(!session.config.enabled);
        assert!(session.pointer.is_none());
        assert!(session.channel_open);
        assert!(
            !session
                .enabled_flag
                .load(std::sync::atomic::Ordering::Relaxed)
        );
        drop(std::fs::remove_file(&config_path));
    }

    #[test]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "the pitch sine peak is bounded by construction"
    )]
    fn nod_does_not_click_by_default() {
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let mut session = session(Arc::clone(&recorded));
        let mut ts_ns = 1_000_000_000_u64;
        let mut feed_pitch = |session: &mut HeadmouseSession, raw: i16| {
            let input = pods_fake::motion::MotionBlockInput {
                ts_ns,
                attitude: [0, 0, 0],
                gyro_raw: [0, raw, 0],
                accel_raw: [0, 0, 0],
                gravity_raw: [0, 0, 1000],
            };
            let packet = pods_fake::motion::wx_packet(
                pods_motion::wire::SVC_DEVMOTION6,
                &pods_fake::motion::encode_block(&input),
            );
            assert!(session.on_packet(&packet));
            ts_ns = ts_ns.wrapping_add(10_000_000);
        };
        for _ in 0..100 {
            feed_pitch(&mut session, 0);
        }
        for step in 0..50_i32 {
            let wave = (2.0 * std::f64::consts::PI * f64::from(step) / 50.0).sin();
            feed_pitch(&mut session, (-120.0 * wave / 0.122) as i16);
        }
        for _ in 0..100 {
            feed_pitch(&mut session, 0);
        }
        assert_eq!(session.counters.clicks, 0);
        drop(session);
        let recorded = recorded.lock().expect("recording lock");
        assert!(
            !recorded
                .iter()
                .any(|event| matches!(event, OutputEvent::Button { .. })),
            "nod produced a click: {recorded:?}"
        );
    }

    #[test]
    fn opentrack_pose_is_sent_and_the_mouse_pauses() {
        use pods_motion::opentrack::OpentrackConfig;
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").expect("socket binds");
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("read timeout sets");
        let port = socket.local_addr().expect("local addr").port();
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let config = HeadmouseConfig {
            enabled: true,
            require_activation: false,
            opentrack: OpentrackConfig {
                enabled: true,
                host: "127.0.0.1".to_string(),
                port,
                rate_hz: 200.0,
                smoothing: 0.0,
                drift_correction: false,
                pause_mouse_when_opentrack: true,
                ..OpentrackConfig::default()
            },
            ..HeadmouseConfig::default()
        };
        let mut session = HeadmouseSession::with_pointer(
            config,
            std::env::temp_dir().join("podpilot-headmouse-opentrack-test.json"),
            ThreadedPointer::spawn(SharedSink {
                recorded: Arc::clone(&recorded),
            }),
        );
        let mut ts_ns = 1_000_000_000_u64;
        for _ in 0..100 {
            let packet = block(ts_ns, 0, 0);
            assert!(session.on_packet(&packet));
            ts_ns = ts_ns.wrapping_add(10_000_000);
        }
        for _ in 0..50 {
            let packet = block(ts_ns, 246, 0);
            assert!(session.on_packet(&packet));
            ts_ns = ts_ns.wrapping_add(10_000_000);
        }
        let mut yaw = 0.0;
        let mut buffer = [0_u8; 48];
        for _ in 0..200 {
            let received = socket.recv(&mut buffer).expect("pose packet arrives");
            assert_eq!(received, 48);
            yaw = f64::from_le_bytes(buffer[24..32].try_into().expect("yaw bytes"));
            if yaw > 10.0 {
                break;
            }
        }
        assert!(yaw > 10.0, "yaw {yaw}");
        drop(session);
        let recorded = recorded.lock().expect("recording lock");
        assert!(
            !recorded
                .iter()
                .any(|event| matches!(event, OutputEvent::Relative { .. })),
            "mouse paused while opentrack runs: {recorded:?}"
        );
    }

    #[test]
    fn yaw_rate_moves_the_pointer_and_a_spike_clicks() {
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let mut session = session(Arc::clone(&recorded));
        drop(session.on_opened(Duration::ZERO));
        drop(session.due(Duration::from_millis(250)));
        let mut ts_ns = 1_000_000_000_u64;
        let step = |session: &mut HeadmouseSession, ts_ns: &mut u64, gyro_z: i16, accel_x: i16| {
            let packet = block(*ts_ns, gyro_z, accel_x);
            assert!(session.on_packet(&packet));
            *ts_ns = ts_ns.wrapping_add(10_000_000);
        };
        for _ in 0..100 {
            step(&mut session, &mut ts_ns, 0, 0);
        }
        for _ in 0..50 {
            step(&mut session, &mut ts_ns, 246, 0);
        }
        step(&mut session, &mut ts_ns, 0, 306);
        for _ in 0..100 {
            step(&mut session, &mut ts_ns, 0, 0);
        }
        assert_eq!(session.counters.clicks, 1);
        assert!(session.counters.moves_px > 0);
        drop(session);
        let recorded = recorded.lock().expect("recording lock");
        let moved_right = recorded
            .iter()
            .any(|event| matches!(event, OutputEvent::Relative { x, .. } if *x > 0));
        assert!(moved_right, "recorded {recorded:?}");
        assert!(recorded.contains(&OutputEvent::Button {
            button: MouseButton::Left,
            pressed: true,
        }));
        assert!(recorded.contains(&OutputEvent::Button {
            button: MouseButton::Left,
            pressed: false,
        }));
    }
}
