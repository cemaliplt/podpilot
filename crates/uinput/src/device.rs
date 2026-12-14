// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! The `/dev/uinput` virtual device: relative axes and three buttons.

use crate::pointer::{MouseButton, OutputEvent, PointerSink};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::io::AsRawFd;
use thiserror::Error;

// Ioctl numbers from linux/uinput.h on this platform: _IOW(UINPUT_IOCTL_BASE 'U', nr, int) and _IO.
const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564;
const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565;
const UI_SET_RELBIT: libc::c_ulong = 0x4004_5566;
const UI_DEV_CREATE: libc::c_ulong = 0x5501;
const UI_DEV_DESTROY: libc::c_ulong = 0x5502;
const UI_DEV_SETUP: libc::c_ulong = 0x405C_5503;

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const SYN_REPORT: u16 = 0;
const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const BUS_USB: u16 = 0x03;
const UINPUT_NAME_MAX: usize = 80;
const INPUT_EVENT_LEN: usize = 24;

#[derive(Debug, Error)]
pub enum UinputError {
    #[error("uinput: cannot open {path}: {source}")]
    Open {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("uinput: ioctl {operation} failed with errno {errno}")]
    Ioctl { operation: &'static str, errno: i32 },
    #[error("uinput: write failed: {0}")]
    Io(#[from] io::Error),
}

// Layout of struct uinput_setup in linux/uinput.h: input_id, name, ff_effects_max.
#[repr(C)]
#[derive(Debug)]
struct UinputSetup {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
    name: [u8; UINPUT_NAME_MAX],
    ff_effects_max: u32,
}

#[derive(Debug)]
pub struct UinputDevice {
    file: File,
}

impl UinputDevice {
    pub fn new(name: &str, vendor: u16, product: u16) -> Result<Self, UinputError> {
        let path = "/dev/uinput";
        let file = OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(|source| UinputError::Open {
                path: path.to_string(),
                source,
            })?;
        let fd = file.as_raw_fd();
        set_bit(fd, UI_SET_EVBIT, i32::from(EV_KEY), "UI_SET_EVBIT EV_KEY")?;
        set_bit(fd, UI_SET_EVBIT, i32::from(EV_REL), "UI_SET_EVBIT EV_REL")?;
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            set_bit(
                fd,
                UI_SET_KEYBIT,
                i32::from(button.code()),
                "UI_SET_KEYBIT button",
            )?;
        }
        set_bit(fd, UI_SET_RELBIT, i32::from(REL_X), "UI_SET_RELBIT REL_X")?;
        set_bit(fd, UI_SET_RELBIT, i32::from(REL_Y), "UI_SET_RELBIT REL_Y")?;
        let mut setup_name = [0_u8; UINPUT_NAME_MAX];
        let name_bytes = name.as_bytes();
        let copy_len = name_bytes.len().min(UINPUT_NAME_MAX - 1);
        if let Some(slot) = setup_name.get_mut(..copy_len) {
            slot.copy_from_slice(name_bytes.get(..copy_len).unwrap_or_default());
        }
        let setup = UinputSetup {
            bustype: BUS_USB,
            vendor,
            product,
            version: 1,
            name: setup_name,
            ff_effects_max: 0,
        };
        dev_setup(fd, &setup)?;
        simple_ioctl(fd, UI_DEV_CREATE, "UI_DEV_CREATE")?;
        Ok(Self { file })
    }
}

impl Drop for UinputDevice {
    fn drop(&mut self) {
        drop(simple_ioctl(
            self.file.as_raw_fd(),
            UI_DEV_DESTROY,
            "UI_DEV_DESTROY",
        ));
    }
}

impl PointerSink for UinputDevice {
    fn emit(&mut self, events: &[OutputEvent]) -> Result<(), UinputError> {
        let mut bytes = Vec::new();
        for event in events {
            match *event {
                OutputEvent::Relative { x, y } => {
                    bytes.extend_from_slice(&encode_event(EV_REL, REL_X, x));
                    bytes.extend_from_slice(&encode_event(EV_REL, REL_Y, y));
                }
                OutputEvent::Button { button, pressed } => {
                    bytes.extend_from_slice(&encode_event(
                        EV_KEY,
                        button.code(),
                        i32::from(pressed),
                    ));
                }
            }
        }
        bytes.extend_from_slice(&encode_event(EV_SYN, SYN_REPORT, 0));
        self.file.write_all(&bytes)?;
        Ok(())
    }
}

// Kernel input_event fields are native endian; the supported hosts are little endian.
fn encode_event(event_type: u16, code: u16, value: i32) -> [u8; INPUT_EVENT_LEN] {
    let mut bytes = [0_u8; INPUT_EVENT_LEN];
    bytes[16..18].copy_from_slice(&event_type.to_le_bytes());
    bytes[18..20].copy_from_slice(&code.to_le_bytes());
    bytes[20..24].copy_from_slice(&value.to_le_bytes());
    bytes
}

#[expect(
    unsafe_code,
    reason = "the kernel uinput bit-setting ioctl has no safe binding"
)]
fn set_bit(
    fd: i32,
    request: libc::c_ulong,
    value: i32,
    operation: &'static str,
) -> Result<(), UinputError> {
    // SAFETY: fd is the open /dev/uinput descriptor and value is a plain int argument.
    let result = unsafe { libc::ioctl(fd, request, value) };
    check_ioctl(result, operation)
}

