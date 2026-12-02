//! UI state ownership, parsing, settings transactions, targets, recording, and run actions.

use super::{view::*, windows::*};
use crate::{
    backend::{windows::SendInputBackend, InputBackend},
    config::Config,
    engine::Engine,
    hotkeys,
    macro_engine::{self, Macro},
    panic_thread::{self, PanicThread},
    recorder,
    replay::Recording,
    sliding::{self, SlidingCurve},
    synthetic_pointer::IndependentPointerCapability,
    target,
    types::{ClickMode, MouseButton, Point as NaacPoint, TargetBinding, TargetPoint},
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::Duration,
};

pub(super) static ENGINE: OnceLock<Arc<Engine<SendInputBackend>>> = OnceLock::new();
pub(super) static ACTIVE_MODE: OnceLock<Mutex<ClickMode>> = OnceLock::new();
pub(super) static LOADED_MACRO: OnceLock<Mutex<Option<Macro>>> = OnceLock::new();
pub(super) static LAST_RECORDING: OnceLock<Mutex<Option<Recording>>> = OnceLock::new();
pub(super) static PANIC_THREAD: OnceLock<Mutex<Option<PanicThread>>> = OnceLock::new();
pub(super) static CURRENT_TOGGLE_ID: AtomicI32 = AtomicI32::new(HOTKEY_TOGGLE);
pub(super) static CURRENT_TOGGLE_CHORD: AtomicU64 = AtomicU64::new(0);
pub(super) static CURRENT_PANIC_CHORD: AtomicU64 = AtomicU64::new(0);
pub(super) static CAPTURE_SLOT: AtomicI32 = AtomicI32::new(0);
pub(super) static TARGET_BINDING: OnceLock<Mutex<Option<TargetBinding>>> = OnceLock::new();
pub(super) static POINTER_INDEPENDENT: AtomicBool = AtomicBool::new(false);
pub(super) static FREE_RUN_UNCAPPED: AtomicBool = AtomicBool::new(false);
pub(super) static FREE_RUN_DOUBLE: AtomicBool = AtomicBool::new(false);
pub(super) static AUTO_DETECT_PENDING: AtomicBool = AtomicBool::new(false);
pub(super) static AUTO_DETECT_DEADLINE: OnceLock<Mutex<Option<std::time::Instant>>> =
    OnceLock::new();
pub(super) static SELECTING_TARGET: AtomicBool = AtomicBool::new(false);
pub(super) static LAST_ENGINE_ERROR: OnceLock<Mutex<Option<String>>> = OnceLock::new();
pub(super) static SELECTION_OUTLINE: OnceLock<Mutex<Option<Rect>>> = OnceLock::new();
pub(super) static WAS_RUNNING: AtomicBool = AtomicBool::new(false);
const PANEL_MODE: i32 = 0;
const PANEL_SYSTEM: i32 = 1;
const PANEL_ABOUT: i32 = 2;
static ACTIVE_PANEL: AtomicI32 = AtomicI32::new(PANEL_MODE);
static MINIMIZE_TO_TRAY: AtomicBool = AtomicBool::new(true);
static AUTOSTART_ENABLED: AtomicBool = AtomicBool::new(false);
pub(super) static ALLOW_CLOSE: AtomicBool = AtomicBool::new(false);
static TRAY_REGISTERED: AtomicBool = AtomicBool::new(false);
static TRAY_ICON_HANDLE: AtomicU64 = AtomicU64::new(0);
pub(super) static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
static LAST_TRAY_STATE: AtomicI32 = AtomicI32::new(-1);
static PIX_COPIED_UNTIL: OnceLock<Mutex<Option<std::time::Instant>>> = OnceLock::new();

pub(super) const PIX_KEY_EMAIL: &str = "protoncracker@duck.com";
const TRAY_UID: u32 = 1;
const RUN_REG_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_REG_VALUE: &str = "NotAnAutoclicker";
const SETTINGS_KEY_MINIMIZE_TO_TRAY: &str = "app.minimize_to_tray";

pub(super) fn about_open() -> bool {
    ACTIVE_PANEL.load(Ordering::Acquire) == PANEL_ABOUT
}

pub(super) fn system_open() -> bool {
    ACTIVE_PANEL.load(Ordering::Acquire) == PANEL_SYSTEM
}

pub(super) fn minimize_to_tray() -> bool {
    MINIMIZE_TO_TRAY.load(Ordering::Acquire)
}

pub(super) fn autostart_enabled() -> bool {
    AUTOSTART_ENABLED.load(Ordering::Acquire)
}

pub(super) fn should_start_in_tray_from_args<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter().skip(1).any(|arg| {
        let a = arg.as_ref();
        a.eq_ignore_ascii_case("--tray") || a.eq_ignore_ascii_case("--minimized")
    })
}

pub(super) fn format_autostart_command(exe_path: &std::path::Path) -> String {
    format!("\"{}\" --tray", exe_path.display())
}

pub(super) fn pix_copied_active() -> bool {
    PIX_COPIED_UNTIL
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .is_some_and(|until| until.is_some_and(|at| std::time::Instant::now() < at))
}

pub(super) fn clear_expired_pix_copied() -> bool {
    let Ok(mut guard) = PIX_COPIED_UNTIL.get_or_init(|| Mutex::new(None)).lock() else {
        return false;
    };
    if guard.is_some_and(|at| std::time::Instant::now() >= at) {
        *guard = None;
        true
    } else {
        false
    }
}

pub(super) fn engine() -> &'static Arc<Engine<SendInputBackend>> {
    ENGINE.get().expect("engine initialized before UI")
}

pub(super) fn active_mode_cell() -> &'static Mutex<ClickMode> {
    ACTIVE_MODE.get_or_init(|| Mutex::new(ClickMode::FreeRun))
}
pub(super) fn active_mode() -> ClickMode {
    active_mode_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or(ClickMode::FreeRun)
}
pub(super) fn set_active_mode(m: ClickMode) {
    if let Ok(mut g) = active_mode_cell().lock() {
        *g = m;
    }
}
pub(super) fn tab_mode(id: i32) -> Option<ClickMode> {
    MODE_SPECS
        .iter()
        .find(|spec| spec.id == id)
        .map(|spec| spec.mode.clone())
}
pub(super) fn uncapped_enabled() -> bool {
    FREE_RUN_UNCAPPED.load(Ordering::Acquire)
}
pub(super) fn free_run_double() -> bool {
    FREE_RUN_DOUBLE.load(Ordering::Acquire)
}
pub(super) fn pointer_independent() -> bool {
    POINTER_INDEPENDENT.load(Ordering::Acquire)
}
pub(super) fn is_capturing_slot(id: i32) -> bool {
    CAPTURE_SLOT.load(Ordering::Acquire) == id
}

pub(super) fn loaded_macro() -> Option<Macro> {
    LOADED_MACRO
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|g| g.clone())
}
pub(super) fn set_loaded_macro(m: Option<Macro>) {
    if let Ok(mut g) = LOADED_MACRO.get_or_init(|| Mutex::new(None)).lock() {
        *g = m;
    }
}
pub(super) fn last_recording() -> Option<Recording> {
    LAST_RECORDING
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|g| g.clone())
}
pub(super) fn set_last_recording(r: Option<Recording>) {
    if let Ok(mut g) = LAST_RECORDING.get_or_init(|| Mutex::new(None)).lock() {
        *g = r;
    }
}

fn app_data_dir_from(
    appdata: Option<std::ffi::OsString>,
    local_appdata: Option<std::ffi::OsString>,
    exe_dir: Option<PathBuf>,
) -> PathBuf {
    for candidate in [appdata, local_appdata] {
        if let Some(base) = candidate.filter(|value| !value.is_empty()) {
            return PathBuf::from(base).join("NotAnAutoclicker");
        }
    }
    exe_dir.unwrap_or_else(|| PathBuf::from("."))
}

pub(super) fn app_data_dir() -> PathBuf {
    app_data_dir_from(
        std::env::var_os("APPDATA"),
        std::env::var_os("LOCALAPPDATA"),
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(PathBuf::from)),
    )
}

pub(super) fn macros_dir() -> PathBuf {
    app_data_dir().join("macros")
}
pub(super) fn default_macro_path() -> PathBuf {
    macros_dir().join("default.naac")
}
pub(super) fn settings_path() -> PathBuf {
    app_data_dir().join("settings.cfg")
}

// ---------- per-mode field parsing ----------

pub(super) fn get_text(window: Hwnd, id: i32) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: control returns the requested child HWND; buffer is writable for max UTF-16 units
    // and remains live for the synchronous GetWindowTextW call.
    let length = unsafe {
        GetWindowTextW(
            control(window, id),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    };
    if length <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buffer[..length as usize])
    }
}
pub(super) fn parse_ms(window: Hwnd, id: i32) -> Result<Duration, String> {
    parse_ms_text(&get_text(window, id))
}

fn parse_ms_text(text: &str) -> Result<Duration, String> {
    let ms: u64 = text
        .trim()
        .parse()
        .map_err(|_| "interval must be a positive whole number of ms".to_string())?;
    if ms == 0 || ms > 60_000 {
        return Err("interval must be from 1 to 60000 ms".into());
    }
    Ok(Duration::from_millis(ms))
}

