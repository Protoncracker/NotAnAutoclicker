#![cfg(windows)]
use notanautoclicker::{
    synthetic_pointer::{windows::SyntheticPenDevice, TargetedPointerEvent},
    target::windows::{capture_foreground, resolve_binding},
    types::Point,
};

#[test]
#[ignore = "injects a real synthetic pen tap; requires explicit guarded environment"]
fn guarded_real_synthetic_pen_tap() {
    assert_eq!(
        std::env::var("NAAC_POINTER_TEST").as_deref(),
        Ok("I_UNDERSTAND"),
        "set NAAC_POINTER_TEST=I_UNDERSTAND only on a disposable desktop"
    );
    let expected = std::env::var("NAAC_TARGET_PROCESS")
        .expect("set NAAC_TARGET_PROCESS to the exact foreground executable name");
    let x: i32 = std::env::var("NAAC_TARGET_X")
        .expect("set NAAC_TARGET_X")
        .parse()
        .expect("NAAC_TARGET_X must be i32");
    let y: i32 = std::env::var("NAAC_TARGET_Y")
        .expect("set NAAC_TARGET_Y")
        .parse()
        .expect("NAAC_TARGET_Y must be i32");
    let binding = capture_foreground(0).expect("foreground target and cursor must be inspectable");
    assert!(
        binding
            .identity
            .process_name
            .eq_ignore_ascii_case(&expected),
        "unexpected foreground process"
    );
    let point = Point { x, y };
    assert_eq!(
        resolve_binding(&binding),
        Ok(point),
        "guard coordinates must equal the captured, still-eligible cursor point"
    );
    let device = SyntheticPenDevice::create().expect("synthetic pen capability required");
    device
        .send(TargetedPointerEvent::PrimaryDown(point))
        .expect("down rejected");
    device
        .send(TargetedPointerEvent::PrimaryUp(point))
        .expect("up rejected");
}