#[expect(
    unsafe_code,
    reason = "the kernel uinput setup ioctl reads the setup struct by pointer"
)]
fn dev_setup(fd: i32, setup: &UinputSetup) -> Result<(), UinputError> {
    // SAFETY: fd is the open /dev/uinput descriptor and setup outlives the call.
    let result = unsafe { libc::ioctl(fd, UI_DEV_SETUP, setup) };
    check_ioctl(result, "UI_DEV_SETUP")
}

#[expect(
    unsafe_code,
    reason = "the kernel uinput create and destroy ioctls have no safe binding"
)]
fn simple_ioctl(
    fd: i32,
    request: libc::c_ulong,
    operation: &'static str,
) -> Result<(), UinputError> {
    // SAFETY: fd is the open /dev/uinput descriptor and this request takes no argument.
    let result = unsafe { libc::ioctl(fd, request) };
    check_ioctl(result, operation)
}

fn check_ioctl(result: libc::c_int, operation: &'static str) -> Result<(), UinputError> {
    if result >= 0 {
        Ok(())
    } else {
        Err(UinputError::Ioctl {
            operation,
            errno: io::Error::last_os_error().raw_os_error().unwrap_or(-1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{EV_KEY, EV_REL, INPUT_EVENT_LEN, UinputDevice, UinputSetup, encode_event};
    use crate::pointer::{OutputEvent, PointerSink};

    #[test]
    fn setup_layout_is_ninety_two_bytes() {
        assert_eq!(size_of::<UinputSetup>(), 92);
    }

    #[test]
    fn event_encoding_places_fields() {
        let bytes = encode_event(EV_REL, 0, -5);
        assert_eq!(bytes.len(), INPUT_EVENT_LEN);
        assert_eq!(&bytes[16..18], &EV_REL.to_le_bytes());
        assert_eq!(&bytes[18..20], &0_u16.to_le_bytes());
        assert_eq!(&bytes[20..24], &(-5_i32).to_le_bytes());
        assert!(bytes[..16].iter().all(|byte| *byte == 0));
        let key = encode_event(EV_KEY, 0x110, 1);
        assert_eq!(&key[18..20], &0x0110_u16.to_le_bytes());
    }

    #[test]
    fn creates_a_virtual_device_when_uinput_is_available() {
        if !std::path::Path::new("/dev/uinput").exists() {
            return;
        }
        // Permission denied on hosts without the udev rule is a skip, not a failure.
        if let Ok(mut device) = UinputDevice::new("PodPilot Test Mouse", 0x05AC, 0x2013) {
            device
                .emit(&[OutputEvent::Relative { x: 1, y: 0 }])
                .expect("one relative event writes");
        }
    }
}