pub(super) fn parse_free_run_interval(
    interval_text: &str,
    uncapped: bool,
) -> Result<Duration, String> {
    if uncapped {
        Ok(Duration::ZERO)
    } else {
        parse_ms_text(interval_text)
    }
}
pub(super) fn parse_button_name(s: &str) -> Result<MouseButton, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "left" | "l" => Ok(MouseButton::Left),
        "right" | "r" => Ok(MouseButton::Right),
        "middle" | "m" => Ok(MouseButton::Middle),
        other => Err(format!(
            "unrecognized button \"{other}\" (use left, right, or middle)"
        )),
    }
}
pub(super) fn parse_points(window: Hwnd) -> Result<Vec<TargetPoint>, String> {
    let text = get_text(window, ID_MP_POINTS);
    let interval = parse_ms(window, ID_MP_INTERVAL)?;
    if text.trim().is_empty() {
        return Err("enter at least one point as x,y".into());
    }
    let mut points = Vec::new();
    for (i, part) in text
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        let (x, y) = part
            .split_once(',')
            .ok_or_else(|| format!("point {} must be x,y", i + 1))?;
        let x: i32 = x
            .trim()
            .parse()
            .map_err(|_| format!("point {} has a bad x", i + 1))?;
        let y: i32 = y
            .trim()
            .parse()
            .map_err(|_| format!("point {} has a bad y", i + 1))?;
        points.push(TargetPoint {
            point: NaacPoint { x, y },
            interval,
            phase: Duration::from_millis(i as u64 * 10),
            button: MouseButton::Left,
        });
    }
    Ok(points)
}
pub(super) fn parse_synchronous(window: Hwnd) -> Result<(Vec<MouseButton>, Duration), String> {
    let text = get_text(window, ID_SYNC_BUTTONS);
    let interval = parse_ms(window, ID_SYNC_INTERVAL)?;
    let mut buttons = Vec::new();
    for token in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        buttons.push(parse_button_name(token)?);
    }
    if buttons.is_empty() {
        return Err("list at least one button: left, right, or middle".into());
    }
    Ok((buttons, interval))
}
pub(super) fn parse_point(text: &str) -> Result<NaacPoint, String> {
    let (x, y) = text
        .trim()
        .split_once(',')
        .ok_or_else(|| format!("\"{}\" must be x,y", text.trim()))?;
    let x: i32 = x
        .trim()
        .parse()
        .map_err(|_| "point has a bad x".to_string())?;
    let y: i32 = y
        .trim()
        .parse()
        .map_err(|_| "point has a bad y".to_string())?;
    Ok(NaacPoint { x, y })
}
pub(super) fn parse_curve(text: &str) -> Result<SlidingCurve, String> {
    let lower = text.trim().to_ascii_lowercase();
    if lower == "linear" {
        return Ok(SlidingCurve::Linear);
    }
    if let Some(rest) = lower.strip_prefix("bezier") {
        let rest = rest.trim_start_matches(':').trim();
        let curviness: f32 = if rest.is_empty() {
            0.3
        } else {
            rest.parse()
                .map_err(|_| "bad curviness value".to_string())?
        };
        return Ok(SlidingCurve::Bezier { curviness });
    }
    Err(format!(
        "unrecognized curve \"{lower}\" (use linear or bezier:0.3)"
    ))
}
/// Parses the Sliding Click mode's two combined fields: `"x,y -> x,y"` for the path, and
/// `"duration_ms,steps,curve[,button]"` for the rest. Two compact CSV-style fields instead of
/// six separate ones, matching the pattern Multipoint/Synchronous already use, so this mode
/// needed no new rows in the control window's layout.
pub(super) fn parse_sliding(
    window: Hwnd,
) -> Result<
    (
        NaacPoint,
        NaacPoint,
        Duration,
        usize,
        SlidingCurve,
        MouseButton,
    ),
    String,
> {
    let path_text = get_text(window, ID_SLIDE_PATH);
    let (start_text, end_text) = path_text
        .split_once("->")
        .ok_or_else(|| "path must look like \"x,y -> x,y\"".to_string())?;
    let start = parse_point(start_text)?;
    let end = parse_point(end_text)?;

    let params_text = get_text(window, ID_SLIDE_PARAMS);
    let parts: Vec<&str> = params_text.split(',').map(str::trim).collect();
    if parts.len() < 3 {
        return Err("params must be \"duration_ms,steps,curve[,button]\"".into());
    }

    let duration_ms: u64 = parts[0]
        .parse()
        .map_err(|_| "duration must be a positive whole number of ms".to_string())?;
    if duration_ms == 0 || duration_ms > 60_000 {
        return Err("duration must be from 1 to 60000 ms".into());
    }

    let steps: usize = parts[1]
        .parse()
        .map_err(|_| "steps must be a whole number".to_string())?;
    if steps > 10_000 {
        return Err("steps must be 10000 or fewer".into());
    }

    let curve = parse_curve(parts[2])?;
    let button = if parts.len() >= 4 {
        parse_button_name(parts[3])?
    } else {
        MouseButton::Left
    };

    Ok((
        start,
        end,
        Duration::from_millis(duration_ms),
        steps,
        curve,
        button,
    ))
}

// ---------- mode switching & About ----------

const MODE_CONTROL_IDS: &[i32] = &[
    ID_INTERVAL,
    ID_INTERVAL_UP,
    ID_INTERVAL_DOWN,
    ID_ACTION_SINGLE,
    ID_ACTION_DOUBLE,
    ID_FREE_RUN_UNCAPPED,
    ID_POINTER_STRATEGY,
    ID_MACRO_LOAD,
    ID_MACRO_RECORD,
    ID_MACRO_SAVE_AS,
    ID_REPLAY_RECORD,
    ID_MP_POINTS,
    ID_MP_INTERVAL,
    ID_SYNC_BUTTONS,
    ID_SYNC_INTERVAL,
    ID_LONG_BUTTON,
    ID_SLIDE_PATH,
    ID_SLIDE_PARAMS,
];

const SHARED_TARGET_HOTKEY_IDS: &[i32] = &[
    ID_TARGET_AUTO,
    ID_TARGET_SELECT,
    ID_TARGET_CLEAR,
    ID_HOTKEY_TOGGLE,
    ID_HOTKEY_PANIC,
];

pub(super) fn open_system(window: Hwnd) {
    if engine().is_running() {
        return;
    }
    ACTIVE_PANEL.store(PANEL_SYSTEM, Ordering::Release);
    refresh_autostart_state();
    for &id in MODE_CONTROL_IDS {
        set_visible(control(window, id), false);
    }
    for &id in ABOUT_WORKSPACE_IDS {
        set_visible(control(window, id), false);
    }
    for &id in SYSTEM_WORKSPACE_IDS {
        set_visible(control(window, id), true);
    }
    for &id in SHARED_TARGET_HOTKEY_IDS {
        set_visible(control(window, id), true);
    }
    sync_target_clear_enabled(window, true);
    set_status(
        window,
        "Configure system tray, Windows startup, and global shortcuts.",
    );
    redraw(window);
}

pub(super) fn open_about(window: Hwnd) {
    if engine().is_running() {
        return;
    }
    ACTIVE_PANEL.store(PANEL_ABOUT, Ordering::Release);
    for &id in MODE_CONTROL_IDS {
        set_visible(control(window, id), false);
    }
    for &id in SYSTEM_WORKSPACE_IDS {
        set_visible(control(window, id), false);
    }
    for &id in SHARED_TARGET_HOTKEY_IDS {
        set_visible(control(window, id), false);
    }
    for &id in ABOUT_WORKSPACE_IDS {
        set_visible(control(window, id), true);
    }
    set_status(window, "NotAnAutoclicker is free software under GNU GPLv3.");
    redraw(window);
}

// ---------- system tray & Windows startup ----------

fn fill_tray_tip(buf: &mut [u16; 128], text: &str) {
    buf.fill(0);
    for (slot, unit) in buf.iter_mut().take(127).zip(text.encode_utf16()) {
        *slot = unit;
    }
}

fn current_tray_state_code() -> i32 {
    if !engine().is_running() {
        0
    } else if engine().observable_run_state() == 2 {
        2
    } else {
        1
    }
}

fn tray_tooltip_for_state(state: i32) -> &'static str {
    match state {
        1 => "NotAnAutoclicker Studio — Running",
        2 => "NotAnAutoclicker Studio — Paused",
        _ => "NotAnAutoclicker Studio — Ready",
    }
}

pub(super) fn add_tray_icon(window: Hwnd, icon: isize) {
    if window == 0 || icon == 0 {
        return;
    }
    TRAY_ICON_HANDLE.store(icon as u64, Ordering::Release);
    let state = current_tray_state_code();
    let mut data = NotifyIconDataW {
        cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
        hwnd: window,
        uid: TRAY_UID,
        uflags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        callback_message: WM_TRAYICON,
        hicon: icon,
        sz_tip: [0u16; 128],
    };
    fill_tray_tip(&mut data.sz_tip, tray_tooltip_for_state(state));
    // SAFETY: data is fully initialized with cb_size matching NotifyIconDataW and live window/icon.
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } != 0 {
        TRAY_REGISTERED.store(true, Ordering::Release);
        LAST_TRAY_STATE.store(state, Ordering::Release);
    }
}

