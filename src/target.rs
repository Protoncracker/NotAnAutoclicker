//! Foreground-window targeting: an optional rule limiting dispatch to
//! only fire while a named process or window title owns the foreground — the same thing a
//! physical mouse is implicitly subject to (you can only click what's in front of you), made
//! explicit and automatic.
//!
//! This is the supported half of "app-specific targeting". Posting input directly to an
//! unfocused window (background messaging) is a permanent non-goal and is not implemented
//! here or anywhere else in this project — see the IntentBlueprint.

use crate::types::{Point, Size, TargetBinding, TargetPauseReason, TargetSpec};

/// Host-testable snapshot of the mutable window facts checked immediately before a targeted
/// click. The Windows adapter gathers the same facts through Win32 calls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RuntimeWindowSnapshot {
    /// Opaque root-window identifier observed at dispatch time.
    pub root_id: u64,
    /// Current owner process used to detect a recycled root identifier.
    pub process_id: u32,
    /// Whether the selected root still denotes a live window.
    pub exists: bool,
    /// Whether the selected window is currently minimized.
    pub minimized: bool,
    /// Opaque root identifier that currently owns the foreground.
    pub foreground_root: u64,
    /// Opaque root identifier covering the resolved target point.
    pub covering_root: u64,
    /// Current client-area extent.
    pub client_size: Size,
    /// Current client origin in screen coordinates.
    pub client_origin_screen: Point,
}

/// Validates a fresh runtime snapshot and resolves a binding to a screen point.
///
/// Validation fails closed with the first applicable [`TargetPauseReason`]. The function is
/// pure, does not mutate `binding`, and uses saturating addition for hostile coordinate values.
pub fn resolve_snapshot(
    binding: &TargetBinding,
    snapshot: RuntimeWindowSnapshot,
) -> Result<Point, TargetPauseReason> {
    if !snapshot.exists {
        return Err(TargetPauseReason::Closed);
    }
    if snapshot.root_id != binding.identity.root_id
        || snapshot.process_id != binding.identity.process_id
    {
        return Err(TargetPauseReason::RecycledWindow);
    }
    if snapshot.minimized {
        return Err(TargetPauseReason::Minimized);
    }
    if snapshot.foreground_root != snapshot.root_id {
        return Err(TargetPauseReason::NotForeground);
    }
    let point = binding.anchor.client_point;
    if point.x < 0
        || point.y < 0
        || point.x >= snapshot.client_size.width
        || point.y >= snapshot.client_size.height
    {
        return Err(TargetPauseReason::PointOutsideClient);
    }
    if snapshot.covering_root != snapshot.root_id {
        return Err(TargetPauseReason::PointCovered);
    }
    Ok(Point {
        x: snapshot.client_origin_screen.x.saturating_add(point.x),
        y: snapshot.client_origin_screen.y.saturating_add(point.y),
    })
}

/// Parses the settings-file form: `process:notepad.exe`, `title:Untitled - Notepad`, or an
/// empty/whitespace string for "no target" (`None`, meaning unconditional dispatch).
pub fn parse_target(text: &str) -> Result<Option<TargetSpec>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    let (prefix, rest) = trimmed.split_once(':').ok_or_else(|| {
        "expected \"process:name.exe\" or \"title:Window Title\", or leave blank".to_string()
    })?;
    let rest = rest.trim();
    if rest.is_empty() {
        return Err("target name must not be empty".into());
    }
    // A control character (e.g. an embedded NUL) would round-trip through the settings file
    // and later reach a Win32 wide-string API that treats NUL as a terminator, silently
    // truncating the match target to something shorter than what was actually configured.
    if rest.chars().any(char::is_control) {
        return Err("target name must not contain control characters".into());
    }

    match prefix.trim().to_ascii_lowercase().as_str() {
        "process" => {
            // The real gate (`foreground_process_name` below) only ever compares against the
            // foreground process's bare file name, never a full path. Normalize here so a
            // pasted full path (a natural mistake) behaves identically to the bare name instead
            // of silently never matching anything.
            let name = rest.rsplit(['\\', '/']).next().unwrap_or(rest);
            if name.is_empty() {
                return Err("target name must not be empty".into());
            }
            Ok(Some(TargetSpec::ForegroundProcess(name.to_string())))
        }
        "title" => Ok(Some(TargetSpec::ForegroundTitle(rest.to_string()))),
        other => Err(format!(
            "unrecognized target kind \"{other}\" (use process: or title:)"
        )),
    }
}

