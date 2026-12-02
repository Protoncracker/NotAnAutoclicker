//! UI-specific Win32 types, constants, FFI declarations, and value conversion.

pub(super) type Hwnd = isize;
pub(super) type Wparam = usize;
pub(super) type Lparam = isize;
pub(super) type Lresult = isize;

pub(super) const WM_NULL: u32 = 0x0000;
pub(super) const WM_DESTROY: u32 = 0x0002;
pub(super) const WM_SIZE: u32 = 0x0005;
pub(super) const WM_KILLFOCUS: u32 = 0x0008;
pub(super) const WM_PAINT: u32 = 0x000f;
pub(super) const WM_CLOSE: u32 = 0x0010;
pub(super) const WM_ERASEBKGND: u32 = 0x0014;
pub(super) const WM_GETMINMAXINFO: u32 = 0x0024;
pub(super) const WM_DRAWITEM: u32 = 0x002b;
pub(super) const WM_SETCURSOR: u32 = 0x0020;
pub(super) const WM_SETFONT: u32 = 0x0030;
pub(super) const WM_CONTEXTMENU: u32 = 0x007b;
pub(super) const WM_SETICON: u32 = 0x0080;
pub(super) const WM_NCHITTEST: u32 = 0x0084;
pub(super) const WM_NCLBUTTONDBLCLK: u32 = 0x00a3;
pub(super) const WM_KEYDOWN: u32 = 0x0100;
pub(super) const WM_SYSKEYDOWN: u32 = 0x0104;
pub(super) const WM_COMMAND: u32 = 0x0111;
pub(super) const WM_TIMER: u32 = 0x0113;
pub(super) const WM_CTLCOLOREDIT: u32 = 0x0133;
pub(super) const WM_CTLCOLORSTATIC: u32 = 0x0138;
pub(super) const WM_LBUTTONDOWN: u32 = 0x0201;
pub(super) const WM_LBUTTONUP: u32 = 0x0202;
pub(super) const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub(super) const WM_RBUTTONUP: u32 = 0x0205;
pub(super) const WM_PARENTNOTIFY: u32 = 0x0210;
pub(super) const WM_CAPTURECHANGED: u32 = 0x0215;
pub(super) const WM_CANCELMODE: u32 = 0x001f;
pub(super) const EM_SETSEL: u32 = 0x00B1;
pub(super) const VK_CONTROL: i32 = 0x11;
pub(super) const WM_HOTKEY: u32 = 0x0312;
pub(super) const WM_TRAYICON: u32 = 0x8001;

pub(super) const WS_POPUP: u32 = 0x80000000;
pub(super) const WS_CHILD: u32 = 0x40000000;
pub(super) const WS_VISIBLE: u32 = 0x10000000;
pub(super) const WS_TABSTOP: u32 = 0x00010000;
pub(super) const WS_MINIMIZEBOX: u32 = 0x00020000;
pub(super) const WS_MAXIMIZEBOX: u32 = 0x00010000;
pub(super) const WS_SYSMENU: u32 = 0x00080000;
pub(super) const WS_CLIPCHILDREN: u32 = 0x02000000;
pub(super) const WS_CLIPSIBLINGS: u32 = 0x04000000;

/// Borderless top-level Studio window supporting taskbar minimize, maximize/restore,
/// and DWM-rounded corners with custom-drawn titlebar chrome.
pub(super) const WS_STUDIO_WINDOW: u32 =
    WS_POPUP | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;

pub(super) const ES_AUTOHSCROLL: u32 = 0x0080;
pub(super) const BS_OWNERDRAW: u32 = 0x0000000B;
pub(super) const BN_CLICKED: u16 = 0;
pub(super) const EN_CHANGE: u16 = 0x0300;
pub(super) const EN_SETFOCUS: u16 = 0x0100;
pub(super) const EN_KILLFOCUS: u16 = 0x0200;

pub(super) const SW_HIDE: i32 = 0;
pub(super) const SW_SHOWNORMAL: i32 = 1;
pub(super) const SW_SHOW: i32 = 5;
pub(super) const SW_MINIMIZE: i32 = 6;
pub(super) const SW_MAXIMIZE: i32 = 3;
pub(super) const SW_RESTORE: i32 = 9;