pub(super) fn readd_tray_icon(window: Hwnd) {
    let icon = TRAY_ICON_HANDLE.load(Ordering::Acquire) as isize;
    if icon != 0 {
        add_tray_icon(window, icon);
    }
}

pub(super) fn update_tray_tooltip(window: Hwnd) {
    if window == 0 || !TRAY_REGISTERED.load(Ordering::Acquire) {
        return;
    }
    let state = current_tray_state_code();
    if LAST_TRAY_STATE.swap(state, Ordering::AcqRel) == state {
        return;
    }
    let mut data = NotifyIconDataW {
        cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
        hwnd: window,
        uid: TRAY_UID,
        uflags: NIF_TIP,
        callback_message: 0,
        hicon: 0,
        sz_tip: [0u16; 128],
    };
    fill_tray_tip(&mut data.sz_tip, tray_tooltip_for_state(state));
    // SAFETY: data is fully initialized and references the registered tray icon on this HWND.
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

pub(super) fn remove_tray_icon(window: Hwnd) {
    if window == 0 || !TRAY_REGISTERED.swap(false, Ordering::AcqRel) {
        return;
    }
    let data = NotifyIconDataW {
        cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
        hwnd: window,
        uid: TRAY_UID,
        uflags: 0,
        callback_message: 0,
        hicon: 0,
        sz_tip: [0u16; 128],
    };
    // SAFETY: data is fully initialized and identifies the previously added tray icon.
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

pub(super) fn show_from_tray(window: Hwnd) {
    if window == 0 {
        return;
    }
    // SAFETY: window is a live top-level HWND owned by the UI thread.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        } else {
            ShowWindow(window, SW_SHOW);
        }
        SetForegroundWindow(window);
    }
    redraw(window);
}

pub(super) fn hide_to_tray(window: Hwnd) {
    if window == 0 {
        return;
    }
    cancel_target_selection(window);
    // SAFETY: window is a live top-level HWND; hiding preserves tray icon and global hotkeys.
    unsafe {
        ShowWindow(window, SW_HIDE);
    }
}

pub(super) fn toggle_window_visibility(window: Hwnd) {
    if window == 0 {
        return;
    }
    // SAFETY: window is live; IsWindowVisible checks whether Studio is currently shown.
    if unsafe { IsWindowVisible(window) != 0 } {
        hide_to_tray(window);
    } else {
        show_from_tray(window);
    }
}

pub(super) fn tray_exit(window: Hwnd) {
    ALLOW_CLOSE.store(true, Ordering::Release);
    if window != 0 {
        // SAFETY: window is a live top-level HWND on its owning thread.
        unsafe {
            DestroyWindow(window);
        }
    }
}

pub(super) fn show_tray_menu(window: Hwnd) {
    if window == 0 {
        return;
    }
    refresh_autostart_state();
    // SAFETY: CreatePopupMenu returns an owned HMENU destroyed unconditionally below.
    let menu = unsafe { CreatePopupMenu() };
    if menu == 0 {
        return;
    }
    // SAFETY: window is live; IsWindowVisible checks whether Studio is currently shown.
    let visible = unsafe { IsWindowVisible(window) != 0 };
    let show_label = wide(if visible {
        "Hide to Tray"
    } else {
        "Show Studio"
    });
    let toggle_label = wide(if engine().is_running() {
        "Stop"
    } else {
        "Start"
    });
    let min_tray_label = wide("Minimize to Tray on Close");
    let autostart_label = wide("Start with Windows");
    let exit_label = wide("Exit");

    let min_flags = MF_STRING | if minimize_to_tray() { MF_CHECKED } else { 0 };
    let auto_flags = MF_STRING | if autostart_enabled() { MF_CHECKED } else { 0 };

    // SAFETY: menu is live and all label buffers remain alive for each AppendMenuW call.
    unsafe {
        AppendMenuW(menu, MF_STRING, IDM_TRAY_SHOW as usize, show_label.as_ptr());
        AppendMenuW(
            menu,
            MF_STRING,
            IDM_TRAY_TOGGLE as usize,
            toggle_label.as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, core::ptr::null());
        AppendMenuW(
            menu,
            min_flags,
            IDM_TRAY_MIN_TO_TRAY as usize,
            min_tray_label.as_ptr(),
        );
        AppendMenuW(
            menu,
            auto_flags,
            IDM_TRAY_AUTOSTART as usize,
            autostart_label.as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, core::ptr::null());
        AppendMenuW(menu, MF_STRING, IDM_TRAY_EXIT as usize, exit_label.as_ptr());
    }

    let mut pt = WinPoint { x: 0, y: 0 };
    // SAFETY: pt is writable storage; SetForegroundWindow + TrackPopupMenu + WM_NULL follow MSDN
    // tray-menu dismissal requirements, and DestroyMenu releases menu immediately afterward.
    unsafe {
        GetCursorPos(&mut pt);
        SetForegroundWindow(window);
        TrackPopupMenu(
            menu,
            TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            window,
            core::ptr::null(),
        );
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

pub(super) fn refresh_autostart_state() -> bool {
    let enabled = query_autostart_registry();
    AUTOSTART_ENABLED.store(enabled, Ordering::Release);
    enabled
}

fn query_autostart_registry() -> bool {
    let subkey = wide(RUN_REG_SUBKEY);
    let value = wide(RUN_REG_VALUE);
    let mut hkey: isize = 0;
    // SAFETY: subkey is NUL-terminated UTF-16; hkey is closed before returning on success.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if opened != ERROR_SUCCESS || hkey == 0 {
        return false;
    }
    let mut kind: u32 = 0;
    let mut len: u32 = 0;
    // SAFETY: hkey is live; querying with null data buffer checks existence and size safely.
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            value.as_ptr(),
            core::ptr::null(),
            &mut kind,
            core::ptr::null_mut(),
            &mut len,
        )
    };
    // SAFETY: matches RegOpenKeyExW above.
    unsafe {
        RegCloseKey(hkey);
    }
    status == ERROR_SUCCESS && kind == REG_SZ && len > 2
}

fn write_autostart_registry(enabled: bool) -> Result<(), String> {
    let subkey = wide(RUN_REG_SUBKEY);
    let value = wide(RUN_REG_VALUE);
    let mut hkey: isize = 0;
    // SAFETY: subkey is NUL-terminated UTF-16; hkey is closed on every exit path below.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if opened != ERROR_SUCCESS || hkey == 0 {
        return Err(format!(
            "Windows registry key unavailable (error {opened})."
        ));
    }

    let outcome = if enabled {
        match std::env::current_exe() {
            Ok(exe) => {
                let cmd = wide(&format_autostart_command(&exe));
                let Some(byte_len) = cmd
                    .len()
                    .checked_mul(std::mem::size_of::<u16>())
                    .and_then(|n| u32::try_from(n).ok())
                else {
                    // SAFETY: closes hkey before returning error.
                    unsafe { RegCloseKey(hkey) };
                    return Err("executable path is too long for Windows startup entry.".into());
                };
                // SAFETY: hkey is live, value and cmd are NUL-terminated UTF-16 buffers, and
                // byte_len matches the exact byte size of cmd.
                let code = unsafe {
                    RegSetValueExW(
                        hkey,
                        value.as_ptr(),
                        0,
                        REG_SZ,
                        cmd.as_ptr() as *const u8,
                        byte_len,
                    )
                };
                if code == ERROR_SUCCESS {
                    Ok(())
                } else {
                    Err(format!("Could not enable Windows startup (error {code})."))
                }
            }
            Err(error) => Err(format!("Could not resolve executable path: {error}")),
        }
    } else {
        // SAFETY: hkey is live and value is NUL-terminated UTF-16.
        let code = unsafe { RegDeleteValueW(hkey, value.as_ptr()) };
        if code == ERROR_SUCCESS || code == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(format!("Could not disable Windows startup (error {code})."))
        }
    };

    // SAFETY: matches RegOpenKeyExW above.
    unsafe {
        RegCloseKey(hkey);
    }
    outcome
}

pub(super) fn toggle_minimize_to_tray(window: Hwnd) {
    let next = !MINIMIZE_TO_TRAY.fetch_xor(true, Ordering::AcqRel);
    apply_settings(window);
    set_status(
        window,
        if next {
            "Minimize to tray enabled — closing keeps NAAC in the tray."
        } else {
            "Minimize to tray disabled — closing exits NAAC."
        },
    );
    redraw(window);
}

pub(super) fn toggle_autostart(window: Hwnd) {
    let next = !autostart_enabled();
    match write_autostart_registry(next) {
        Ok(()) => {
            AUTOSTART_ENABLED.store(next, Ordering::Release);
            set_status(
                window,
                if next {
                    "Start with Windows enabled (launches hidden in system tray)."
                } else {
                    "Start with Windows disabled."
                },
            );
        }
        Err(error) => {
            refresh_autostart_state();
            set_status(window, &error);
        }
    }
    redraw(window);
}

