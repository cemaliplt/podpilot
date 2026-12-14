// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! SensorDataWX (opcode 0x17) and RemoteHID stream requests and decode.
#![expect(
    clippy::arithmetic_side_effects,
    reason = "byte offsets and unit conversions inside packets whose length was just checked"
)]
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::as_conversions,
    reason = "report fields are documented as f32 and int16 wire values"
)]

use crate::math::Vec3;

/// Opcode 0x17, service id 0x10, the ten byte prefix of every SensorDataWX packet.
pub const WX_PREFIX: [u8; 10] = [0x04, 0x00, 0x04, 0x00, 0x17, 0x00, 0x00, 0x00, 0x10, 0x00];
/// Opcode 0x17, service id 0x08, the ten byte prefix of every RemoteHID packet.
pub const RHID_PREFIX: [u8; 10] = [0x04, 0x00, 0x04, 0x00, 0x17, 0x00, 0x00, 0x00, 0x08, 0x00];
/// Activity service, used by the start command that wakes the sensor route.
pub const SVC_ACTIVITY: u8 = 0x0E;
/// The 58 byte motion block service sent at the requested interval.
pub const SVC_DEVMOTION6: u8 = 0x10;
/// Gyroscope degrees per second per LSB from the AirPods captures.
pub const DEFAULT_DPS_PER_LSB: f64 = 0.122;
/// One g is 1000 raw gravity units; acceleration is converted to m/s^2 with this factor.
const GRAVITY_MS2_PER_RAW: f64 = 9.81 / 1000.0;
/// A motion block is at least this long; the extra fields up to 58 bytes are optional.
const BLOCK_MIN_LEN: usize = 50;
/// The block carries the motion energy and sample counter from this length on.
const META_MIN_LEN: usize = 56;

/// The start command for one service at `interval_us` (0 stops it); `sequence` counts requests.
// Sample output for service 0x10, interval 10000, sequence 1:
// 04 00 04 00 17 00 00 00 10 00 0f 00 08 01 42 0b 08 10 10 02 1a 05 01 10 27 00 00
#[must_use]
pub fn stream_request(service: u8, interval_us: u32, sequence: u8) -> Vec<u8> {
    let mut packet = Vec::with_capacity(27);
    packet.extend_from_slice(&WX_PREFIX);
    packet.extend_from_slice(&15_u16.to_le_bytes());
    packet.extend_from_slice(&[0x08, sequence, 0x42, 0x0b, 0x08, service]);
    packet.extend_from_slice(&[0x10, 0x02, 0x1a, 0x05, 0x01]);
    packet.extend_from_slice(&interval_us.to_le_bytes());
    packet
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RhidKind {
    Connect,
    Disconnect,
    InputReport,
    SetReport,
    GetReport,
    DeviceConfirmConnect,
    Unknown(u8),
}

impl RhidKind {
    fn from_bits(bits: u8) -> Self {
        match bits {
            0 => Self::Connect,
            1 => Self::Disconnect,
            2 => Self::InputReport,
            3 => Self::SetReport,
            4 => Self::GetReport,
            5 => Self::DeviceConfirmConnect,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RhidSubpacket<'a> {
    pub kind: RhidKind,
    pub device: u8,
    pub payload: &'a [u8],
}

/// Splits a RemoteHID packet into its subpackets.
// Sample input: packet starting 04 00 04 00 17 00 00 00 08 00, then body length, version, generation, 0, 0,
// then a subpacket header such as 87 98 01 00 (device 7, length 817, kind Connect).
#[must_use]
pub fn rhid_subpackets(packet: &[u8]) -> Vec<RhidSubpacket<'_>> {
    let Some(body_len) = packet
        .get(10..12)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u16::from_le_bytes)
    else {
        return Vec::new();
    };
    if packet.get(..10) != Some(&RHID_PREFIX[..]) || packet.len() < 16 {
        return Vec::new();
    }
    let Some(body) = packet.get(12..12 + usize::from(body_len)) else {
        return Vec::new();
    };
    let mut subpackets = Vec::new();
    let mut rest = body.get(4..).unwrap_or_default();
    while let Some(header) = rest.get(..4).and_then(|bytes| bytes.try_into().ok()) {
        let header = u32::from_le_bytes(header);
        let len = usize::try_from((header >> 7) & 0x3ff).unwrap_or(0);
        if len < 4 || rest.len() < len {
            break;
        }
        let kind = RhidKind::from_bits(((header >> 17) & 7) as u8);
        let device = (header & 0x7f) as u8;
        let payload = rest.get(4..len).unwrap_or_default();
        subpackets.push(RhidSubpacket {
            kind,
            device,
            payload,
        });
        rest = rest.get(len..).unwrap_or_default();
    }
    subpackets
}

/// Motion blocks carried by a devmotion6 input report, skipping its leading report type byte.
#[must_use]
pub fn rhid_motion_blocks<'a>(
    subpackets: &[RhidSubpacket<'a>],
    motion_device: u8,
) -> Vec<&'a [u8]> {
    subpackets
        .iter()
        .filter(|sub| sub.kind == RhidKind::InputReport && sub.device == motion_device)
        .filter_map(|sub| sub.payload.get(1..).filter(|block| block.len() >= 51))
        .collect()
}

