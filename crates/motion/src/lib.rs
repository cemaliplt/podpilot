//! AirPods head-tracking sensor stream: wire decode, motion engine and cursor mapping.

pub mod engine;
pub mod filter;
pub mod math;
pub mod mouse;
pub mod wire;

pub use engine::{BiasConfig, MotionEngine, Profile, Rates};
pub use math::Vec3;
pub use mouse::{HeadMouse, MouseConfig};
pub use wire::{
    BlockMeta, ImuSample, SVC_ACTIVITY, SVC_DEVMOTION6, WX_PREFIX, motion_blocks, parse_block,
    stream_request,
};