pub(super) const CF_UNICODETEXT: u32 = 13;
pub(super) const GMEM_MOVEABLE: u32 = 0x0002;

pub(super) const HTCLIENT: isize = 1;
pub(super) const HTCAPTION: isize = 2;

pub(super) const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
pub(super) const MONITOR_DEFAULTTONEAREST: u32 = 2;
pub(super) const LOGPIXELSX: i32 = 88;
pub(super) const DI_NORMAL: u32 = 0x0003;
pub(super) const IDC_ARROW: u16 = 32512;
pub(super) const IDC_HAND: u16 = 32649;

/// Window-registered hotkey id for the toggle. The panic hotkey lives on `panic_thread`.
pub(super) const HOTKEY_TOGGLE: i32 = 1;
pub(super) const HOTKEY_TOGGLE_ALT: i32 = 2;
pub(super) const MOD_NOREPEAT: u32 = 0x4000;

pub(super) const ODT_BUTTON: u32 = 4;
pub(super) const ODS_DISABLED: u32 = 4;

pub(super) const DT_LEFT: u32 = 0x0000_0000;
pub(super) const DT_CENTER: u32 = 0x0000_0001;
pub(super) const DT_RIGHT: u32 = 0x0000_0002;
pub(super) const DT_VCENTER: u32 = 0x0000_0004;
pub(super) const DT_WORDBREAK: u32 = 0x0000_0010;
pub(super) const DT_SINGLELINE: u32 = 0x0000_0020;
pub(super) const DT_NOPREFIX: u32 = 0x0000_0800;
pub(super) const DT_END_ELLIPSIS: u32 = 0x0000_8000;

pub(super) const IMAGE_ICON: u32 = 1;
pub(super) const LR_SHARED: u32 = 0x8000;
pub(super) const IDI_APP_ICON: u16 = 101;
pub(super) const IDI_AUTHOR_ICON: u16 = 102;

pub(super) const NIM_ADD: u32 = 0x0000_0000;
pub(super) const NIM_MODIFY: u32 = 0x0000_0001;
pub(super) const NIM_DELETE: u32 = 0x0000_0002;
pub(super) const NIF_MESSAGE: u32 = 0x0000_0001;
pub(super) const NIF_ICON: u32 = 0x0000_0002;
pub(super) const NIF_TIP: u32 = 0x0000_0004;

pub(super) const MF_STRING: u32 = 0x0000_0000;
pub(super) const MF_CHECKED: u32 = 0x0000_0008;
pub(super) const MF_SEPARATOR: u32 = 0x0000_0800;
pub(super) const TPM_RIGHTBUTTON: u32 = 0x0002;
pub(super) const TPM_BOTTOMALIGN: u32 = 0x0020;

pub(super) const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
pub(super) const KEY_QUERY_VALUE: u32 = 0x0001;
pub(super) const KEY_SET_VALUE: u32 = 0x0002;
pub(super) const REG_SZ: u32 = 1;
pub(super) const ERROR_SUCCESS: i32 = 0;
pub(super) const ERROR_FILE_NOT_FOUND: i32 = 2;

pub(super) const FW_NORMAL: i32 = 400;
pub(super) const FW_SEMIBOLD: i32 = 600;
pub(super) const FW_BOLD: i32 = 700;
pub(super) const DEFAULT_CHARSET: u32 = 1;
pub(super) const OUT_DEFAULT_PRECIS: u32 = 0;
pub(super) const CLIP_DEFAULT_PRECIS: u32 = 0;
pub(super) const CLEARTYPE_QUALITY: u32 = 5;
pub(super) const DEFAULT_PITCH_AND_FAMILY: u32 = 0;

pub(super) const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
pub(super) const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
pub(super) const DWMWA_BORDER_COLOR: u32 = 34;
pub(super) const DWMWCP_ROUND: u32 = 2;

pub(super) const NULL_PEN_STOCK: i32 = 8;
pub(super) const NULL_BRUSH_STOCK: i32 = 5;
pub(super) const DC_PEN_STOCK: i32 = 19;
pub(super) const DC_BRUSH_STOCK: i32 = 18;
pub(super) const SRCCOPY: u32 = 0x00CC_0020;

