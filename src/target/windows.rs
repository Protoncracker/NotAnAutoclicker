use super::*;
use crate::engine::ForegroundGate;
use crate::types::{
    Point, RuntimeWindowIdentity, Size, TargetAnchor, TargetBinding, TargetPauseReason,
};

type Hwnd = isize;

#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> Hwnd;
    fn GetWindowThreadProcessId(window: Hwnd, process_id: *mut u32) -> u32;
    fn GetWindowTextW(window: Hwnd, buffer: *mut u16, max: i32) -> i32;
    fn GetAncestor(window: Hwnd, flags: u32) -> Hwnd;
    fn IsWindow(window: Hwnd) -> i32;
    fn IsWindowVisible(window: Hwnd) -> i32;
    fn IsIconic(window: Hwnd) -> i32;
    fn GetClientRect(window: Hwnd, rect: *mut Rect) -> i32;
    fn ClientToScreen(window: Hwnd, point: *mut WinPoint) -> i32;
    fn ScreenToClient(window: Hwnd, point: *mut WinPoint) -> i32;
    fn WindowFromPoint(point: WinPoint) -> Hwnd;
    fn GetCursorPos(point: *mut WinPoint) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> isize;
    fn QueryFullProcessImageNameW(
        process: isize,
        flags: u32,
        buffer: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn CloseHandle(handle: isize) -> i32;
    fn GetCurrentProcessId() -> u32;
}

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const GA_ROOT: u32 = 2;
#[repr(C)]
#[derive(Clone, Copy)]
struct WinPoint {
    x: i32,
    y: i32,
}
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

fn root(window: Hwnd) -> Hwnd {
    if window == 0 {
        0
    } else {
        // SAFETY: window is treated as an opaque candidate handle; GetAncestor validates it and
        // retains no caller-owned memory.
        unsafe { GetAncestor(window, GA_ROOT) }
    }
}

fn window_title(window: Hwnd) -> String {
    let mut buffer = [0u16; 512];
    // SAFETY: buffer is writable for its reported length and window is an opaque HWND candidate;
    // the call writes at most max UTF-16 units and retains no pointer.
    let length = unsafe { GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
    if length <= 0 {
        String::new()
    } else {
        let mut title = String::from_utf16_lossy(&buffer[..length as usize]);
        if length as usize == buffer.len() - 1 {
            title.push('…');
        }
        title
    }
}

fn process_name(pid: u32) -> Result<String, String> {
    // SAFETY: pid is a numeric OS identifier and no raw pointer crosses this call.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle == 0 {
        return Err("could not inspect the target process".into());
    }
    let mut buffer = [0u16; 512];
    let mut size = buffer.len() as u32;
    // SAFETY: handle is live and owned here; buffer and size are writable for this synchronous
    // call, with size initialized to the buffer capacity.
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size) };
    // SAFETY: handle was successfully opened above and ownership ends exactly once here.
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        return Err("could not read the target process name".into());
    }
    let path = String::from_utf16_lossy(&buffer[..size as usize]);
    Ok(path.rsplit(['\\', '/']).next().unwrap_or(&path).to_string())
}

/// Captures the external foreground root and current physical cursor position. No input is
/// injected and the runtime HWND is stored only as an opaque in-memory id.
pub fn capture_foreground(app_window: Hwnd) -> Result<TargetBinding, String> {
    // SAFETY: GetForegroundWindow has no pointer arguments and returns an opaque borrowed HWND.
    let foreground = unsafe { GetForegroundWindow() };
    let mut cursor = WinPoint { x: 0, y: 0 };
    // SAFETY: cursor points to valid writable WinPoint storage for the synchronous call.
    if unsafe { GetCursorPos(&mut cursor) } == 0 {
        return Err("could not read the cursor position".into());
    }
    capture_window_at(
        app_window,
        foreground,
        Point {
            x: cursor.x,
            y: cursor.y,
        },
    )
}

/// Captures the root containing `screen_point`; suitable for the release of a captured
/// finder drag, which prevents that release from reaching the external target.
pub fn capture_at_screen_point(
    app_window: Hwnd,
    screen_point: Point,
) -> Result<TargetBinding, String> {
    // SAFETY: WinPoint is passed by value with the documented ABI and contains only coordinates.
    let candidate = unsafe {
        WindowFromPoint(WinPoint {
            x: screen_point.x,
            y: screen_point.y,
        })
    };
    capture_window_at(app_window, candidate, screen_point)
}

