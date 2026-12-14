//! A virtual relative mouse over `/dev/uinput` for teeth clicks and head movement.

pub mod device;
pub mod pointer;

pub use device::{UinputDevice, UinputError};
pub use pointer::{MouseButton, OutputEvent, PointerSink, PointerWriter, ThreadedPointer};
