# NotAnAutoclicker

Windows-only, foreground-desktop autoclicker written in native Rust with **zero external dependencies**. Free and open source under GNU GPLv3 — no ads, no paywall, no account, and no artificial CPS cap. Every mouse button, key, and optional synthetic pen contact is tracked and released cleanly on stop.

Uses documented Win32 APIs only. It never conceals synthetic input, never bypasses anti-cheat or access controls, and never injects into unfocused windows. See [`NotAnAutoclicker.iblueprint`](NotAnAutoclicker.iblueprint).

## Modes

| Mode | What it does |
|---|---|
| Free Run | Clicks at a fixed interval or explicitly uncapped until stopped. |
| Macro | Plays a recorded or loaded `.naac` macro on loop, honouring each step's own delay. |
| Replay | Plays back a captured recording once at its original timing. |
| Multipoint | Cycles several screen positions, each with its own interval and phase offset. |
| Synchronous | Fires several buttons on the same clock tick so they land together. |
| Long Click | Presses and holds one button until stopped. |
| Sliding Click | Runs a drag from one point to another, linear or curved. |

Recording captures both mouse and keyboard events.

## Building

Requires stable Rust, a Windows target, and a Windows resource compiler (`rc.exe` from the Windows SDK on MSVC, or a target-prefixed `windres` for MinGW):

```bash
cargo build --release
```

The standalone binary is emitted at `target/release/naac.exe`.

Cross-compiling from Linux or macOS:

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

## Usage

Launching `naac.exe` opens the native dark control window (`NotAnAutoclicker Studio`) with the seven-mode sidebar, an **About & Author** panel (version, GPLv3 license, community links, optional support hub, and one-click Pix copy), live CPS/mode readout, Start/Stop, target selection, pointer strategy selector, and inline hotkey binding.

- **Free Run:** Defaults to a 10 ms interval (`Single` or `Double` click per tick). Toggle `Uncapped` (`Max speed`) to remove the deliberate inter-click wait and run as fast as Windows and the target window accept input. Defaults off on every launch and never weakens either stop path.
- **Hotkeys:** Defaults are `F6` (toggle) and `Ctrl+Shift+F12` (emergency stop). Click `Bind` on either shortcut to record a new chord (`Esc` or focus loss cancels; conflicts leave the previous live shortcut intact). The emergency hotkey runs on its own raised-priority thread so a busy dispatch loop cannot starve it.
- **System Tray & Start with Windows:** Open the `System` sidebar tab (or right-click the notification-area tray icon) to toggle **Minimize to Tray** (hiding the window on close while keeping global hotkeys live), toggle **Start with Windows** (per-user `HKCU\...\Run` entry launching `naac.exe --tray`), hide to tray immediately, Start/Stop, or Exit cleanly.
- **Targeted / Independent Pen (Windows 10 1809+):** Dynamically loads Windows synthetic-pointer APIs for Free Run primary clicks on an exact foreground window and client point. Losing focus, moving/closing the window, or covering the point pauses immediately without redirecting or backlogging clicks.
- **Safe Release:** Stopping via button, hotkey, emergency hotkey, or window close releases every tracked button, key, and synthetic contact; if Windows rejects a release, status surfaces it and retries on subsequent stop.

## Testing

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

The unit and integration suites verify scheduling, uncapped saturation, double-click cadence, foreground gating, safe release across all seven modes, `NAAC1` macro persistence, atomic settings writes, lock-free SPSC ring behavior, absolute `SendInput` coordinate mapping, and the embedded PE icon/version/manifest resources.

## License

Copyright (c) 2026 protoncracker.
Licensed under GNU GPL version 3 or any later version (`GPL-3.0-or-later`).
See [LICENSE](LICENSE) for the full text.