pub(super) fn about_link_for_id(id: i32) -> Option<(&'static str, &'static str)> {
    match id {
        ID_ABOUT_WEBSITE => Some(("protoncracker.com", "https://protoncracker.com/")),
        ID_ABOUT_GITHUB => Some((
            "GitHub repository",
            "https://github.com/Protoncracker/NotAnAutoclicker",
        )),
        ID_ABOUT_DISCORD => Some(("Discord community", "https://discord.gg/wuYvh4cEUH")),
        ID_ABOUT_SPONSORS => Some((
            "GitHub Sponsors",
            "https://github.com/sponsors/protoncracker",
        )),
        ID_ABOUT_PATREON => Some(("Patreon", "https://www.patreon.com/protoncracker")),
        ID_ABOUT_KOFI => Some(("Ko-fi", "https://ko-fi.com/protoncracker")),
        ID_ABOUT_COFFEE => Some((
            "Buy Me a Coffee",
            "https://www.buymeacoffee.com/protoncracker",
        )),
        ID_ABOUT_PAYPAL => Some(("PayPal", "https://paypal.me/protoncracker")),
        ID_ABOUT_MONERO => Some(("Monero", "https://protoncracker.com/monero")),
        ID_ABOUT_DONATE_HUB => Some((
            "protoncracker.com/donate",
            "https://protoncracker.com/donate",
        )),
        _ => None,
    }
}

pub(super) fn open_about_link(window: Hwnd, id: i32) {
    let Some((label, url)) = about_link_for_id(id) else {
        return;
    };
    let op = wide("open");
    let target = wide(url);
    // SAFETY: window is a live HWND; op and target are NUL-terminated UTF-16 buffers containing
    // compile-time static HTTPS URLs only, with null parameters/directory.
    let result = unsafe {
        ShellExecuteW(
            window,
            op.as_ptr(),
            target.as_ptr(),
            core::ptr::null(),
            core::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result > 32 {
        set_status(window, &format!("Opened {label} in your browser."));
    } else {
        set_status(
            window,
            &format!("Could not open {label} in the default browser."),
        );
    }
}

pub(super) fn copy_pix_key(window: Hwnd) {
    if copy_unicode_to_clipboard(window, PIX_KEY_EMAIL) {
        if let Ok(mut until) = PIX_COPIED_UNTIL.get_or_init(|| Mutex::new(None)).lock() {
            *until = Some(std::time::Instant::now() + Duration::from_secs(2));
        }
        set_status(
            window,
            &format!("Pix key copied to clipboard ({PIX_KEY_EMAIL})."),
        );
    } else {
        set_status(window, "Could not copy Pix key to the clipboard.");
    }
    redraw(window);
}

fn copy_unicode_to_clipboard(window: Hwnd, text: &str) -> bool {
    let utf16 = wide(text);
    let Some(byte_len) = utf16.len().checked_mul(std::mem::size_of::<u16>()) else {
        return false;
    };
    // SAFETY: GMEM_MOVEABLE is required by SetClipboardData; failure returns 0.
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) };
    if hmem == 0 {
        return false;
    }
    // SAFETY: hmem is a live moveable allocation of byte_len bytes.
    let dst = unsafe { GlobalLock(hmem) } as *mut u16;
    if dst.is_null() {
        // SAFETY: GlobalLock failed so we still own hmem and must free it.
        unsafe { GlobalFree(hmem) };
        return false;
    }
    // SAFETY: dst points to byte_len writable bytes (>= utf16.len() u16 elements) and does not
    // overlap with utf16.
    unsafe {
        core::ptr::copy_nonoverlapping(utf16.as_ptr(), dst, utf16.len());
        GlobalUnlock(hmem);
    }
    // SAFETY: window is the live UI HWND owning this message thread.
    if unsafe { OpenClipboard(window) } == 0 {
        // SAFETY: OpenClipboard failed; hmem was never handed to the OS.
        unsafe { GlobalFree(hmem) };
        return false;
    }
    // SAFETY: clipboard is currently open on this thread.
    unsafe { EmptyClipboard() };
    // SAFETY: clipboard is open and hmem holds a NUL-terminated UTF-16 buffer.
    let placed = unsafe { SetClipboardData(CF_UNICODETEXT, hmem) };
    // SAFETY: matches the successful OpenClipboard call above.
    unsafe { CloseClipboard() };
    if placed == 0 {
        // SAFETY: SetClipboardData failed, so ownership of hmem remained with us.
        unsafe { GlobalFree(hmem) };
        return false;
    }
    true
}

fn show_mode_controls(window: Hwnd, mode: &ClickMode) {
    ACTIVE_PANEL.store(PANEL_MODE, Ordering::Release);
    for &id in ABOUT_WORKSPACE_IDS {
        set_visible(control(window, id), false);
    }
    for &id in SYSTEM_WORKSPACE_IDS {
        set_visible(control(window, id), false);
    }
    for &id in SHARED_TARGET_HOTKEY_IDS {
        set_visible(control(window, id), true);
    }
    for &id in MODE_CONTROL_IDS {
        set_visible(control(window, id), false);
    }

    match mode {
        ClickMode::FreeRun => {
            for id in [
                ID_INTERVAL,
                ID_INTERVAL_UP,
                ID_INTERVAL_DOWN,
                ID_ACTION_SINGLE,
                ID_ACTION_DOUBLE,
                ID_FREE_RUN_UNCAPPED,
                ID_POINTER_STRATEGY,
            ] {
                set_visible(control(window, id), true);
            }
            set_interval_enabled(window, true);
        }
        ClickMode::Macro => {
            set_visible(control(window, ID_MACRO_LOAD), true);
            set_visible(control(window, ID_MACRO_RECORD), true);
            set_visible(control(window, ID_MACRO_SAVE_AS), true);
        }
        ClickMode::Replay => {
            set_visible(control(window, ID_REPLAY_RECORD), true);
        }
        ClickMode::Multipoint => {
            set_visible(control(window, ID_MP_POINTS), true);
            set_visible(control(window, ID_MP_INTERVAL), true);
        }
        ClickMode::Synchronous => {
            set_visible(control(window, ID_SYNC_BUTTONS), true);
            set_visible(control(window, ID_SYNC_INTERVAL), true);
        }
        ClickMode::LongClick => {
            set_visible(control(window, ID_LONG_BUTTON), true);
        }
        ClickMode::SlidingClick => {
            set_visible(control(window, ID_SLIDE_PATH), true);
            set_visible(control(window, ID_SLIDE_PARAMS), true);
        }
    }
}

pub(super) fn select_mode(window: Hwnd, mode: ClickMode) {
    if engine().is_running() {
        engine().stop();
    }
    set_active_mode(mode.clone());
    set_text(window, ID_TOGGLE, "Start");
    show_mode_controls(window, &mode);

    let status = match mode {
        ClickMode::Macro => {
            if loaded_macro().is_some() {
                "Macro loaded. Press Start to run it on loop.".to_string()
            } else {
                "No macro yet — Load an existing one or Record New.".to_string()
            }
        }
        ClickMode::Replay => {
            if last_recording().is_some() {
                "Recording ready. Press Start to play it back.".to_string()
            } else {
                "Nothing recorded yet. Press Record.".to_string()
            }
        }
        ClickMode::SlidingClick => {
            "Enter a path and params, then press Start to run the drag once.".to_string()
        }
        _ => "Ready.".to_string(),
    };
    set_status(window, &status);
    sync_target_clear_enabled(window, !engine().is_running());
    redraw(window);
}

// ---------- Macro / Replay recording actions ----------

/// Builds a `NAAC1` filter string for the file dialogs: null-separated pairs, double-null
/// terminated. `wide()` can't produce this (it appends one trailing null, not the embedded
/// ones a multi-entry filter needs), so it's assembled directly.
pub(super) fn macro_filter() -> Vec<u16> {
    let mut filter = Vec::new();
    for part in [
        "NotAnAutoclicker Macro (*.naac)",
        "*.naac",
        "All Files (*.*)",
        "*.*",
    ] {
        filter.extend(part.encode_utf16());
        filter.push(0);
    }
    filter.push(0);
    filter
}

/// Shows the standard Open dialog filtered to `.naac` files. Returns `None` on cancel — the
/// caller leaves the current status untouched rather than treating a cancel as an error.
pub(super) fn pick_macro_open(window: Hwnd) -> Option<PathBuf> {
    let filter = macro_filter();
    let title = wide("Load Macro");
    let def_ext = wide("naac");
    let mut file_buf = [0u16; 260];
    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: window,
        h_instance: 0,
        lpstr_filter: filter.as_ptr(),
        lpstr_custom_filter: std::ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: file_buf.len() as u32,
        lpstr_file_title: std::ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: std::ptr::null(),
        lpstr_title: title.as_ptr(),
        flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: def_ext.as_ptr(),
        l_cust_data: 0,
        lpfn_hook: 0,
        lp_template_name: std::ptr::null(),
        pv_reserved: 0,
        dw_reserved: 0,
        flags_ex: 0,
    };
    // SAFETY: ofn points to a fully initialized structure whose referenced UTF-16 buffers all
    // remain live and sized as declared for the modal call.
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let len = file_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(file_buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..len])))
}

