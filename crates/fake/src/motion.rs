// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! Builds SensorDataWX motion packets for fake pods.

// Sample block: byte 0 is 1, then little endian fields at the offsets pods-motion parses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionBlockInput {
    pub ts_ns: u64,
    pub attitude: [i16; 3],
    pub gyro_raw: [i16; 3],
    pub accel_raw: [i16; 3],
    pub gravity_raw: [i16; 3],
}

#[must_use]
pub fn encode_block(input: &MotionBlockInput) -> [u8; 58] {
    let mut block = [0_u8; 58];
    block[0] = 1;
    block[1..9].copy_from_slice(&input.ts_ns.to_le_bytes());
    write_vec3(&mut block, 20, input.attitude);
    write_vec3(&mut block, 26, input.gyro_raw);
    write_vec3(&mut block, 38, input.accel_raw);
    write_vec3(&mut block, 44, input.gravity_raw);
    block
}

/// One SensorDataWX packet carrying `block` for `service`.
// Sample output for service 0x10 and a 58 byte block starting 01:
// 04 00 04 00 17 00 00 00 10 00 40 00 3a 3e 08 10 1a 3a 01 ...
#[must_use]
pub fn wx_packet(service: u8, block: &[u8]) -> Vec<u8> {
    let inner_len = block.len().saturating_add(4);
    let mut body = vec![
        0x3A,
        u8::try_from(inner_len).unwrap_or(u8::MAX),
        0x08,
        service,
        0x1A,
        u8::try_from(block.len()).unwrap_or(u8::MAX),
    ];
    body.extend_from_slice(block);
    let mut packet = Vec::new();
    packet.extend_from_slice(&pods_motion::wire::WX_PREFIX);
    packet.extend_from_slice(&u16::try_from(body.len()).unwrap_or(u16::MAX).to_le_bytes());
    packet.extend_from_slice(&body);
    packet
}

fn write_vec3(block: &mut [u8; 58], offset: usize, values: [i16; 3]) {
    let Some(rest) = block.get_mut(offset..) else {
        return;
    };
    let (slots, _) = rest.as_chunks_mut::<2>();
    for (slot, value) in slots.iter_mut().zip(values.iter()) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}
