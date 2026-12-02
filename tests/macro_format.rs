//! The `NAAC1` macro file format is a trust boundary: the bytes come off disk and may have
//! been truncated by a power loss, corrupted, hand-edited, or written by a different version.
//! Every rejection branch in `load_macro` gets a test here, because the failure mode of a
//! missed one is executing attacker- or garbage-controlled input against the user's desktop.

mod common;

use common::temp_path;
use notanautoclicker::macro_engine::{load_macro, save_macro, Macro, MacroError};
use notanautoclicker::types::{MacroActionKind, MacroStep, MouseButton, Point};
use std::time::Duration;

const MAGIC: &[u8; 5] = b"NAAC1";
const VERSION: u8 = 1;
const HEADER: usize = 11;
const STEP: usize = 18;
const MAX_STEPS: usize = 100_000;

/// Builds a header for `count` declared steps.
fn header(count: u32, repeat: bool) -> Vec<u8> {
    let mut bytes = Vec::from(*MAGIC);
    bytes.push(VERSION);
    bytes.push(u8::from(repeat));
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes
}

/// One raw 18-byte step record.
fn step(delay_us: u64, tag: u8, button: u8, payload: [u8; 8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(STEP);
    bytes.extend_from_slice(&delay_us.to_le_bytes());
    bytes.push(tag);
    bytes.push(button);
    bytes.extend_from_slice(&payload);
    bytes
}

/// Writes `bytes` to a scratch file, loads it, and cleans up.
fn load_bytes(tag: &str, bytes: &[u8]) -> Result<Macro, MacroError> {
    let path = temp_path(tag);
    std::fs::write(&path, bytes).expect("failed to stage test file");
    let result = load_macro(&path);
    let _ = std::fs::remove_file(&path);
    result
}

fn assert_invalid(tag: &str, bytes: &[u8]) {
    match load_bytes(tag, bytes) {
        Err(MacroError::Invalid(_)) => {}
        Err(MacroError::Io(e)) => panic!("{tag}: expected a validation error, got I/O error {e}"),
        Ok(m) => panic!(
            "{tag}: accepted {} bytes of malformed input as {} steps",
            bytes.len(),
            m.steps.len()
        ),
    }
}

// ---------- header rejection ----------

#[test]
fn rejects_an_empty_file() {
    assert_invalid("empty", &[]);
}

#[test]
fn rejects_a_truncated_header() {
    for length in 0..HEADER {
        let full = header(0, false);
        assert_invalid("short-header", &full[..length.min(full.len())]);
    }
}

#[test]
fn rejects_a_bad_magic() {
    let mut bytes = header(0, false);
    bytes[0] = b'X';
    assert_invalid("bad-magic", &bytes);
}

#[test]
fn rejects_a_future_version() {
    let mut bytes = header(0, false);
    bytes[5] = VERSION + 1;
    assert_invalid("future-version", &bytes);
}

#[test]
fn rejects_a_zero_version() {
    let mut bytes = header(0, false);
    bytes[5] = 0;
    assert_invalid("zero-version", &bytes);
}

// ---------- body rejection ----------

#[test]
fn rejects_a_declared_count_larger_than_the_body() {
    let mut bytes = header(2, false);
    bytes.extend(step(1, 0, 0, [0; 8])); // only one step actually present
    assert_invalid("count-overruns-body", &bytes);
}

#[test]
fn rejects_a_body_larger_than_the_declared_count() {
    let mut bytes = header(1, false);
    bytes.extend(step(1, 0, 0, [0; 8]));
    bytes.extend(step(1, 0, 0, [0; 8])); // trailing extra step
    assert_invalid("body-overruns-count", &bytes);
}

#[test]
fn rejects_trailing_garbage_that_is_not_a_whole_step() {
    let mut bytes = header(1, false);
    bytes.extend(step(1, 0, 0, [0; 8]));
    bytes.extend_from_slice(&[0xff, 0xff, 0xff]);
    assert_invalid("ragged-tail", &bytes);
}

#[test]
fn rejects_an_absurd_declared_count_without_allocating_it() {
    // A 4-byte length field can claim four billion steps. The guard must reject on the count
    // itself, before anything sizes a buffer from it.
    let bytes = header(u32::MAX, false);
    assert_invalid("absurd-count", &bytes);
}

#[test]
fn rejects_a_count_just_over_the_cap() {
    let bytes = header(MAX_STEPS as u32 + 1, false);
    assert_invalid("over-cap", &bytes);
}

#[test]
fn rejects_an_unknown_action_tag() {
    // 0-6 are assigned (Click/Down/Up/Move/KeyPress/KeyDown/KeyUp); anything past that is unknown.
    for tag in [7u8, 8, 100, 255] {
        let mut bytes = header(1, false);
        bytes.extend(step(1, tag, 0, [0; 8]));
        assert_invalid("unknown-action", &bytes);
    }
}

#[test]
fn rejects_an_invalid_button_code() {
    // Tags 0/1/2 all carry a button; every one must validate it.
    for tag in [0u8, 1, 2] {
        for button in [3u8, 4, 255] {
            let mut bytes = header(1, false);
            bytes.extend(step(1, tag, button, [0; 8]));
            assert_invalid("bad-button", &bytes);
        }
    }
}

#[test]
fn reports_a_missing_file_as_io_not_corruption() {
    let path = temp_path("absent");
    match load_macro(&path) {
        Err(MacroError::Io(_)) => {}
        other => panic!("expected an I/O error for a missing file, got {other:?}"),
    }
}

// ---------- acceptance and round-tripping ----------

#[test]
fn accepts_a_zero_step_macro() {
    let macro_ = load_bytes("empty-macro", &header(0, true)).expect("an empty macro is valid");
    assert!(macro_.steps.is_empty());
    assert!(macro_.repeat);
}

#[test]
fn round_trips_every_action_kind() {
    let original = Macro {
        repeat: true,
        steps: vec![
            MacroStep {
                delay: Duration::from_micros(0),
                action: MacroActionKind::Click(MouseButton::Left),
            },
            MacroStep {
                delay: Duration::from_micros(1),
                action: MacroActionKind::Down(MouseButton::Right),
            },
            MacroStep {
                delay: Duration::from_micros(2),
                action: MacroActionKind::Up(MouseButton::Middle),
            },
            MacroStep {
                delay: Duration::from_micros(3),
                action: MacroActionKind::MoveTo(Point {
                    x: i32::MIN,
                    y: i32::MAX,
                }),
            },
            MacroStep {
                delay: Duration::from_micros(4),
                action: MacroActionKind::KeyPress(u16::MAX),
            },
            MacroStep {
                delay: Duration::from_micros(5),
                action: MacroActionKind::KeyDown(0x41),
            },
            MacroStep {
                delay: Duration::from_micros(6),
                action: MacroActionKind::KeyUp(0x41),
            },
        ],
    };
    let path = temp_path("round-trip");
    save_macro(&path, &original).expect("save should succeed");
    let loaded = load_macro(&path).expect("load should succeed");
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded, original);
}