/// Shows the standard Save dialog filtered to `.naac` files. `OFN_OVERWRITEPROMPT` asks the OS
/// to confirm before clobbering an existing file, so this never silently replaces one.
pub(super) fn pick_macro_save(window: Hwnd) -> Option<PathBuf> {
    let filter = macro_filter();
    let title = wide("Save Macro As");
    let def_ext = wide("naac");
    let mut file_buf = [0u16; 260];
    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: window,
        h_instance: 0,
        lpstr_filter: filter.as_ptr(),
        lpstr_custom_filter: std::ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: file_buf.len() as u32,
        lpstr_file_title: std::ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: std::ptr::null(),
        lpstr_title: title.as_ptr(),
        flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: def_ext.as_ptr(),
        l_cust_data: 0,
        lpfn_hook: 0,
        lp_template_name: std::ptr::null(),
        pv_reserved: 0,
        dw_reserved: 0,
        flags_ex: 0,
    };
    // SAFETY: ofn and every buffer it references remain valid and writable as declared for the
    // duration of the synchronous modal dialog.
    if unsafe { GetSaveFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let len = file_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(file_buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..len])))
}

pub(super) fn macro_load(window: Hwnd) {
    let Some(path) = pick_macro_open(window) else {
        return;
    };
    match macro_engine::load_macro(&path) {
        Ok(m) => {
            let n = m.steps.len();
            set_loaded_macro(Some(m));
            set_status(window, &format!("Loaded macro: {n} steps."));
        }
        Err(error) => set_status(window, &format!("Could not load that macro: {error}")),
    }
    redraw(window);
}

pub(super) fn macro_save_as(window: Hwnd) {
    let Some(macro_) = loaded_macro() else {
        set_status(window, "Load or record a macro first.");
        redraw(window);
        return;
    };
    let Some(path) = pick_macro_save(window) else {
        return;
    };
    match macro_engine::save_macro(&path, &macro_) {
        Ok(()) => set_status(window, "Macro saved."),
        Err(error) => set_status(window, &format!("Could not save: {error}")),
    }
    redraw(window);
}

/// Appends a warning when the capture queue overflowed, so a recording with holes in it is
/// never presented as complete.
pub(super) fn gap_note() -> String {
    match recorder::windows::dropped_events() {
        0 => String::new(),
        n => format!(" Warning: {n} events were dropped, so the timing has gaps."),
    }
}

pub(super) fn macro_toggle_record(window: Hwnd) {
    if recorder::windows::is_recording() {
        let recording = recorder::windows::end_recording();
        let note = gap_note();
        let macro_ = macro_engine::from_recording(&recording);
        let n = macro_.steps.len();
        let status = match std::fs::create_dir_all(macros_dir())
            .map_err(|e| e.to_string())
            .and_then(|()| {
                macro_engine::save_macro(&default_macro_path(), &macro_)
                    .map_err(|e| format!("{e:?}"))
            }) {
            Ok(()) => format!("Captured {n} steps and saved as the macro.{note}"),
            Err(error) => format!("Captured {n} steps but could not save them: {error}"),
        };
        set_loaded_macro(Some(macro_));
        set_status(window, &status);
    } else {
        match recorder::windows::begin_recording() {
            Ok(()) => set_status(
                window,
                "Recording mouse and keyboard... then press Stop Recording.",
            ),
            Err(e) => set_status(window, &e),
        }
    }
    redraw(window);
}

pub(super) fn replay_toggle_record(window: Hwnd) {
    if recorder::windows::is_recording() {
        let recording = recorder::windows::end_recording();
        let note = gap_note();
        let n = recording.events.len();
        set_last_recording(Some(recording));
        set_status(
            window,
            &format!("Captured {n} events. Press Start to play them back.{note}"),
        );
    } else {
        match recorder::windows::begin_recording() {
            Ok(()) => set_status(
                window,
                "Recording mouse and keyboard... then press Stop Recording.",
            ),
            Err(e) => set_status(window, &e),
        }
    }
    redraw(window);
}

// ---------- settings: hotkeys + target ----------

pub(super) fn load_settings() -> (String, String, String, Option<String>) {
    match Config::load(&settings_path()) {
        Ok(cfg) => {
            if let Some(raw) = cfg.get(SETTINGS_KEY_MINIMIZE_TO_TRAY) {
                MINIMIZE_TO_TRAY.store(
                    !matches!(
                        raw.trim().to_ascii_lowercase().as_str(),
                        "false" | "0" | "off"
                    ),
                    Ordering::Release,
                );
            }
            match crate::settings::AppSettings::from_config(&cfg) {
                Ok(settings) => (
                    settings.toggle.to_string(),
                    settings.emergency.to_string(),
                    target::format_target(&settings.legacy_target),
                    None,
                ),
                Err(error) => (
                    "F6".to_string(),
                    "Ctrl+Shift+F12".to_string(),
                    String::new(),
                    Some(format!(
                        "Settings were not loaded and were preserved: {error}"
                    )),
                ),
            }
        }
        Err(error) => (
            "F6".to_string(),
            "Ctrl+Shift+F12".to_string(),
            String::new(),
            settings_path()
                .exists()
                .then(|| format!("Settings were not loaded and were preserved: {error:?}")),
        ),
    }
}

pub(super) fn panic_thread_cell() -> &'static Mutex<Option<PanicThread>> {
    PANIC_THREAD.get_or_init(|| Mutex::new(None))
}

/// Registers both candidates before retiring either working shortcut. This makes shortcut
/// application one transaction across the window-owned toggle and thread-owned emergency key.
pub(super) fn replace_hotkeys_transactional(
    window: Hwnd,
    tm: u32,
    tk: u32,
    pm: u32,
    pk: u32,
) -> bool {
    let Ok(mut panic_guard) = panic_thread_cell().lock() else {
        return false;
    };
    let panic_packed = ((pm as u64) << 32) | pk as u64;
    let panic_candidate = if CURRENT_PANIC_CHORD.load(Ordering::Acquire) == panic_packed {
        None
    } else {
        match panic_thread::spawn(Arc::clone(engine()), pm, pk) {
            Ok(candidate) => Some(candidate),
            Err(_) => return false,
        }
    };

    let toggle_packed = ((tm as u64) << 32) | tk as u64;
    let old_toggle_id = CURRENT_TOGGLE_ID.load(Ordering::Acquire);
    let toggle_candidate = if CURRENT_TOGGLE_CHORD.load(Ordering::Acquire) == toggle_packed {
        None
    } else {
        let id = if old_toggle_id == HOTKEY_TOGGLE {
            HOTKEY_TOGGLE_ALT
        } else {
            HOTKEY_TOGGLE
        };
        // SAFETY: window is the live UI HWND, id is one of two process-owned IDs, and the chord
        // was parsed and validated before this registration attempt.
        if unsafe { RegisterHotKey(window, id, tm | MOD_NOREPEAT, tk) } == 0 {
            if let Some(candidate) = panic_candidate {
                candidate.shutdown();
            }
            return false;
        }
        Some(id)
    };

    if let Some(id) = toggle_candidate {
        if CURRENT_TOGGLE_CHORD.load(Ordering::Acquire) != 0 {
            // SAFETY: old_toggle_id names the previously successful registration on this HWND;
            // ownership is replaced only after the new chord registered successfully.
            unsafe { UnregisterHotKey(window, old_toggle_id) };
        }
        CURRENT_TOGGLE_ID.store(id, Ordering::Release);
        CURRENT_TOGGLE_CHORD.store(toggle_packed, Ordering::Release);
    }
    let old_panic = panic_candidate.and_then(|candidate| {
        CURRENT_PANIC_CHORD.store(panic_packed, Ordering::Release);
        panic_guard.replace(candidate)
    });
    drop(panic_guard);
    if let Some(old) = old_panic {
        old.shutdown();
    }
    true
}

