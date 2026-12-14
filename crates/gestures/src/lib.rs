// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! Teeth click detection over the AirPods sensor stream, with activation routing.
#![expect(
    clippy::arithmetic_side_effects,
    reason = "sensor timestamps and float maths on bounded readings"
)]

pub mod buffer;
pub mod detector;
pub mod router;

pub use buffer::{BufferStats, GestureSample, SensorBuffer};
pub use detector::{GestureConfig, GestureDetector, GestureEvent, GestureKind, RejectedCounts};
pub use router::GestureRouter;