#[test]
fn round_trips_extreme_delays() {
    let original = Macro {
        repeat: false,
        steps: vec![
            MacroStep {
                delay: Duration::ZERO,
                action: MacroActionKind::Click(MouseButton::Left),
            },
            MacroStep {
                delay: Duration::from_micros(u64::MAX),
                action: MacroActionKind::Click(MouseButton::Left),
            },
        ],
    };
    let path = temp_path("extreme-delay");
    save_macro(&path, &original).expect("save should succeed");
    let loaded = load_macro(&path).expect("load should succeed");
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded, original);
}

#[test]
fn save_refuses_to_write_more_than_the_cap() {
    let macro_ = Macro {
        repeat: false,
        steps: vec![
            MacroStep {
                delay: Duration::ZERO,
                action: MacroActionKind::Click(MouseButton::Left)
            };
            MAX_STEPS + 1
        ],
    };
    let path = temp_path("over-cap-save");
    assert!(matches!(
        save_macro(&path, &macro_),
        Err(MacroError::Invalid(_))
    ));
    assert!(
        !path.exists(),
        "a rejected save must not leave a partial file behind"
    );
}

#[test]
fn save_accepts_exactly_the_cap() {
    let macro_ = Macro {
        repeat: false,
        steps: vec![
            MacroStep {
                delay: Duration::ZERO,
                action: MacroActionKind::Click(MouseButton::Left)
            };
            MAX_STEPS
        ],
    };
    let path = temp_path("at-cap-save");
    save_macro(&path, &macro_).expect("the cap itself must be allowed");
    let loaded = load_macro(&path).expect("a file at the cap must load back");
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded.steps.len(), MAX_STEPS);
}

#[test]
fn a_saved_file_has_exactly_the_expected_size() {
    let macro_ = Macro {
        repeat: false,
        steps: vec![
            MacroStep {
                delay: Duration::from_micros(7),
                action: MacroActionKind::Click(MouseButton::Left)
            };
            3
        ],
    };
    let path = temp_path("size");
    save_macro(&path, &macro_).expect("save should succeed");
    let size = std::fs::metadata(&path).expect("file should exist").len() as usize;
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        size,
        HEADER + 3 * STEP,
        "the on-disk layout is a documented contract"
    );
}

#[test]
fn every_single_byte_corruption_is_either_rejected_or_loads_as_valid_data() {
    // Flipping any one byte must never produce a panic, a hang, or an out-of-bounds read.
    // It is allowed to still parse (a delay byte, for instance, is free-form) — what it must
    // not do is crash.
    let macro_ = Macro {
        repeat: false,
        steps: vec![
            MacroStep {
                delay: Duration::from_micros(9),
                action: MacroActionKind::MoveTo(Point { x: 3, y: 4 }),
            },
            MacroStep {
                delay: Duration::from_micros(9),
                action: MacroActionKind::Click(MouseButton::Middle),
            },
        ],
    };
    let path = temp_path("fuzz-source");
    save_macro(&path, &macro_).expect("save should succeed");
    let clean = std::fs::read(&path).expect("read back");
    let _ = std::fs::remove_file(&path);

    for index in 0..clean.len() {
        for mutation in [0x00u8, 0xff, 0x7f] {
            let mut corrupted = clean.clone();
            corrupted[index] = mutation;
            // Either outcome is fine; the point is that neither panics.
            let _ = load_bytes("fuzz", &corrupted);
        }
    }
}
