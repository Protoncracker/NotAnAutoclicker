use notanautoclicker::{
    target::{parse_target, resolve_snapshot, RuntimeWindowSnapshot},
    types::{
        Point, RuntimeWindowIdentity, Size, TargetAnchor, TargetBinding, TargetPauseReason,
        TargetSpec,
    },
};

fn binding() -> TargetBinding {
    TargetBinding {
        identity: RuntimeWindowIdentity {
            root_id: 44,
            process_id: 7,
            process_name: "firefox.exe".into(),
            title: "Probe".into(),
        },
        anchor: TargetAnchor {
            client_point: Point { x: 40, y: 50 },
            reference_size: Size {
                width: 800,
                height: 600,
            },
        },
    }
}

#[test]
fn legacy_target_prefix_matching_is_case_insensitive() {
    assert_eq!(
        parse_target("PROCESS:notepad.exe").unwrap(),
        Some(TargetSpec::ForegroundProcess("notepad.exe".into()))
    );
    assert_eq!(
        parse_target("Title:Untitled").unwrap(),
        Some(TargetSpec::ForegroundTitle("Untitled".into()))
    );
}
fn snapshot() -> RuntimeWindowSnapshot {
    RuntimeWindowSnapshot {
        root_id: 44,
        process_id: 7,
        exists: true,
        minimized: false,
        foreground_root: 44,
        covering_root: 44,
        client_size: Size {
            width: 800,
            height: 600,
        },
        client_origin_screen: Point { x: 100, y: 200 },
    }
}
#[test]
fn same_exact_root_resolves_after_temporary_loss() {
    let b = binding();
    let mut s = snapshot();
    s.foreground_root = 99;
    assert_eq!(
        resolve_snapshot(&b, s),
        Err(TargetPauseReason::NotForeground)
    );
    assert_eq!(
        resolve_snapshot(&b, snapshot()),
        Ok(Point { x: 140, y: 250 })
    );
}
#[test]
fn another_firefox_window_is_not_the_same_runtime_target() {
    let mut s = snapshot();
    s.root_id = 45;
    assert_eq!(
        resolve_snapshot(&binding(), s),
        Err(TargetPauseReason::RecycledWindow)
    );
}
#[test]
fn recycled_pid_closed_covered_and_outside_are_distinct() {
    let b = binding();
    let mut s = snapshot();
    s.process_id = 8;
    assert_eq!(
        resolve_snapshot(&b, s),
        Err(TargetPauseReason::RecycledWindow)
    );
    let mut s = snapshot();
    s.exists = false;
    assert_eq!(resolve_snapshot(&b, s), Err(TargetPauseReason::Closed));
    let mut s = snapshot();
    s.covering_root = 99;
    assert_eq!(
        resolve_snapshot(&b, s),
        Err(TargetPauseReason::PointCovered)
    );
    let mut s = snapshot();
    s.client_size = Size {
        width: 10,
        height: 10,
    };
    assert_eq!(
        resolve_snapshot(&b, s),
        Err(TargetPauseReason::PointOutsideClient)
    );
}
