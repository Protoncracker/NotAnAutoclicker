//! Authored macros: the in-memory model, the playback cursor, and the `NAAC1` file format.
//!
//! The on-disk format is a versioned little-endian binary layout — a fixed header followed by
//! a flat array of fixed-width step records — so loading is one read into a pre-sized buffer
//! with no parsing overhead.
//!
//! Everything `load_macro` reads is untrusted: the file may have been truncated by a power
//! loss, corrupted, hand-edited, or written by a different version. Every field is validated
//! before it can influence what gets injected into the user's desktop.

use crate::{
    replay::Recording,
    types::{InputEvent, MacroActionKind, MacroStep},
};
use std::time::Duration;

mod persistence;
mod playback;

pub use persistence::{load_macro, save_macro, MacroError};
pub use playback::{Macro, MacroPlayer};

/// Converts a captured `Recording` into an authored `Macro`, so a recording can be saved,
/// looped, and replayed through the same `run_macro` path as a hand-written one.
///
/// Every captured event type translates 1:1 into a step — mouse down/up/move and, now that the
/// recorder captures `WH_KEYBOARD_LL` too, key down/up. Nothing is silently dropped.
pub fn from_recording(recording: &Recording) -> Macro {
    let mut steps = Vec::with_capacity(recording.events.len());
    let mut previous = Duration::ZERO;

    for recorded in &recording.events {
        let action = match recorded.event {
            InputEvent::MouseDown(button) => MacroActionKind::Down(button),
            InputEvent::MouseUp(button) => MacroActionKind::Up(button),
            InputEvent::MouseMove(point) => MacroActionKind::MoveTo(point),
            InputEvent::KeyDown(vk) => MacroActionKind::KeyDown(vk),
            InputEvent::KeyUp(vk) => MacroActionKind::KeyUp(vk),
        };
        steps.push(MacroStep {
            delay: recorded.after.saturating_sub(previous),
            action,
        });
        previous = recorded.after;
    }

    Macro {
        steps,
        repeat: false,
    }
}

#[cfg(test)]
mod tests {
    use super::persistence::{HEADER_LEN, MAGIC, MAX_STEPS, STEP_LEN, VERSION};
    use super::*;
    use crate::{replay::RecordedEvent, types::MouseButton};
    use std::fs;

    #[test]
    fn from_recording_diffs_delays_and_keeps_keys() {
        let recording = Recording {
            events: vec![
                RecordedEvent {
                    after: Duration::from_millis(10),
                    event: InputEvent::MouseDown(MouseButton::Left),
                },
                RecordedEvent {
                    after: Duration::from_millis(15),
                    event: InputEvent::MouseUp(MouseButton::Left),
                },
                RecordedEvent {
                    after: Duration::from_millis(20),
                    event: InputEvent::KeyDown(0x41),
                },
                RecordedEvent {
                    after: Duration::from_millis(22),
                    event: InputEvent::KeyUp(0x41),
                },
            ],
        };
        let macro_ = from_recording(&recording);
        assert_eq!(macro_.steps.len(), 4);
        assert_eq!(macro_.steps[0].delay, Duration::from_millis(10));
        assert_eq!(macro_.steps[1].delay, Duration::from_millis(5));
        assert_eq!(macro_.steps[2].action, MacroActionKind::KeyDown(0x41));
        assert_eq!(macro_.steps[2].delay, Duration::from_millis(5));
        assert_eq!(macro_.steps[3].action, MacroActionKind::KeyUp(0x41));
        assert_eq!(macro_.steps[3].delay, Duration::from_millis(2));
        assert!(!macro_.repeat);
    }

    #[test]
    fn player_accumulates_across_repeats() {
        let macro_ = Macro {
            repeat: true,
            steps: vec![MacroStep {
                delay: Duration::from_micros(1),
                action: MacroActionKind::Click(MouseButton::Left),
            }],
        };
        let mut player = MacroPlayer::new(macro_);
        assert_eq!(player.step().unwrap().0, Duration::from_micros(1));
        assert_eq!(player.step().unwrap().0, Duration::from_micros(2));
    }

    #[test]
    fn player_reset_rewinds_the_clock() {
        let macro_ = Macro {
            repeat: false,
            steps: vec![MacroStep {
                delay: Duration::from_micros(5),
                action: MacroActionKind::Click(MouseButton::Left),
            }],
        };
        let mut player = MacroPlayer::new(macro_);
        assert_eq!(player.step().unwrap().0, Duration::from_micros(5));
        player.reset();
        assert_eq!(player.step().unwrap().0, Duration::from_micros(5));
    }

    /// Writes `bytes` to a scratch file unique to this test run, so parallel `cargo test`
    /// threads never collide on the same path.
    fn stage(tag: &str, bytes: &[u8]) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("naac-unit-{}-{tag}-{n}.bin", std::process::id()));
        fs::write(&path, bytes).expect("failed to stage test file");
        path
    }

    /// The reason string reaching the user must actually distinguish these three header
    /// defects rather than collapsing them into one "bad header" message — a truncated file, a
    /// non-macro file, and a version mismatch call for different next steps from the user.
    #[test]
    fn header_defects_report_distinct_reasons() {
        let good = header_bytes(0, false);

        let path = stage("short", &good[..HEADER_LEN - 1]);
        let err = load_macro(&path).unwrap_err().to_string();
        let _ = fs::remove_file(&path);
        assert!(err.contains("too short"), "got: {err}");

        let mut bad_magic = good.clone();
        bad_magic[0] = b'X';
        let path = stage("magic", &bad_magic);
        let err = load_macro(&path).unwrap_err().to_string();
        let _ = fs::remove_file(&path);
        assert!(err.contains("not a recognized macro file"), "got: {err}");

        let mut bad_version = good.clone();
        bad_version[5] = VERSION + 1;
        let path = stage("version", &bad_version);
        let err = load_macro(&path).unwrap_err().to_string();
        let _ = fs::remove_file(&path);
        assert!(err.contains("incompatible version"), "got: {err}");
    }

    /// A declared count over the cap and a body whose length doesn't match its (in-range)
    /// declared count are different failures — one says the file lied about how big it is
    /// allowed to be, the other says its bytes don't add up — and must not share one message.
    #[test]
    fn body_length_defects_report_distinct_reasons() {
        let mut over_cap = header_bytes(MAX_STEPS as u32 + 1, false);
        over_cap.resize(HEADER_LEN, 0); // no body needed: the count itself is already rejected
        let path = stage("over-cap", &over_cap);
        let err = load_macro(&path).unwrap_err().to_string();
        let _ = fs::remove_file(&path);
        assert!(
            err.contains("more steps than this app allows"),
            "got: {err}"
        );

        let mut short_body = header_bytes(1, false);
        short_body.extend_from_slice(&[0u8; STEP_LEN - 1]); // one byte short of the one declared step
        let path = stage("short-body", &short_body);
        let err = load_macro(&path).unwrap_err().to_string();
        let _ = fs::remove_file(&path);
        assert!(
            err.contains("does not match its declared step count"),
            "got: {err}"
        );
    }

    /// Builds a valid header for `count` declared steps, mirroring the on-disk layout documented
    /// at the top of this file.
    fn header_bytes(count: u32, repeat: bool) -> Vec<u8> {
        let mut bytes = Vec::from(*MAGIC);
        bytes.push(VERSION);
        bytes.push(u8::from(repeat));
        bytes.extend_from_slice(&count.to_le_bytes());
        bytes
    }
}