pub(super) fn apply_settings(window: Hwnd) {
    let toggle_text = get_text(window, ID_HOTKEY_TOGGLE);
    let panic_text = get_text(window, ID_HOTKEY_PANIC);
    let target = engine().target();

    let parsed = hotkeys::parse(&toggle_text).and_then(|toggle| {
        let panic = hotkeys::parse(&panic_text)?;
        Ok((toggle, panic))
    });

    match parsed {
        Ok(((tm, tk), (pm, pk))) => {
            let toggle_chord = hotkeys::HotkeyChord::new(tm, tk).expect("parsed hotkey is valid");
            let panic_chord = hotkeys::HotkeyChord::new(pm, pk).expect("parsed hotkey is valid");
            if let Err(error) = hotkeys::validate_distinct(toggle_chord, panic_chord) {
                set_status(window, &format!("Couldn't apply settings: {error}"));
                return;
            }
            if !replace_hotkeys_transactional(window, tm, tk, pm, pk) {
                set_status(
                    window,
                    "Shortcut unavailable. Previous working shortcuts were kept.",
                );
                return;
            }

            engine().set_target(target.clone());

            let path = settings_path();
            let mut cfg = match Config::load(&path) {
                Ok(cfg) => {
                    if let Err(error) = crate::settings::AppSettings::from_config(&cfg) {
                        set_status(window,&format!("Settings applied, but the existing settings file was preserved: {error}"));
                        return;
                    }
                    cfg
                }
                Err(_) if !path.exists() => Config::default(),
                Err(error) => {
                    set_status(window,&format!("Settings applied, but the existing settings file is invalid and was preserved: {error:?}"));
                    return;
                }
            };
            cfg.set("hotkey.toggle", hotkeys::format(tm, tk));
            cfg.set("hotkey.panic", hotkeys::format(pm, pk));
            cfg.set("target.spec", target::format_target(&target));
            sync_target_clear_enabled(window, !engine().is_running());
            cfg.set(
                "settings.version",
                crate::settings::SETTINGS_VERSION.to_string(),
            );
            cfg.set(
                SETTINGS_KEY_MINIMIZE_TO_TRAY,
                if minimize_to_tray() { "true" } else { "false" },
            );
            cfg.set(
                "pointer.free_run",
                if POINTER_INDEPENDENT.load(Ordering::Acquire) {
                    "independent_pen"
                } else {
                    "physical_cursor"
                },
            );
            if let Some(binding) = target_binding() {
                cfg.set("target.mode", "selected");
                cfg.set("target.client_x", binding.anchor.client_point.x.to_string());
                cfg.set("target.client_y", binding.anchor.client_point.y.to_string());
                cfg.set(
                    "target.reference_width",
                    binding.anchor.reference_size.width.to_string(),
                );
                cfg.set(
                    "target.reference_height",
                    binding.anchor.reference_size.height.to_string(),
                );
            } else {
                cfg.set(
                    "target.mode",
                    if AUTO_DETECT_PENDING.load(Ordering::Acquire) {
                        "auto"
                    } else {
                        "anywhere"
                    },
                );
                for key in [
                    "target.client_x",
                    "target.client_y",
                    "target.reference_width",
                    "target.reference_height",
                ] {
                    cfg.remove(key);
                }
            }
            let save_result = match path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => {
                    std::fs::create_dir_all(parent).and_then(|()| cfg.save(&path))
                }
                _ => cfg.save(&path),
            };
            match save_result {
                Ok(()) => set_status(window, "Settings updated and saved."),
                Err(error) => {
                    set_status(window, &format!("Settings applied, but not saved: {error}"))
                }
            }
        }
        Err(error) => set_status(window, &format!("Couldn't apply settings: {error}")),
    }
}

pub(super) fn begin_hotkey_capture(window: Hwnd, slot: i32) {
    engine().stop();
    CAPTURE_SLOT.store(slot, Ordering::Release);
    set_status(
        window,
        "Press the new shortcut. Escape cancels; held keys do not repeat.",
    );
    // SAFETY: window is the live top-level UI HWND on its owning message-loop thread.
    unsafe { SetFocus(window) };
    redraw(window);
}

pub(super) fn captured_modifiers() -> u32 {
    let down = |vk| {
        // SAFETY: GetKeyState takes a numeric virtual-key code and has no pointer arguments.
        (unsafe { GetKeyState(vk) }) < 0
    };
    let mut m = 0;
    if down(0x11) {
        m |= hotkeys::MOD_CONTROL
    }
    if down(0x10) {
        m |= hotkeys::MOD_SHIFT
    }
    if down(0x12) {
        m |= hotkeys::MOD_ALT
    }
    if down(0x5B) || down(0x5C) {
        m |= hotkeys::MOD_WIN
    }
    m
}
pub(super) fn is_modifier_vk(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}
pub(super) fn handle_hotkey_capture(window: Hwnd, vk: u32, lparam: Lparam) -> bool {
    let slot = CAPTURE_SLOT.load(Ordering::Acquire);
    if slot == 0 {
        return false;
    }
    if vk == 0x1B {
        CAPTURE_SLOT.store(0, Ordering::Release);
        set_status(
            window,
            "Shortcut capture cancelled; previous shortcut kept.",
        );
        return true;
    }
    if is_modifier_vk(vk) || (lparam as usize & (1 << 30)) != 0 {
        return true;
    }
    let Ok(chord) = hotkeys::HotkeyChord::new(captured_modifiers(), vk) else {
        return true;
    };
    set_text(window, slot, &chord.to_string());
    CAPTURE_SLOT.store(0, Ordering::Release);
    apply_settings(window);
    true
}

pub(super) fn target_binding() -> Option<TargetBinding> {
    TARGET_BINDING
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|v| v.clone())
}
pub(super) fn commit_target(window: Hwnd, binding: TargetBinding) {
    let summary = format!("process:{}", binding.identity.process_name);
    if let Ok(mut value) = TARGET_BINDING.get_or_init(|| Mutex::new(None)).lock() {
        *value = Some(binding.clone());
    }
    engine().set_target(Some(crate::types::TargetSpec::ForegroundProcess(
        binding.identity.process_name.clone(),
    )));
    set_text(window, ID_TARGET_SPEC, &summary);
    AUTO_DETECT_PENDING.store(false, Ordering::Release);
    set_status(
        window,
        &format!(
            "Target ready: {} at {}, {}.",
            binding.identity.process_name,
            binding.anchor.client_point.x,
            binding.anchor.client_point.y
        ),
    );
    apply_settings(window);
}
pub(super) fn capture_external_target(window: Hwnd) -> bool {
    match target::windows::capture_foreground(window) {
        Ok(binding) => {
            commit_target(window, binding);
            true
        }
        Err(error) => {
            set_status(window, &format!("Target not captured: {error}"));
            false
        }
    }
}
pub(super) fn begin_auto_detect(window: Hwnd) {
    engine().stop();
    AUTO_DETECT_PENDING.store(true, Ordering::Release);
    set_status(window,"Auto-detect armed. Press the toggle shortcut over the target, or press Start for a 3-second countdown.");
}
pub(super) fn begin_target_selection(window: Hwnd) {
    engine().stop();
    SELECTING_TARGET.store(true, Ordering::Release);
    // SAFETY: window is the live UI HWND on the owning thread; capture is released on every
    // selection terminal path and Win32 safely replaces any prior capture.
    unsafe { SetCapture(window) };
    update_selection_outline(window);
    set_status(
        window,
        "Selection active: hold and drag onto a point in another application. Escape cancels.",
    );
}
pub(super) fn cancel_target_selection(window: Hwnd) {
    if SELECTING_TARGET.swap(false, Ordering::AcqRel) {
        clear_selection_outline();
        // SAFETY: called on the capture-owning UI thread; ReleaseCapture is also safe if capture
        // was already lost and reports failure without invalid memory access.
        unsafe { ReleaseCapture() };
        set_status(window, "Target selection cancelled; previous target kept.");
    }
}
pub(super) fn finish_target_selection(window: Hwnd) {
    if !SELECTING_TARGET.swap(false, Ordering::AcqRel) {
        return;
    }
    clear_selection_outline();
    // SAFETY: called on the capture-owning UI thread after atomically ending selection.
    unsafe { ReleaseCapture() };
    let mut point = WinPoint { x: 0, y: 0 };
    // SAFETY: point is valid writable WinPoint storage for the synchronous call.
    if unsafe { GetCursorPos(&mut point) } == 0 {
        set_status(
            window,
            "Target selection failed: could not read the cursor position.",
        );
        return;
    }
    match target::windows::capture_at_screen_point(
        window,
        NaacPoint {
            x: point.x,
            y: point.y,
        },
    ) {
        Ok(binding) => commit_target(window, binding),
        Err(error) => set_status(window, &format!("Target selection failed: {error}")),
    }
}
pub(super) fn draw_selection_outline(rect: Rect) {
    // SAFETY: HWND zero requests the screen DC and transfers one matching ReleaseDC obligation.
    let dc = unsafe { GetDC(0) };
    if dc != 0 {
        // SAFETY: dc is live, rect is initialized and borrowed only for DrawFocusRect, and the
        // screen DC is released exactly once before leaving the branch.
        unsafe {
            DrawFocusRect(dc, &rect);
            ReleaseDC(0, dc);
        }
    }
}
pub(super) fn clear_selection_outline() {
    if let Ok(mut outline) = SELECTION_OUTLINE.get_or_init(|| Mutex::new(None)).lock() {
        if let Some(previous) = outline.take() {
            draw_selection_outline(previous);
        }
    }
}
pub(super) fn update_selection_outline(app_window: Hwnd) {
    let mut point = WinPoint { x: 0, y: 0 };
    // SAFETY: point is valid writable WinPoint storage for the synchronous call.
    if unsafe { GetCursorPos(&mut point) } == 0 {
        return;
    }
    // SAFETY: point is passed by value; the returned candidate and app_window are opaque HWNDs
    // accepted by GetAncestor, with GA_ROOT represented by documented value 2.
    let (root, app_root) = unsafe {
        (
            GetAncestor(WindowFromPoint(point), 2),
            GetAncestor(app_window, 2),
        )
    };
    let mut candidate = None;
    if root != 0 && root != app_root {
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: root is a nonzero external root candidate and rect is writable storage.
        if unsafe { GetWindowRect(root, &mut rect) } != 0 {
            candidate = Some(rect);
        }
    }
    if let Ok(mut outline) = SELECTION_OUTLINE.get_or_init(|| Mutex::new(None)).lock() {
        if *outline == candidate {
            return;
        }
        if let Some(previous) = outline.take() {
            draw_selection_outline(previous);
        }
        if let Some(rect) = candidate {
            draw_selection_outline(rect);
            *outline = Some(rect);
        }
    }
}
pub(super) fn clear_target(window: Hwnd) {
    engine().stop();
    if let Ok(mut value) = TARGET_BINDING.get_or_init(|| Mutex::new(None)).lock() {
        *value = None;
    }
    engine().set_target(None);
    POINTER_INDEPENDENT.store(false, Ordering::Release);
    AUTO_DETECT_PENDING.store(false, Ordering::Release);
    set_text(window, ID_TARGET_SPEC, "");
    set_text(window, ID_POINTER_STRATEGY, "Physical cursor");
    set_status(window, "Target cleared. Physical cursor mode is active.");
    sync_target_clear_enabled(window, true);
    apply_settings(window);
    redraw(window);
}
pub(super) fn toggle_pointer_strategy(window: Hwnd) {
    if POINTER_INDEPENDENT.load(Ordering::Acquire) {
        POINTER_INDEPENDENT.store(false, Ordering::Release);
        set_text(window, ID_POINTER_STRATEGY, "Physical cursor");
        set_status(window, "Physical cursor mode selected.");
        apply_settings(window);
        return;
    }
    if target_binding().is_none() {
        set_status(
            window,
            "Select or auto-detect a target point before enabling Independent pen.",
        );
        return;
    }
    match SendInputBackend.targeted_pointer_capability() {
        IndependentPointerCapability::AvailableUnverified
        | IndependentPointerCapability::VerifiedThisBuild => {
            POINTER_INDEPENDENT.store(true, Ordering::Release);
            set_text(window, ID_POINTER_STRATEGY, "Independent pen (available)");
            set_status(
                window,
                "Independent pen is available but browser verification is still required.",
            );
            apply_settings(window)
        }
        IndependentPointerCapability::UnsupportedOs => set_status(
            window,
            "Independent pen is unsupported on this Windows version.",
        ),
        IndependentPointerCapability::DeviceCreationFailed { os_code } => set_status(
            window,
            &format!("Independent pen unavailable: Windows error {os_code}."),
        ),
        IndependentPointerCapability::Unknown => {
            set_status(window, "Independent pen capability is not known yet.")
        }
    }
}

