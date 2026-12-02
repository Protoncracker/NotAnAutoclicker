use super::*;

#[repr(C)]
#[derive(Clone, Copy)]
struct MouseInput {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeybdInput {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}

/// Mirrors the C union inside `INPUT` (`mi`/`ki`/`hi`). Rust has no notion of a tagged
/// union that infers its active member from `kind`, so this is a real `union`: exactly one
/// field is meaningful at a time, selected by `Input::kind`. Both members are `Copy` and
/// share the same leading layout convention as their C counterparts, so writing one and
/// reading `Input` as a whole is what `SendInput` expects.
#[repr(C)]
#[derive(Clone, Copy)]
union InputData {
    mouse: MouseInput,
    keyboard: KeybdInput,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    kind: u32,
    data: InputData,
}

#[link(name = "user32")]
extern "system" {
    fn SendInput(count: u32, inputs: *const Input, size: i32) -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
}

const INPUT_MOUSE: u32 = 0;
const INPUT_KEYBOARD: u32 = 1;
const LD: u32 = 0x0002;
const LU: u32 = 0x0004;
const RD: u32 = 0x0008;
const RU: u32 = 0x0010;
const MD: u32 = 0x0020;
const MU: u32 = 0x0040;
const MOVE: u32 = 0x0001;
/// `MOUSEEVENTF_ABSOLUTE`. Without this flag, `SendInput` reads `MouseInput::dx/dy` as a
/// *relative* pixel delta from the cursor's current position, not the absolute coordinate
/// `InputEvent::MouseMove(Point)` carries. `dx`/`dy` under this flag must additionally be
/// normalized to `0..=65535` (see `normalize_absolute_point`) — they stop meaning pixels.
const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;
/// `MOUSEEVENTF_VIRTUALDESK`: maps the normalized coordinate across the whole virtual
/// desktop (every monitor) instead of just the primary screen, so a `Point` on a secondary
/// monitor lands where it was authored on a multi-monitor system.
const MOUSEEVENTF_VIRTUALDESK: u32 = 0x4000;
/// `KEYEVENTF_KEYUP`. Absent means key-down; present means key-up. Virtual-key codes are
/// sent directly (no `KEYEVENTF_SCANCODE`), matching the `u16` VK codes already carried by
/// `InputEvent::KeyDown`/`KeyUp` and the `NAAC1` format.
const KEYEVENTF_KEYUP: u32 = 0x0002;

// `GetSystemMetrics` indices for the virtual desktop's origin and extent (spans every
// monitor, and can have a negative origin when a monitor sits above/left of the primary).
const SM_XVIRTUALSCREEN: i32 = 76;
const SM_YVIRTUALSCREEN: i32 = 77;
const SM_CXVIRTUALSCREEN: i32 = 78;
const SM_CYVIRTUALSCREEN: i32 = 79;

use crate::synthetic_pointer::windows::SyntheticPenDevice;
use std::sync::OnceLock;

/// Foreground-desktop mouse and keyboard input through the documented `SendInput` API.
pub struct SendInputBackend;

static SYNTHETIC_PEN: OnceLock<
    Result<SyntheticPenDevice, crate::synthetic_pointer::TargetedPointerError>,
> = OnceLock::new();

impl SendInputBackend {
    fn mouse_record(flags: u32, dx: i32, dy: i32) -> Input {
        Input {
            kind: INPUT_MOUSE,
            data: InputData {
                mouse: MouseInput {
                    dx,
                    dy,
                    data: 0,
                    flags,
                    time: 0,
                    extra: 0,
                },
            },
        }
    }

    fn key_record(vk: u16, key_up: bool) -> Input {
        let flags = if key_up { KEYEVENTF_KEYUP } else { 0 };
        Input {
            kind: INPUT_KEYBOARD,
            data: InputData {
                keyboard: KeybdInput {
                    vk,
                    scan: 0,
                    flags,
                    time: 0,
                    extra: 0,
                },
            },
        }
    }

