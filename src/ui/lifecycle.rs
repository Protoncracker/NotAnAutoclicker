//! Window lifecycle, message dispatch, class registration, and the public UI entry points.

use super::{controller::*, view::*, windows::*};
use crate::{
    backend::windows::SendInputBackend, engine::Engine, recorder, target, types::ClickMode,
};
use std::{
    sync::{atomic::Ordering, Arc, Mutex},
    time::Duration,
};

fn monitor_rects(window: Hwnd, flag: u32) -> Option<(Rect, Rect)> {
    // SAFETY: MonitorFromWindow accepts 0 or a live HWND and a documented monitor flag.
    let monitor = unsafe { MonitorFromWindow(window, flag) };
    if monitor == 0 {
        return None;
    }
    let mut mi = MonitorInfo {
        cb_size: std::mem::size_of::<MonitorInfo>() as u32,
        rc_monitor: Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        rc_work: Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        dw_flags: 0,
    };
    // SAFETY: monitor is a live HMONITOR and mi.cb_size matches MonitorInfo's size.
    if unsafe { GetMonitorInfoW(monitor, &mut mi) } != 0 {
        Some((mi.rc_monitor, mi.rc_work))
    } else {
        None
    }
}

fn is_edit_hwnd(window: Hwnd, hwnd: Hwnd) -> bool {
    hwnd != 0
        && [
            ID_INTERVAL,
            ID_MP_POINTS,
            ID_MP_INTERVAL,
            ID_SYNC_BUTTONS,
            ID_SYNC_INTERVAL,
            ID_LONG_BUTTON,
            ID_SLIDE_PATH,
            ID_SLIDE_PARAMS,
        ]
        .iter()
        .any(|&id| control(window, id) == hwnd)
}

