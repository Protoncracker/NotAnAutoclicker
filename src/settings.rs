//! Typed, versioned settings conversion layered over the forward-compatible Config map.

use crate::{
    config::Config,
    hotkeys::{self, HotkeyChord},
    types::{Point, Size, TargetSpec},
};

/// Highest typed settings schema understood by this build.
pub const SETTINGS_VERSION: u32 = 2;
/// How free-run dispatch chooses its destination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetMode {
    /// Dispatch wherever the physical cursor currently points.
    Anywhere,
    /// Resolve a foreground destination automatically.
    Auto,
    /// Require the user-selected runtime window and client point.
    Selected,
}
/// Pointer implementation used for free-run dispatch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerStrategy {
    /// Move and click the ordinary system cursor through `SendInput`.
    PhysicalCursor,
    /// Use the guarded synthetic-pen path without moving the ordinary cursor.
    IndependentPen,
}
/// Persistable half of a target binding; runtime window handles are intentionally excluded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PersistedAnchor {
    /// Client-relative selected point.
    pub point: Point,
    /// Positive client size used to validate the point.
    pub reference_size: Size,
}
/// Validated application settings used by the UI and dispatch controller.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppSettings {
    /// Shortcut that toggles the configured run mode.
    pub toggle: HotkeyChord,
    /// Independent shortcut that stops and releases all tracked input.
    pub emergency: HotkeyChord,
    /// Destination-selection policy.
    pub target_mode: TargetMode,
    /// Legacy process/title foreground gate retained for settings compatibility.
    pub legacy_target: Option<TargetSpec>,
    /// Persisted client-area point, when selected targeting is configured.
    pub anchor: Option<PersistedAnchor>,
    /// Physical-cursor or independent-pen dispatch strategy.
    pub pointer: PointerStrategy,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            toggle: HotkeyChord::new(0, 0x75).unwrap(),
            emergency: HotkeyChord::new(hotkeys::MOD_CONTROL | hotkeys::MOD_SHIFT, 0x7B).unwrap(),
            target_mode: TargetMode::Anywhere,
            legacy_target: None,
            anchor: None,
            pointer: PointerStrategy::PhysicalCursor,
        }
    }
}
impl AppSettings {
    /// Converts a forward-compatible [`Config`] map into validated typed settings.
    ///
    /// Unknown keys remain in `config`; malformed, partial, incompatible, or unsupported values
    /// return an actionable error and no partial [`AppSettings`].
    pub fn from_config(config: &Config) -> Result<Self, String> {
        let mut value = Self::default();
        if let Some(raw) = config.get("settings.version") {
            let version = raw
                .parse::<u32>()
                .map_err(|_| "settings.version must be a positive integer".to_string())?;
            if version > SETTINGS_VERSION {
                return Err(format!(
                    "settings file version {version} is newer than this build supports"
                ));
            }
        }
        if let Some(text) = config.get("hotkey.toggle") {
            let (m, v) = hotkeys::parse(text)?;
            value.toggle = HotkeyChord::new(m, v)?;
        }
        if let Some(text) = config.get("hotkey.panic") {
            let (m, v) = hotkeys::parse(text)?;
            value.emergency = HotkeyChord::new(m, v)?;
        }
        hotkeys::validate_distinct(value.toggle, value.emergency)?;
        value.legacy_target = crate::target::parse_target(config.get("target.spec").unwrap_or(""))?;
        value.target_mode = match config.get("target.mode") {
            Some("auto") => TargetMode::Auto,
            Some("selected") => TargetMode::Selected,
            Some("anywhere") | None => {
                if value.legacy_target.is_some() {
                    TargetMode::Selected
                } else {
                    TargetMode::Anywhere
                }
            }
            Some(other) => return Err(format!("unsupported target.mode {other:?}")),
        };
        value.pointer = match config.get("pointer.free_run") {
            Some("independent_pen") => PointerStrategy::IndependentPen,
            Some("physical_cursor") | None => PointerStrategy::PhysicalCursor,
            Some(other) => return Err(format!("unsupported pointer.free_run {other:?}")),
        };
        let coordinate = |key: &str| -> Result<Option<i32>, String> {
            config
                .get(key)
                .map(|v| {
                    v.parse::<i32>()
                        .map_err(|_| format!("{key} must be a signed integer"))
                })
                .transpose()
        };
        let values = (
            coordinate("target.client_x")?,
            coordinate("target.client_y")?,
            coordinate("target.reference_width")?,
            coordinate("target.reference_height")?,
        );
        value.anchor = match values {
            (None, None, None, None) => None,
            (Some(x), Some(y), Some(w), Some(h))
                if w > 0 && h > 0 && x >= 0 && y >= 0 && x < w && y < h =>
            {
                Some(PersistedAnchor {
                    point: Point { x, y },
                    reference_size: Size {
                        width: w,
                        height: h,
                    },
                })
            }
            (Some(_), Some(_), Some(_), Some(_)) => {
                return Err("saved target point is outside its reference client area".into())
            }
            _ => return Err("saved target point is incomplete".into()),
        };
        if value.pointer == PointerStrategy::IndependentPen
            && (value.target_mode != TargetMode::Selected || value.anchor.is_none())
        {
            return Err("independent pen requires a selected target point".into());
        }
        Ok(value)
    }
    /// Writes every setting owned by this schema into `config` while preserving unknown keys.
    pub fn apply_to_config(&self, config: &mut Config) {
        config.set("settings.version", SETTINGS_VERSION.to_string());
        config.set("hotkey.toggle", self.toggle.to_string());
        config.set("hotkey.panic", self.emergency.to_string());
        config.set(
            "target.mode",
            match self.target_mode {
                TargetMode::Anywhere => "anywhere",
                TargetMode::Auto => "auto",
                TargetMode::Selected => "selected",
            },
        );
        config.set(
            "target.spec",
            crate::target::format_target(&self.legacy_target),
        );
        config.set(
            "pointer.free_run",
            match self.pointer {
                PointerStrategy::PhysicalCursor => "physical_cursor",
                PointerStrategy::IndependentPen => "independent_pen",
            },
        );
        if let Some(a) = self.anchor {
            config.set("target.client_x", a.point.x.to_string());
            config.set("target.client_y", a.point.y.to_string());
            config.set("target.reference_width", a.reference_size.width.to_string());
            config.set(
                "target.reference_height",
                a.reference_size.height.to_string(),
            );
        } else {
            for key in [
                "target.client_x",
                "target.client_y",
                "target.reference_width",
                "target.reference_height",
            ] {
                config.remove(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_process_migrates_without_inventing_point() {
        let c = Config::parse("target.spec=process:firefox.exe\n").unwrap();
        let s = AppSettings::from_config(&c).unwrap();
        assert_eq!(s.target_mode, TargetMode::Selected);
        assert!(s.anchor.is_none());
        assert_eq!(s.pointer, PointerStrategy::PhysicalCursor);
    }
    #[test]
    fn independent_requires_complete_valid_anchor() {
        let c=Config::parse("target.mode=selected\npointer.free_run=independent_pen\ntarget.client_x=10\ntarget.client_y=10\ntarget.reference_width=100\ntarget.reference_height=100\n").unwrap();
        assert!(AppSettings::from_config(&c).is_ok());
        let c = Config::parse("target.mode=selected\npointer.free_run=independent_pen\n").unwrap();
        assert!(AppSettings::from_config(&c).is_err());
    }
    #[test]
    fn unknown_keys_survive_typed_round_trip() {
        let mut c = Config::parse("future.key=keep\n").unwrap();
        AppSettings::from_config(&c)
            .unwrap()
            .apply_to_config(&mut c);
        assert_eq!(c.get("future.key"), Some("keep"));
    }
    #[test]
    fn newer_settings_versions_are_preserved_not_downgraded() {
        let c = Config::parse("settings.version=999\nfuture.key=keep\n").unwrap();
        assert!(AppSettings::from_config(&c).unwrap_err().contains("newer"));
        assert_eq!(c.get("future.key"), Some("keep"));
    }
    #[test]
    fn clearing_an_anchor_removes_every_coordinate_key() {
        let mut c = Config::parse("target.client_x=1\ntarget.client_y=2\ntarget.reference_width=3\ntarget.reference_height=4\n").unwrap();
        AppSettings::default().apply_to_config(&mut c);
        for key in [
            "target.client_x",
            "target.client_y",
            "target.reference_width",
            "target.reference_height",
        ] {
            assert_eq!(c.get(key), None);
        }
    }
}
