//! Validation and persistence for the hostile `NAAC1` file seam.

use super::Macro;
use crate::types::{MacroActionKind, MacroStep, MouseButton, Point};
use std::{fs, io, path::Path, time::Duration};

pub(super) const MAGIC: &[u8; 5] = b"NAAC1";
pub(super) const VERSION: u8 = 1;

/// `MAGIC` + version + repeat flag + step count.
pub(super) const HEADER_LEN: usize = 11;
/// Delay (`u64`) + action tag + button + 8-byte payload.
pub(super) const STEP_LEN: usize = 18;
/// Upper bound on steps in one macro. Bounds both the file size a load will accept and the
/// allocation a declared count can request.
pub(super) const MAX_STEPS: usize = 100_000;

// Action tags, as written to disk. These are a format contract: never renumber them.
const TAG_CLICK: u8 = 0;
const TAG_DOWN: u8 = 1;
const TAG_UP: u8 = 2;
const TAG_MOVE: u8 = 3;
const TAG_KEY: u8 = 4;
const TAG_KEY_DOWN: u8 = 5;
const TAG_KEY_UP: u8 = 6;

/// Failure returned by `NAAC1` validation or filesystem persistence.
#[derive(Debug)]
pub enum MacroError {
    /// The file was readable but its contents are not a valid macro.
    Invalid(&'static str),
    /// Filesystem read, write, flush, rename, or cleanup failure.
    Io(io::Error),
}

impl std::fmt::Display for MacroError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(reason) => write!(f, "invalid macro file: {reason}"),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for MacroError {}

/// Encodes one step's 10-byte action field: tag, button, and an 8-byte payload.
fn encode_action(action: &MacroActionKind) -> [u8; 10] {
    let mut field = [0u8; 10];
    match action {
        MacroActionKind::Click(button) => {
            field[0] = TAG_CLICK;
            field[1] = button.code();
        }
        MacroActionKind::Down(button) => {
            field[0] = TAG_DOWN;
            field[1] = button.code();
        }
        MacroActionKind::Up(button) => {
            field[0] = TAG_UP;
            field[1] = button.code();
        }
        MacroActionKind::MoveTo(point) => {
            field[0] = TAG_MOVE;
            field[2..6].copy_from_slice(&point.x.to_le_bytes());
            field[6..10].copy_from_slice(&point.y.to_le_bytes());
        }
        MacroActionKind::KeyPress(key) => {
            field[0] = TAG_KEY;
            field[2..4].copy_from_slice(&key.to_le_bytes());
        }
        MacroActionKind::KeyDown(key) => {
            field[0] = TAG_KEY_DOWN;
            field[2..4].copy_from_slice(&key.to_le_bytes());
        }
        MacroActionKind::KeyUp(key) => {
            field[0] = TAG_KEY_UP;
            field[2..4].copy_from_slice(&key.to_le_bytes());
        }
    }
    field
}

/// Decodes one step's action field, rejecting unknown tags and out-of-range button codes.
///
/// The key-code fields are deliberately *not* range-checked against the 0-255 span real VK
/// codes occupy: the on-disk field is `u16` for header-format headroom (see `encode_action`),
/// and `round_trips_every_action_kind` pins `u16::MAX` as a value this
/// format must carry losslessly. `engine.rs`'s `held_keys` table indexes by the *low byte* of
/// the code, so a value above `0xFF` reaching it aliases onto whatever key already occupies
/// that low byte instead of being rejected — a real gap, but one in the engine's held-state
/// tracking, not in this format's decode step; fixing it here would silently start rejecting
/// values this format's own round-trip contract requires it to accept.
fn decode_action(raw: &[u8]) -> Result<MacroActionKind, MacroError> {
    let button = || {
        MouseButton::from_code(raw[9])
            .ok_or(MacroError::Invalid("contains an unrecognized mouse button"))
    };
    let key = |raw: &[u8]| u16::from_le_bytes(raw[10..12].try_into().expect("fixed-width slice"));
    match raw[8] {
        TAG_CLICK => Ok(MacroActionKind::Click(button()?)),
        TAG_DOWN => Ok(MacroActionKind::Down(button()?)),
        TAG_UP => Ok(MacroActionKind::Up(button()?)),
        TAG_MOVE => Ok(MacroActionKind::MoveTo(Point {
            x: i32::from_le_bytes(raw[10..14].try_into().expect("fixed-width slice")),
            y: i32::from_le_bytes(raw[14..18].try_into().expect("fixed-width slice")),
        })),
        TAG_KEY => Ok(MacroActionKind::KeyPress(key(raw))),
        TAG_KEY_DOWN => Ok(MacroActionKind::KeyDown(key(raw))),
        TAG_KEY_UP => Ok(MacroActionKind::KeyUp(key(raw))),
        _ => Err(MacroError::Invalid(
            "contains an unrecognized action type (or was saved by a newer version)",
        )),
    }
}

/// Writes `macro_` to `path`. The step cap is enforced before any bytes are produced, so a
/// rejected macro never leaves a partial file behind.
pub fn save_macro(path: &Path, macro_: &Macro) -> Result<(), MacroError> {
    if macro_.steps.len() > MAX_STEPS {
        return Err(MacroError::Invalid(
            "has more steps than this app allows to save",
        ));
    }

    let mut bytes = Vec::with_capacity(HEADER_LEN + macro_.steps.len() * STEP_LEN);
    bytes.extend_from_slice(MAGIC);
    bytes.push(VERSION);
    bytes.push(u8::from(macro_.repeat));
    bytes.extend_from_slice(&(macro_.steps.len() as u32).to_le_bytes());

    for step in &macro_.steps {
        // Saturate rather than wrap: a delay beyond u64 microseconds (~584,000 years) is not
        // a real schedule, and wrapping it would turn a huge pause into an instant click.
        let delay_us = step.delay.as_micros().min(u64::MAX as u128) as u64;
        bytes.extend_from_slice(&delay_us.to_le_bytes());
        bytes.extend_from_slice(&encode_action(&step.action));
    }

    fs::write(path, bytes).map_err(MacroError::Io)
}

/// Reads and validates a macro file.
///
/// Validation order matters: the declared step count is range-checked *before* it is used to
/// size anything, so a corrupt four-byte length field cannot request a multi-gigabyte
/// allocation. The body length must then match the declared count exactly — a file that is
/// short, long, or ragged is rejected rather than partially executed.
///
/// Each rejection branch carries its own reason rather than one catch-all "bad header" or
/// "truncated" message: a version mismatch (a real file from a different app version), a bad
/// signature (not a macro file at all), and a truncated header (a file cut short by e.g. a
/// power loss) are different situations and a non-technical user's next step differs for each.
pub fn load_macro(path: &Path) -> Result<Macro, MacroError> {
    let bytes = fs::read(path).map_err(MacroError::Io)?;

    if bytes.len() < HEADER_LEN {
        return Err(MacroError::Invalid(
            "too short to be a macro file (truncated)",
        ));
    }
    if &bytes[..MAGIC.len()] != MAGIC {
        return Err(MacroError::Invalid("not a recognized macro file"));
    }
    if bytes[5] != VERSION {
        return Err(MacroError::Invalid(
            "saved by an incompatible version of this app",
        ));
    }

    let repeat = bytes[6] != 0;
    let count = u32::from_le_bytes(bytes[7..11].try_into().expect("fixed-width slice")) as usize;
    if count > MAX_STEPS {
        return Err(MacroError::Invalid(
            "declares more steps than this app allows (corrupted or hand-edited)",
        ));
    }
    if bytes.len() != HEADER_LEN + count * STEP_LEN {
        return Err(MacroError::Invalid(
            "file size does not match its declared step count (truncated or corrupted)",
        ));
    }

    let mut steps = Vec::with_capacity(count);
    for raw in bytes[HEADER_LEN..].chunks_exact(STEP_LEN) {
        let delay = Duration::from_micros(u64::from_le_bytes(
            raw[..8].try_into().expect("fixed-width slice"),
        ));
        steps.push(MacroStep {
            delay,
            action: decode_action(raw)?,
        });
    }

    Ok(Macro { steps, repeat })
}
