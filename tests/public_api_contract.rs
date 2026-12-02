//! Compile-time characterization of the crate's public Rust interface.
//!
//! Most assertions are function-pointer assignments: moving an item, changing an argument or
//! return type, or narrowing visibility fails this test at compile time before a refactor can
//! accidentally become an interface change.

use notanautoclicker::{
    backend::{self, InputBackend, NullBackend},
    config::{Config, ConfigError},
    engine::{AlwaysForeground, Engine, ForegroundGate},
    hotkey_capture::{CaptureOutcome, HotkeyCaptureState, Modifier},
    hotkeys::{self, HotkeyChord},
    macro_engine::{self, Macro, MacroError, MacroPlayer},
    recorder::Recorder,
    replay::{RecordedEvent, Recording, ReplayPlayer},
    ring_buffer::SpscRing,
    settings::{AppSettings, PersistedAnchor, PointerStrategy, TargetMode, SETTINGS_VERSION},
    sliding::{self, SlidingCurve},
    synthetic_pointer::{IndependentPointerCapability, TargetedPointerError, TargetedPointerEvent},
    target::{self, RuntimeWindowSnapshot},
    target_picker::{PickerOutcome, PickerState, SelectionCancelReason, TargetPicker},
    timing,
    types::{
        ClickMode, InputEvent, MacroActionKind, MacroStep, MouseButton, Point,
        RuntimeWindowIdentity, Size, TargetAnchor, TargetBinding, TargetPauseReason, TargetPoint,
        TargetSpec,
    },
    ui_state::{HotkeySlot, UiEvent, UiRunState},
};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

fn assert_backend_trait<T: InputBackend>() {
    let _: fn(&T, InputEvent) -> Result<(), String> = T::send;
    let _: fn(&T, MouseButton) -> Result<(), String> = T::click;
    let _: fn(&T) -> IndependentPointerCapability = T::targeted_pointer_capability;
    let _: fn(&T, TargetedPointerEvent) -> Result<(), String> = T::send_targeted_pointer;
}

fn assert_gate_trait<T: ForegroundGate>() {
    let _: fn(&T, &TargetSpec) -> bool = T::is_target_foreground;
}