    /// Maps an absolute screen-pixel `(x, y)` — what every `MoveTo(Point)` caller (Sliding
    /// Click, Multipoint, Replay) carries — onto the normalized `0..=65535` coordinate pair
    /// `MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK` requires. Queries the virtual
    /// desktop's current origin and extent on every call rather than caching them, since a
    /// monitor can be attached, detached, or rearranged while the app is running.
    fn normalize_to_virtual_desktop(x: i32, y: i32) -> (i32, i32) {
        // SAFETY: GetSystemMetrics has no pointer arguments or caller-owned lifetime; each
        // requested index is a documented virtual-desktop metric.
        let (origin_x, origin_y, extent_w, extent_h) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        normalize_absolute_point(x, y, origin_x, origin_y, extent_w, extent_h)
    }

    /// Submits `records` in a single `SendInput` call and requires every one to be
    /// accepted. Windows returns the number of records actually inserted; anything short
    /// means a lower-level hook or UIPI blocked the batch, which is a hard failure.
    fn submit(records: &[Input]) -> Result<(), String> {
        // SAFETY: records.as_ptr() remains valid for records.len() contiguous Input values for
        // the duration of the synchronous call, and cbSize exactly matches Input's ABI layout.
        let inserted = unsafe {
            SendInput(
                records.len() as u32,
                records.as_ptr(),
                std::mem::size_of::<Input>() as i32,
            )
        };
        if inserted as usize == records.len() {
            Ok(())
        } else {
            Err(format!(
                "SendInput accepted {inserted} of {} input records",
                records.len()
            ))
        }
    }
}

/// `(down_flag, up_flag)` for a button.
fn button_flags(button: MouseButton) -> (u32, u32) {
    match button {
        MouseButton::Left => (LD, LU),
        MouseButton::Right => (RD, RU),
        MouseButton::Middle => (MD, MU),
    }
}

impl InputBackend for SendInputBackend {
    fn send(&self, event: InputEvent) -> Result<(), String> {
        let record = match event {
            InputEvent::MouseDown(button) => Self::mouse_record(button_flags(button).0, 0, 0),
            InputEvent::MouseUp(button) => Self::mouse_record(button_flags(button).1, 0, 0),
            InputEvent::MouseMove(Point { x, y }) => {
                let (nx, ny) = Self::normalize_to_virtual_desktop(x, y);
                Self::mouse_record(
                    MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    nx,
                    ny,
                )
            }
            InputEvent::KeyDown(vk) => Self::key_record(vk, false),
            InputEvent::KeyUp(vk) => Self::key_record(vk, true),
        };
        Self::submit(&[record])
    }

    /// One `SendInput` call carrying both the press and the release. This halves the
    /// syscall count on the hot path and makes the pair atomic from the OS's point of
    /// view — no other injected input can interleave between the down and the up.
    fn click(&self, button: MouseButton) -> Result<(), String> {
        let (down, up) = button_flags(button);
        Self::submit(&[Self::mouse_record(down, 0, 0), Self::mouse_record(up, 0, 0)])
    }

    fn targeted_pointer_capability(&self) -> IndependentPointerCapability {
        match SYNTHETIC_PEN.get_or_init(SyntheticPenDevice::create) {
            Ok(device) => device.capability(),
            Err(crate::synthetic_pointer::TargetedPointerError::Unsupported) => {
                IndependentPointerCapability::UnsupportedOs
            }
            Err(crate::synthetic_pointer::TargetedPointerError::DeviceUnavailable(os_code)) => {
                IndependentPointerCapability::DeviceCreationFailed { os_code: *os_code }
            }
            Err(_) => IndependentPointerCapability::DeviceCreationFailed { os_code: 0 },
        }
    }

    fn send_targeted_pointer(&self, event: TargetedPointerEvent) -> Result<(), String> {
        match SYNTHETIC_PEN.get_or_init(SyntheticPenDevice::create) {
            Ok(device) => device.send(event).map_err(|e| e.to_string()),
            Err(error) => Err(error.to_string()),
        }
    }
}