fn capture_window_at(
    app_window: Hwnd,
    candidate: Hwnd,
    screen_point: Point,
) -> Result<TargetBinding, String> {
    let window = root(candidate);
    let selectable = if window != 0 {
        // SAFETY: these inspection APIs accept opaque candidate HWND values, have no pointer
        // arguments, and retain no caller-owned data.
        unsafe { IsWindow(window) != 0 && IsWindowVisible(window) != 0 && IsIconic(window) == 0 }
    } else {
        false
    };
    if !selectable {
        return Err("select a visible, non-minimized application window".into());
    }
    if window == root(app_window) {
        return Err("NotAnAutoclicker cannot target its own window".into());
    }
    let mut pid = 0;
    // SAFETY: pid is valid writable storage and window was validated live above.
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    // SAFETY: GetCurrentProcessId has no arguments or caller-owned memory.
    let current_pid = unsafe { GetCurrentProcessId() };
    if pid == 0 || pid == current_pid {
        return Err("NotAnAutoclicker cannot target its own process".into());
    }
    let mut client = WinPoint {
        x: screen_point.x,
        y: screen_point.y,
    };
    // SAFETY: window is validated and client points to initialized writable storage.
    if unsafe { ScreenToClient(window, &mut client) } == 0 {
        return Err("could not convert the selected point".into());
    }
    let mut rect = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: window is validated and rect is writable for the complete Rect structure.
    if unsafe { GetClientRect(window, &mut rect) } == 0
        || client.x < rect.left
        || client.y < rect.top
        || client.x >= rect.right
        || client.y >= rect.bottom
    {
        return Err("select a point inside the target client area".into());
    }
    let process_name = process_name(pid)?;
    Ok(TargetBinding {
        identity: RuntimeWindowIdentity {
            root_id: window as usize as u64,
            process_id: pid,
            process_name,
            title: window_title(window),
        },
        anchor: TargetAnchor {
            client_point: Point {
                x: client.x,
                y: client.y,
            },
            reference_size: Size {
                width: rect.right - rect.left,
                height: rect.bottom - rect.top,
            },
        },
    })
}

/// Revalidates exact runtime identity, foreground ownership, client bounds, and point
/// coverage, then resolves the current screen coordinate for one targeted tap.
pub fn resolve_binding(binding: &TargetBinding) -> Result<Point, TargetPauseReason> {
    let window = binding.identity.root_id as usize as Hwnd;
    // SAFETY: IsWindow accepts opaque values and performs the validity check without dereferencing
    // caller-owned memory.
    if window == 0 || unsafe { IsWindow(window) } == 0 {
        return Err(TargetPauseReason::Closed);
    }
    let mut pid = 0;
    // SAFETY: window is live after IsWindow and pid is writable storage.
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid != binding.identity.process_id {
        return Err(TargetPauseReason::RecycledWindow);
    }
    // SAFETY: window remains a validated opaque HWND and IsIconic takes no pointers.
    if unsafe { IsIconic(window) } != 0 {
        return Err(TargetPauseReason::Minimized);
    }
    // SAFETY: GetForegroundWindow has no pointer arguments and returns a borrowed opaque HWND.
    let foreground = unsafe { GetForegroundWindow() };
    if root(foreground) != window {
        return Err(TargetPauseReason::NotForeground);
    }
    let mut rect = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: window is live and rect is writable for the complete structure.
    if unsafe { GetClientRect(window, &mut rect) } == 0 {
        return Err(TargetPauseReason::InspectionDenied);
    }
    let p = binding.anchor.client_point;
    if p.x < rect.left || p.y < rect.top || p.x >= rect.right || p.y >= rect.bottom {
        return Err(TargetPauseReason::PointOutsideClient);
    }
    let mut screen = WinPoint { x: p.x, y: p.y };
    // SAFETY: window is live and screen points to initialized writable WinPoint storage.
    if unsafe { ClientToScreen(window, &mut screen) } == 0 {
        return Err(TargetPauseReason::InspectionDenied);
    }
    // SAFETY: screen is passed by value using the documented WinPoint ABI.
    let covering = unsafe { WindowFromPoint(screen) };
    if root(covering) != window {
        return Err(TargetPauseReason::PointCovered);
    }
    Ok(Point {
        x: screen.x,
        y: screen.y,
    })
}

/// The foreground window's title, or empty if there is none or it could not be read.
fn foreground_title() -> String {
    // SAFETY: GetForegroundWindow has no pointer arguments and returns a borrowed opaque HWND.
    let window = unsafe { GetForegroundWindow() };
    if window == 0 {
        return String::new();
    }
    let mut buffer = [0u16; 512];
    // SAFETY: buffer is writable for max UTF-16 units and remains live for the synchronous call.
    let length = unsafe { GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
    if length <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buffer[..length as usize])
    }
}

/// The executable file name (not the full path) owning the foreground window, or empty if
/// there is no foreground window or its process could not be queried — e.g. an elevated
/// process this one has no permission to inspect.
fn foreground_process_name() -> String {
    // SAFETY: GetForegroundWindow has no pointer arguments and returns a borrowed opaque HWND.
    let window = unsafe { GetForegroundWindow() };
    if window == 0 {
        return String::new();
    }

    let mut pid = 0u32;
    // SAFETY: pid is valid writable storage; invalid/stale HWNDs are reported by a zero result.
    if unsafe { GetWindowThreadProcessId(window, &mut pid) } == 0 {
        return String::new();
    }

    process_name(pid).unwrap_or_default()
}

/// Checks the real foreground window against a `TargetSpec`. Process-name comparison is
/// case-insensitive, matching Windows' own treatment of executable names.
pub struct WindowsForegroundGate;

impl ForegroundGate for WindowsForegroundGate {
    fn is_target_foreground(&self, target: &TargetSpec) -> bool {
        match target {
            TargetSpec::ForegroundProcess(name) => {
                foreground_process_name().eq_ignore_ascii_case(name)
            }
            TargetSpec::ForegroundTitle(title) => foreground_title() == *title,
        }
    }
}