#[test]
fn public_paths_and_signatures_remain_stable() {
    assert_backend_trait::<NullBackend>();
    assert_gate_trait::<AlwaysForeground>();

    let _: fn(i32, i32, i32) -> i32 = backend::normalize_absolute_axis;
    let _: fn(i32, i32, i32, i32, i32, i32) -> (i32, i32) = backend::normalize_absolute_point;

    let _: fn(&str) -> Result<Config, ConfigError> = Config::parse;
    let _: fn(&Path) -> Result<Config, ConfigError> = Config::load;
    let _: fn(&Config, &Path) -> std::io::Result<()> = Config::save;
    let _: for<'a> fn(&'a Config, &str) -> Option<&'a str> = Config::get;
    let _: fn(&mut Config, &str) = Config::remove;

    type TestEngine = Engine<NullBackend>;
    let _: fn(Arc<NullBackend>, Duration) -> TestEngine = TestEngine::new;
    let _: fn(Arc<NullBackend>, Duration, Arc<dyn ForegroundGate>) -> TestEngine =
        TestEngine::with_gate;
    let _: fn(&TestEngine, Duration) -> Result<(), &'static str> =
        TestEngine::set_free_run_interval;
    let _: fn(&TestEngine) -> Duration = TestEngine::interval;
    let _: fn(&TestEngine) = TestEngine::start;
    let _: fn(&TestEngine) -> bool = TestEngine::is_running;
    let _: fn(&TestEngine) -> u64 = TestEngine::click_count;
    let _: fn(&TestEngine) -> u64 = TestEngine::observable_run_state;
    let _: fn(&TestEngine) -> Option<TargetPauseReason> = TestEngine::pause_reason;
    let _: fn(&TestEngine, Option<TargetSpec>) = TestEngine::set_target;
    let _: fn(&TestEngine) -> Option<TargetSpec> = TestEngine::target;
    let _: fn(&TestEngine) -> bool = TestEngine::release_failed;
    let _: fn(&TestEngine) -> bool = TestEngine::any_held;
    let _: fn(&TestEngine) = TestEngine::stop;
    let _: fn(&TestEngine) = TestEngine::release_held;
    let _: fn(&TestEngine) -> Result<(), String> = TestEngine::run_free_run;
    type ResolveFn = fn() -> Result<Point, TargetPauseReason>;
    let _: fn(&TestEngine, ResolveFn) -> Result<(), String> =
        TestEngine::run_targeted_free_run::<ResolveFn>;
    let _: fn(&TestEngine, &[TargetPoint]) -> Result<(), String> = TestEngine::run_multipoint;
    let _: fn(&TestEngine, Macro) -> Result<(), String> = TestEngine::run_macro;
    let _: fn(&TestEngine, Recording, f64) -> Result<(), String> = TestEngine::run_replay;
    let _: fn(&TestEngine, Vec<MouseButton>, Duration) -> Result<(), String> =
        TestEngine::run_synchronous;
    let _: fn(&TestEngine, MouseButton) -> Result<(), String> = TestEngine::run_long_click;

    let chord = HotkeyChord::new(hotkeys::MOD_CONTROL, 0x75).unwrap();
    let _: fn(u32, u32) -> Result<HotkeyChord, String> = HotkeyChord::new;
    let _: fn(HotkeyChord) -> u32 = HotkeyChord::modifiers;
    let _: fn(HotkeyChord) -> u32 = HotkeyChord::vk;
    let _: fn(HotkeyChord, HotkeyChord) -> Result<(), String> = hotkeys::validate_distinct;
    let _: fn(&str) -> Result<(u32, u32), String> = hotkeys::parse;
    let _: fn(u32, u32) -> String = hotkeys::format;
    let _: [u32; 4] = [
        hotkeys::MOD_ALT,
        hotkeys::MOD_CONTROL,
        hotkeys::MOD_SHIFT,
        hotkeys::MOD_WIN,
    ];

    let _: fn(HotkeyChord) -> HotkeyCaptureState = HotkeyCaptureState::begin;
    let _: fn(&HotkeyCaptureState) -> HotkeyChord = HotkeyCaptureState::previous;
    let _: fn(&HotkeyCaptureState) -> u32 = HotkeyCaptureState::held_modifiers;
    let _: fn(&HotkeyCaptureState) -> bool = HotkeyCaptureState::is_active;
    let _: fn(&mut HotkeyCaptureState, Modifier, bool) -> CaptureOutcome =
        HotkeyCaptureState::modifier;
    let _: fn(&mut HotkeyCaptureState, u32, bool) -> Result<CaptureOutcome, String> =
        HotkeyCaptureState::key_down;
    let _: fn(&mut HotkeyCaptureState) -> CaptureOutcome = HotkeyCaptureState::focus_lost;

    let _: fn(Macro) -> MacroPlayer = MacroPlayer::new;
    let _: fn(&mut MacroPlayer) -> Option<(Duration, MacroActionKind)> = MacroPlayer::step;
    let _: fn(&mut MacroPlayer) = MacroPlayer::reset;
    let _: fn(&Recording) -> Macro = macro_engine::from_recording;
    let _: fn(&Path, &Macro) -> Result<(), MacroError> = macro_engine::save_macro;
    let _: fn(&Path) -> Result<Macro, MacroError> = macro_engine::load_macro;

    let _: fn() -> Recorder = Recorder::new;
    let _: fn(&mut Recorder) = Recorder::start;
    let _: fn(&mut Recorder, Instant, InputEvent) = Recorder::record_at;
    let _: fn(&mut Recorder, InputEvent) = Recorder::record;
    let _: fn(&mut Recorder) -> Recording = Recorder::stop;
    let _: fn(&Recorder) -> bool = Recorder::is_recording;
    let _: fn(&Recorder) -> usize = Recorder::len;
    let _: fn(&Recorder) -> bool = Recorder::is_empty;

    let _: fn(Recording) -> ReplayPlayer = ReplayPlayer::new;
    let _: for<'a> fn(&'a mut ReplayPlayer) -> Option<&'a RecordedEvent> = ReplayPlayer::step;
    let _: fn(&mut ReplayPlayer) = ReplayPlayer::reset;

    let ring = SpscRing::<u32, 8>::new();
    let _: fn() -> SpscRing<u32, 8> = SpscRing::<u32, 8>::new;
    let _: fn(&SpscRing<u32, 8>, u32) -> Result<(), u32> = SpscRing::<u32, 8>::push;
    let _: fn(&SpscRing<u32, 8>) -> Option<u32> = SpscRing::<u32, 8>::pop;
    let _: fn(&SpscRing<u32, 8>) -> bool = SpscRing::<u32, 8>::is_empty;
    assert!(ring.is_empty());

    let _: u32 = SETTINGS_VERSION;
    let _: fn(&Config) -> Result<AppSettings, String> = AppSettings::from_config;
    let _: fn(&AppSettings, &mut Config) = AppSettings::apply_to_config;

    let _: fn(Point, Point, Duration, usize, SlidingCurve, MouseButton) -> Macro =
        sliding::build_drag_macro;
    let _: Duration = timing::SPIN_WINDOW;
    let _: fn(Duration) -> (Duration, Duration) = timing::split_wait;
    let _: fn(Duration, f64) -> Duration = timing::scale_duration;
    let _: fn(Instant, Duration) -> Instant = timing::saturating_add;
    let _: fn(Instant) = timing::wait_until;

    let _: fn(&str) -> Result<Option<TargetSpec>, String> = target::parse_target;
    let _: fn(&Option<TargetSpec>) -> String = target::format_target;
    let _: fn(&TargetBinding, RuntimeWindowSnapshot) -> Result<Point, TargetPauseReason> =
        target::resolve_snapshot;

    let _: fn(Option<TargetBinding>) -> TargetPicker = TargetPicker::new;
    let _: fn(&TargetPicker) -> &PickerState = TargetPicker::state;
    let _: fn(&TargetPicker) -> Option<&TargetBinding> = TargetPicker::previous;
    let _: fn(&mut TargetPicker) = TargetPicker::begin;
    let _: fn(&mut TargetPicker, Option<u64>) -> PickerOutcome = TargetPicker::preview;
    let _: fn(&mut TargetPicker, TargetBinding) -> PickerOutcome = TargetPicker::commit;
    let _: fn(&mut TargetPicker, SelectionCancelReason) -> PickerOutcome = TargetPicker::cancel;

    let _: fn(MouseButton) -> u8 = MouseButton::code;
    let _: fn(u8) -> Option<MouseButton> = MouseButton::from_code;
    let _: fn(UiRunState, UiEvent) -> UiRunState = UiRunState::transition;
    let _: fn(&UiRunState) -> &'static str = UiRunState::label;

    let mut config = Config::default();
    config.set("contract", "value");
    let _ = (
        chord,
        ConfigError::Line(1, String::new()),
        MacroError::Invalid("contract"),
        Modifier::Control,
        Modifier::Shift,
        Modifier::Alt,
        Modifier::Win,
        CaptureOutcome::Pending,
        IndependentPointerCapability::Unknown,
        IndependentPointerCapability::UnsupportedOs,
        IndependentPointerCapability::DeviceCreationFailed { os_code: 0 },
        IndependentPointerCapability::AvailableUnverified,
        IndependentPointerCapability::VerifiedThisBuild,
        TargetedPointerEvent::PrimaryDown(Point { x: 0, y: 0 }),
        TargetedPointerError::Unsupported,
        TargetedPointerError::DeviceUnavailable(0),
        TargetedPointerError::InvalidPoint,
        TargetedPointerError::InjectionRejected(0),
        TargetedPointerError::ReleaseRejected(0),
        TargetMode::Anywhere,
        TargetMode::Auto,
        TargetMode::Selected,
        PointerStrategy::PhysicalCursor,
        PointerStrategy::IndependentPen,
        SlidingCurve::Linear,
        SlidingCurve::Bezier { curviness: 0.0 },
        HotkeySlot::Toggle,
        HotkeySlot::Emergency,
    );

    // Public fields and variant payloads are part of the interface too.
    let point = Point { x: 1, y: 2 };
    let size = Size {
        width: 3,
        height: 4,
    };
    let identity = RuntimeWindowIdentity {
        root_id: 5,
        process_id: 6,
        process_name: "app.exe".into(),
        title: "App".into(),
    };
    let anchor = TargetAnchor {
        client_point: point,
        reference_size: size,
    };
    let binding = TargetBinding { identity, anchor };
    let _ = PersistedAnchor {
        point,
        reference_size: size,
    };
    let _ = AppSettings {
        toggle: chord,
        emergency: HotkeyChord::new(hotkeys::MOD_SHIFT, 0x7B).unwrap(),
        target_mode: TargetMode::Selected,
        legacy_target: Some(TargetSpec::ForegroundProcess("app.exe".into())),
        anchor: Some(PersistedAnchor {
            point,
            reference_size: size,
        }),
        pointer: PointerStrategy::PhysicalCursor,
    };
    let _ = Macro {
        steps: vec![MacroStep {
            delay: Duration::ZERO,
            action: MacroActionKind::MoveTo(point),
        }],
        repeat: false,
    };
    let _ = Recording {
        events: vec![RecordedEvent {
            after: Duration::ZERO,
            event: InputEvent::MouseMove(point),
        }],
    };
    let _ = TargetPoint {
        point,
        interval: Duration::from_millis(1),
        phase: Duration::ZERO,
        button: MouseButton::Left,
    };
    let _ = RuntimeWindowSnapshot {
        root_id: binding.identity.root_id,
        process_id: binding.identity.process_id,
        exists: true,
        minimized: false,
        foreground_root: binding.identity.root_id,
        covering_root: binding.identity.root_id,
        client_size: size,
        client_origin_screen: point,
    };
    let _ = [
        ClickMode::FreeRun,
        ClickMode::Macro,
        ClickMode::Replay,
        ClickMode::Multipoint,
        ClickMode::Synchronous,
        ClickMode::LongClick,
        ClickMode::SlidingClick,
    ];
}