// Studio color tokens in Win32 COLORREF (little-endian 0x00BBGGRR).
pub(super) const BG_WINDOW: u32 = 0x0014_0F0D;
pub(super) const BG_SIDEBAR: u32 = 0x0012_0D0B;
pub(super) const BG_CARD: u32 = 0x001F_1613;
pub(super) const BG_SUBCARD: u32 = 0x001B_1310;
pub(super) const BG_FIELD: u32 = 0x0014_0E0C;
pub(super) const BG_BTN: u32 = 0x0030_231E;
pub(super) const BG_BTN_HOVER: u32 = 0x003E_2E28;
pub(super) const BG_BTN_MUTED: u32 = 0x0026_1C18;
pub(super) const BG_TAB_ACTIVE: u32 = 0x0034_1C18;
pub(super) const BG_TAB_HOVER: u32 = 0x0024_1814;
pub(super) const BG_BADGE: u32 = 0x0026_1B17;
pub(super) const BG_BADGE_ACTIVE: u32 = 0x0046_221E;
pub(super) const BG_SWITCH_OFF: u32 = 0x0038_2B26;

pub(super) const BORDER_SUBTLE: u32 = 0x0036_2722;
pub(super) const BORDER_DIVIDER: u32 = 0x002B_1F1B;
pub(super) const BORDER_BTN: u32 = 0x0046_332E;
pub(super) const BORDER_ACTIVE: u32 = 0x00E5_524F;
pub(super) const BORDER_BADGE_ACTIVE: u32 = 0x008A_463E;
pub(super) const BORDER_DANGER: u32 = 0x002C_2454;

pub(super) const ACCENT: u32 = 0x00EC_5658;
pub(super) const ACCENT_HOVER: u32 = 0x00F4_686A;
pub(super) const ACCENT_TEXT: u32 = 0x00FF_988E;
pub(super) const TEXT: u32 = 0x00F9_F5F1;
pub(super) const TEXT_SOFT: u32 = 0x00E1_D5CB;
pub(super) const MUTED: u32 = 0x00A6_948A;
pub(super) const DIM: u32 = 0x0078_655C;
pub(super) const DANGER: u32 = 0x003E_3EE5;
pub(super) const DANGER_HOVER: u32 = 0x0052_52F0;
pub(super) const DANGER_TEXT: u32 = 0x0060_52E0;
pub(super) const SUCCESS: u32 = 0x005E_C522;
pub(super) const WARNING: u32 = 0x0008_B3EA;