extern "system" fn window_proc(
    window: Hwnd,
    message: u32,
    wparam: Wparam,
    lparam: Lparam,
) -> Lresult {
    match message {
        WM_ERASEBKGND => 1,
        WM_CLOSE => {
            if !ALLOW_CLOSE.load(Ordering::Acquire) && minimize_to_tray() {
                hide_to_tray(window);
            } else {
                // SAFETY: window is a live top-level HWND owned by this UI thread.
                unsafe {
                    DestroyWindow(window);
                }
            }
            0
        }
        WM_TRAYICON => {
            let event = (lparam & 0xffff) as u32;
            match event {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => show_from_tray(window),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(window),
                _ => {}
            }
            0
        }
        WM_PAINT => {
            let mut paint = std::mem::MaybeUninit::<Paint>::zeroed();
            // SAFETY: window is the live HWND supplied for WM_PAINT and paint outlives EndPaint.
            let screen_dc = unsafe { BeginPaint(window, paint.as_mut_ptr()) };
            let mut client = Rect {
                left: 0,
                top: 0,
                right: BASE_WINDOW_WIDTH,
                bottom: BASE_WINDOW_HEIGHT,
            };
            // SAFETY: window is live during message dispatch and client is writable Rect storage.
            unsafe {
                GetClientRect(window, &mut client);
            }
            let (width, height) = (client.right - client.left, client.bottom - client.top);
            let dpi = window_dpi(window);

            paint_double_buffered(screen_dc, width, height, |dc| {
                let layout = StudioLayout::compute(width, height, dpi);
                paint_studio_background(dc, window, &layout);
            });

            // SAFETY: BeginPaint initialized paint above; EndPaint closes the paint cycle.
            unsafe {
                EndPaint(window, &paint.assume_init());
            }
            0
        }
        WM_SIZE => {
            let layout = StudioLayout::for_window(window);
            relayout_controls(window, &layout);
            HOVERED.store(0, Ordering::Relaxed);
            update_hover(window);
            redraw(window);
            0
        }
        WM_GETMINMAXINFO => {
            // SAFETY: lparam points to a live MINMAXINFO struct supplied by Windows.
            let info = unsafe { &mut *(lparam as *mut MinMaxInfo) };
            let dpi = window_dpi(window);
            info.pt_min_track_size = WinPoint {
                x: px(BASE_WINDOW_WIDTH, dpi),
                y: px(BASE_WINDOW_HEIGHT, dpi),
            };
            if let Some((rc_monitor, rc_work)) = monitor_rects(window, MONITOR_DEFAULTTONEAREST) {
                info.pt_max_position = WinPoint {
                    x: rc_work.left - rc_monitor.left,
                    y: rc_work.top - rc_monitor.top,
                };
                info.pt_max_size = WinPoint {
                    x: rc_work.right - rc_work.left,
                    y: rc_work.bottom - rc_work.top,
                };
            }
            0
        }
        WM_SETCURSOR => {
            update_hover(window);
            let hit = lparam & 0xffff;
            let target_hwnd = wparam as Hwnd;
            if hit == HTCLIENT && target_hwnd != 0 && target_hwnd != window {
                // SAFETY: target_hwnd is a child HWND supplied by WM_SETCURSOR.
                let ctrl_id = unsafe { GetDlgCtrlID(target_hwnd) };
                // SAFETY: target_hwnd is valid for this message.
                let enabled = unsafe { IsWindowEnabled(target_hwnd) != 0 };
                if enabled && is_interactive_hover_id(ctrl_id) {
                    // SAFETY: IDC_HAND is a standard system cursor identifier.
                    let hand = unsafe { LoadCursorW(0, integer_resource(IDC_HAND)) };
                    if hand != 0 {
                        // SAFETY: hand is a shared OS cursor handle.
                        unsafe { SetCursor(hand) };
                        return 1;
                    }
                }
            }
            // SAFETY: forwards non-button cursor requests (e.g., EDIT I-beam or window resize/frame) to OS.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
        WM_NCHITTEST => {
            let screen_x = (lparam & 0xffff) as i16 as i32;
            let screen_y = ((lparam >> 16) & 0xffff) as i16 as i32;
            let mut pt = WinPoint {
                x: screen_x,
                y: screen_y,
            };
            // SAFETY: window is live and pt is writable WinPoint storage.
            unsafe {
                ScreenToClient(window, &mut pt);
            }
            let layout = StudioLayout::for_window(window);
            if pt.y >= 0 && pt.y < layout.header_h && pt.x < layout.win_min.left {
                HTCAPTION
            } else {
                // SAFETY: forwards non-caption hit tests to DefWindowProcW.
                unsafe { DefWindowProcW(window, message, wparam, lparam) }
            }
        }
        WM_NCLBUTTONDBLCLK if wparam as isize == HTCAPTION => {
            // SAFETY: window is live and IsZoomed/ShowWindow take documented constants.
            unsafe {
                let cmd = if IsZoomed(window) != 0 {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                };
                ShowWindow(window, cmd);
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            // SAFETY: WM_CTLCOLORSTATIC supplies a live control DC in wparam.
            unsafe {
                SetBkMode(wparam as isize, 1);
                SetTextColor(wparam as isize, MUTED);
            }
            brush(&DARK_BRUSH, BG_WINDOW)
        }
        WM_CTLCOLOREDIT => {
            let enabled = !engine().is_running() && !uncapped_enabled();
            let bg = if enabled { BG_FIELD } else { BG_SUBCARD };
            // SAFETY: WM_CTLCOLOREDIT supplies a live edit-control DC in wparam.
            unsafe {
                SetBkColor(wparam as isize, bg);
                SetTextColor(wparam as isize, if enabled { TEXT } else { DIM });
            }
            if enabled {
                brush(&FIELD_BRUSH, BG_FIELD)
            } else {
                brush(&CARD_BRUSH, BG_SUBCARD)
            }
        }
        WM_DRAWITEM => {
            // SAFETY: WM_DRAWITEM supplies a valid DRAWITEMSTRUCT pointer in lparam for this call.
            let draw = unsafe { &*(lparam as *const DrawItem) };
            if draw.control_type == ODT_BUTTON {
                paint_owner_draw_button(draw, window);
                return 1;
            }
            0
        }
        WM_COMMAND => {
            let code = (wparam >> 16) as u16;
            let id = (wparam & 0xffff) as i32;
            match code {
                EN_CHANGE if id == ID_INTERVAL => {
                    redraw(window);
                }
                EN_SETFOCUS | EN_KILLFOCUS => {
                    redraw(window);
                }
                BN_CLICKED => match id {
                    ID_WIN_MIN => {
                        // SAFETY: window is live and SW_MINIMIZE is a documented show command.
                        unsafe {
                            ShowWindow(window, SW_MINIMIZE);
                        }
                    }
                    ID_WIN_MAX => {
                        // SAFETY: window is live and IsZoomed/ShowWindow take documented commands.
                        unsafe {
                            let cmd = if IsZoomed(window) != 0 {
                                SW_RESTORE
                            } else {
                                SW_MAXIMIZE
                            };
                            ShowWindow(window, cmd);
                        }
                    }
                    ID_WIN_CLOSE => {
                        // SAFETY: window is live; posting WM_CLOSE performs clean teardown.
                        unsafe {
                            PostMessageW(window, WM_CLOSE, 0, 0);
                        }
                    }
                    ID_TOGGLE => toggle(window),
                    ID_INTERVAL_UP => adjust_interval(window, 1),
                    ID_INTERVAL_DOWN => adjust_interval(window, -1),
                    ID_ACTION_SINGLE => set_free_run_double(window, false),
                    ID_ACTION_DOUBLE => set_free_run_double(window, true),
                    ID_FREE_RUN_UNCAPPED => toggle_free_run_uncapped(window),
                    ID_MACRO_LOAD => macro_load(window),
                    ID_MACRO_RECORD => macro_toggle_record(window),
                    ID_MACRO_SAVE_AS => macro_save_as(window),
                    ID_REPLAY_RECORD => replay_toggle_record(window),
                    ID_HOTKEY_TOGGLE | ID_HOTKEY_PANIC => begin_hotkey_capture(window, id),
                    ID_TARGET_AUTO => begin_auto_detect(window),
                    ID_TARGET_SELECT => begin_target_selection(window),
                    ID_TARGET_CLEAR => clear_target(window),
                    ID_POINTER_STRATEGY => toggle_pointer_strategy(window),
                    ID_TAB_SYSTEM => open_system(window),
                    ID_SYS_MIN_TO_TRAY => toggle_minimize_to_tray(window),
                    ID_SYS_AUTOSTART => toggle_autostart(window),
                    ID_SYS_HIDE_NOW => hide_to_tray(window),
                    ID_TAB_ABOUT => open_about(window),
                    ID_ABOUT_PIX_COPY => copy_pix_key(window),
                    IDM_TRAY_SHOW => toggle_window_visibility(window),
                    IDM_TRAY_TOGGLE => toggle(window),
                    IDM_TRAY_MIN_TO_TRAY => toggle_minimize_to_tray(window),
                    IDM_TRAY_AUTOSTART => toggle_autostart(window),
                    IDM_TRAY_EXIT => tray_exit(window),
                    _ => {
                        if about_link_for_id(id).is_some() {
                            open_about_link(window, id);
                        } else if let Some(mode) = tab_mode(id) {
                            select_mode(window, mode);
                        }
                    }
                },
                _ => {}
            }
            0
        }
        WM_KEYDOWN if wparam as u32 == 0x1B && SELECTING_TARGET.load(Ordering::Acquire) => {
            cancel_target_selection(window);
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if handle_hotkey_capture(window, wparam as u32, lparam) => 0,
        WM_KILLFOCUS if CAPTURE_SLOT.swap(0, Ordering::AcqRel) != 0 => {
            set_status(
                window,
                "Shortcut capture cancelled; previous shortcut kept.",
            );
            0
        }
        WM_HOTKEY if wparam as i32 == CURRENT_TOGGLE_ID.load(Ordering::Acquire) => {
            if AUTO_DETECT_PENDING.load(Ordering::Acquire) && !capture_external_target(window) {
                return 0;
            }
            toggle(window);
            0
        }
        WM_LBUTTONUP if SELECTING_TARGET.load(Ordering::Acquire) => {
            finish_target_selection(window);
            0
        }
        WM_PARENTNOTIFY
            if (wparam & 0xffff) as u32 == WM_LBUTTONDOWN
                && ((wparam >> 16) & 0xffff) as i32 == ID_TARGET_SELECT =>
        {
            begin_target_selection(window);
            0
        }
        WM_CAPTURECHANGED | WM_CANCELMODE if SELECTING_TARGET.load(Ordering::Acquire) => {
            cancel_target_selection(window);
            0
        }
        WM_TIMER => {
            if SELECTING_TARGET.load(Ordering::Acquire) {
                update_selection_outline(window);
            }
            let expired = AUTO_DETECT_DEADLINE
                .get_or_init(|| Mutex::new(None))
                .lock()
                .ok()
                .and_then(|mut deadline| {
                    if deadline.is_some_and(|at| std::time::Instant::now() >= at) {
                        *deadline = None;
                        Some(())
                    } else {
                        None
                    }
                })
                .is_some();
            if expired && capture_external_target(window) {
                toggle(window);
            }
            let running = engine().is_running();
            let was_running = WAS_RUNNING.swap(running, Ordering::AcqRel);
            let mut changed = running != was_running;
            if clear_expired_pix_copied() {
                changed = true;
            }
            if running != was_running {
                set_configuration_enabled(window, !running);
            }
            if running {
                let state = engine().observable_run_state();
                if LAST_RUN_STATE.swap(state, Ordering::AcqRel) != state {
                    if state == 2 {
                        if let Some(reason) = engine().pause_reason() {
                            set_status(window, pause_status(reason));
                        }
                    }
                    changed = true;
                }
                let clicks = engine().click_count();
                if state != 2 && LAST_CLICK_COUNT.swap(clicks, Ordering::AcqRel) != clicks {
                    set_status(window, &format!("Running — {clicks} clicks sent."));
                    changed = true;
                }
            } else if was_running {
                set_text(window, ID_TOGGLE, "Start");
                let error = LAST_ENGINE_ERROR
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .ok()
                    .and_then(|mut value| value.take());
                if let Some(error) = error {
                    set_status(window, &format!("Error: {error}"));
                } else {
                    set_status(window, stop_status());
                }
                changed = true;
            }
            update_tray_tooltip(window);
            update_hover(window);
            if changed {
                redraw(window);
            }
            0
        }
        WM_DESTROY => {
            remove_tray_icon(window);
            cancel_target_selection(window);
            engine().stop();
            if recorder::windows::is_recording() {
                recorder::windows::end_recording();
            }
            if let Ok(mut guard) = panic_thread_cell().lock() {
                if let Some(thread) = guard.take() {
                    thread.shutdown();
                }
            }
            // SAFETY: window is being destroyed on its owning thread; timer/hotkey cleanup is safe.
            unsafe {
                KillTimer(window, 1);
                UnregisterHotKey(window, CURRENT_TOGGLE_ID.load(Ordering::Acquire));
                PostQuitMessage(0);
            }
            0
        }
        _ => {
            let taskbar_msg = TASKBAR_CREATED_MSG.load(Ordering::Acquire);
            if taskbar_msg != 0 && message == taskbar_msg {
                readd_tray_icon(window);
                return 0;
            }
            // SAFETY: forwards unhandled messages to DefWindowProcW per Win32 contract.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
    }
}

/// Shows a startup failure in a native message box.
pub fn report_fatal(error: &str) {
    let text = wide(&format!("NotAnAutoclicker could not start.\n\n{error}"));
    let caption = wide("NotAnAutoclicker");
    const MB_ICONERROR: u32 = 0x10;
    // SAFETY: both text buffers are live NUL-terminated UTF-16 strings; owner zero is desktop.
    unsafe {
        MessageBoxW(0, text.as_ptr(), caption.as_ptr(), MB_ICONERROR);
    }
}

/// Runs the visible native control surface. A busy optional hotkey never prevents launch.
pub fn run() -> Result<(), String> {
    // SAFETY: SetProcessDPIAware is idempotent and matches the checked-in System-DPI manifest.
    unsafe {
        SetProcessDPIAware();
    }

    let (toggle_text, panic_text, target_text, settings_warning) = load_settings();
    let target = target::parse_target(&target_text).unwrap_or(None);

    let gate: Arc<dyn crate::engine::ForegroundGate> =
        Arc::new(target::windows::WindowsForegroundGate);
    let eng = Arc::new(Engine::with_gate(
        Arc::new(SendInputBackend),
        Duration::from_millis(10),
        gate,
    ));
    eng.set_target(target);
    let _ = ENGINE.set(eng);

    let class_name = wide("NotAnAutoclickerWindow");
    let title = wide("NotAnAutoclicker Studio");
    // SAFETY: a null name requests the current executable module handle.
    let instance = unsafe { GetModuleHandleW(core::ptr::null()) };
    // SAFETY: integer_resource encodes embedded icon resource ID 101.
    let large_icon = unsafe {
        LoadImageW(
            instance,
            integer_resource(IDI_APP_ICON),
            IMAGE_ICON,
            32,
            32,
            LR_SHARED,
        )
    };
    // SAFETY: same embedded-resource and shared-lifetime contract as large_icon.
    let small_icon = unsafe {
        LoadImageW(
            instance,
            integer_resource(IDI_APP_ICON),
            IMAGE_ICON,
            16,
            16,
            LR_SHARED,
        )
    };
    if large_icon == 0 || small_icon == 0 {
        return Err("could not load the embedded application icon".into());
    }
    // SAFETY: integer_resource encodes embedded author avatar icon resource ID 102.
    let author_icon = unsafe {
        LoadImageW(
            instance,
            integer_resource(IDI_AUTHOR_ICON),
            IMAGE_ICON,
            64,
            64,
            LR_SHARED,
        )
    };
    let taskbar_msg_name = wide("TaskbarCreated");
    // SAFETY: taskbar_msg_name is NUL-terminated UTF-16.
    let taskbar_msg = unsafe { RegisterWindowMessageW(taskbar_msg_name.as_ptr()) };
    TASKBAR_CREATED_MSG.store(taskbar_msg, Ordering::Release);
    refresh_autostart_state();
    let start_in_tray = should_start_in_tray_from_args(std::env::args());
    // SAFETY: IDC_ARROW is a documented standard system cursor identifier.
    let cursor = unsafe { LoadCursorW(0, integer_resource(IDC_ARROW)) };
    let class = WndClass {
        style: 0,
        proc: Some(window_proc),
        cls_extra: 0,
        wnd_extra: 0,
        instance,
        icon: large_icon,
        cursor,
        background: brush(&DARK_BRUSH, BG_WINDOW),
        menu: core::ptr::null(),
        class: class_name.as_ptr(),
    };
    // SAFETY: class and referenced strings remain live for RegisterClassW.
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err("could not register the control-window class".into());
    }

    // Query desktop DPI before creating the window so initial dimensions match active scaling.
    let desktop_dpi = {
        // SAFETY: GetDC(0) borrows the screen DC and ReleaseDC(0, dc) releases it immediately.
        let dc = unsafe { GetDC(0) };
        if dc == 0 {
            96
        } else {
            // SAFETY: dc is the live screen DC and LOGPIXELSX is a documented index.
            let val = unsafe { GetDeviceCaps(dc, LOGPIXELSX) };
            // SAFETY: dc was returned by GetDC(0) above.
            unsafe { ReleaseDC(0, dc) };
            val.clamp(96, 384)
        }
    };

    let win_w = px(BASE_WINDOW_WIDTH, desktop_dpi);
    let win_h = px(BASE_WINDOW_HEIGHT, desktop_dpi);
    let (start_x, start_y) = match monitor_rects(0, MONITOR_DEFAULTTOPRIMARY) {
        Some((_, work)) => (
            work.left + ((work.right - work.left - win_w) / 2).max(0),
            work.top + ((work.bottom - work.top - win_h) / 2).max(0),
        ),
        None => (0, 0),
    };

    // SAFETY: class/title are live NUL-terminated strings and dimensions are centered DPI-scaled constants.
    let window = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_STUDIO_WINDOW,
            start_x,
            start_y,
            win_w,
            win_h,
            0,
            0,
            instance,
            core::ptr::null(),
        )
    };
    if window == 0 {
        return Err("could not create the control window".into());
    }

    initialize_window(
        window,
        InitialView {
            instance,
            small_icon,
            large_icon,
            author_icon,
            start_in_tray,
            toggle_text: &toggle_text,
            panic_text: &panic_text,
            target_text: &target_text,
            settings_warning: settings_warning.as_deref(),
        },
    );

    add_tray_icon(window, small_icon);
    select_mode(window, ClickMode::FreeRun);

    let mut message = std::mem::MaybeUninit::<Msg>::zeroed();
    loop {
        // SAFETY: message is writable storage and GetMessageW initializes it on positive return.
        let result = unsafe { GetMessageW(message.as_mut_ptr(), 0, 0, 0) };
        if result <= 0 {
            break;
        }
        // SAFETY: positive GetMessageW return guarantees message is initialized.
        let message = unsafe { message.assume_init_read() };
        let capturing =
            CAPTURE_SLOT.load(Ordering::Acquire) != 0 || SELECTING_TARGET.load(Ordering::Acquire);
        if !capturing && message.message == WM_KEYDOWN && message.wparam == b'A' as usize {
            // SAFETY: GetKeyState checks VK_CONTROL synchronously on the message thread.
            let ctrl_down = unsafe { GetKeyState(VK_CONTROL) } < 0;
            if ctrl_down {
                // SAFETY: GetFocus returns the currently focused HWND or 0.
                let focused = unsafe { GetFocus() };
                if is_edit_hwnd(window, focused) {
                    // SAFETY: focused is a live child EDIT HWND owned by this UI thread.
                    unsafe { SendMessageW(focused, EM_SETSEL, 0, usize::MAX as Lparam) };
                    continue;
                }
            }
        }
        if !capturing {
            // SAFETY: window and message are live on the UI thread; IsDialogMessageW handles Tab.
            if unsafe { IsDialogMessageW(window, &message) } != 0 {
                continue;
            }
        }
        // SAFETY: message was initialized by GetMessageW and belongs to this UI thread.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}
