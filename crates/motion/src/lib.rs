// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! AirPods head-tracking sensor stream: wire decode, motion engine and cursor mapping.

pub mod engine;
pub mod filter;
pub mod math;
pub mod mouse;
pub mod opentrack;
pub mod wire;

pub use engine::{
    BiasConfig, CalibAccumulator, MotionEngine, Profile, Rates, profile_from_calibration,
};
pub use math::Vec3;
pub use mouse::{HeadMouse, MouseConfig};
pub use opentrack::{HeadSigns, HeadTracker, OpentrackConfig, UdpSender, encode_pose};
pub use wire::{
    BlockMeta, ImuSample, SVC_ACTIVITY, SVC_DEVMOTION6, WX_PREFIX, motion_blocks, parse_block,
    stream_request,
};