enum FieldValue<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed(&'a [u8]),
}

fn read_varint(buf: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0_u64;
    let mut shift = 0_u32;
    for (index, &byte) in buf.iter().enumerate() {
        value |= u64::from(byte & 0x7f).checked_shl(shift)?;
        if byte & 0x80 == 0 {
            return Some((value, index + 1));
        }
        shift = shift.checked_add(7)?;
        if shift >= 64 {
            return None;
        }
    }
    None
}

// Sample input: body 08 01 42 0b 08 10 ... -> fields (1, Varint(1)), (8, Bytes(08 10 ...)).
fn protobuf_fields(mut buf: &[u8]) -> Option<Vec<(u64, FieldValue<'_>)>> {
    let mut fields = Vec::new();
    while !buf.is_empty() {
        let (key, used) = read_varint(buf)?;
        buf = buf.get(used..)?;
        let field = key >> 3;
        let wire = key & 7;
        match wire {
            0 => {
                let (value, used) = read_varint(buf)?;
                buf = buf.get(used..)?;
                fields.push((field, FieldValue::Varint(value)));
            }
            2 => {
                let (len, used) = read_varint(buf)?;
                buf = buf.get(used..)?;
                let len = usize::try_from(len).ok()?;
                let value = buf.get(..len)?;
                buf = buf.get(len..)?;
                fields.push((field, FieldValue::Bytes(value)));
            }
            5 => {
                let value = buf.get(..4)?;
                buf = buf.get(4..)?;
                fields.push((field, FieldValue::Fixed(value)));
            }
            1 => {
                let value = buf.get(..8)?;
                buf = buf.get(8..)?;
                fields.push((field, FieldValue::Fixed(value)));
            }
            _ => return None,
        }
    }
    Some(fields)
}

/// The sensor blocks in one SensorDataWX packet, one per streaming service report.
// Sample input: 04 00 04 00 17 00 00 00 10 00 45 00 08 ff 7f 10 01 3a 3e 08 10 1a 3a 01 50 21 ... 00 34 aa c6 37 86 ff 00 00.
#[must_use]
pub fn motion_blocks(packet: &[u8]) -> Vec<&[u8]> {
    if packet.len() < 12 || packet.get(..10) != Some(&WX_PREFIX[..]) {
        return Vec::new();
    }
    let Some(body_len) = packet
        .get(10..12)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u16::from_le_bytes)
    else {
        return Vec::new();
    };
    let Some(body) = packet.get(12..12 + usize::from(body_len)) else {
        return Vec::new();
    };
    let Some(fields) = protobuf_fields(body) else {
        return Vec::new();
    };
    let mut blocks = Vec::new();
    for (field, value) in fields {
        let FieldValue::Bytes(inner) = value else {
            continue;
        };
        if field != 7 {
            continue;
        }
        let Some(inner_fields) = protobuf_fields(inner) else {
            continue;
        };
        let mut service = None;
        let mut block = None;
        for (inner_field, inner_value) in inner_fields {
            match (inner_field, inner_value) {
                (1, FieldValue::Varint(value)) => service = Some(value),
                (3, FieldValue::Bytes(bytes)) => block = Some(bytes),
                _ => {}
            }
        }
        let wanted = matches!(service, Some(0x0E | 0x0F | 0x10));
        if wanted && let Some(bytes) = block.filter(|bytes| bytes.len() >= BLOCK_MIN_LEN) {
            blocks.push(bytes);
        }
    }
    blocks
}