#[cfg(windows)]
#[test]
fn windows_public_paths_and_signatures_remain_stable() {
    use notanautoclicker::{
        backend::windows::SendInputBackend,
        panic_thread::{self, PanicThread},
        recorder::windows as recorder_windows,
        synthetic_pointer::windows::SyntheticPenDevice,
        target::windows as target_windows,
        ui,
    };

    assert_backend_trait::<SendInputBackend>();
    assert_gate_trait::<target_windows::WindowsForegroundGate>();
    type PanicSpawnFn = fn(Arc<Engine<NullBackend>>, u32, u32) -> Result<PanicThread, String>;
    let _: PanicSpawnFn = panic_thread::spawn::<NullBackend>;
    let _: fn(PanicThread) = PanicThread::shutdown;
    let _: fn() -> Result<(), String> = recorder_windows::begin_recording;
    let _: fn() -> Recording = recorder_windows::end_recording;
    let _: fn() -> bool = recorder_windows::is_recording;
    let _: fn() -> usize = recorder_windows::recorded_len;
    let _: fn() -> u64 = recorder_windows::dropped_events;
    let _: fn() -> Result<SyntheticPenDevice, TargetedPointerError> = SyntheticPenDevice::create;
    let _: fn(&SyntheticPenDevice) -> IndependentPointerCapability = SyntheticPenDevice::capability;
    let _: fn(&SyntheticPenDevice, TargetedPointerEvent) -> Result<(), TargetedPointerError> =
        SyntheticPenDevice::send;
    let _: fn(isize) -> Result<TargetBinding, String> = target_windows::capture_foreground;
    let _: fn(isize, Point) -> Result<TargetBinding, String> =
        target_windows::capture_at_screen_point;
    let _: fn(&TargetBinding) -> Result<Point, TargetPauseReason> = target_windows::resolve_binding;
    let _: fn(&str) = ui::report_fatal;
    let _: fn() -> Result<(), String> = ui::run;
}