/// Milliseconds between UI ticks: status/click-count refresh and hover polling.
pub(super) const UI_POLL_MS: u32 = 60;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(super) struct WinPoint {
    pub(super) x: i32,
    pub(super) y: i32,
}
#[repr(C)]
pub(super) struct Msg {
    pub(super) hwnd: Hwnd,
    pub(super) message: u32,
    pub(super) wparam: Wparam,
    pub(super) lparam: Lparam,
    pub(super) time: u32,
    pub(super) pt: WinPoint,
}
#[repr(C)]
pub(super) struct WndClass {
    pub(super) style: u32,
    pub(super) proc: Option<extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
    pub(super) cls_extra: i32,
    pub(super) wnd_extra: i32,
    pub(super) instance: isize,
    pub(super) icon: isize,
    pub(super) cursor: isize,
    pub(super) background: isize,
    pub(super) menu: *const u16,
    pub(super) class: *const u16,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Rect {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}
#[repr(C)]
pub(super) struct Paint {
    pub(super) dc: isize,
    pub(super) erase: i32,
    pub(super) rect: Rect,
    pub(super) restore: i32,
    pub(super) update: i32,
    pub(super) reserved: [u8; 32],
}
#[repr(C)]
pub(super) struct DrawItem {
    pub(super) control_type: u32,
    pub(super) control_id: u32,
    pub(super) item_id: u32,
    pub(super) action: u32,
    pub(super) state: u32,
    pub(super) window: Hwnd,
    pub(super) dc: isize,
    pub(super) rect: Rect,
    pub(super) data: usize,
}
#[repr(C)]
pub(super) struct SizeWin {
    pub(super) cx: i32,
    pub(super) cy: i32,
}
#[repr(C)]
pub(super) struct MonitorInfo {
    pub(super) cb_size: u32,
    pub(super) rc_monitor: Rect,
    pub(super) rc_work: Rect,
    pub(super) dw_flags: u32,
}
#[repr(C)]
pub(super) struct MinMaxInfo {
    pub(super) pt_reserved: WinPoint,
    pub(super) pt_max_size: WinPoint,
    pub(super) pt_max_position: WinPoint,
    pub(super) pt_min_track_size: WinPoint,
    pub(super) pt_max_track_size: WinPoint,
}

#[repr(C)]
pub(super) struct NotifyIconDataW {
    pub(super) cb_size: u32,
    pub(super) hwnd: Hwnd,
    pub(super) uid: u32,
    pub(super) uflags: u32,
    pub(super) callback_message: u32,
    pub(super) hicon: isize,
    pub(super) sz_tip: [u16; 128],
}

/// Mirrors `OPENFILENAMEW`. Field order and pointer-sized fields matter — this must lay out
/// identically to the real struct for `GetOpenFileNameW`/`GetSaveFileNameW` to read it correctly.
#[repr(C)]
pub(super) struct OpenFileNameW {
    pub(super) l_struct_size: u32,
    pub(super) hwnd_owner: Hwnd,
    pub(super) h_instance: isize,
    pub(super) lpstr_filter: *const u16,
    pub(super) lpstr_custom_filter: *mut u16,
    pub(super) n_max_cust_filter: u32,
    pub(super) n_filter_index: u32,
    pub(super) lpstr_file: *mut u16,
    pub(super) n_max_file: u32,
    pub(super) lpstr_file_title: *mut u16,
    pub(super) n_max_file_title: u32,
    pub(super) lpstr_initial_dir: *const u16,
    pub(super) lpstr_title: *const u16,
    pub(super) flags: u32,
    pub(super) n_file_offset: u16,
    pub(super) n_file_extension: u16,
    pub(super) lpstr_def_ext: *const u16,
    pub(super) l_cust_data: isize,
    pub(super) lpfn_hook: usize,
    pub(super) lp_template_name: *const u16,
    pub(super) pv_reserved: usize,
    pub(super) dw_reserved: u32,
    pub(super) flags_ex: u32,
}

pub(super) const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
pub(super) const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
pub(super) const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
pub(super) const OFN_EXPLORER: u32 = 0x0008_0000;
pub(super) const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

#[link(name = "user32")]
extern "system" {
    pub(super) fn RegisterClassW(class: *const WndClass) -> u16;
    pub(super) fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: isize,
        instance: isize,
        param: *const core::ffi::c_void,
    ) -> Hwnd;
    pub(super) fn DefWindowProcW(
        window: Hwnd,
        message: u32,
        wparam: Wparam,
        lparam: Lparam,
    ) -> Lresult;
    pub(super) fn ShowWindow(window: Hwnd, command: i32) -> i32;
    pub(super) fn UpdateWindow(window: Hwnd) -> i32;
    pub(super) fn InvalidateRect(window: Hwnd, rect: *const Rect, erase: i32) -> i32;
    pub(super) fn MoveWindow(
        window: Hwnd,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        repaint: i32,
    ) -> i32;
    pub(super) fn IsZoomed(window: Hwnd) -> i32;
    pub(super) fn IsDialogMessageW(dialog: Hwnd, message: *const Msg) -> i32;
    pub(super) fn GetMessageW(message: *mut Msg, window: Hwnd, min: u32, max: u32) -> i32;
    pub(super) fn TranslateMessage(message: *const Msg) -> i32;
    pub(super) fn DispatchMessageW(message: *const Msg) -> Lresult;
    pub(super) fn PostMessageW(window: Hwnd, message: u32, wparam: Wparam, lparam: Lparam) -> i32;
    pub(super) fn PostQuitMessage(code: i32);
    pub(super) fn RegisterHotKey(window: Hwnd, id: i32, modifiers: u32, key: u32) -> i32;
    pub(super) fn UnregisterHotKey(window: Hwnd, id: i32) -> i32;
    pub(super) fn GetWindowTextW(window: Hwnd, buffer: *mut u16, max: i32) -> i32;
    pub(super) fn SetWindowTextW(window: Hwnd, text: *const u16) -> i32;
    pub(super) fn GetDlgItem(window: Hwnd, id: i32) -> Hwnd;
    pub(super) fn GetClientRect(window: Hwnd, rect: *mut Rect) -> i32;
    pub(super) fn SetTimer(window: Hwnd, id: usize, elapsed_ms: u32, callback: isize) -> usize;
    pub(super) fn KillTimer(window: Hwnd, id: usize) -> i32;
    pub(super) fn MessageBoxW(
        window: Hwnd,
        text: *const u16,
        caption: *const u16,
        kind: u32,
    ) -> i32;
    pub(super) fn BeginPaint(window: Hwnd, paint: *mut Paint) -> isize;
    pub(super) fn EndPaint(window: Hwnd, paint: *const Paint) -> i32;
    pub(super) fn FillRect(dc: isize, rect: *const Rect, brush: isize) -> i32;
    pub(super) fn CreateSolidBrush(color: u32) -> isize;
    pub(super) fn SetTextColor(dc: isize, color: u32) -> u32;
    pub(super) fn SetBkColor(dc: isize, color: u32) -> u32;
    pub(super) fn SetBkMode(dc: isize, mode: i32) -> i32;
    pub(super) fn DrawTextW(
        dc: isize,
        text: *const u16,
        length: i32,
        rect: *mut Rect,
        format: u32,
    ) -> i32;
    pub(super) fn LoadImageW(
        instance: isize,
        name: *const u16,
        kind: u32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> isize;
    pub(super) fn LoadCursorW(instance: isize, name: *const u16) -> isize;
    pub(super) fn SetCursor(cursor: isize) -> isize;
    pub(super) fn GetDlgCtrlID(window: Hwnd) -> i32;
    pub(super) fn IsWindowVisible(window: Hwnd) -> i32;
    pub(super) fn IsWindowEnabled(window: Hwnd) -> i32;
    pub(super) fn DrawIconEx(
        dc: isize,
        x_left: i32,
        y_top: i32,
        icon: isize,
        cx_width: i32,
        cy_width: i32,
        step_if_ani_cur: u32,
        flicker_free_draw: isize,
        flags: u32,
    ) -> i32;
    pub(super) fn SendMessageW(
        window: Hwnd,
        message: u32,
        wparam: Wparam,
        lparam: Lparam,
    ) -> Lresult;
    pub(super) fn SetProcessDPIAware() -> i32;
    pub(super) fn GetCursorPos(point: *mut WinPoint) -> i32;
    pub(super) fn ScreenToClient(window: Hwnd, point: *mut WinPoint) -> i32;
    pub(super) fn GetFocus() -> Hwnd;
    pub(super) fn SetFocus(window: Hwnd) -> Hwnd;
    pub(super) fn GetKeyState(key: i32) -> i16;
    pub(super) fn SetCapture(window: Hwnd) -> Hwnd;
    pub(super) fn ReleaseCapture() -> i32;
    pub(super) fn EnableWindow(window: Hwnd, enabled: i32) -> i32;
    pub(super) fn WindowFromPoint(point: WinPoint) -> Hwnd;
    pub(super) fn GetAncestor(window: Hwnd, flags: u32) -> Hwnd;
    pub(super) fn GetWindowRect(window: Hwnd, rect: *mut Rect) -> i32;
    pub(super) fn GetDC(window: Hwnd) -> isize;
    pub(super) fn ReleaseDC(window: Hwnd, dc: isize) -> i32;
    pub(super) fn DrawFocusRect(dc: isize, rect: *const Rect) -> i32;
    pub(super) fn MonitorFromWindow(window: Hwnd, flags: u32) -> isize;
    pub(super) fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    pub(super) fn OpenClipboard(window: Hwnd) -> i32;
    pub(super) fn EmptyClipboard() -> i32;
    pub(super) fn SetClipboardData(format: u32, mem: isize) -> isize;
    pub(super) fn CloseClipboard() -> i32;
    pub(super) fn SetForegroundWindow(window: Hwnd) -> i32;
    pub(super) fn IsIconic(window: Hwnd) -> i32;
    pub(super) fn DestroyWindow(window: Hwnd) -> i32;
    pub(super) fn RegisterWindowMessageW(name: *const u16) -> u32;
    pub(super) fn CreatePopupMenu() -> isize;
    pub(super) fn AppendMenuW(menu: isize, flags: u32, item_id: usize, text: *const u16) -> i32;
    pub(super) fn TrackPopupMenu(
        menu: isize,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        window: Hwnd,
        rect: *const Rect,
    ) -> i32;
    pub(super) fn DestroyMenu(menu: isize) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    pub(super) fn GetModuleHandleW(name: *const u16) -> isize;
    pub(super) fn GlobalAlloc(flags: u32, bytes: usize) -> isize;
    pub(super) fn GlobalLock(mem: isize) -> *mut core::ffi::c_void;
    pub(super) fn GlobalUnlock(mem: isize) -> i32;
    pub(super) fn GlobalFree(mem: isize) -> isize;
}
#[link(name = "gdi32")]
extern "system" {
    pub(super) fn GetDeviceCaps(dc: isize, index: i32) -> i32;
    pub(super) fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face_name: *const u16,
    ) -> isize;
    pub(super) fn RoundRect(
        dc: isize,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        ellipse_width: i32,
        ellipse_height: i32,
    ) -> i32;
    pub(super) fn Rectangle(dc: isize, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    pub(super) fn Ellipse(dc: isize, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    pub(super) fn MoveToEx(dc: isize, x: i32, y: i32, pt: *mut WinPoint) -> i32;
    pub(super) fn LineTo(dc: isize, x: i32, y: i32) -> i32;
    pub(super) fn Polygon(dc: isize, apt: *const WinPoint, cpt: i32) -> i32;
    pub(super) fn GetTextExtentPoint32W(
        dc: isize,
        string: *const u16,
        count: i32,
        size: *mut SizeWin,
    ) -> i32;
    pub(super) fn SelectObject(dc: isize, object: isize) -> isize;
    pub(super) fn GetStockObject(index: i32) -> isize;
    pub(super) fn SetDCPenColor(dc: isize, color: u32) -> u32;
    pub(super) fn SetDCBrushColor(dc: isize, color: u32) -> u32;
    pub(super) fn CreatePen(style: i32, width: i32, color: u32) -> isize;
    pub(super) fn CreateCompatibleDC(dc: isize) -> isize;
    pub(super) fn CreateCompatibleBitmap(dc: isize, width: i32, height: i32) -> isize;
    pub(super) fn BitBlt(
        dest_dc: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        src_dc: isize,
        src_x: i32,
        src_y: i32,
        rop: u32,
    ) -> i32;
    pub(super) fn DeleteObject(object: isize) -> i32;
    pub(super) fn DeleteDC(dc: isize) -> isize;
}
#[link(name = "dwmapi")]
extern "system" {
    pub(super) fn DwmSetWindowAttribute(
        window: Hwnd,
        attribute: u32,
        value: *const core::ffi::c_void,
        size: u32,
    ) -> i32;
}
#[link(name = "comdlg32")]
extern "system" {
    pub(super) fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    pub(super) fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    pub(super) fn ShellExecuteW(
        hwnd: Hwnd,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show_cmd: i32,
    ) -> isize;
    pub(super) fn Shell_NotifyIconW(message: u32, data: *const NotifyIconDataW) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    pub(super) fn RegOpenKeyExW(
        hkey: isize,
        sub_key: *const u16,
        options: u32,
        sam_desired: u32,
        result: *mut isize,
    ) -> i32;
    pub(super) fn RegQueryValueExW(
        hkey: isize,
        value_name: *const u16,
        reserved: *const u32,
        kind: *mut u32,
        data: *mut u8,
        data_len: *mut u32,
    ) -> i32;
    pub(super) fn RegSetValueExW(
        hkey: isize,
        value_name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        data_len: u32,
    ) -> i32;
    pub(super) fn RegDeleteValueW(hkey: isize, value_name: *const u16) -> i32;
    pub(super) fn RegCloseKey(hkey: isize) -> i32;
}

pub(super) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub(super) fn integer_resource(id: u16) -> *const u16 {
    usize::from(id) as *const u16
}
