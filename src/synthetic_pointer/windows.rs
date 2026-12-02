use super::*;
use std::{
    ffi::{c_char, c_void, CStr},
    sync::Mutex,
};
type Handle = isize;
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WinPoint {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PointerInfo {
    pointer_type: u32,
    pointer_id: u32,
    frame_id: u32,
    pointer_flags: u32,
    source_device: Handle,
    hwnd_target: Handle,
    pt_pixel_location: WinPoint,
    pt_himetric_location: WinPoint,
    pt_pixel_location_raw: WinPoint,
    pt_himetric_location_raw: WinPoint,
    time: u32,
    history_count: u32,
    input_data: i32,
    key_states: u32,
    performance_count: u64,
    button_change_type: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PointerPenInfo {
    pointer_info: PointerInfo,
    pen_flags: u32,
    pen_mask: u32,
    pressure: u32,
    rotation: u32,
    tilt_x: i32,
    tilt_y: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
union PointerTypeData {
    pen_info: PointerPenInfo,
    padding: [u64; 18],
}
#[repr(C)]
#[derive(Clone, Copy)]
struct PointerTypeInfo {
    pointer_type: u32,
    data: PointerTypeData,
}
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<PointerInfo>() == 96);
    assert!(std::mem::size_of::<PointerPenInfo>() == 120);
    assert!(std::mem::size_of::<PointerTypeInfo>() == 152);
};
#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(std::mem::size_of::<PointerInfo>() == 88);
    assert!(std::mem::size_of::<PointerPenInfo>() == 112);
    assert!(std::mem::size_of::<PointerTypeInfo>() == 144);
};
type CreateFn = unsafe extern "system" fn(u32, u32, u32) -> Handle;
type InjectFn = unsafe extern "system" fn(Handle, *const PointerTypeInfo, u32) -> i32;
type DestroyFn = unsafe extern "system" fn(Handle);
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetProcAddress(module: Handle, name: *const c_char) -> *mut c_void;
    fn GetLastError() -> u32;
}
const PT_PEN: u32 = 3;
const FEEDBACK_NONE: u32 = 3;
const NEW: u32 = 1;
const INRANGE: u32 = 2;
const INCONTACT: u32 = 4;
const FIRSTBUTTON: u32 = 0x10;
const DOWN: u32 = 0x10000;
const UP: u32 = 0x40000;
const FIRST_DOWN: u32 = 1;
const FIRST_UP: u32 = 2;
const PEN_MASK_PRESSURE: u32 = 1;
const ERROR_NOT_READY: u32 = 21;
struct Device {
    handle: Handle,
    inject: InjectFn,
    destroy: DestroyFn,
}
// SAFETY: the opaque handle and immutable function pointers may move between threads; every API
// operation is serialized by SyntheticPenDevice's Mutex and Windows owns pointed-to state.
unsafe impl Send for Device {}
// SAFETY: shared Device access occurs only behind the same Mutex, including destruction after
// exclusive ownership is recovered during drop.
unsafe impl Sync for Device {}
impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: handle was returned by create, remains uniquely owned by Device, and destroy is
        // the matching function resolved from the same loaded system module.
        unsafe { (self.destroy)(self.handle) }
    }
}
/// Owned Windows synthetic-pen handle serialized across dispatch and emergency release.
///
/// Dropping the final value destroys the underlying device. Successful construction proves API
/// availability only; browser acceptance remains gated as [`IndependentPointerCapability::AvailableUnverified`].
pub struct SyntheticPenDevice {
    device: Mutex<Device>,
}
impl SyntheticPenDevice {
    /// Dynamically loads the documented synthetic-pointer APIs and creates one-contact pen device.
    ///
    /// Returns [`TargetedPointerError::Unsupported`] when the APIs are absent and
    /// [`TargetedPointerError::DeviceUnavailable`] when Windows rejects device creation.
    pub fn create() -> Result<Self, TargetedPointerError> {
        let user32: Vec<u16> = "user32.dll\0".encode_utf16().collect();
        // SAFETY: user32 is a live NUL-terminated UTF-16 name and GetModuleHandleW only borrows it.
        let module = unsafe { GetModuleHandleW(user32.as_ptr()) };
        if module == 0 {
            return Err(TargetedPointerError::Unsupported);
        }
        fn symbol(module: Handle, name: &CStr) -> *mut c_void {
            // SAFETY: module is the live user32 module handle and name is NUL-terminated; the
            // returned address is validated for null before conversion or use.
            unsafe { GetProcAddress(module, name.as_ptr()) }
        }
        let create = symbol(module, c"CreateSyntheticPointerDevice");
        let inject = symbol(module, c"InjectSyntheticPointerInput");
        let destroy = symbol(module, c"DestroySyntheticPointerDevice");
        if create.is_null() || inject.is_null() || destroy.is_null() {
            return Err(TargetedPointerError::Unsupported);
        }
        // SAFETY: each non-null address was resolved by its exact documented export name from
        // user32.dll and is converted to the corresponding system-ABI signature declared above.
        let create: CreateFn = unsafe { std::mem::transmute(create) };
        // SAFETY: same exact-export and ABI guarantee as create.
        let inject: InjectFn = unsafe { std::mem::transmute(inject) };
        // SAFETY: same exact-export and ABI guarantee as create.
        let destroy: DestroyFn = unsafe { std::mem::transmute(destroy) };
        // SAFETY: create is the validated API pointer; PT_PEN, one contact, and no feedback are
        // documented argument values and no caller-owned pointer crosses the boundary.
        let handle = unsafe { create(PT_PEN, 1, FEEDBACK_NONE) };
        if handle == 0 {
            // SAFETY: called immediately on the same thread after the failing Win32 API.
            let code = unsafe { GetLastError() };
            return Err(TargetedPointerError::DeviceUnavailable(code));
        }
        Ok(Self {
            device: Mutex::new(Device {
                handle,
                inject,
                destroy,
            }),
        })
    }
    /// Reports API/device availability without claiming external browser verification.
    pub fn capability(&self) -> IndependentPointerCapability {
        IndependentPointerCapability::AvailableUnverified
    }
    /// Serializes and injects one contact transition, retrying transient `ERROR_NOT_READY` twice.
    ///
    /// Returns a distinct release rejection for an unaccepted up frame so the engine preserves
    /// pessimistic ownership and can retry during safe release.
    pub fn send(&self, event: TargetedPointerEvent) -> Result<(), TargetedPointerError> {
        let (point, flags, change, is_release) = match event {
            TargetedPointerEvent::PrimaryDown(p) => (
                p,
                NEW | INRANGE | INCONTACT | DOWN | FIRSTBUTTON,
                FIRST_DOWN,
                false,
            ),
            TargetedPointerEvent::PrimaryUp(p) => (p, UP, FIRST_UP, true),
        };
        let mut pen = PointerPenInfo::default();
        pen.pointer_info.pointer_type = PT_PEN;
        pen.pointer_info.pointer_id = 1;
        pen.pointer_info.pointer_flags = flags;
        pen.pointer_info.pt_pixel_location = WinPoint {
            x: point.x,
            y: point.y,
        };
        pen.pointer_info.button_change_type = change;
        pen.pen_mask = PEN_MASK_PRESSURE;
        pen.pressure = if is_release { 0 } else { 320 };
        let frame = PointerTypeInfo {
            pointer_type: PT_PEN,
            data: PointerTypeData { pen_info: pen },
        };
        let guard = self
            .device
            .lock()
            .map_err(|_| TargetedPointerError::DeviceUnavailable(0))?;
        for attempt in 0..=2 {
            // SAFETY: guard keeps the device alive and serialized; frame points to one fully
            // initialized PointerTypeInfo value for the synchronous one-frame call.
            let accepted = unsafe { (guard.inject)(guard.handle, &frame, 1) };
            if accepted != 0 {
                return Ok(());
            }
            // SAFETY: queried immediately after the failing injection on the same thread.
            let code = unsafe { GetLastError() };
            if code != ERROR_NOT_READY || attempt == 2 {
                return Err(if is_release {
                    TargetedPointerError::ReleaseRejected(code)
                } else {
                    TargetedPointerError::InjectionRejected(code)
                });
            }
            std::thread::yield_now();
        }
        unreachable!()
    }
}
#[test]
fn ffi_layout_is_pointer_aligned_and_large_enough() {
    assert_eq!(std::mem::size_of::<WinPoint>(), 8);
    assert_eq!(
        std::mem::align_of::<PointerInfo>(),
        std::mem::align_of::<usize>()
    );
    assert_eq!(std::mem::size_of::<PointerTypeInfo>(), 152);
}