pub(super) fn start_auto_detect_countdown(window: Hwnd) {
    if let Ok(mut deadline) = AUTO_DETECT_DEADLINE.get_or_init(|| Mutex::new(None)).lock() {
        *deadline = Some(std::time::Instant::now() + Duration::from_secs(3));
    }
    set_status(
        window,
        "Auto-detect in 3 seconds. Switch to the target and place the cursor.",
    );
}

pub(super) fn sync_target_clear_enabled(window: Hwnd, configuration_enabled: bool) {
    let has_target = target_binding().is_some() || engine().target().is_some();
    // SAFETY: ID_TARGET_CLEAR is a process-owned button child HWND.
    unsafe {
        EnableWindow(
            control(window, ID_TARGET_CLEAR),
            (configuration_enabled && has_target) as i32,
        );
    }
}

pub(super) fn set_configuration_enabled(window: Hwnd, enabled: bool) {
    for id in [
        ID_INTERVAL,
        ID_INTERVAL_UP,
        ID_INTERVAL_DOWN,
        ID_ACTION_SINGLE,
        ID_ACTION_DOUBLE,
        ID_FREE_RUN_UNCAPPED,
        ID_HOTKEY_TOGGLE,
        ID_HOTKEY_PANIC,
        ID_TARGET_AUTO,
        ID_TARGET_SELECT,
        ID_POINTER_STRATEGY,
        ID_MODE_FREE,
        ID_MODE_MACRO,
        ID_MODE_REPLAY,
        ID_MODE_MP,
        ID_MODE_SYNC,
        ID_MODE_LONG,
        ID_MODE_SLIDE,
        ID_TAB_SYSTEM,
        ID_TAB_ABOUT,
    ] {
        // SAFETY: control returns a child HWND (or zero, which EnableWindow rejects safely); this
        // executes on the owning UI thread and passes a normalized BOOL value.
        unsafe { EnableWindow(control(window, id), enabled as i32) };
    }
    sync_target_clear_enabled(window, enabled);
    set_interval_enabled(window, enabled);
}

fn set_interval_enabled(window: Hwnd, configuration_enabled: bool) {
    let enabled = configuration_enabled && !FREE_RUN_UNCAPPED.load(Ordering::Acquire);
    for id in [ID_INTERVAL, ID_INTERVAL_UP, ID_INTERVAL_DOWN] {
        // SAFETY: id names an interval child control owned by this UI thread.
        unsafe { EnableWindow(control(window, id), enabled as i32) };
    }
}

pub(super) fn set_free_run_double(window: Hwnd, double: bool) {
    if engine().is_running() || active_mode() != ClickMode::FreeRun {
        return;
    }
    FREE_RUN_DOUBLE.store(double, Ordering::Release);
    engine().set_double_click(double);
    set_status(
        window,
        if double {
            "Click action set to Double (two clicks per interval)."
        } else {
            "Click action set to Single."
        },
    );
    redraw(window);
}

pub(super) fn adjust_interval(window: Hwnd, delta: i32) {
    if engine().is_running() || uncapped_enabled() || active_mode() != ClickMode::FreeRun {
        return;
    }
    let current = get_text(window, ID_INTERVAL)
        .trim()
        .parse::<i64>()
        .unwrap_or(10);
    let next = (current + i64::from(delta)).clamp(1, 60_000);
    set_text(window, ID_INTERVAL, &next.to_string());
    redraw(window);
}

pub(super) fn toggle_free_run_uncapped(window: Hwnd) {
    if engine().is_running() || active_mode() != ClickMode::FreeRun {
        return;
    }
    let uncapped = !FREE_RUN_UNCAPPED.fetch_xor(true, Ordering::AcqRel);
    let text = if uncapped {
        "Uncapped: On"
    } else {
        "Uncapped: Off"
    };
    set_text(window, ID_FREE_RUN_UNCAPPED, text);
    set_interval_enabled(window, true);
    set_status(
        window,
        if uncapped {
            "Uncapped Free Run enabled. Windows and this PC set the limit."
        } else {
            "Uncapped Free Run disabled. The interval controls timing."
        },
    );
    redraw(window);
}
pub(super) fn pause_status(reason: crate::types::TargetPauseReason) -> &'static str {
    match reason {
        crate::types::TargetPauseReason::Closed => "Paused: selected window was closed.",
        crate::types::TargetPauseReason::RecycledWindow => {
            "Paused: selected window identity changed."
        }
        crate::types::TargetPauseReason::NotForeground => {
            "Paused: selected window is not foreground."
        }
        crate::types::TargetPauseReason::Minimized => "Paused: selected window is minimized.",
        crate::types::TargetPauseReason::PointOutsideClient => {
            "Paused: selected point is outside the client area."
        }
        crate::types::TargetPauseReason::PointCovered => {
            "Paused: another window covers the selected point."
        }
        crate::types::TargetPauseReason::InspectionDenied => {
            "Paused: Windows denied target inspection."
        }
    }
}

// ---------- Start/Stop ----------

/// Reports the outcome of a stop honestly: if the engine could not get a release accepted, a
/// button or key may still physically be down and saying "all released" would be a lie.
pub(super) fn stop_status() -> &'static str {
    if engine().release_failed() {
        "Stopped, but Windows rejected a release — press Stop again or check the target window."
    } else {
        "Stopped. Everything held has been released."
    }
}

fn start_free_run(eng: &Arc<Engine<SendInputBackend>>, interval: Duration) -> Result<(), String> {
    eng.set_free_run_interval(interval)
        .map_err(str::to_string)?;
    eng.set_double_click(FREE_RUN_DOUBLE.load(Ordering::Acquire));
    if POINTER_INDEPENDENT.load(Ordering::Acquire) {
        let binding = target_binding()
            .ok_or_else(|| "Independent pen requires a selected target point.".to_string())?;
        match SendInputBackend.targeted_pointer_capability() {
            IndependentPointerCapability::AvailableUnverified
            | IndependentPointerCapability::VerifiedThisBuild => {}
            _ => {
                return Err(
                    "Independent pen is unavailable; choose Physical cursor explicitly.".into(),
                )
            }
        }
        eng.start();
        let worker = Arc::clone(eng);
        std::thread::spawn(move || {
            if let Err(error) =
                worker.run_targeted_free_run(|| target::windows::resolve_binding(&binding))
            {
                if let Ok(mut slot) = LAST_ENGINE_ERROR.get_or_init(|| Mutex::new(None)).lock() {
                    *slot = Some(error);
                }
            }
        });
        return Ok(());
    }

    eng.start();
    let worker = Arc::clone(eng);
    std::thread::spawn(move || {
        let _ = worker.run_free_run();
    });
    Ok(())
}