/// Renders a target back into the form `parse_target` accepts, for round-tripping through the
/// settings file and displaying the current value in the UI.
pub fn format_target(target: &Option<TargetSpec>) -> String {
    match target {
        None => String::new(),
        Some(TargetSpec::ForegroundProcess(name)) => format!("process:{name}"),
        Some(TargetSpec::ForegroundTitle(title)) => format!("title:{title}"),
    }
}

#[cfg(windows)]
/// Win32 window inspection, selection, foreground gating, and runtime binding resolution.
pub mod windows;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_is_no_target() {
        assert_eq!(parse_target("").unwrap(), None);
        assert_eq!(parse_target("   ").unwrap(), None);
    }

    #[test]
    fn parses_process_and_title() {
        assert_eq!(
            parse_target("process:notepad.exe").unwrap(),
            Some(TargetSpec::ForegroundProcess("notepad.exe".into()))
        );
        assert_eq!(
            parse_target("title:Untitled - Notepad").unwrap(),
            Some(TargetSpec::ForegroundTitle("Untitled - Notepad".into()))
        );
    }

    #[test]
    fn trims_whitespace_around_both_sides() {
        assert_eq!(
            parse_target("  process : notepad.exe  ").unwrap(),
            Some(TargetSpec::ForegroundProcess("notepad.exe".into()))
        );
    }

    #[test]
    fn rejects_missing_colon() {
        assert!(parse_target("notepad.exe").is_err());
    }

    #[test]
    fn rejects_unknown_prefix() {
        assert!(parse_target("window:notepad.exe").is_err());
    }

    #[test]
    fn rejects_an_empty_name() {
        assert!(parse_target("process:").is_err());
        assert!(parse_target("process:   ").is_err());
    }

    #[test]
    fn rejects_a_control_character_in_the_name() {
        assert!(parse_target("process:notepad.exe\u{7}").is_err());
        assert!(parse_target("title:Untitled\u{0}Notepad").is_err());
    }

    #[test]
    fn normalizes_a_full_path_to_the_bare_process_name() {
        // The real gate only ever compares against the foreground process's bare file name
        // (`foreground_process_name` strips the path there too), so a pasted full path must
        // behave identically to the bare name instead of silently never matching.
        assert_eq!(
            parse_target(r"process:C:\Games\App\game.exe").unwrap(),
            Some(TargetSpec::ForegroundProcess("game.exe".into()))
        );
        assert_eq!(
            parse_target("process:/usr/bin/wine/notepad.exe").unwrap(),
            Some(TargetSpec::ForegroundProcess("notepad.exe".into()))
        );
    }

    #[test]
    fn rejects_a_path_that_normalizes_to_an_empty_name() {
        assert!(parse_target(r"process:C:\Games\App\").is_err());
    }

    #[test]
    fn a_title_may_contain_a_colon() {
        assert_eq!(
            parse_target("title:Chrome: New Tab").unwrap(),
            Some(TargetSpec::ForegroundTitle("Chrome: New Tab".into()))
        );
    }

    #[test]
    fn format_round_trips_every_variant() {
        for target in [
            None,
            Some(TargetSpec::ForegroundProcess("game.exe".into())),
            Some(TargetSpec::ForegroundTitle("My Window".into())),
        ] {
            assert_eq!(parse_target(&format_target(&target)).unwrap(), target);
        }
    }
}
