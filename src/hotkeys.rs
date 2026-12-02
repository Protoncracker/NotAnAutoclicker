//! Portable hotkey string parsing: "Ctrl+Shift+F12" <-> (modifiers, virtual-key code).
//! Pure logic, no Windows dependency, so this is fully unit-tested on any host — the UI just
//! calls `parse`/`format` and hands the result to `RegisterHotKey`.

/// Win32-compatible Alt modifier flag.
pub const MOD_ALT: u32 = 0x0001;
/// Win32-compatible Control modifier flag.
pub const MOD_CONTROL: u32 = 0x0002;
/// Win32-compatible Shift modifier flag.
pub const MOD_SHIFT: u32 = 0x0004;
/// Win32-compatible Windows-key modifier flag.
pub const MOD_WIN: u32 = 0x0008;
const VALID_MODIFIERS: u32 = MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN;

/// A validated Win32 global-hotkey chord with one virtual key and optional modifiers.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct HotkeyChord {
    modifiers: u32,
    vk: u32,
}

impl HotkeyChord {
    /// Validates and constructs a chord.
    ///
    /// Rejects unsupported modifier bits and virtual-key codes outside `1..=255`.
    pub fn new(modifiers: u32, vk: u32) -> Result<Self, String> {
        if modifiers & !VALID_MODIFIERS != 0 {
            return Err("hotkey contains unsupported modifier flags".into());
        }
        if !(1..=0xFF).contains(&vk) {
            return Err("hotkey virtual-key code must be between 1 and 255".into());
        }
        Ok(Self { modifiers, vk })
    }
    /// Returns the combined [`MOD_ALT`], [`MOD_CONTROL`], [`MOD_SHIFT`], and [`MOD_WIN`] flags.
    pub fn modifiers(self) -> u32 {
        self.modifiers
    }
    /// Returns the validated Win32 virtual-key code.
    pub fn vk(self) -> u32 {
        self.vk
    }
}

impl std::fmt::Display for HotkeyChord {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&format(self.modifiers, self.vk))
    }
}

/// Rejects identical toggle and emergency chords so emergency stop remains independently usable.
pub fn validate_distinct(toggle: HotkeyChord, panic: HotkeyChord) -> Result<(), String> {
    if toggle == panic {
        Err("toggle and emergency shortcuts must be different".into())
    } else {
        Ok(())
    }
}

/// Parses a hotkey string like "Ctrl+Shift+F12" (case-insensitive, order-insensitive modifiers,
/// exactly one non-modifier key) into `(modifiers, virtual_key_code)`.
pub fn parse(text: &str) -> Result<(u32, u32), String> {
    if text.trim().is_empty() {
        // Caught up front so the message names the actual problem instead of the misleading
        // "has no key, only modifiers" below, which implies modifiers were at least present.
        return Err("the hotkey field cannot be empty".into());
    }

    let mut modifiers = 0u32;
    let mut vk: Option<u32> = None;
    for raw in text.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= MOD_CONTROL,
            "shift" => modifiers |= MOD_SHIFT,
            "alt" => modifiers |= MOD_ALT,
            "win" | "windows" | "super" => modifiers |= MOD_WIN,
            key => {
                if vk.is_some() {
                    return Err(format!("\"{text}\" names more than one key"));
                }
                vk = Some(parse_key(key).ok_or_else(|| format!("unrecognized key \"{key}\""))?);
            }
        }
    }
    let vk = vk.ok_or_else(|| format!("\"{text}\" has no key, only modifiers"))?;
    HotkeyChord::new(modifiers, vk).map(|chord| (chord.modifiers(), chord.vk()))
}

fn parse_key(key: &str) -> Option<u32> {
    if let Some(rest) = key.strip_prefix("vk_") {
        if rest.len() == 2 {
            return u32::from_str_radix(rest, 16)
                .ok()
                .filter(|vk| (1..=0xFF).contains(vk));
        }
    }
    if let Some(rest) = key.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=24).contains(&n) {
                return Some(0x6F + n);
            }
        }
    }
    if key.len() == 1 {
        let c = key.chars().next().unwrap();
        if c.is_ascii_alphabetic() {
            return Some(c.to_ascii_uppercase() as u32);
        }
        if c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    match key {
        "space" => Some(0x20),
        "tab" => Some(0x09),
        "esc" | "escape" => Some(0x1B),
        "enter" | "return" => Some(0x0D),
        "backspace" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "insert" | "ins" => Some(0x2D),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" | "pgup" => Some(0x21),
        "pagedown" | "pgdn" => Some(0x22),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "left" => Some(0x25),
        "right" => Some(0x27),
        _ => None,
    }
}