pub(super) fn toggle(window: Hwnd) {
    let eng = engine();
    if eng.is_running() {
        eng.stop();
        set_status(window, stop_status());
        redraw(window);
        return;
    }
    if AUTO_DETECT_PENDING.load(Ordering::Acquire) {
        start_auto_detect_countdown(window);
        return;
    }
    let mode = active_mode();
    if about_open() || system_open() {
        show_mode_controls(window, &mode);
    }
    let uncapped_free_run = mode == ClickMode::FreeRun && FREE_RUN_UNCAPPED.load(Ordering::Acquire);
    let outcome: Result<(), String> = match mode {
        ClickMode::FreeRun => {
            parse_free_run_interval(&get_text(window, ID_INTERVAL), uncapped_free_run)
                .and_then(|interval| start_free_run(eng, interval))
        }
        ClickMode::Macro => match loaded_macro() {
            Some(mut m) => {
                m.repeat = true;
                eng.start();
                let worker = Arc::clone(eng);
                std::thread::spawn(move || {
                    let _ = worker.run_macro(m);
                });
                Ok(())
            }
            None => Err("Load or record a macro first.".into()),
        },
        ClickMode::Replay => match last_recording() {
            Some(r) => {
                eng.start();
                let worker = Arc::clone(eng);
                std::thread::spawn(move || {
                    let _ = worker.run_replay(r, 1.0);
                });
                Ok(())
            }
            None => Err("Record something first.".into()),
        },
        ClickMode::Multipoint => parse_points(window).map(|points| {
            eng.start();
            let worker = Arc::clone(eng);
            std::thread::spawn(move || {
                let _ = worker.run_multipoint(&points);
            });
        }),
        ClickMode::Synchronous => parse_synchronous(window).map(|(buttons, interval)| {
            eng.start();
            let worker = Arc::clone(eng);
            std::thread::spawn(move || {
                let _ = worker.run_synchronous(buttons, interval);
            });
        }),
        ClickMode::LongClick => {
            parse_button_name(&get_text(window, ID_LONG_BUTTON)).map(|button| {
                eng.start();
                let worker = Arc::clone(eng);
                std::thread::spawn(move || {
                    let _ = worker.run_long_click(button);
                });
            })
        }
        ClickMode::SlidingClick => {
            parse_sliding(window).map(|(start, end, duration, steps, curve, button)| {
                let macro_ = sliding::build_drag_macro(start, end, duration, steps, curve, button);
                eng.start();
                let worker = Arc::clone(eng);
                std::thread::spawn(move || {
                    let _ = worker.run_macro(macro_);
                });
            })
        }
    };
    match outcome {
        Ok(()) => {
            set_text(window, ID_TOGGLE, "Stop");
            set_status(
                window,
                if uncapped_free_run {
                    "Running uncapped. Windows and this PC set the limit."
                } else {
                    "Running."
                },
            );
        }
        Err(error) => set_status(window, &error),
    }
    redraw(window);
}

pub(super) fn button_text(id: i32) -> String {
    match id {
        ID_TOGGLE => if engine().is_running() {
            "Stop"
        } else {
            "Start"
        }
        .to_string(),
        ID_FREE_RUN_UNCAPPED => if FREE_RUN_UNCAPPED.load(Ordering::Acquire) {
            "Uncapped: On"
        } else {
            "Uncapped: Off"
        }
        .to_string(),
        ID_MODE_FREE => "Free Run".to_string(),
        ID_MODE_MACRO => "Macro".to_string(),
        ID_MODE_REPLAY => "Replay".to_string(),
        ID_MODE_MP => "Multipoint".to_string(),
        ID_MODE_SYNC => "Synchronous".to_string(),
        ID_MODE_LONG => "Long Click".to_string(),
        ID_MODE_SLIDE => "Sliding Click".to_string(),
        ID_MACRO_LOAD => "Load Macro".to_string(),
        ID_MACRO_RECORD => {
            if recorder::windows::is_recording() {
                "Stop Recording".to_string()
            } else {
                "Record New".to_string()
            }
        }
        ID_MACRO_SAVE_AS => "Save As".to_string(),
        ID_REPLAY_RECORD => {
            if recorder::windows::is_recording() {
                "Stop Recording".to_string()
            } else {
                "Record".to_string()
            }
        }
        ID_HOTKEY_APPLY => "Apply".to_string(),
        ID_TARGET_AUTO => "Auto-detect".to_string(),
        ID_TARGET_SELECT => "Select".to_string(),
        ID_TARGET_CLEAR => "Clear".to_string(),
        ID_POINTER_STRATEGY => {
            if POINTER_INDEPENDENT.load(Ordering::Acquire) {
                "Independent pen".to_string()
            } else {
                "Physical cursor".to_string()
            }
        }
        ID_TAB_SYSTEM => "System".to_string(),
        ID_SYS_MIN_TO_TRAY => {
            if minimize_to_tray() {
                "Minimize to tray: On".to_string()
            } else {
                "Minimize to tray: Off".to_string()
            }
        }
        ID_SYS_AUTOSTART => {
            if autostart_enabled() {
                "Start with Windows: On".to_string()
            } else {
                "Start with Windows: Off".to_string()
            }
        }
        ID_SYS_HIDE_NOW => "Hide to System Tray Now".to_string(),
        ID_TAB_ABOUT => "About".to_string(),
        ID_ABOUT_WEBSITE => "Website".to_string(),
        ID_ABOUT_GITHUB => "GitHub".to_string(),
        ID_ABOUT_DISCORD => "Discord".to_string(),
        ID_ABOUT_SPONSORS => "GitHub Sponsors".to_string(),
        ID_ABOUT_PATREON => "Patreon".to_string(),
        ID_ABOUT_KOFI => "Ko-fi".to_string(),
        ID_ABOUT_COFFEE => "Coffee".to_string(),
        ID_ABOUT_PAYPAL => "PayPal".to_string(),
        ID_ABOUT_MONERO => "Monero".to_string(),
        ID_ABOUT_PIX_COPY => {
            if pix_copied_active() {
                "Copied!".to_string()
            } else {
                "Copy Pix".to_string()
            }
        }
        ID_ABOUT_DONATE_HUB => "All support options — protoncracker.com/donate".to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncapped_free_run_ignores_the_disabled_interval_field() {
        assert_eq!(
            parse_free_run_interval("not a number", true),
            Ok(Duration::ZERO)
        );
        assert_eq!(
            parse_free_run_interval("10", false),
            Ok(Duration::from_millis(10))
        );
        assert!(parse_free_run_interval("0", false).is_err());
    }

    #[test]
    fn about_links_are_https_and_cover_every_support_and_community_button() {
        for id in [
            ID_ABOUT_WEBSITE,
            ID_ABOUT_GITHUB,
            ID_ABOUT_DISCORD,
            ID_ABOUT_SPONSORS,
            ID_ABOUT_PATREON,
            ID_ABOUT_KOFI,
            ID_ABOUT_COFFEE,
            ID_ABOUT_PAYPAL,
            ID_ABOUT_MONERO,
            ID_ABOUT_DONATE_HUB,
        ] {
            let (label, url) = about_link_for_id(id).expect("every About link button maps to URL");
            assert!(!label.is_empty());
            assert!(url.starts_with("https://"), "non-HTTPS About URL: {url}");
        }
        assert!(about_link_for_id(ID_ABOUT_PIX_COPY).is_none());
    }

    #[test]
    fn autostart_command_quotes_executable_and_appends_tray_flag() {
        let cmd = format_autostart_command(std::path::Path::new(
            r"C:\Program Files\NotAnAutoclicker\naac.exe",
        ));
        assert_eq!(
            cmd,
            "\"C:\\Program Files\\NotAnAutoclicker\\naac.exe\" --tray"
        );
        assert!(should_start_in_tray_from_args(["naac.exe", "--tray"]));
        assert!(should_start_in_tray_from_args(["naac.exe", "--MINIMIZED"]));
        assert!(!should_start_in_tray_from_args(["naac.exe"]));
    }

    #[test]
    fn app_data_dir_prefers_roaming_then_local_then_executable_dir() {
        use std::ffi::OsString;
        assert_eq!(
            app_data_dir_from(
                Some(OsString::from(r"C:\Users\alice\AppData\Roaming")),
                Some(OsString::from(r"C:\Users\alice\AppData\Local")),
                Some(PathBuf::from(r"C:\Program Files\NAAC")),
            ),
            PathBuf::from(r"C:\Users\alice\AppData\Roaming\NotAnAutoclicker")
        );
        assert_eq!(
            app_data_dir_from(
                Some(OsString::new()),
                Some(OsString::from(r"C:\Users\alice\AppData\Local")),
                Some(PathBuf::from(r"C:\Program Files\NAAC")),
            ),
            PathBuf::from(r"C:\Users\alice\AppData\Local\NotAnAutoclicker")
        );
        assert_eq!(
            app_data_dir_from(None, None, Some(PathBuf::from(r"D:\Portable\NAAC"))),
            PathBuf::from(r"D:\Portable\NAAC")
        );
        assert_eq!(app_data_dir_from(None, None, None), PathBuf::from("."));
    }
}