/// Extra fields of a 58 byte block, from MousePods docs/DISCOVERIES.md section 12.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockMeta {
    /// 0x43 still, 0x83 fidget, 0x03 moving.
    pub motion_state: u8,
    pub flags: u8,
    pub motion_energy: f32,
    /// Increments by 4 per block; a larger jump means lost samples.
    pub counter: u16,
    /// The earbuds' own clock, around 0.9 MHz.
    pub sensor_clock: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImuSample {
    pub ts_ns: u64,
    pub gyro_dps: Vec3,
    pub gravity: Vec3,
    /// User acceleration in m/s^2, with gravity removed.
    pub accel_ms2: Vec3,
    /// Attitude quaternion vector part in Q15, [20:26] of the block.
    pub attitude: Option<[i16; 3]>,
    pub meta: Option<BlockMeta>,
}

fn le_i16(bytes: &[u8]) -> Option<i16> {
    let bytes: [u8; 2] = bytes.try_into().ok()?;
    Some(i16::from_le_bytes(bytes))
}

fn le_vec3_i16(bytes: &[u8]) -> Option<[i16; 3]> {
    Some([
        le_i16(bytes.get(0..2)?)?,
        le_i16(bytes.get(2..4)?)?,
        le_i16(bytes.get(4..6)?)?,
    ])
}

// Sample output for block bytes with ts 0x0102030405060708 at offset 1: ts_ns = 0x0102030405060708.
/// Decodes the 58 byte devmotion6 block.
#[must_use]
pub fn parse_block(block: &[u8], dps_per_lsb: f64) -> Option<ImuSample> {
    if block.len() < BLOCK_MIN_LEN {
        return None;
    }
    let ts_ns = u64::from_le_bytes(block.get(1..9)?.try_into().ok()?);
    let attitude = le_vec3_i16(block.get(20..26)?);
    let gyro_raw = le_vec3_i16(block.get(26..32)?)?;
    let accel_raw = le_vec3_i16(block.get(38..44)?)?;
    let gravity_raw = le_vec3_i16(block.get(44..50)?)?;
    let gyro_dps = Vec3::new(
        f64::from(gyro_raw[0]) * dps_per_lsb,
        f64::from(gyro_raw[1]) * dps_per_lsb,
        f64::from(gyro_raw[2]) * dps_per_lsb,
    );
    let accel_ms2 = Vec3::new(
        f64::from(accel_raw[0]) * GRAVITY_MS2_PER_RAW,
        f64::from(accel_raw[1]) * GRAVITY_MS2_PER_RAW,
        f64::from(accel_raw[2]) * GRAVITY_MS2_PER_RAW,
    );
    let gravity = Vec3::new(
        f64::from(gravity_raw[0]),
        f64::from(gravity_raw[1]),
        f64::from(gravity_raw[2]),
    );
    let meta = parse_meta(block);
    Some(ImuSample {
        ts_ns,
        gyro_dps,
        gravity,
        accel_ms2,
        attitude,
        meta,
    })
}

/// Extra fields on blocks of at least 56 bytes.
#[must_use]
pub fn parse_meta(block: &[u8]) -> Option<BlockMeta> {
    if block.len() < META_MIN_LEN {
        return None;
    }
    let flags = *block.get(10)?;
    let motion_state = *block.get(11)?;
    let sensor_clock = u32::from_le_bytes(block.get(12..16)?.try_into().ok()?);
    let motion_energy = f32::from_le_bytes(block.get(50..54)?.try_into().ok()?);
    let counter = u16::from_le_bytes(block.get(54..56)?.try_into().ok()?);
    Some(BlockMeta {
        motion_state,
        flags,
        motion_energy,
        counter,
        sensor_clock,
    })
}
