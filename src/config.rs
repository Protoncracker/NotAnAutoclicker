//! The `key=value` settings file parser and serializer.
//!
//! Two properties drive the design. Malformed input is rejected with a line number rather
//! than resolved to a best guess — a config that quietly selects the wrong hotkey is worse
//! than one that refuses to load. And unknown keys are preserved verbatim, so an older build
//! cannot destroy settings written by a newer one.
//!
//! Parsing happens once at startup, never on the dispatch thread.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// An ordered map of settings. `BTreeMap` rather than `HashMap` so `save` emits a stable,
/// diffable key order; the map is tiny and only read off the hot path.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Config {
    values: BTreeMap<String, String>,
}

/// Failure returned while loading or parsing a settings file.
#[derive(Debug, Eq, PartialEq)]
pub enum ConfigError {
    /// A rejected line, as a 1-based physical line number and a reason.
    Line(usize, String),
    /// A filesystem or UTF-8 decoding failure, preserved as an actionable message.
    Io(String),
}

impl Config {
    /// Parses a settings file.
    ///
    /// Blank lines and `#` comments are skipped but still count toward line numbers, so the
    /// reported position matches what the user sees in an editor. Only the first `=` on a line
    /// separates key from value, so values may contain `=` freely. Parsing is all-or-nothing:
    /// a rejected line discards everything, rather than returning a half-applied config.
    ///
    /// A leading UTF-8 BOM (`\u{FEFF}`) is stripped before line-splitting. Notepad and other
    /// Windows editors write one by default; without stripping it, the first `key=value` line
    /// would silently fail to match its expected key (the BOM becomes part of it) and every
    /// caller would see that setting as merely *missing* rather than malformed — the exact
    /// silent-wrong-guess failure mode this format is designed to avoid.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut values = BTreeMap::new();

        for (index, raw) in text.lines().enumerate() {
            let number = index + 1;
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let Some((key, value)) = line.split_once('=') else {
                return Err(ConfigError::Line(number, "expected key=value".into()));
            };

            let key = key.trim();
            if key.is_empty() || key.chars().any(char::is_control) {
                return Err(ConfigError::Line(number, "invalid key".into()));
            }

            // A control character (e.g. an embedded NUL) surviving into a value would be
            // stored verbatim and later handed to a Win32 wide-string API downstream (hotkey
            // text, target spec, file paths) that treats NUL as a terminator — silently
            // truncating whatever the user actually configured. Reject it here, at the trust
            // boundary, same as the key check just above.
            let value = value.trim();
            if value.chars().any(char::is_control) {
                return Err(ConfigError::Line(number, "invalid value".into()));
            }

            if values.insert(key.to_string(), value.to_string()).is_some() {
                // Silently keeping the first or last value would leave the user unable to tell
                // which one actually took effect.
                return Err(ConfigError::Line(number, "duplicate key".into()));
            }
        }

        Ok(Self { values })
    }

    /// Reads and parses the complete UTF-8 settings file at `path`.
    ///
    /// Returns [`ConfigError::Io`] for open, read, or decoding failures and otherwise applies
    /// [`Config::parse`]'s all-or-nothing validation. No state is changed on failure.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = fs::read_to_string(path).map_err(|e| ConfigError::Io(e.to_string()))?;
        Self::parse(&text)
    }

    /// Atomically writes every key, including ones this version does not understand. The
    /// temporary file is flushed before replacement; any failure leaves the old destination
    /// untouched and the temporary file available for diagnosis when cleanup is unsafe.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        use std::fmt::Write as _;

        let mut body = String::new();
        for (key, value) in &self.values {
            let _ = writeln!(body, "{key}={value}");
        }
        atomic_write(path, body.as_bytes())
    }

    /// Borrows the exact value associated with `key`, if present, in logarithmic time.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// Inserts or replaces one key/value pair without performing format-specific validation.
    ///
    /// The caller retains responsibility for passing values that can later be serialized.
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.values.insert(key.into(), value.into());
    }

    /// Removes `key` when present; a missing key is a no-op.
    pub fn remove(&mut self, key: &str) {
        self.values.remove(key);
    }
}

fn temp_path_for(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().and_then(|v| v.to_str()).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "settings path has no valid file name",
        )
    })?;
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    Ok(path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), sequence)))
}

fn atomic_write(path: &Path, body: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "settings parent directory does not exist",
        ));
    }
    let temp = temp_path_for(path)?;
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(body)?;
        file.sync_all()?;
        drop(file);
        replace_file(&temp, path)?;
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(not(windows))]
fn replace_file(temp: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(temp, destination)
}

#[cfg(windows)]
fn replace_file(temp: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn ReplaceFileW(
            replaced: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut std::ffi::c_void,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }
    if !destination.exists() {
        return fs::rename(temp, destination);
    }
    let dst: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let src: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: src and dst are live NUL-terminated UTF-16 buffers; optional pointers are null as
    // permitted by ReplaceFileW, and the call does not retain any pointer after returning.
    let ok = unsafe {
        ReplaceFileW(
            dst.as_ptr(),
            src.as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_rejects_duplicates() {
        let config = Config::parse("# comment\ninterval_us=1000\nmode=macro\n").unwrap();
        assert_eq!(config.get("mode"), Some("macro"));
        assert_eq!(config.get("interval_us"), Some("1000"));
        assert!(matches!(
            Config::parse("a=1\na=2"),
            Err(ConfigError::Line(2, _))
        ));
    }

    #[test]
    fn strips_a_leading_utf8_bom() {
        // Notepad and friends write one by default; without stripping it the first key would
        // silently fail to match and look "missing" rather than malformed.
        let config = Config::parse("\u{feff}hotkey.toggle=F6\n").unwrap();
        assert_eq!(config.get("hotkey.toggle"), Some("F6"));
    }

    #[test]
    fn rejects_a_control_character_in_a_value() {
        let error = Config::parse("hotkey.toggle=F6\u{7}\n").unwrap_err();
        assert!(matches!(error, ConfigError::Line(1, _)));
    }
}
