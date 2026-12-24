//! Real capture replay: fixture frames through decode, motion engine and teeth detection.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_precision_loss,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture replay in tests: bounded counts, timestamps and fixture loading"
)]

use pods_fake::motion::{MotionBlockInput, encode_block, wx_packet};
use pods_gestures::detector::{GestureConfig, GestureDetector, GestureKind};
use pods_gestures::{GestureSample, SensorBuffer};
use pods_motion::Vec3;
use pods_motion::engine::{BiasConfig, MotionEngine, Profile};
use pods_motion::wire::{
    DEFAULT_DPS_PER_LSB, SVC_DEVMOTION6, motion_blocks, parse_block, rhid_motion_blocks,
    rhid_subpackets,
};

struct FrameRow {
    phase: String,
    hex: String,
}

fn load_fixture(name: &str) -> Vec<FrameRow> {
    let path = format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).expect("fixture file reads");
    let value: serde_json::Value = serde_json::from_str(&text).expect("fixture is json");
    let rows = value.as_array().expect("fixture is a row array");
    rows.iter()
        .filter_map(|row| {
            let cells = row.as_array()?;
            Some(FrameRow {
                phase: cells.get(1)?.as_str()?.to_string(),
                hex: cells.get(2)?.as_str()?.to_string(),
            })
        })
        .collect()
}

fn from_hex(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index + 1 < bytes.len() {
        out.push((hex_value(bytes[index]) << 4) | hex_value(bytes[index + 1]));
        index += 2;
    }
    out
}

fn hex_value(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => 0,
    }
}

struct Replay {
    engine: MotionEngine,
    buffer: SensorBuffer,
    detector: GestureDetector,
    last_ts_ns: Option<u64>,
    kinds: Vec<GestureKind>,
}

impl Replay {
    fn new(config: GestureConfig) -> Self {
        Self {
            engine: MotionEngine::new(BiasConfig::default(), Profile::default()),
            buffer: SensorBuffer::new(0.03),
            detector: GestureDetector::new(config),
            last_ts_ns: None,
            kinds: Vec::new(),
        }
    }

    fn on_block(&mut self, block: &[u8]) {
        let Some(sample) = parse_block(block, DEFAULT_DPS_PER_LSB) else {
            return;
        };
        let dt_s = self.last_ts_ns.and_then(|last| {
            sample.ts_ns.checked_sub(last).and_then(|diff| {
                let seconds = diff as f64 / 1.0e9;
                if seconds > 0.0 && seconds < 0.15 {
                    Some(seconds)
                } else {
                    None
                }
            })
        });
        let dt_s = dt_s.unwrap_or(0.01);
        self.last_ts_ns = Some(sample.ts_ns);
        let rates = self.engine.step(sample.gyro_dps, sample.gravity, dt_s);
        let produced = self.buffer.push(GestureSample::new(
            sample.ts_ns as f64 / 1.0e9,
            sample.gyro_dps,
            sample.accel_ms2,
            sample.gravity,
            Vec3::new(rates.yaw, rates.pitch, rates.roll),
        ));
        for frozen in produced {
            for event in self.detector.feed(frozen) {
                self.kinds.push(event.kind);
            }
        }
    }
}

#[test]
fn generator_roundtrip_through_motion_decode() {
    let input = MotionBlockInput {
        ts_ns: 123_456_789,
        attitude: [10, -20, 30],
        gyro_raw: [100, -200, 300],
        accel_raw: [1000, 0, -500],
        gravity_raw: [0, 0, 1000],
    };
    let block = encode_block(&input);
    let packet = wx_packet(SVC_DEVMOTION6, &block);
    let blocks = motion_blocks(&packet);
    assert_eq!(blocks.len(), 1);
    let sample = parse_block(blocks[0], DEFAULT_DPS_PER_LSB).expect("generated block parses");
    assert_eq!(sample.ts_ns, input.ts_ns);
    assert!((sample.gyro_dps.x - 12.2).abs() < 1.0e-9);
    assert!((sample.gyro_dps.y + 24.4).abs() < 1.0e-9);
    assert!((sample.accel_ms2.x - 9.81).abs() < 1.0e-9);
    assert_eq!(sample.gravity.z, 1000.0);
}

#[test]
fn labo_speech_excerpt_has_no_teeth_clicks() {
    let rows = load_fixture("labo_mots_excerpt.json");
    assert!(
        rows.iter()
            .all(|row| row.phase == "pause" || row.phase.starts_with("mot_"))
    );
    let config = GestureConfig {
        click_thresh: 0.268,
        ..GestureConfig::default()
    };
    let mut replay = Replay::new(config);
    for row in &rows {
        let packet = from_hex(&row.hex);
        for block in motion_blocks(&packet) {
            replay.on_block(block);
        }
    }
    assert_eq!(replay.kinds.len(), 0, "kinds {:?}", replay.kinds);
}

#[test]
fn cma_walk_marche_excerpt_has_no_teeth_clicks() {
    let rows = load_fixture("cma_walk_marche_excerpt.json");
    assert!(rows.iter().all(|row| row.phase == "marche"));
    let config = GestureConfig {
        click_thresh: 0.3,
        ..GestureConfig::default()
    };
    let mut replay = Replay::new(config);
    for row in &rows {
        let packet = from_hex(&row.hex);
        let subpackets = rhid_subpackets(&packet);
        for block in rhid_motion_blocks(&subpackets, 7) {
            replay.on_block(block);
        }
    }
    // Looking down at the path is a gesture of its own, not a click.
    assert!(
        !replay
            .kinds
            .iter()
            .any(|kind| matches!(kind, GestureKind::TeethClick | GestureKind::TeethDouble)),
        "kinds {:?}",
        replay.kinds
    );
}
