// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! Relative moves and button clicks on top of a pointer sink.

use crate::device::UinputError;
use std::collections::VecDeque;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// How long a click holds the button down, in milliseconds.
const CLICK_HOLD_MS: u64 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

impl MouseButton {
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::Left => 0x0110,
            Self::Right => 0x0111,
            Self::Middle => 0x0112,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputEvent {
    Relative { x: i32, y: i32 },
    Button { button: MouseButton, pressed: bool },
}

pub trait PointerSink: Send {
    fn emit(&mut self, events: &[OutputEvent]) -> Result<(), UinputError>;
}

#[derive(Debug)]
pub struct PointerWriter<S: PointerSink> {
    sink: S,
}

impl<S: PointerSink> PointerWriter<S> {
    pub const fn new(sink: S) -> Self {
        Self { sink }
    }

    pub const fn sink(&self) -> &S {
        &self.sink
    }

    pub fn move_rel(&mut self, x: i32, y: i32) -> Result<(), UinputError> {
        if x == 0 && y == 0 {
            return Ok(());
        }
        self.sink.emit(&[OutputEvent::Relative { x, y }])
    }

    /// Presses and releases at once; the threaded pointer owns the hold timing.
    pub fn click_now(&mut self, button: MouseButton) -> Result<(), UinputError> {
        self.sink.emit(&[OutputEvent::Button {
            button,
            pressed: true,
        }])?;
        self.sink.emit(&[OutputEvent::Button {
            button,
            pressed: false,
        }])
    }
}

enum Command {
    Events(Vec<OutputEvent>),
    Click(MouseButton),
    Shutdown,
}

#[derive(Debug)]
pub struct ThreadedPointer {
    sender: Sender<Command>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl ThreadedPointer {
    pub fn spawn<S: PointerSink + Send + 'static>(mut sink: S) -> Self {
        let (sender, receiver) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let mut pending: VecDeque<Command> = VecDeque::new();
            loop {
                let command = match pending.pop_front() {
                    Some(command) => Some(command),
                    None => receiver.recv().ok(),
                };
                match command {
                    None | Some(Command::Shutdown) => return,
                    Some(Command::Events(events)) => {
                        drop(sink.emit(&events));
                    }
                    Some(Command::Click(button)) => {
                        drop(sink.emit(&[OutputEvent::Button {
                            button,
                            pressed: true,
                        }]));
                        let deadline = Instant::now()
                            .checked_add(Duration::from_millis(CLICK_HOLD_MS))
                            .unwrap_or_else(Instant::now);
                        loop {
                            let remaining = deadline.saturating_duration_since(Instant::now());
                            if remaining.is_zero() {
                                break;
                            }
                            match receiver.recv_timeout(remaining) {
                                Ok(next) => pending.push_back(next),
                                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                                    break;
                                }
                            }
                        }
                        drop(sink.emit(&[OutputEvent::Button {
                            button,
                            pressed: false,
                        }]));
                    }
                }
            }
        });
        Self {
            sender,
            handle: Some(handle),
        }
    }

    pub fn move_rel(&self, x: i32, y: i32) {
        if x != 0 || y != 0 {
            drop(
                self.sender
                    .send(Command::Events(vec![OutputEvent::Relative { x, y }])),
            );
        }
    }

    pub fn click(&self, button: MouseButton) {
        drop(self.sender.send(Command::Click(button)));
    }

    pub fn shutdown(mut self) {
        drop(self.sender.send(Command::Shutdown));
        if let Some(handle) = self.handle.take() {
            drop(handle.join());
        }
    }
}

impl Drop for ThreadedPointer {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            drop(self.sender.send(Command::Shutdown));
            drop(handle.join());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MouseButton, OutputEvent, PointerWriter, ThreadedPointer};
    use crate::device::UinputError;
    use crate::pointer::PointerSink;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    #[derive(Debug, Default)]
    struct RecordingSink {
        batches: Vec<Vec<OutputEvent>>,
    }

    impl PointerSink for RecordingSink {
        fn emit(&mut self, events: &[OutputEvent]) -> Result<(), UinputError> {
            self.batches.push(events.to_vec());
            Ok(())
        }
    }

    type Recorded = Vec<(Instant, Vec<OutputEvent>)>;

    struct SharedSink {
        state: Arc<Mutex<Recorded>>,
    }

    impl PointerSink for SharedSink {
        fn emit(&mut self, events: &[OutputEvent]) -> Result<(), UinputError> {
            if let Ok(mut recorded) = self.state.lock() {
                recorded.push((Instant::now(), events.to_vec()));
            }
            Ok(())
        }
    }

    #[test]
    fn writer_forwards_moves_and_skips_zero() {
        let mut writer = PointerWriter::new(RecordingSink::default());
        writer.move_rel(3, -2).expect("move writes");
        writer.move_rel(0, 0).expect("zero move is a no-op");
        let batches = &writer.sink().batches;
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0], vec![OutputEvent::Relative { x: 3, y: -2 }]);
    }

    #[test]
    fn writer_click_presses_then_releases() {
        let mut writer = PointerWriter::new(RecordingSink::default());
        writer.click_now(MouseButton::Left).expect("click writes");
        let batches = &writer.sink().batches;
        assert_eq!(batches.len(), 2);
        assert_eq!(
            batches[0],
            vec![OutputEvent::Button {
                button: MouseButton::Left,
                pressed: true
            }]
        );
        assert_eq!(
            batches[1],
            vec![OutputEvent::Button {
                button: MouseButton::Left,
                pressed: false
            }]
        );
    }

    #[test]
    fn threaded_click_holds_the_button() {
        let state = Arc::new(Mutex::new(Vec::new()));
        let pointer = ThreadedPointer::spawn(SharedSink {
            state: Arc::clone(&state),
        });
        pointer.move_rel(5, 0);
        pointer.click(MouseButton::Right);
        pointer.shutdown();
        let recorded = state.lock().expect("recording lock");
        assert_eq!(recorded.len(), 3);
        assert_eq!(recorded[0].1, vec![OutputEvent::Relative { x: 5, y: 0 }]);
        assert_eq!(
            recorded[1].1,
            vec![OutputEvent::Button {
                button: MouseButton::Right,
                pressed: true
            }]
        );
        assert_eq!(
            recorded[2].1,
            vec![OutputEvent::Button {
                button: MouseButton::Right,
                pressed: false
            }]
        );
        assert!(recorded[2].0 - recorded[1].0 >= Duration::from_millis(15));
    }
}