/// Inverse of `parse`, for showing the currently-configured hotkey back in the UI.
pub fn format(modifiers: u32, vk: u32) -> String {
    let mut parts = Vec::new();
    if modifiers & MOD_CONTROL != 0 {
        parts.push("Ctrl".to_string());
    }
    if modifiers & MOD_SHIFT != 0 {
        parts.push("Shift".to_string());
    }
    if modifiers & MOD_ALT != 0 {
        parts.push("Alt".to_string());
    }
    if modifiers & MOD_WIN != 0 {
        parts.push("Win".to_string());
    }
    parts.push(key_name(vk));
    parts.join("+")
}

fn key_name(vk: u32) -> String {
    if (0x70..=0x87).contains(&vk) {
        return format!("F{}", vk - 0x6F);
    }
    if (0x41..=0x5A).contains(&vk) || (0x30..=0x39).contains(&vk) {
        if let Some(c) = char::from_u32(vk) {
            return c.to_string();
        }
    }
    match vk {
        0x20 => "Space",
        0x09 => "Tab",
        0x1B => "Esc",
        0x0D => "Enter",
        0x08 => "Backspace",
        0x2E => "Delete",
        0x2D => "Insert",
        0x24 => "Home",
        0x23 => "End",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x26 => "Up",
        0x28 => "Down",
        0x25 => "Left",
        0x27 => "Right",
        _ => return format!("VK_{vk:02X}"),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_bare_key() {
        assert_eq!(parse("F6").unwrap(), (0, 0x75));
    }
    #[test]
    fn parses_combo_any_order() {
        assert_eq!(
            parse("Shift+Ctrl+F12").unwrap(),
            (MOD_CONTROL | MOD_SHIFT, 0x7B)
        );
    }
    #[test]
    fn is_case_insensitive() {
        assert_eq!(
            parse("ctrl+shift+f12").unwrap(),
            parse("CTRL+SHIFT+F12").unwrap()
        );
    }
    #[test]
    fn parses_letter_and_digit() {
        assert_eq!(parse("A").unwrap(), (0, 0x41));
        assert_eq!(parse("5").unwrap(), (0, 0x35));
    }
    #[test]
    fn rejects_two_keys() {
        assert!(parse("F6+F7").is_err());
    }
    #[test]
    fn rejects_modifiers_only() {
        assert!(parse("Ctrl+Shift").is_err());
    }
    #[test]
    fn rejects_unknown_key() {
        assert!(parse("F99").is_err());
        assert!(parse("Blorp").is_err());
    }
    #[test]
    fn round_trips() {
        let (m, k) = parse("Ctrl+Shift+F12").unwrap();
        assert_eq!(format(m, k), "Ctrl+Shift+F12");
        let (m, k) = parse("F6").unwrap();
        assert_eq!(format(m, k), "F6");
    }
    #[test]
    fn rejects_empty_and_whitespace_only_input() {
        assert!(parse("").is_err());
        assert!(parse("   ").is_err());
    }
    #[test]
    fn empty_input_names_the_actual_problem() {
        assert_eq!(parse("").unwrap_err(), "the hotkey field cannot be empty");
    }
    #[test]
    fn a_repeated_modifier_is_harmless() {
        assert_eq!(parse("Ctrl+Ctrl+F6").unwrap(), (MOD_CONTROL, 0x75));
    }
    #[test]
    fn a_lone_separator_is_rejected_not_panicked() {
        assert!(parse("+").is_err());
        assert!(parse("++").is_err());
    }
    #[test]
    fn rejects_a_second_key_disguised_as_a_letter() {
        assert!(parse("F6+A+B").is_err());
    }
    #[test]
    fn unknown_valid_vk_round_trips_stably() {
        let text = format(MOD_ALT, 0xE8);
        assert_eq!(text, "Alt+VK_E8");
        assert_eq!(parse(&text).unwrap(), (MOD_ALT, 0xE8));
    }
    #[test]
    fn duplicate_app_shortcuts_are_rejected() {
        let chord = HotkeyChord::new(MOD_CONTROL, 0x41).unwrap();
        assert!(validate_distinct(chord, chord).is_err());
    }
}
