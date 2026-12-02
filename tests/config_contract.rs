//! Settings file parser and round-trip contract tests.
//!
//! Two properties matter beyond plain parsing. First, malformed input is rejected with a line
//! number rather than silently resolving to a surprising value — a config that quietly picks
//! the wrong hotkey is worse than one that refuses to load. Second, keys this version does not
//! understand survive a load/save cycle unchanged, so an older build cannot destroy a newer
//! build's settings.

mod common;

use common::temp_path;
use notanautoclicker::config::{Config, ConfigError};

fn parse_err(text: &str) -> ConfigError {
    Config::parse(text).expect_err("expected this input to be rejected")
}

fn line_of(error: &ConfigError) -> usize {
    match error {
        ConfigError::Line(n, _) => *n,
        ConfigError::Io(e) => panic!("expected a line error, got I/O error {e}"),
    }
}

// ---------- acceptance ----------

#[test]
fn parses_keys_values_comments_and_blank_lines() {
    let config = Config::parse("# leading comment\n\nhotkey.toggle=F6\n\n   hotkey.panic = Ctrl+Shift+F12   \n# trailing\n")
        .expect("this is a well-formed file");
    assert_eq!(config.get("hotkey.toggle"), Some("F6"));
    assert_eq!(config.get("hotkey.panic"), Some("Ctrl+Shift+F12"));
    assert_eq!(config.get("absent"), None);
}

#[test]
fn trims_surrounding_whitespace_from_keys_and_values() {
    let config =
        Config::parse("\t mode \t = \t macro \t\n").expect("whitespace is not significant");
    assert_eq!(config.get("mode"), Some("macro"));
}

#[test]
fn accepts_crlf_line_endings() {
    // Settings files written by Notepad on Windows arrive with CRLF.
    let config = Config::parse("a=1\r\nb=2\r\n").expect("CRLF must parse");
    assert_eq!(config.get("a"), Some("1"));
    assert_eq!(config.get("b"), Some("2"));
}

#[test]
fn keeps_an_empty_value() {
    let config = Config::parse("macro.path=\n").expect("an empty value is meaningful");
    assert_eq!(config.get("macro.path"), Some(""));
}

#[test]
fn only_the_first_equals_separates_key_from_value() {
    let config = Config::parse("expr=a=b=c\n").expect("values may contain equals signs");
    assert_eq!(config.get("expr"), Some("a=b=c"));
}

#[test]
fn an_empty_file_is_a_valid_empty_config() {
    assert_eq!(
        Config::parse("").expect("empty is valid"),
        Config::default()
    );
    assert_eq!(
        Config::parse("\n\n# just comments\n").expect("comment-only is valid"),
        Config::default()
    );
}

// ---------- rejection, with line numbers ----------

#[test]
fn rejects_a_line_without_a_separator() {
    let error = parse_err("hotkey.toggle F6\n");
    assert_eq!(line_of(&error), 1);
}

#[test]
fn rejects_an_empty_key() {
    assert_eq!(line_of(&parse_err("=value\n")), 1);
    assert_eq!(line_of(&parse_err("   =value\n")), 1);
}

#[test]
fn rejects_a_control_character_in_a_key() {
    assert_eq!(line_of(&parse_err("bad\u{7}key=1\n")), 1);
}

#[test]
fn rejects_a_duplicate_key_rather_than_picking_one() {
    // Silently taking the first or last value is the failure this guard exists to prevent:
    // the user would have no way to tell which hotkey actually took effect.
    let error = parse_err("interval=10\ninterval=20\n");
    assert_eq!(line_of(&error), 2);
}

#[test]
fn a_duplicate_key_differing_only_in_surrounding_whitespace_is_still_rejected() {
    // Keys are trimmed before being stored (see `trims_surrounding_whitespace_from_keys_and_values`
    // above); the duplicate check must run on that trimmed form too, or "a=1\n a =2" would silently
    // evade it by comparing the untrimmed strings instead.
    let error = parse_err("a=1\n a =2\n");
    assert_eq!(line_of(&error), 2);
}

#[test]
fn reports_the_true_line_number_past_comments_and_blanks() {
    let error = parse_err("# one\n\n# three\nbroken line\n");
    assert_eq!(
        line_of(&error),
        4,
        "line numbers must count every physical line, not just entries"
    );
}

#[test]
fn a_rejected_file_yields_no_partial_config() {
    // Parse is all-or-nothing: a later bad line must discard the good ones before it.
    assert!(Config::parse("good=1\nbroken\n").is_err());
}

// ---------- persistence ----------

#[test]
fn saves_and_loads_round_trip() {
    let mut config = Config::default();
    config.set("hotkey.toggle", "F6");
    config.set("hotkey.panic", "Ctrl+Shift+F12");
    config.set("interval_us", "10000");

    let path = temp_path("config-round-trip");
    config.save(&path).expect("save should succeed");
    let loaded = Config::load(&path).expect("load should succeed");
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded, config);
}

#[test]
fn unknown_keys_survive_a_load_save_cycle() {
    // A version that does not understand a key must preserve it verbatim on save.
    let original = "hotkey.toggle=F6\nsetting.from.a.newer.build=keep me\n";
    let path = temp_path("config-forward-compat");
    std::fs::write(&path, original).expect("stage");

    let loaded = Config::load(&path).expect("load should succeed");
    loaded.save(&path).expect("save should succeed");
    let round_tripped = Config::load(&path).expect("reload should succeed");
    let _ = std::fs::remove_file(&path);

    assert_eq!(
        round_tripped.get("setting.from.a.newer.build"),
        Some("keep me")
    );
    assert_eq!(round_tripped.get("hotkey.toggle"), Some("F6"));
}

#[test]
fn set_overwrites_in_place_without_creating_a_duplicate() {
    let mut config = Config::default();
    config.set("mode", "free");
    config.set("mode", "macro");
    assert_eq!(config.get("mode"), Some("macro"));

    let path = temp_path("config-overwrite");
    config.save(&path).expect("save should succeed");
    let text = std::fs::read_to_string(&path).expect("read back");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        text.matches("mode=").count(),
        1,
        "an overwritten key must be written once"
    );
    // And the file it produced must be loadable, i.e. save never emits a duplicate-key file
    // that its own parser would reject.
    assert!(Config::parse(&text).is_ok());
}

#[test]
fn a_missing_file_is_an_io_error_not_a_parse_error() {
    match Config::load(&temp_path("config-absent")) {
        Err(ConfigError::Io(_)) => {}
        other => panic!("expected an I/O error, got {other:?}"),
    }
}

#[test]
fn a_corrupt_file_on_disk_is_reported_with_its_line_number() {
    let path = temp_path("config-corrupt");
    std::fs::write(&path, "ok=1\n\u{0}garbage\n").expect("stage");
    let error = Config::load(&path).expect_err("corrupt input must be rejected");
    let _ = std::fs::remove_file(&path);
    assert_eq!(line_of(&error), 2);
}
