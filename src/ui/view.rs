use super::{
    controller::{
        about_open, active_mode, autostart_enabled, engine, free_run_double, get_text,
        is_capturing_slot, last_recording, loaded_macro, minimize_to_tray, pix_copied_active,
        pointer_independent, system_open, target_binding, uncapped_enabled, PIX_KEY_EMAIL,
    },
    windows::*,
};
use crate::types::{ClickMode, TargetBinding, TargetSpec};
use std::sync::{
    atomic::{AtomicI32, AtomicU64, Ordering},
    Mutex, OnceLock,
};

/// Keeps child-control creation uniform while preserving per-control class, label, style, and ID.
macro_rules! create_control {
    ($($argument:expr),+ $(,)?) => {{
        // SAFETY: every invocation passes live NUL-terminated UTF-16 class/text buffers, the live
        // parent HWND and module instance, integer child IDs, and null creation data.
        unsafe { CreateWindowExW($($argument),+) }
    }};
}

pub(super) const fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

pub(super) fn pt_in_rect(r: Rect, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ModeSpec {
    pub(super) id: i32,
    pub(super) mode: ClickMode,
    pub(super) label: &'static str,
    pub(super) badge: &'static str,
    pub(super) title: &'static str,
    pub(super) subtitle: &'static str,
}

pub(super) const ID_INTERVAL: i32 = 1001;
pub(super) const ID_TOGGLE: i32 = 1002;
pub(super) const ID_STATUS: i32 = 1003;
pub(super) const ID_FREE_RUN_UNCAPPED: i32 = 1004;
pub(super) const ID_INTERVAL_UP: i32 = 1005;
pub(super) const ID_INTERVAL_DOWN: i32 = 1006;
pub(super) const ID_ACTION_SINGLE: i32 = 1007;
pub(super) const ID_ACTION_DOUBLE: i32 = 1008;
pub(super) const ID_MACRO_LOAD: i32 = 1101;
pub(super) const ID_MACRO_RECORD: i32 = 1102;
pub(super) const ID_MACRO_SAVE_AS: i32 = 1103;
pub(super) const ID_REPLAY_RECORD: i32 = 1111;
pub(super) const ID_MP_POINTS: i32 = 1121;
pub(super) const ID_MP_INTERVAL: i32 = 1122;
pub(super) const ID_SYNC_BUTTONS: i32 = 1131;
pub(super) const ID_SYNC_INTERVAL: i32 = 1132;
pub(super) const ID_LONG_BUTTON: i32 = 1141;
pub(super) const ID_SLIDE_PATH: i32 = 1151;
pub(super) const ID_SLIDE_PARAMS: i32 = 1152;
pub(super) const ID_MODE_FREE: i32 = 1201;
pub(super) const ID_MODE_MACRO: i32 = 1202;
pub(super) const ID_MODE_REPLAY: i32 = 1203;
pub(super) const ID_MODE_MP: i32 = 1204;
pub(super) const ID_MODE_SYNC: i32 = 1205;
pub(super) const ID_MODE_LONG: i32 = 1206;
pub(super) const ID_MODE_SLIDE: i32 = 1207;
pub(super) const ID_HOTKEY_TOGGLE: i32 = 1301;
pub(super) const ID_HOTKEY_PANIC: i32 = 1302;
pub(super) const ID_HOTKEY_APPLY: i32 = 1303;
pub(super) const ID_TARGET_SPEC: i32 = 1304;
pub(super) const ID_TARGET_AUTO: i32 = 1305;
pub(super) const ID_TARGET_SELECT: i32 = 1306;
pub(super) const ID_TARGET_CLEAR: i32 = 1307;
pub(super) const ID_POINTER_STRATEGY: i32 = 1308;
pub(super) const ID_WIN_MIN: i32 = 1401;
pub(super) const ID_WIN_MAX: i32 = 1402;
pub(super) const ID_WIN_CLOSE: i32 = 1403;
pub(super) const ID_TAB_ABOUT: i32 = 1501;
pub(super) const ID_ABOUT_WEBSITE: i32 = 1502;
pub(super) const ID_ABOUT_GITHUB: i32 = 1503;
pub(super) const ID_ABOUT_DISCORD: i32 = 1504;
pub(super) const ID_ABOUT_SPONSORS: i32 = 1505;
pub(super) const ID_ABOUT_PATREON: i32 = 1506;
pub(super) const ID_ABOUT_KOFI: i32 = 1507;
pub(super) const ID_ABOUT_COFFEE: i32 = 1508;
pub(super) const ID_ABOUT_PAYPAL: i32 = 1509;
pub(super) const ID_ABOUT_MONERO: i32 = 1510;
pub(super) const ID_ABOUT_PIX_COPY: i32 = 1511;
pub(super) const ID_ABOUT_DONATE_HUB: i32 = 1512;
pub(super) const ID_TAB_SYSTEM: i32 = 1520;
pub(super) const ID_SYS_MIN_TO_TRAY: i32 = 1521;
pub(super) const ID_SYS_AUTOSTART: i32 = 1522;
pub(super) const ID_SYS_HIDE_NOW: i32 = 1523;

pub(super) const IDM_TRAY_SHOW: i32 = 1601;
pub(super) const IDM_TRAY_TOGGLE: i32 = 1602;
pub(super) const IDM_TRAY_MIN_TO_TRAY: i32 = 1603;
pub(super) const IDM_TRAY_AUTOSTART: i32 = 1604;
pub(super) const IDM_TRAY_EXIT: i32 = 1605;

pub(super) const SYSTEM_WORKSPACE_IDS: &[i32] =
    &[ID_SYS_MIN_TO_TRAY, ID_SYS_AUTOSTART, ID_SYS_HIDE_NOW];

pub(super) const ABOUT_WORKSPACE_IDS: &[i32] = &[
    ID_ABOUT_WEBSITE,
    ID_ABOUT_GITHUB,
    ID_ABOUT_DISCORD,
    ID_ABOUT_SPONSORS,
    ID_ABOUT_PATREON,
    ID_ABOUT_KOFI,
    ID_ABOUT_COFFEE,
    ID_ABOUT_PAYPAL,
    ID_ABOUT_MONERO,
    ID_ABOUT_PIX_COPY,
    ID_ABOUT_DONATE_HUB,
];

pub(super) const BASE_WINDOW_WIDTH: i32 = 692;
pub(super) const BASE_WINDOW_HEIGHT: i32 = 640;

pub(super) const MODE_SPECS: [ModeSpec; 7] = [
    ModeSpec {
        id: ID_MODE_FREE,
        mode: ClickMode::FreeRun,
        label: "Free Run",
        badge: "CPS",
        title: "Free Run Mode",
        subtitle: "Continuous rapid clicking at fixed or uncapped intervals",
    },
    ModeSpec {
        id: ID_MODE_MACRO,
        mode: ClickMode::Macro,
        label: "Macro",
        badge: "SEQ",
        title: "Macro Mode",
        subtitle: "Play back authored or recorded NAAC1 mouse and keyboard sequences",
    },
    ModeSpec {
        id: ID_MODE_REPLAY,
        mode: ClickMode::Replay,
        label: "Replay",
        badge: "REC",
        title: "Replay Mode",
        subtitle: "Capture and replay exact desktop mouse and keyboard timing",
    },
    ModeSpec {
        id: ID_MODE_SLIDE,
        mode: ClickMode::SlidingClick,
        label: "Sliding Click",
        badge: "VEC",
        title: "Sliding Click Mode",
        subtitle: "Interpolated linear or Bezier pointer drag paths",
    },
    ModeSpec {
        id: ID_MODE_MP,
        mode: ClickMode::Multipoint,
        label: "Multipoint",
        badge: "PTS",
        title: "Multipoint Mode",
        subtitle: "Dispatch clicks across multiple coordinates on independent schedules",
    },
    ModeSpec {
        id: ID_MODE_SYNC,
        mode: ClickMode::Synchronous,
        label: "Synchronous",
        badge: "SYNC",
        title: "Synchronous Mode",
        subtitle: "Fire multiple mouse buttons together on one shared clock tick",
    },
    ModeSpec {
        id: ID_MODE_LONG,
        mode: ClickMode::LongClick,
        label: "Long Click",
        badge: "HOLD",
        title: "Long Click Mode",
        subtitle: "Hold one mouse button continuously until stopped or panic-released",
    },
];

pub(super) fn mode_spec(mode: &ClickMode) -> &'static ModeSpec {
    MODE_SPECS
        .iter()
        .find(|spec| &spec.mode == mode)
        .unwrap_or(&MODE_SPECS[0])
}

pub(super) fn px(logical: i32, dpi: i32) -> i32 {
    (logical * dpi + 48) / 96
}

pub(super) fn window_dpi(window: Hwnd) -> i32 {
    if window == 0 {
        return 96;
    }
    // SAFETY: window is a live HWND; GetDC returns a display DC released immediately below.
    let dc = unsafe { GetDC(window) };
    if dc == 0 {
        return 96;
    }
    // SAFETY: dc is live and LOGPIXELSX is a documented GetDeviceCaps index.
    let dpi = unsafe { GetDeviceCaps(dc, LOGPIXELSX) };
    // SAFETY: dc was obtained from GetDC(window) above.
    unsafe { ReleaseDC(window, dc) };
    dpi.clamp(96, 384)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct StudioLayout {
    pub(super) dpi: i32,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) header_h: i32,
    pub(super) sidebar_w: i32,
    pub(super) app_badge: Rect,
    pub(super) win_min: Rect,
    pub(super) win_max: Rect,
    pub(super) win_close: Rect,
    pub(super) mode_eyebrow: Rect,
    pub(super) mode_tabs: [Rect; 7],
    pub(super) about_divider_y: i32,
    pub(super) system_tab: Rect,
    pub(super) about_tab: Rect,
    pub(super) sync_card: Rect,
    pub(super) mode_title: Rect,
    pub(super) mode_subtitle: Rect,
    pub(super) sys_tray_card: Rect,
    pub(super) sys_tray_switch: Rect,
    pub(super) sys_autostart_card: Rect,
    pub(super) sys_autostart_switch: Rect,
    pub(super) sys_hide_btn: Rect,
    pub(super) about_card1: Rect,
    pub(super) about_card2: Rect,
    pub(super) about_monogram: Rect,
    pub(super) about_website: Rect,
    pub(super) about_github: Rect,
    pub(super) about_discord: Rect,
    pub(super) about_sponsors: Rect,
    pub(super) about_patreon: Rect,
    pub(super) about_kofi: Rect,
    pub(super) about_coffee: Rect,
    pub(super) about_paypal: Rect,
    pub(super) about_monero: Rect,
    pub(super) about_pix_bar: Rect,
    pub(super) about_pix_copy: Rect,
    pub(super) about_donate_hub: Rect,
    pub(super) card1: Rect,
    pub(super) card1_inner_left: i32,
    pub(super) card1_inner_right: i32,
    pub(super) label1: Rect,
    pub(super) label2: Rect,
    pub(super) interval_box: Rect,
    pub(super) interval_edit: Rect,
    pub(super) interval_up: Rect,
    pub(super) interval_down: Rect,
    pub(super) action_group: Rect,
    pub(super) action_single: Rect,
    pub(super) action_double: Rect,
    pub(super) uncapped_card: Rect,
    pub(super) uncapped_switch: Rect,
    pub(super) pointer_card: Rect,
    pub(super) pointer_switch: Rect,
    pub(super) macro_load: Rect,
    pub(super) macro_record: Rect,
    pub(super) macro_save: Rect,
    pub(super) replay_record: Rect,
    pub(super) field1_box: Rect,
    pub(super) field1_edit: Rect,
    pub(super) field2_box: Rect,
    pub(super) field2_edit: Rect,
    pub(super) mode_info_box: Rect,
    pub(super) card2: Rect,
    pub(super) target_eyebrow: Rect,
    pub(super) target_auto: Rect,
    pub(super) target_select: Rect,
    pub(super) target_clear: Rect,
    pub(super) target_readout: Rect,
    pub(super) hotkey_toggle_label: Rect,
    pub(super) hotkey_panic_label: Rect,
    pub(super) hotkey_panic_badge: Rect,
    pub(super) hotkey_toggle: Rect,
    pub(super) hotkey_panic: Rect,
    pub(super) footer_dot_center: WinPoint,
    pub(super) status_primary: Rect,
    pub(super) status_secondary: Rect,
    pub(super) toggle_btn: Rect,
}

impl StudioLayout {
    pub(super) fn compute(width: i32, height: i32, dpi: i32) -> Self {
        let s = |v: i32| px(v, dpi);
        let width = width.max(s(BASE_WINDOW_WIDTH));
        let height = height.max(s(BASE_WINDOW_HEIGHT));
        let header_h = s(48);
        let sidebar_w = s(212);

        let win_btn_w = s(38);
        let win_close = rect(width - win_btn_w, 0, win_btn_w, header_h);
        let win_max = rect(width - win_btn_w * 2, 0, win_btn_w, header_h);
        let win_min = rect(width - win_btn_w * 3, 0, win_btn_w, header_h);
        let app_badge = rect(s(14), s(11), s(26), s(26));

        let tab_x = s(12);
        let tab_w = sidebar_w - s(24);
        let tab_h = s(40);
        let tab_gap = s(6);
        let tab_start_y = header_h + s(44);
        let mode_tabs = std::array::from_fn(|i| {
            rect(
                tab_x,
                tab_start_y + (i as i32) * (tab_h + tab_gap),
                tab_w,
                tab_h,
            )
        });
        let mode_eyebrow = rect(s(20), header_h + s(18), tab_w, s(18));
        let sync_card = rect(tab_x, height - s(64), tab_w, s(50));
        let about_tab = rect(tab_x, sync_card.top - s(48), tab_w, tab_h);
        let system_tab = rect(tab_x, about_tab.top - tab_gap - tab_h, tab_w, tab_h);
        let about_divider_y = system_tab.top - s(10);

        // Cap workspace content width when maximized so fields never stretch into wide slabs.
        let avail_w = width - sidebar_w;
        let max_content_w = s(660);
        let content_w = (avail_w - s(48)).min(max_content_w).max(s(400));
        let side_pad = ((avail_w - content_w) / 2).max(s(24));
        let main_left = sidebar_w + side_pad;
        let main_right = main_left + content_w;
        let mode_title = rect(main_left, header_h + s(16), main_right - main_left, s(26));
        let mode_subtitle = rect(main_left, header_h + s(46), main_right - main_left, s(20));

        let card1_top = header_h + s(76);
        let card1_h = s(184);
        let card1 = rect(main_left, card1_top, main_right - main_left, card1_h);

        let pad = s(16);
        let inner_left = card1.left + pad;
        let inner_right = card1.right - pad;
        let inner_w = inner_right - inner_left;
        let col_gap = s(14);
        let col_w = (inner_w - col_gap) / 2;
        let col2_left = inner_left + col_w + col_gap;

        let label1 = rect(inner_left, card1_top + s(14), col_w, s(18));
        let label2 = rect(col2_left, card1_top + s(14), inner_right - col2_left, s(18));

        let row1_y = card1_top + s(36);
        let row1_h = s(40);
        let interval_box = rect(inner_left, row1_y, col_w, row1_h);
        let step_w = s(24);
        let ms_w = s(30);
        let interval_edit = rect(
            interval_box.left + s(10),
            interval_box.top + s(10),
            (col_w - step_w - ms_w - s(22)).max(s(40)),
            row1_h - s(18),
        );
        let interval_up = rect(
            interval_box.right - ms_w - step_w - s(4),
            interval_box.top + s(4),
            step_w,
            (row1_h - s(8)) / 2,
        );
        let interval_down = rect(
            interval_box.right - ms_w - step_w - s(4),
            interval_up.bottom,
            step_w,
            interval_box.bottom - s(4) - interval_up.bottom,
        );

        let action_group = rect(col2_left, row1_y, inner_right - col2_left, row1_h);
        let seg_pad = s(4);
        let seg_w = (action_group.width() - seg_pad * 3) / 2;
        let action_single = rect(
            action_group.left + seg_pad,
            action_group.top + seg_pad,
            seg_w,
            row1_h - seg_pad * 2,
        );
        let action_double = rect(
            action_single.right + seg_pad,
            action_group.top + seg_pad,
            action_group.right - seg_pad - (action_single.right + seg_pad),
            row1_h - seg_pad * 2,
        );

        let row2_y = card1_top + s(90);
        let row2_h = s(76);
        let uncapped_card = rect(inner_left, row2_y, col_w, row2_h);
        let pointer_card = rect(col2_left, row2_y, inner_right - col2_left, row2_h);
        let sw_w = s(42);
        let sw_h = s(22);
        let uncapped_switch = rect(
            uncapped_card.right - s(14) - sw_w,
            uncapped_card.top + (row2_h - sw_h) / 2,
            sw_w,
            sw_h,
        );
        let pointer_switch = rect(
            pointer_card.right - s(14) - sw_w,
            pointer_card.top + (row2_h - sw_h) / 2,
            sw_w,
            sw_h,
        );

        let macro_gap = s(10);
        let macro_w = (inner_w - macro_gap * 2) / 3;
        let macro_load = rect(inner_left, card1_top + s(20), macro_w, s(38));
        let macro_record = rect(
            macro_load.right + macro_gap,
            card1_top + s(20),
            macro_w,
            s(38),
        );
        let macro_save = rect(
            macro_record.right + macro_gap,
            card1_top + s(20),
            inner_right - (macro_record.right + macro_gap),
            s(38),
        );
        let replay_record = rect(inner_left, card1_top + s(20), inner_w, s(38));

        let field1_box = rect(inner_left, card1_top + s(36), inner_w, s(38));
        let field1_edit = rect(
            field1_box.left + s(10),
            field1_box.top + s(9),
            inner_w - s(20),
            s(22),
        );
        let field2_box = rect(inner_left, card1_top + s(114), inner_w, s(38));
        let field2_edit = rect(
            field2_box.left + s(10),
            field2_box.top + s(9),
            inner_w - s(20),
            s(22),
        );
        let mode_info_box = rect(inner_left, card1_top + s(76), inner_w, s(86));

        let card2_top = card1.bottom + s(14);
        let card2_h = s(196);
        let card2 = rect(main_left, card2_top, main_right - main_left, card2_h);

        // System & Startup controls live inside card1 while keeping card2 (Target & Hotkeys) live.
        let sys_row_y = card1_top + s(16);
        let sys_row_h = s(76);
        let sys_tray_card = rect(inner_left, sys_row_y, col_w, sys_row_h);
        let sys_autostart_card = rect(col2_left, sys_row_y, inner_right - col2_left, sys_row_h);
        let sys_tray_switch = rect(
            sys_tray_card.right - s(14) - sw_w,
            sys_tray_card.top + (sys_row_h - sw_h) / 2,
            sw_w,
            sw_h,
        );
        let sys_autostart_switch = rect(
            sys_autostart_card.right - s(14) - sw_w,
            sys_autostart_card.top + (sys_row_h - sw_h) / 2,
            sw_w,
            sw_h,
        );
        let sys_hide_btn = rect(inner_left, sys_tray_card.bottom + s(14), inner_w, s(36));

        // About & Author workspace cards share the exact same vertical envelope as card1 + card2.
        let about_card1_h = s(166);
        let about_card1 = rect(main_left, card1_top, main_right - main_left, about_card1_h);
        let about_card2_top = about_card1.bottom + s(14);
        let about_card2 = rect(
            main_left,
            about_card2_top,
            main_right - main_left,
            card2.bottom - about_card2_top,
        );
        let about_monogram = rect(inner_left, about_card1.top + s(14), s(44), s(44));
        let about_comm_gap = s(10);
        let about_comm_w = (inner_w - about_comm_gap * 2) / 3;
        let about_comm_y = about_card1.bottom - s(14) - s(34);
        let about_website = rect(inner_left, about_comm_y, about_comm_w, s(34));
        let about_github = rect(
            about_website.right + about_comm_gap,
            about_comm_y,
            about_comm_w,
            s(34),
        );
        let about_discord = rect(
            about_github.right + about_comm_gap,
            about_comm_y,
            inner_right - (about_github.right + about_comm_gap),
            s(34),
        );

        let about_feat_y = about_card2.top + s(34);
        let about_feat_h = s(34);
        let about_feat_gap = s(10);
        let about_feat_w = (inner_w - about_feat_gap) / 2;
        let about_sponsors = rect(inner_left, about_feat_y, about_feat_w, about_feat_h);
        let about_patreon = rect(
            about_sponsors.right + about_feat_gap,
            about_feat_y,
            inner_right - (about_sponsors.right + about_feat_gap),
            about_feat_h,
        );

        let about_tip_y = about_sponsors.bottom + s(8);
        let about_tip_h = s(32);
        let about_tip_gap = s(8);
        let about_tip_w = (inner_w - about_tip_gap * 3) / 4;
        let about_kofi = rect(inner_left, about_tip_y, about_tip_w, about_tip_h);
        let about_coffee = rect(
            about_kofi.right + about_tip_gap,
            about_tip_y,
            about_tip_w,
            about_tip_h,
        );
        let about_paypal = rect(
            about_coffee.right + about_tip_gap,
            about_tip_y,
            about_tip_w,
            about_tip_h,
        );
        let about_monero = rect(
            about_paypal.right + about_tip_gap,
            about_tip_y,
            inner_right - (about_paypal.right + about_tip_gap),
            about_tip_h,
        );

        let about_pix_bar = rect(inner_left, about_kofi.bottom + s(10), inner_w, s(42));
        let pix_btn_w = s(84);
        let pix_btn_h = s(28);
        let about_pix_copy = rect(
            about_pix_bar.right - s(8) - pix_btn_w,
            about_pix_bar.top + (about_pix_bar.height() - pix_btn_h) / 2,
            pix_btn_w,
            pix_btn_h,
        );
        let about_donate_hub = rect(inner_left, about_pix_bar.bottom + s(10), inner_w, s(30));
        let clear_w = s(54);
        let select_w = s(72);
        let auto_w = s(94);
        let btn_h = s(30);
        let btn_y = card2_top + s(14);
        let target_clear = rect(inner_right - clear_w, btn_y, clear_w, btn_h);
        let target_select = rect(target_clear.left - s(8) - select_w, btn_y, select_w, btn_h);
        let target_auto = rect(target_select.left - s(8) - auto_w, btn_y, auto_w, btn_h);
        let target_eyebrow = rect(
            inner_left,
            btn_y,
            (target_auto.left - s(8) - inner_left).max(s(120)),
            btn_h,
        );
        let target_readout = rect(inner_left, card2_top + s(56), inner_w, s(40));

        let hk_label_y = card2_top + s(110);
        let hotkey_toggle_label = rect(inner_left, hk_label_y, col_w, s(18));
        let hotkey_panic_label = rect(col2_left, hk_label_y, s(96), s(18));
        let hotkey_panic_badge = rect(
            col2_left + s(84),
            hk_label_y,
            inner_right - (col2_left + s(84)),
            s(18),
        );
        let hk_box_y = card2_top + s(132);
        let hk_box_h = s(42);
        let hotkey_toggle = rect(inner_left, hk_box_y, col_w, hk_box_h);
        let hotkey_panic = rect(col2_left, hk_box_y, inner_right - col2_left, hk_box_h);

        let footer_top = card2.bottom + s(14);
        let footer_bottom = (footer_top + s(86)).min(height - s(16));
        let footer_mid_y = (footer_top + footer_bottom) / 2;
        let toggle_w = s(152);
        let toggle_h = s(46);
        let toggle_btn = rect(
            main_right - toggle_w,
            footer_mid_y - toggle_h / 2,
            toggle_w,
            toggle_h,
        );
        let footer_dot_center = WinPoint {
            x: main_left + s(6),
            y: footer_mid_y - s(6),
        };
        let status_left = main_left + s(20);
        let status_w = (toggle_btn.left - s(14) - status_left).max(s(120));
        let status_primary = rect(status_left, footer_mid_y - s(18), status_w, s(20));
        let status_secondary = rect(status_left, footer_mid_y + s(3), status_w, s(32));

        Self {
            dpi,
            width,
            height,
            header_h,
            sidebar_w,
            app_badge,
            win_min,
            win_max,
            win_close,
            mode_eyebrow,
            mode_tabs,
            about_divider_y,
            system_tab,
            about_tab,
            sync_card,
            mode_title,
            mode_subtitle,
            sys_tray_card,
            sys_tray_switch,
            sys_autostart_card,
            sys_autostart_switch,
            sys_hide_btn,
            about_card1,
            about_card2,
            about_monogram,
            about_website,
            about_github,
            about_discord,
            about_sponsors,
            about_patreon,
            about_kofi,
            about_coffee,
            about_paypal,
            about_monero,
            about_pix_bar,
            about_pix_copy,
            about_donate_hub,
            card1,
            card1_inner_left: inner_left,
            card1_inner_right: inner_right,
            label1,
            label2,
            interval_box,
            interval_edit,
            interval_up,
            interval_down,
            action_group,
            action_single,
            action_double,
            uncapped_card,
            uncapped_switch,
            pointer_card,
            pointer_switch,
            macro_load,
            macro_record,
            macro_save,
            replay_record,
            field1_box,
            field1_edit,
            field2_box,
            field2_edit,
            mode_info_box,
            card2,
            target_eyebrow,
            target_auto,
            target_select,
            target_clear,
            target_readout,
            hotkey_toggle_label,
            hotkey_panic_label,
            hotkey_panic_badge,
            hotkey_toggle,
            hotkey_panic,
            footer_dot_center,
            status_primary,
            status_secondary,
            toggle_btn,
        }
    }

    pub(super) fn for_window(window: Hwnd) -> Self {
        let dpi = window_dpi(window);
        let mut client = Rect {
            left: 0,
            top: 0,
            right: px(BASE_WINDOW_WIDTH, dpi),
            bottom: px(BASE_WINDOW_HEIGHT, dpi),
        };
        if window != 0 {
            // SAFETY: window is a live HWND and client is writable Rect storage.
            unsafe {
                GetClientRect(window, &mut client);
            }
        }
        Self::compute(client.right - client.left, client.bottom - client.top, dpi)
    }
}

impl Rect {
    pub(super) const fn width(self) -> i32 {
        self.right - self.left
    }
    pub(super) const fn height(self) -> i32 {
        self.bottom - self.top
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum StatusTone {
    Idle,
    Active,
    Warning,
    Danger,
    Capturing,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StatusBanner {
    tone: StatusTone,
    primary: String,
    secondary: String,
}

static STATUS_BANNER: OnceLock<Mutex<StatusBanner>> = OnceLock::new();
static APP_SMALL_ICON: AtomicU64 = AtomicU64::new(0);
static AUTHOR_ICON: AtomicU64 = AtomicU64::new(0);

pub(super) static DARK_BRUSH: OnceLock<isize> = OnceLock::new();
pub(super) static CARD_BRUSH: OnceLock<isize> = OnceLock::new();
pub(super) static FIELD_BRUSH: OnceLock<isize> = OnceLock::new();
pub(super) static FONT_DPI: AtomicI32 = AtomicI32::new(96);
pub(super) static TITLEBAR_FONT: OnceLock<isize> = OnceLock::new();
pub(super) static HERO_FONT: OnceLock<isize> = OnceLock::new();
pub(super) static SECTION_FONT: OnceLock<isize> = OnceLock::new();
pub(super) static BODY_FONT: OnceLock<isize> = OnceLock::new();
pub(super) static SMALL_FONT: OnceLock<isize> = OnceLock::new();
pub(super) static BADGE_FONT: OnceLock<isize> = OnceLock::new();
pub(super) static MONO_FONT: OnceLock<isize> = OnceLock::new();

pub(super) static HOVERED: AtomicI32 = AtomicI32::new(0);
pub(super) static LAST_CLICK_COUNT: AtomicU64 = AtomicU64::new(u64::MAX);
pub(super) static LAST_RUN_STATE: AtomicU64 = AtomicU64::new(u64::MAX);

pub(super) struct Backbuffer {
    dc: isize,
    bitmap: isize,
    width: i32,
    height: i32,
}
pub(super) static BACKBUFFER: OnceLock<Mutex<Option<Backbuffer>>> = OnceLock::new();
pub(super) static BUTTON_BACKBUFFER: OnceLock<Mutex<Option<Backbuffer>>> = OnceLock::new();

pub(super) fn paint_double_buffered(
    screen_dc: isize,
    width: i32,
    height: i32,
    draw: impl FnOnce(isize),
) {
    paint_double_buffered_with(&BACKBUFFER, screen_dc, width, height, draw);
}

fn paint_double_buffered_with(
    slot: &OnceLock<Mutex<Option<Backbuffer>>>,
    screen_dc: isize,
    width: i32,
    height: i32,
    draw: impl FnOnce(isize),
) {
    let cell = slot.get_or_init(|| Mutex::new(None));
    let Ok(mut guard) = cell.lock() else {
        return;
    };
    let stale = match &*guard {
        Some(bb) => bb.width != width || bb.height != height,
        None => true,
    };
    if stale {
        if let Some(old) = guard.take() {
            // SAFETY: Backbuffer uniquely owns both handles; DeleteDC deselects bitmap first.
            unsafe {
                DeleteDC(old.dc);
                DeleteObject(old.bitmap);
            }
        }
        // SAFETY: screen_dc is the live paint DC supplied by BeginPaint/WM_DRAWITEM.
        let dc = unsafe { CreateCompatibleDC(screen_dc) };
        if dc == 0 {
            return;
        }
        // SAFETY: screen_dc is live; positive clamped dimensions avoid zero-size bitmaps.
        let bitmap = unsafe { CreateCompatibleBitmap(screen_dc, width.max(1), height.max(1)) };
        if bitmap == 0 {
            // SAFETY: dc was created above and has no selected bitmap.
            unsafe { DeleteDC(dc) };
            return;
        }
        // SAFETY: dc and bitmap are live compatible GDI handles owned here.
        if unsafe { SelectObject(dc, bitmap) } == 0 {
            // SAFETY: selection failed, so both handles can be deleted safely.
            unsafe {
                DeleteObject(bitmap);
                DeleteDC(dc);
            }
            return;
        }
        *guard = Some(Backbuffer {
            dc,
            bitmap,
            width,
            height,
        });
    }
    if let Some(bb) = guard.as_ref() {
        draw(bb.dc);
        // SAFETY: screen_dc and bb.dc are live compatible DCs bounded by client dimensions.
        unsafe {
            BitBlt(screen_dc, 0, 0, width, height, bb.dc, 0, 0, SRCCOPY);
        }
    }
}

pub(super) fn control(window: Hwnd, id: i32) -> Hwnd {
    // SAFETY: window is the live parent HWND and id is a process-owned child identifier.
    unsafe { GetDlgItem(window, id) }
}

pub(super) fn set_text(window: Hwnd, id: i32, text: &str) {
    let text = wide(text);
    // SAFETY: text is NUL-terminated UTF-16 and SetWindowTextW copies it synchronously.
    unsafe {
        SetWindowTextW(control(window, id), text.as_ptr());
    }
}

pub(super) fn classify_status(raw: &str) -> (StatusTone, String, String) {
    let trimmed = raw.trim();
    if trimmed == "Ready." || trimmed.is_empty() {
        return (
            StatusTone::Idle,
            "Ready to execute".into(),
            "Applies immediately • No restart required".into(),
        );
    }
    if trimmed.starts_with("Running") {
        return (
            StatusTone::Active,
            trimmed.to_string(),
            "Press toggle or Panic Hotkey to stop safely".into(),
        );
    }
    if let Some(rest) = trimmed.strip_prefix("Paused:") {
        return (
            StatusTone::Warning,
            "Paused — target ineligible".into(),
            rest.trim().to_string(),
        );
    }
    if trimmed.starts_with("Stopped, but Windows rejected") {
        return (
            StatusTone::Danger,
            "Release failed".into(),
            "Windows rejected a release — press Stop again or check target.".into(),
        );
    }
    if trimmed.starts_with("Stopped.") {
        return (
            StatusTone::Idle,
            "Stopped safely".into(),
            "Everything held has been released.".into(),
        );
    }
    if trimmed.starts_with("Pix key copied") {
        return (
            StatusTone::Active,
            "Pix key copied".into(),
            PIX_KEY_EMAIL.to_string(),
        );
    }
    if trimmed.starts_with("Opened ") {
        return (
            StatusTone::Idle,
            trimmed.to_string(),
            "External link launched in default browser".into(),
        );
    }
    if trimmed.starts_with("Press the new shortcut") {
        return (
            StatusTone::Capturing,
            "Capturing shortcut...".into(),
            "Press key combination. Escape cancels; held keys do not repeat.".into(),
        );
    }
    if trimmed.starts_with("Selection active") {
        return (
            StatusTone::Capturing,
            "Selecting target window...".into(),
            "Hold and drag onto target point, then release. Escape cancels.".into(),
        );
    }
    if trimmed.starts_with("Auto-detect") {
        return (
            StatusTone::Capturing,
            "Auto-detect armed".into(),
            trimmed.to_string(),
        );
    }
    if trimmed.starts_with("Recording mouse") {
        return (
            StatusTone::Danger,
            "Recording input...".into(),
            "Perform actions, then press Stop Recording.".into(),
        );
    }
    if let Some(rest) = trimmed.strip_prefix("Target ready:") {
        return (
            StatusTone::Idle,
            "Target locked".into(),
            rest.trim().to_string(),
        );
    }
    if trimmed.starts_with("No macro yet") {
        return (
            StatusTone::Idle,
            "No macro loaded".into(),
            "Load an existing .naac file or press Record New.".into(),
        );
    }
    if trimmed.starts_with("Enter a path and params") {
        return (
            StatusTone::Idle,
            "Ready — Sliding Click".into(),
            "Configure drag path and params, then press Start.".into(),
        );
    }
    if trimmed.starts_with("Uncapped Free Run enabled.") {
        return (
            StatusTone::Idle,
            "Uncapped mode enabled".into(),
            "Windows timer and PC speed determine the rate.".into(),
        );
    }
    if trimmed.starts_with("Uncapped Free Run disabled.") {
        return (
            StatusTone::Idle,
            "Timed interval active".into(),
            "Interval controls the Free Run click rate.".into(),
        );
    }
    if trimmed.starts_with("Click action set to Double") {
        return (
            StatusTone::Idle,
            "Click action: Double".into(),
            "Dispatches two clicks per interval tick.".into(),
        );
    }
    if trimmed.starts_with("Error:")
        || trimmed.starts_with("Couldn't")
        || trimmed.starts_with("Shortcut unavailable")
        || trimmed.starts_with("Target selection failed")
        || trimmed.starts_with("Target not captured")
        || trimmed.starts_with("Select or auto-detect")
        || trimmed.starts_with("Independent pen unavailable")
        || trimmed.starts_with("Independent pen is unsupported")
        || trimmed.starts_with("Load or record")
        || trimmed.starts_with("Record something")
        || trimmed.starts_with("Could not")
        || trimmed.contains("must be")
        || trimmed.contains("unrecognized")
    {
        return (
            StatusTone::Danger,
            "Action blocked".into(),
            trimmed.to_string(),
        );
    }
    (
        StatusTone::Idle,
        trimmed.to_string(),
        "Applies immediately • No restart required".into(),
    )
}

pub(super) fn set_status(window: Hwnd, text: &str) {
    set_text(window, ID_STATUS, text);
    let (tone, primary, secondary) = classify_status(text);
    let cell = STATUS_BANNER.get_or_init(|| {
        Mutex::new(StatusBanner {
            tone: StatusTone::Idle,
            primary: "Ready to execute".into(),
            secondary: "Applies immediately • No restart required".into(),
        })
    });
    if let Ok(mut guard) = cell.lock() {
        *guard = StatusBanner {
            tone,
            primary,
            secondary,
        };
    }
    redraw(window);
}

fn current_status_banner() -> StatusBanner {
    STATUS_BANNER
        .get_or_init(|| {
            Mutex::new(StatusBanner {
                tone: StatusTone::Idle,
                primary: "Ready to execute".into(),
                secondary: "Applies immediately • No restart required".into(),
            })
        })
        .lock()
        .map(|g| g.clone())
        .unwrap_or(StatusBanner {
            tone: StatusTone::Idle,
            primary: "Ready to execute".into(),
            secondary: "Applies immediately • No restart required".into(),
        })
}

pub(super) fn set_visible(hwnd: Hwnd, visible: bool) {
    if hwnd != 0 {
        // SAFETY: hwnd is a nonzero child HWND owned by the UI thread.
        unsafe {
            ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }
}

const OWNER_DRAW_IDS: &[i32] = &[
    ID_WIN_MIN,
    ID_WIN_MAX,
    ID_WIN_CLOSE,
    ID_MODE_FREE,
    ID_MODE_MACRO,
    ID_MODE_REPLAY,
    ID_MODE_SLIDE,
    ID_MODE_MP,
    ID_MODE_SYNC,
    ID_MODE_LONG,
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
    ID_TARGET_AUTO,
    ID_TARGET_SELECT,
    ID_TARGET_CLEAR,
    ID_HOTKEY_TOGGLE,
    ID_HOTKEY_PANIC,
    ID_TOGGLE,
    ID_TAB_SYSTEM,
    ID_SYS_MIN_TO_TRAY,
    ID_SYS_AUTOSTART,
    ID_SYS_HIDE_NOW,
    ID_TAB_ABOUT,
    ID_ABOUT_WEBSITE,
    ID_ABOUT_GITHUB,
    ID_ABOUT_DISCORD,
    ID_ABOUT_SPONSORS,
    ID_ABOUT_PATREON,
    ID_ABOUT_KOFI,
    ID_ABOUT_COFFEE,
    ID_ABOUT_PAYPAL,
    ID_ABOUT_MONERO,
    ID_ABOUT_PIX_COPY,
    ID_ABOUT_DONATE_HUB,
];

pub(super) fn redraw_control(window: Hwnd, id: i32) {
    if window != 0 && id != 0 {
        let child = control(window, id);
        if child != 0 {
            // SAFETY: child is a live child HWND owned by window.
            unsafe {
                if IsWindowVisible(child) != 0 {
                    InvalidateRect(child, core::ptr::null(), 0);
                }
            }
        }
    }
}

pub(super) fn redraw(window: Hwnd) {
    if window != 0 {
        // SAFETY: window is the live UI HWND; null rect invalidates the parent surface.
        unsafe {
            InvalidateRect(window, core::ptr::null(), 0);
        }
        // Parent WS_CLIPCHILDREN excludes child HWNDs, so owner-draw buttons must also be invalidated.
        for &id in OWNER_DRAW_IDS {
            redraw_control(window, id);
        }
    }
}

pub(super) fn update_hover(window: Hwnd) -> i32 {
    let hovered_now = hovered_control(window);
    let prev = HOVERED.load(Ordering::Relaxed);
    if prev != hovered_now {
        HOVERED.store(hovered_now, Ordering::Relaxed);
        redraw_control(window, prev);
        redraw_control(window, hovered_now);
    }
    hovered_now
}

pub(super) fn is_interactive_hover_id(id: i32) -> bool {
    id != 0 && OWNER_DRAW_IDS.contains(&id)
}

pub(super) fn brush(slot: &OnceLock<isize>, color: u32) -> isize {
    *slot.get_or_init(|| {
        // SAFETY: CreateSolidBrush takes a value color and returns an owned GDI brush handle.
        unsafe { CreateSolidBrush(color) }
    })
}

pub(super) fn null_pen() -> isize {
    // SAFETY: NULL_PEN_STOCK is a documented OS-owned stock object index.
    unsafe { GetStockObject(NULL_PEN_STOCK) }
}

pub(super) fn null_brush() -> isize {
    // SAFETY: NULL_BRUSH_STOCK is a documented OS-owned stock object index.
    unsafe { GetStockObject(NULL_BRUSH_STOCK) }
}

fn make_font(slot: &OnceLock<isize>, face: &str, logical_height: i32, weight: i32) -> isize {
    let dpi = FONT_DPI.load(Ordering::Relaxed).clamp(96, 384);
    *slot.get_or_init(|| {
        let face_w = wide(face);
        // SAFETY: face_w is NUL-terminated UTF-16; CreateFontW copies it and retains no pointer.
        unsafe {
            CreateFontW(
                -px(logical_height, dpi),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH_AND_FAMILY,
                face_w.as_ptr(),
            )
        }
    })
}

pub(super) fn titlebar_font() -> isize {
    make_font(&TITLEBAR_FONT, "Segoe UI", 13, FW_SEMIBOLD)
}
pub(super) fn hero_font() -> isize {
    make_font(&HERO_FONT, "Segoe UI", 20, FW_BOLD)
}
pub(super) fn section_font() -> isize {
    make_font(&SECTION_FONT, "Segoe UI", 13, FW_SEMIBOLD)
}
pub(super) fn body_font() -> isize {
    make_font(&BODY_FONT, "Segoe UI", 13, FW_NORMAL)
}
pub(super) fn small_font() -> isize {
    make_font(&SMALL_FONT, "Segoe UI", 11, FW_NORMAL)
}
pub(super) fn badge_font() -> isize {
    make_font(&BADGE_FONT, "Segoe UI", 10, FW_BOLD)
}
pub(super) fn mono_font() -> isize {
    make_font(&MONO_FONT, "Consolas", 12, FW_NORMAL)
}

pub(super) fn set_font(control: Hwnd, f: isize) {
    if control != 0 {
        // SAFETY: control is a live child HWND and f is a cached GDI font handle.
        unsafe {
            SendMessageW(control, WM_SETFONT, f as usize, 1);
        }
    }
}

pub(super) fn format_cps_badge(interval_text: &str, uncapped: bool, double_click: bool) -> String {
    if uncapped {
        return "UNCAPPED".to_string();
    }
    let Ok(ms) = interval_text.trim().parse::<u64>() else {
        return "-- CPS".to_string();
    };
    if ms == 0 || ms > 60_000 {
        return "-- CPS".to_string();
    }
    let multiplier = if double_click { 2u64 } else { 1u64 };
    let numerator = 1000 * multiplier;
    if numerator >= ms && numerator % ms == 0 {
        format!("{} CPS", numerator / ms)
    } else if numerator >= ms {
        format!("{:.1} CPS", numerator as f64 / ms as f64)
    } else {
        format!("{:.2} CPS", numerator as f64 / ms as f64)
    }
}

pub(super) fn format_target_readout(
    binding: Option<&TargetBinding>,
    legacy: Option<&TargetSpec>,
) -> (String, String) {
    if let Some(b) = binding {
        let title = b.identity.title.trim();
        let name = if title.is_empty() {
            b.identity.process_name.as_str()
        } else {
            title
        };
        let left = format!("{name} (0x{:08X})", b.identity.root_id);
        let right = format!(
            "X:{} Y:{}",
            b.anchor.client_point.x, b.anchor.client_point.y
        );
        return (left, right);
    }
    match legacy {
        Some(TargetSpec::ForegroundProcess(proc_name)) => (
            format!("Process gate: {proc_name} — select point to lock"),
            String::new(),
        ),
        Some(TargetSpec::ForegroundTitle(title)) => (
            format!("Title gate: {title} — select point to lock"),
            String::new(),
        ),
        None => (
            "No target locked — Anywhere (follows cursor)".to_string(),
            String::new(),
        ),
    }
}

fn fill_rect_solid(dc: isize, r: Rect, color: u32) {
    // SAFETY: dc is a live GDI device context; DC brush is stock and restored.
    unsafe {
        let brush = GetStockObject(DC_BRUSH_STOCK);
        let old = SelectObject(dc, brush);
        SetDCBrushColor(dc, color);
        FillRect(dc, &r, brush);
        SelectObject(dc, old);
    }
}

fn draw_focus_ring(dc: isize, r: Rect, radius: i32, color: u32, thickness: i32) {
    let inset = thickness.max(1);
    let inner = rect(
        r.left + inset / 2,
        r.top + inset / 2,
        (r.width() - inset).max(2),
        (r.height() - inset).max(2),
    );
    // SAFETY: dc is live and temporary GDI pen is restored and deleted below.
    unsafe {
        let pen = CreatePen(0, thickness.max(1), color);
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, null_brush());
        let d = (radius * 2).max(2);
        RoundRect(dc, inner.left, inner.top, inner.right, inner.bottom, d, d);
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

fn fill_round_rect(dc: isize, r: Rect, radius: i32, fill: u32, border: Option<u32>) {
    // SAFETY: dc is a live GDI device context; stock DC brush/pen are OS-owned and restored.
    unsafe {
        let old_brush = SelectObject(dc, GetStockObject(DC_BRUSH_STOCK));
        SetDCBrushColor(dc, fill);
        let old_pen = match border {
            Some(c) => {
                let p = SelectObject(dc, GetStockObject(DC_PEN_STOCK));
                SetDCPenColor(dc, c);
                p
            }
            None => SelectObject(dc, null_pen()),
        };
        let d = (radius * 2).max(2);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, d, d);
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
    }
}

fn fill_circle(dc: isize, cx: i32, cy: i32, radius: i32, color: u32) {
    // SAFETY: dc is a live GDI device context; stock DC brush and null pen are restored.
    unsafe {
        let old_brush = SelectObject(dc, GetStockObject(DC_BRUSH_STOCK));
        let old_pen = SelectObject(dc, null_pen());
        SetDCBrushColor(dc, color);
        Ellipse(dc, cx - radius, cy - radius, cx + radius, cy + radius);
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
    }
}

fn draw_text_rect(dc: isize, text: &str, mut r: Rect, color: u32, f: isize, flags: u32) {
    let w = wide(text);
    // SAFETY: dc is live, w is NUL-terminated UTF-16, and f is a cached GDI font handle.
    unsafe {
        let old_font = SelectObject(dc, f);
        SetBkMode(dc, 1);
        SetTextColor(dc, color);
        DrawTextW(dc, w.as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
        SelectObject(dc, old_font);
    }
}

fn measure_text(dc: isize, text: &str, f: isize) -> SizeWin {
    let w = wide(text);
    let len = w.len().saturating_sub(1) as i32;
    let mut size = SizeWin { cx: 0, cy: 0 };
    // SAFETY: dc is live, w contains len valid UTF-16 code units, and size is writable.
    unsafe {
        let old_font = SelectObject(dc, f);
        GetTextExtentPoint32W(dc, w.as_ptr(), len, &mut size);
        SelectObject(dc, old_font);
    }
    size
}

fn draw_line(dc: isize, x1: i32, y1: i32, x2: i32, y2: i32) {
    // SAFETY: dc is live and MoveToEx/LineTo take value coordinates.
    unsafe {
        MoveToEx(dc, x1, y1, core::ptr::null_mut());
        LineTo(dc, x2, y2);
    }
}

fn draw_mode_icon(dc: isize, mode: &ClickMode, cx: i32, cy: i32, dpi: i32, color: u32) {
    let u = |v: i32| px(v, dpi);
    // SAFETY: dc is live; stock DC pen is restored after drawing crisp 1px vector strokes.
    unsafe {
        let pen = CreatePen(0, u(1).max(1), color);
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, null_brush());
        match mode {
            ClickMode::FreeRun => {
                // Lightning bolt
                let pts = [
                    WinPoint {
                        x: cx + u(1),
                        y: cy - u(6),
                    },
                    WinPoint {
                        x: cx - u(4),
                        y: cy + u(1),
                    },
                    WinPoint {
                        x: cx,
                        y: cy + u(1),
                    },
                    WinPoint {
                        x: cx - u(1),
                        y: cy + u(6),
                    },
                    WinPoint {
                        x: cx + u(4),
                        y: cy - u(1),
                    },
                    WinPoint {
                        x: cx,
                        y: cy - u(1),
                    },
                ];
                let fill = SelectObject(dc, GetStockObject(DC_BRUSH_STOCK));
                SetDCBrushColor(dc, color);
                Polygon(dc, pts.as_ptr(), pts.len() as i32);
                SelectObject(dc, fill);
            }
            ClickMode::Macro => {
                // Stacked layers
                let pts = [
                    WinPoint {
                        x: cx,
                        y: cy - u(6),
                    },
                    WinPoint {
                        x: cx + u(6),
                        y: cy - u(3),
                    },
                    WinPoint { x: cx, y: cy },
                    WinPoint {
                        x: cx - u(6),
                        y: cy - u(3),
                    },
                    WinPoint {
                        x: cx,
                        y: cy - u(6),
                    },
                ];
                for i in 0..4 {
                    draw_line(dc, pts[i].x, pts[i].y, pts[i + 1].x, pts[i + 1].y);
                }
                draw_line(dc, cx - u(6), cy + u(1), cx, cy + u(4));
                draw_line(dc, cx, cy + u(4), cx + u(6), cy + u(1));
                draw_line(dc, cx - u(6), cy + u(4), cx, cy + u(7));
                draw_line(dc, cx, cy + u(7), cx + u(6), cy + u(4));
            }
            ClickMode::Replay => {
                // Loop arrows
                draw_line(dc, cx - u(5), cy - u(2), cx + u(5), cy - u(2));
                draw_line(dc, cx + u(2), cy - u(5), cx + u(5), cy - u(2));
                draw_line(dc, cx + u(2), cy + u(1), cx + u(5), cy - u(2));
                draw_line(dc, cx + u(5), cy + u(3), cx - u(5), cy + u(3));
                draw_line(dc, cx - u(2), cy, cx - u(5), cy + u(3));
                draw_line(dc, cx - u(2), cy + u(6), cx - u(5), cy + u(3));
            }
            ClickMode::SlidingClick => {
                // Vector arrow ->
                draw_line(dc, cx - u(6), cy, cx + u(6), cy);
                draw_line(dc, cx + u(2), cy - u(4), cx + u(6), cy);
                draw_line(dc, cx + u(2), cy + u(4), cx + u(6), cy);
            }
            ClickMode::Multipoint => {
                // Branching nodes
                draw_line(dc, cx - u(4), cy - u(5), cx - u(4), cy + u(5));
                draw_line(dc, cx - u(4), cy, cx + u(4), cy - u(4));
                draw_line(dc, cx - u(4), cy, cx + u(4), cy + u(4));
                fill_circle(dc, cx - u(4), cy - u(5), u(2), color);
                fill_circle(dc, cx + u(4), cy - u(4), u(2), color);
                fill_circle(dc, cx + u(4), cy + u(4), u(2), color);
            }
            ClickMode::Synchronous => {
                // Broadcast signal
                fill_circle(dc, cx, cy, u(2), color);
                draw_line(dc, cx - u(4), cy - u(3), cx - u(5), cy);
                draw_line(dc, cx - u(5), cy, cx - u(4), cy + u(3));
                draw_line(dc, cx + u(4), cy - u(3), cx + u(5), cy);
                draw_line(dc, cx + u(5), cy, cx + u(4), cy + u(3));
                draw_line(dc, cx - u(6), cy - u(5), cx - u(7), cy);
                draw_line(dc, cx - u(7), cy, cx - u(6), cy + u(5));
                draw_line(dc, cx + u(6), cy - u(5), cx + u(7), cy);
                draw_line(dc, cx + u(7), cy, cx + u(6), cy + u(5));
            }
            ClickMode::LongClick => {
                // Stopwatch
                Ellipse(dc, cx - u(5), cy - u(4), cx + u(5), cy + u(6));
                draw_line(dc, cx - u(2), cy - u(6), cx + u(2), cy - u(6));
                draw_line(dc, cx, cy + u(1), cx, cy - u(2));
                draw_line(dc, cx, cy + u(1), cx + u(3), cy + u(1));
            }
        }
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

fn draw_crosshair_icon(dc: isize, cx: i32, cy: i32, dpi: i32, color: u32) {
    let u = |v: i32| px(v, dpi);
    // SAFETY: dc is live and temporary GDI pen is restored and deleted before returning.
    unsafe {
        let pen = CreatePen(0, u(1).max(1), color);
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, null_brush());
        Ellipse(dc, cx - u(4), cy - u(4), cx + u(4), cy + u(4));
        draw_line(dc, cx, cy - u(6), cx, cy - u(2));
        draw_line(dc, cx, cy + u(2), cx, cy + u(6));
        draw_line(dc, cx - u(6), cy, cx - u(2), cy);
        draw_line(dc, cx + u(2), cy, cx + u(6), cy);
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

fn draw_sparkle_icon(dc: isize, cx: i32, cy: i32, dpi: i32, color: u32) {
    let u = |v: i32| px(v, dpi);
    // SAFETY: dc is live and temporary GDI pen is restored and deleted before returning.
    unsafe {
        let pen = CreatePen(0, u(1).max(1), color);
        let old_pen = SelectObject(dc, pen);
        draw_line(dc, cx, cy - u(5), cx, cy + u(5));
        draw_line(dc, cx - u(5), cy, cx + u(5), cy);
        draw_line(dc, cx - u(3), cy - u(3), cx + u(3), cy + u(3));
        draw_line(dc, cx - u(3), cy + u(3), cx + u(3), cy - u(3));
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

fn draw_info_icon(dc: isize, cx: i32, cy: i32, dpi: i32, color: u32) {
    let u = |v: i32| px(v, dpi);
    // SAFETY: dc is live and temporary GDI pen is restored and deleted before returning.
    unsafe {
        let pen = CreatePen(0, u(1).max(1), color);
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, null_brush());
        Ellipse(dc, cx - u(6), cy - u(6), cx + u(6), cy + u(6));
        draw_line(dc, cx, cy - u(1), cx, cy + u(4));
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
    fill_circle(dc, cx, cy - u(3), u(1).max(1), color);
}

fn draw_tray_icon(dc: isize, cx: i32, cy: i32, dpi: i32, color: u32) {
    let u = |v: i32| px(v, dpi);
    // SAFETY: dc is live and temporary GDI pen is restored and deleted before returning.
    unsafe {
        let pen = CreatePen(0, u(1).max(1), color);
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, null_brush());
        Rectangle(dc, cx - u(6), cy - u(5), cx + u(6), cy + u(5));
        draw_line(dc, cx - u(6), cy + u(2), cx + u(6), cy + u(2));
        draw_line(dc, cx, cy - u(3), cx, cy + u(1));
        draw_line(dc, cx - u(2), cy - u(1), cx, cy + u(1));
        draw_line(dc, cx + u(2), cy - u(1), cx, cy + u(1));
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

fn draw_edit_frame(dc: isize, window: Hwnd, box_rect: Rect, edit_id: i32, enabled: bool, dpi: i32) {
    let edit_hwnd = control(window, edit_id);
    // SAFETY: GetFocus returns the currently focused HWND or 0.
    let focused = edit_hwnd != 0 && unsafe { GetFocus() } == edit_hwnd;
    let border = if focused {
        BORDER_ACTIVE
    } else if !enabled {
        BORDER_DIVIDER
    } else {
        BORDER_SUBTLE
    };
    let fill = if enabled { BG_FIELD } else { BG_SUBCARD };
    fill_round_rect(dc, box_rect, px(8, dpi), fill, Some(border));
}

pub(super) fn paint_studio_background(dc: isize, window: Hwnd, layout: &StudioLayout) {
    let dpi = layout.dpi;
    let u = |v: i32| px(v, dpi);
    let full = rect(0, 0, layout.width, layout.height);

    // SAFETY: dc is the offscreen compatible memory DC from paint_double_buffered.
    unsafe {
        FillRect(dc, &full, brush(&DARK_BRUSH, BG_WINDOW));
    }

    // Left sidebar background + divider
    let sidebar = rect(0, layout.header_h, layout.sidebar_w, layout.height);
    // SAFETY: dc is live and CARD_BRUSH/DC_BRUSH are valid GDI brushes.
    unsafe {
        let b = GetStockObject(DC_BRUSH_STOCK);
        let old_b = SelectObject(dc, b);
        SetDCBrushColor(dc, BG_SIDEBAR);
        FillRect(dc, &sidebar, b);
        SelectObject(dc, old_b);
    }

    // Header & divider lines
    // SAFETY: dc is live; stock DC pen is restored after drawing divider lines.
    unsafe {
        let old_pen = SelectObject(dc, GetStockObject(DC_PEN_STOCK));
        SetDCPenColor(dc, BORDER_DIVIDER);
        draw_line(
            dc,
            0,
            layout.header_h - 1,
            layout.width,
            layout.header_h - 1,
        );
        draw_line(
            dc,
            layout.sidebar_w - 1,
            layout.header_h,
            layout.sidebar_w - 1,
            layout.height,
        );
        SelectObject(dc, old_pen);
    }

    // App icon badge + Studio title
    fill_round_rect(
        dc,
        layout.app_badge,
        u(7),
        BG_BADGE_ACTIVE,
        Some(BORDER_BADGE_ACTIVE),
    );
    let small_icon = APP_SMALL_ICON.load(Ordering::Relaxed) as isize;
    if small_icon != 0 {
        let icon_sz = u(16);
        let ix = layout.app_badge.left + (layout.app_badge.width() - icon_sz) / 2;
        let iy = layout.app_badge.top + (layout.app_badge.height() - icon_sz) / 2;
        // SAFETY: small_icon is a shared icon handle loaded from the embedded resource.
        unsafe {
            DrawIconEx(dc, ix, iy, small_icon, icon_sz, icon_sz, 0, 0, DI_NORMAL);
        }
    }
    let title_str = "NotAnAutoclicker Studio";
    let title_size = measure_text(dc, title_str, titlebar_font());
    let title_x = layout.app_badge.right + u(10);
    draw_text_rect(
        dc,
        title_str,
        rect(title_x, 0, title_size.cx + u(6), layout.header_h),
        TEXT,
        titlebar_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let sub_x = title_x + title_size.cx + u(8);
    draw_text_rect(
        dc,
        "• Foreground Desktop Automation",
        rect(
            sub_x,
            0,
            (layout.win_min.left - u(12) - sub_x).max(0),
            layout.header_h,
        ),
        MUTED,
        small_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    // Sidebar eyebrow + divider above About + bottom Instant sync card
    draw_text_rect(
        dc,
        "MODE SELECT",
        layout.mode_eyebrow,
        MUTED,
        badge_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    // SAFETY: dc is live; stock DC pen is restored after drawing sidebar hairline.
    unsafe {
        let old_pen = SelectObject(dc, GetStockObject(DC_PEN_STOCK));
        SetDCPenColor(dc, BORDER_DIVIDER);
        draw_line(
            dc,
            layout.about_tab.left,
            layout.about_divider_y,
            layout.about_tab.right,
            layout.about_divider_y,
        );
        SelectObject(dc, old_pen);
    }
    fill_round_rect(dc, layout.sync_card, u(10), BG_SUBCARD, Some(BORDER_SUBTLE));
    fill_circle(
        dc,
        layout.sync_card.left + u(16),
        layout.sync_card.top + layout.sync_card.height() / 2,
        u(4),
        SUCCESS,
    );
    draw_text_rect(
        dc,
        "Instant sync active",
        rect(
            layout.sync_card.left + u(28),
            layout.sync_card.top + u(9),
            layout.sync_card.width() - u(36),
            u(16),
        ),
        TEXT_SOFT,
        small_font(),
        DT_LEFT | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        "No restart needed",
        rect(
            layout.sync_card.left + u(28),
            layout.sync_card.top + u(26),
            layout.sync_card.width() - u(36),
            u(16),
        ),
        DIM,
        small_font(),
        DT_LEFT | DT_SINGLELINE,
    );

    if about_open() {
        paint_about_workspace(dc, layout);
    } else if system_open() {
        paint_system_workspace(dc, layout);
    } else {
        paint_mode_workspace(dc, window, layout);
    }

    // Footer status dot & 2-line status text
    let banner = current_status_banner();
    let dot_color = match banner.tone {
        StatusTone::Idle => DIM,
        StatusTone::Active => SUCCESS,
        StatusTone::Warning => WARNING,
        StatusTone::Danger => DANGER,
        StatusTone::Capturing => ACCENT,
    };
    fill_circle(
        dc,
        layout.footer_dot_center.x,
        layout.footer_dot_center.y,
        u(5),
        dot_color,
    );
    draw_text_rect(
        dc,
        &banner.primary,
        layout.status_primary,
        TEXT,
        section_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    draw_text_rect(
        dc,
        &banner.secondary,
        layout.status_secondary,
        MUTED,
        small_font(),
        DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
    );

    // Subtle 1px outer frame for Windows 10 compatibility
    // SAFETY: dc is live and stock DC pen / null brush are restored after framing.
    unsafe {
        let old_pen = SelectObject(dc, GetStockObject(DC_PEN_STOCK));
        let old_brush = SelectObject(dc, null_brush());
        SetDCPenColor(dc, BORDER_SUBTLE);
        Rectangle(dc, 0, 0, layout.width, layout.height);
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
    }
}

fn paint_about_workspace(dc: isize, layout: &StudioLayout) {
    let dpi = layout.dpi;
    let u = |v: i32| px(v, dpi);

    // Header + version/license pill
    let title = "About & Author";
    let title_sz = measure_text(dc, title, hero_font());
    draw_text_rect(
        dc,
        title,
        layout.mode_title,
        TEXT,
        hero_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let pill_text = concat!("v", env!("CARGO_PKG_VERSION"), " · GPLv3");
    let pill_sz = measure_text(dc, pill_text, badge_font());
    let pill_rect = rect(
        layout.mode_title.left + title_sz.cx + u(12),
        layout.mode_title.top + u(2),
        pill_sz.cx + u(18),
        u(22),
    );
    fill_round_rect(
        dc,
        pill_rect,
        u(11),
        BG_BADGE_ACTIVE,
        Some(BORDER_BADGE_ACTIVE),
    );
    draw_text_rect(
        dc,
        pill_text,
        pill_rect,
        ACCENT_TEXT,
        badge_font(),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        "Free & open-source Windows desktop automation by protoncracker",
        layout.mode_subtitle,
        MUTED,
        small_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    // Card 1: Author spotlight, manifesto, and community links
    fill_round_rect(dc, layout.about_card1, u(12), BG_CARD, Some(BORDER_SUBTLE));
    let author_icon = AUTHOR_ICON.load(Ordering::Relaxed) as isize;
    if author_icon != 0 {
        let inset = u(2);
        let iw = (layout.about_monogram.width() - inset * 2).max(u(16));
        let ih = (layout.about_monogram.height() - inset * 2).max(u(16));
        fill_round_rect(
            dc,
            layout.about_monogram,
            u(10),
            BG_FIELD,
            Some(BORDER_ACTIVE),
        );
        // SAFETY: author_icon is a shared HICON loaded from embedded resource IDI_AUTHOR_ICON.
        unsafe {
            DrawIconEx(
                dc,
                layout.about_monogram.left + inset,
                layout.about_monogram.top + inset,
                author_icon,
                iw,
                ih,
                0,
                0,
                DI_NORMAL,
            );
        }
    } else {
        fill_round_rect(
            dc,
            layout.about_monogram,
            u(10),
            BG_BADGE_ACTIVE,
            Some(BORDER_ACTIVE),
        );
        draw_text_rect(
            dc,
            "PC",
            layout.about_monogram,
            ACCENT_TEXT,
            section_font(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
    let author_x = layout.about_monogram.right + u(12);
    let author_w = (layout.card1_inner_right - author_x).max(u(120));
    draw_text_rect(
        dc,
        "protoncracker",
        rect(author_x, layout.about_monogram.top + u(2), author_w, u(20)),
        TEXT,
        section_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        "Security researcher · Open-source creator · Privacy toolmaker",
        rect(author_x, layout.about_monogram.top + u(24), author_w, u(18)),
        MUTED,
        small_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    draw_text_rect(
        dc,
        "Built in native Rust with zero dependencies — no ads, no paywalls, no accounts, and no artificial CPS caps. Licensed under GNU GPLv3.",
        rect(
            layout.card1_inner_left,
            layout.about_monogram.bottom + u(10),
            layout.card1_inner_right - layout.card1_inner_left,
            (layout.about_website.top - u(8) - (layout.about_monogram.bottom + u(10))).max(u(24)),
        ),
        TEXT_SOFT,
        small_font(),
        DT_LEFT | DT_WORDBREAK,
    );

    // Card 2: Optional direct support hub + instant Pix copy
    fill_round_rect(dc, layout.about_card2, u(12), BG_CARD, Some(BORDER_SUBTLE));
    draw_text_rect(
        dc,
        "SUPPORT DIRECTLY",
        rect(
            layout.card1_inner_left,
            layout.about_card2.top + u(12),
            u(160),
            u(16),
        ),
        MUTED,
        badge_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        "Optional · keeps tools free & ad-free",
        rect(
            layout.card1_inner_left + u(164),
            layout.about_card2.top + u(12),
            (layout.card1_inner_right - (layout.card1_inner_left + u(164))).max(u(60)),
            u(16),
        ),
        DIM,
        small_font(),
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    // Pix instant copy strip
    let pix_copied = pix_copied_active();
    fill_round_rect(
        dc,
        layout.about_pix_bar,
        u(8),
        BG_FIELD,
        Some(if pix_copied { SUCCESS } else { BORDER_SUBTLE }),
    );
    let pix_text_w =
        (layout.about_pix_copy.left - u(10) - (layout.about_pix_bar.left + u(12))).max(u(80));
    draw_text_rect(
        dc,
        "Pix (Brazil)",
        rect(
            layout.about_pix_bar.left + u(12),
            layout.about_pix_bar.top + u(4),
            pix_text_w,
            u(16),
        ),
        if pix_copied { SUCCESS } else { MUTED },
        small_font(),
        DT_LEFT | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        PIX_KEY_EMAIL,
        rect(
            layout.about_pix_bar.left + u(12),
            layout.about_pix_bar.top + u(20),
            pix_text_w,
            u(18),
        ),
        if pix_copied { TEXT } else { ACCENT_TEXT },
        mono_font(),
        DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
}

fn paint_system_workspace(dc: isize, layout: &StudioLayout) {
    let dpi = layout.dpi;
    let u = |v: i32| px(v, dpi);

    // Header + pill badge
    let title = "System & Startup";
    let title_sz = measure_text(dc, title, hero_font());
    draw_text_rect(
        dc,
        title,
        layout.mode_title,
        TEXT,
        hero_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let pill_text = if autostart_enabled() {
        "TRAY · AUTO"
    } else {
        "TRAY"
    };
    let pill_sz = measure_text(dc, pill_text, badge_font());
    let pill_rect = rect(
        layout.mode_title.left + title_sz.cx + u(12),
        layout.mode_title.top + u(2),
        pill_sz.cx + u(18),
        u(22),
    );
    fill_round_rect(
        dc,
        pill_rect,
        u(11),
        BG_BADGE_ACTIVE,
        Some(BORDER_BADGE_ACTIVE),
    );
    draw_text_rect(
        dc,
        pill_text,
        pill_rect,
        ACCENT_TEXT,
        badge_font(),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        "Control system tray behavior, Windows startup launch, and global hotkeys",
        layout.mode_subtitle,
        MUTED,
        small_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    // Card 1: Tray & Startup toggles + Hide button
    fill_round_rect(dc, layout.card1, u(12), BG_CARD, Some(BORDER_SUBTLE));

    let min_tray = minimize_to_tray();
    fill_round_rect(
        dc,
        layout.sys_tray_card,
        u(8),
        BG_SUBCARD,
        Some(if min_tray {
            BORDER_ACTIVE
        } else {
            BORDER_SUBTLE
        }),
    );
    draw_text_rect(
        dc,
        "Minimize to Tray",
        rect(
            layout.sys_tray_card.left + u(14),
            layout.sys_tray_card.top + u(16),
            layout.sys_tray_switch.left - layout.sys_tray_card.left - u(18),
            u(18),
        ),
        TEXT,
        section_font(),
        DT_LEFT | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        if min_tray {
            "Hide on close · keep keys"
        } else {
            "Exit app when closed"
        },
        rect(
            layout.sys_tray_card.left + u(14),
            layout.sys_tray_card.top + u(38),
            layout.sys_tray_switch.left - layout.sys_tray_card.left - u(18),
            u(16),
        ),
        DIM,
        small_font(),
        DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    let autostart = autostart_enabled();
    fill_round_rect(
        dc,
        layout.sys_autostart_card,
        u(8),
        BG_SUBCARD,
        Some(if autostart {
            BORDER_ACTIVE
        } else {
            BORDER_SUBTLE
        }),
    );
    draw_text_rect(
        dc,
        "Start with Windows",
        rect(
            layout.sys_autostart_card.left + u(14),
            layout.sys_autostart_card.top + u(16),
            layout.sys_autostart_switch.left - layout.sys_autostart_card.left - u(18),
            u(18),
        ),
        TEXT,
        section_font(),
        DT_LEFT | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        if autostart {
            "Launches hidden in tray"
        } else {
            "Manual launch only"
        },
        rect(
            layout.sys_autostart_card.left + u(14),
            layout.sys_autostart_card.top + u(38),
            layout.sys_autostart_switch.left - layout.sys_autostart_card.left - u(18),
            u(16),
        ),
        if autostart { SUCCESS } else { DIM },
        small_font(),
        DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    draw_text_rect(
        dc,
        "Right-click the tray icon anytime to Show, Start/Stop, or Exit cleanly.",
        rect(
            layout.card1_inner_left,
            layout.sys_hide_btn.bottom + u(10),
            layout.card1_inner_right - layout.card1_inner_left,
            u(18),
        ),
        DIM,
        small_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    paint_target_and_hotkeys_card(dc, layout);
}

fn paint_mode_workspace(dc: isize, window: Hwnd, layout: &StudioLayout) {
    let dpi = layout.dpi;
    let u = |v: i32| px(v, dpi);
    let mode = active_mode();
    let spec = mode_spec(&mode);
    let mode_title_sz = measure_text(dc, spec.title, hero_font());
    draw_text_rect(
        dc,
        spec.title,
        layout.mode_title,
        TEXT,
        hero_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let pill_text = if mode == ClickMode::FreeRun {
        format_cps_badge(
            &get_text(window, ID_INTERVAL),
            uncapped_enabled(),
            free_run_double(),
        )
    } else {
        spec.badge.to_string()
    };
    let pill_sz = measure_text(dc, &pill_text, badge_font());
    let pill_left = layout.mode_title.left + mode_title_sz.cx + u(12);
    let pill_rect = rect(
        pill_left,
        layout.mode_title.top + u(2),
        pill_sz.cx + u(18),
        u(22),
    );
    fill_round_rect(
        dc,
        pill_rect,
        u(11),
        BG_BADGE_ACTIVE,
        Some(BORDER_BADGE_ACTIVE),
    );
    draw_text_rect(
        dc,
        &pill_text,
        pill_rect,
        ACCENT_TEXT,
        badge_font(),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        spec.subtitle,
        layout.mode_subtitle,
        MUTED,
        small_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    // Card 1: Mode Parameters
    fill_round_rect(dc, layout.card1, u(12), BG_CARD, Some(BORDER_SUBTLE));
    match mode {
        ClickMode::FreeRun => {
            draw_text_rect(
                dc,
                "Click interval (ms)",
                layout.label1,
                MUTED,
                small_font(),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            draw_text_rect(
                dc,
                "Click action",
                layout.label2,
                MUTED,
                small_font(),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            draw_edit_frame(
                dc,
                window,
                layout.interval_box,
                ID_INTERVAL,
                !uncapped_enabled(),
                dpi,
            );
            draw_text_rect(
                dc,
                "ms",
                rect(
                    layout.interval_box.right - u(32),
                    layout.interval_box.top,
                    u(24),
                    layout.interval_box.height(),
                ),
                if uncapped_enabled() { DIM } else { MUTED },
                small_font(),
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
            fill_round_rect(dc, layout.action_group, u(8), BG_FIELD, Some(BORDER_SUBTLE));

            // Sub-card 1: Uncapped
            fill_round_rect(
                dc,
                layout.uncapped_card,
                u(8),
                BG_SUBCARD,
                Some(BORDER_SUBTLE),
            );
            draw_text_rect(
                dc,
                "Uncapped",
                rect(
                    layout.uncapped_card.left + u(14),
                    layout.uncapped_card.top + u(16),
                    layout.uncapped_switch.left - layout.uncapped_card.left - u(18),
                    u(18),
                ),
                TEXT,
                section_font(),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_text_rect(
                dc,
                "Max speed",
                rect(
                    layout.uncapped_card.left + u(14),
                    layout.uncapped_card.top + u(38),
                    layout.uncapped_switch.left - layout.uncapped_card.left - u(18),
                    u(16),
                ),
                DIM,
                small_font(),
                DT_LEFT | DT_SINGLELINE,
            );

            // Sub-card 2: Physical Cursor / Independent Pen
            let independent = pointer_independent();
            fill_round_rect(
                dc,
                layout.pointer_card,
                u(8),
                BG_SUBCARD,
                Some(if independent {
                    BORDER_ACTIVE
                } else {
                    BORDER_SUBTLE
                }),
            );
            draw_text_rect(
                dc,
                if independent {
                    "Independent Pen"
                } else {
                    "Physical Cursor"
                },
                rect(
                    layout.pointer_card.left + u(14),
                    layout.pointer_card.top + u(16),
                    layout.pointer_switch.left - layout.pointer_card.left - u(18),
                    u(18),
                ),
                TEXT,
                section_font(),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_text_rect(
                dc,
                if independent {
                    "Available · unverified"
                } else {
                    "Hardware move"
                },
                rect(
                    layout.pointer_card.left + u(14),
                    layout.pointer_card.top + u(38),
                    layout.pointer_switch.left - layout.pointer_card.left - u(18),
                    u(16),
                ),
                if independent { WARNING } else { DIM },
                small_font(),
                DT_LEFT | DT_SINGLELINE,
            );
        }
        ClickMode::Macro => {
            fill_round_rect(
                dc,
                layout.mode_info_box,
                u(8),
                BG_SUBCARD,
                Some(BORDER_SUBTLE),
            );
            let info = match loaded_macro() {
                Some(m) => format!(
                    "Loaded macro: {} steps (repeats continuously when started).",
                    m.steps.len()
                ),
                None => "No macro loaded. Load a .naac file or press Record New.".to_string(),
            };
            draw_text_rect(
                dc,
                &info,
                rect(
                    layout.mode_info_box.left + u(14),
                    layout.mode_info_box.top + u(12),
                    layout.mode_info_box.width() - u(28),
                    layout.mode_info_box.height() - u(24),
                ),
                MUTED,
                body_font(),
                DT_LEFT | DT_WORDBREAK,
            );
        }
        ClickMode::Replay => {
            fill_round_rect(
                dc,
                layout.mode_info_box,
                u(8),
                BG_SUBCARD,
                Some(BORDER_SUBTLE),
            );
            let info = match last_recording() {
                Some(r) => format!(
                    "Captured {} input events. Press Start to replay exact timing.",
                    r.events.len()
                ),
                None => "Nothing recorded yet. Press Record, act, then stop recording.".to_string(),
            };
            draw_text_rect(
                dc,
                &info,
                rect(
                    layout.mode_info_box.left + u(14),
                    layout.mode_info_box.top + u(12),
                    layout.mode_info_box.width() - u(28),
                    layout.mode_info_box.height() - u(24),
                ),
                MUTED,
                body_font(),
                DT_LEFT | DT_WORDBREAK,
            );
        }
        ClickMode::Multipoint => {
            draw_text_rect(
                dc,
                "Points (x,y;x,y;...)",
                rect(
                    layout.field1_box.left,
                    layout.card1.top + s_val(14, dpi),
                    layout.field1_box.width(),
                    u(18),
                ),
                MUTED,
                small_font(),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_edit_frame(dc, window, layout.field1_box, ID_MP_POINTS, true, dpi);
            draw_text_rect(
                dc,
                "Interval (ms)",
                rect(
                    layout.field2_box.left,
                    layout.card1.top + s_val(92, dpi),
                    layout.field2_box.width(),
                    u(18),
                ),
                MUTED,
                small_font(),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_edit_frame(dc, window, layout.field2_box, ID_MP_INTERVAL, true, dpi);
        }
        ClickMode::Synchronous => {
            draw_text_rect(
                dc,
                "Buttons (left,right,middle)",
                rect(
                    layout.field1_box.left,
                    layout.card1.top + s_val(14, dpi),
                    layout.field1_box.width(),
                    u(18),
                ),
                MUTED,
                small_font(),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_edit_frame(dc, window, layout.field1_box, ID_SYNC_BUTTONS, true, dpi);
            draw_text_rect(
                dc,
                "Interval (ms)",
                rect(
                    layout.field2_box.left,
                    layout.card1.top + s_val(92, dpi),
                    layout.field2_box.width(),
                    u(18),
                ),
                MUTED,
                small_font(),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_edit_frame(dc, window, layout.field2_box, ID_SYNC_INTERVAL, true, dpi);
        }
        ClickMode::SlidingClick => {
            draw_text_rect(
                dc,
                "Path (x,y -> x,y)",
                rect(
                    layout.field1_box.left,
                    layout.card1.top + s_val(14, dpi),
                    layout.field1_box.width(),
                    u(18),
                ),
                MUTED,
                small_font(),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_edit_frame(dc, window, layout.field1_box, ID_SLIDE_PATH, true, dpi);
            draw_text_rect(
                dc,
                "Duration ms, steps, curve, button",
                rect(
                    layout.field2_box.left,
                    layout.card1.top + s_val(92, dpi),
                    layout.field2_box.width(),
                    u(18),
                ),
                MUTED,
                small_font(),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_edit_frame(dc, window, layout.field2_box, ID_SLIDE_PARAMS, true, dpi);
        }
        ClickMode::LongClick => {
            draw_text_rect(
                dc,
                "Button (left, right, or middle)",
                rect(
                    layout.field1_box.left,
                    layout.card1.top + s_val(14, dpi),
                    layout.field1_box.width(),
                    u(18),
                ),
                MUTED,
                small_font(),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_edit_frame(dc, window, layout.field1_box, ID_LONG_BUTTON, true, dpi);
            fill_round_rect(
                dc,
                rect(
                    layout.card1_inner_left,
                    layout.card1.top + u(88),
                    layout.card1_inner_right - layout.card1_inner_left,
                    u(74),
                ),
                u(8),
                BG_SUBCARD,
                Some(BORDER_SUBTLE),
            );
            draw_text_rect(
                dc,
                "Presses and holds the selected mouse button until stopped via Start/Stop or Panic Hotkey.",
                rect(
                    layout.card1_inner_left + u(14),
                    layout.card1.top + u(102),
                    layout.card1_inner_right - layout.card1_inner_left - u(28),
                    u(48),
                ),
                MUTED,
                body_font(),
                DT_LEFT | DT_WORDBREAK,
            );
        }
    }

    paint_target_and_hotkeys_card(dc, layout);
}

fn paint_target_and_hotkeys_card(dc: isize, layout: &StudioLayout) {
    let dpi = layout.dpi;
    let u = |v: i32| px(v, dpi);

    // Card 2: Target Window & Hotkeys
    fill_round_rect(dc, layout.card2, u(12), BG_CARD, Some(BORDER_SUBTLE));
    draw_text_rect(
        dc,
        "TARGET & HOTKEYS",
        layout.target_eyebrow,
        MUTED,
        badge_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    // Target readout bar
    fill_round_rect(
        dc,
        layout.target_readout,
        u(8),
        BG_FIELD,
        Some(BORDER_SUBTLE),
    );
    let binding = target_binding();
    let legacy = engine().target();
    let (target_left, target_right) = format_target_readout(binding.as_ref(), legacy.as_ref());
    let right_w = if target_right.is_empty() {
        0
    } else {
        measure_text(dc, &target_right, mono_font()).cx + u(16)
    };
    draw_text_rect(
        dc,
        &target_left,
        rect(
            layout.target_readout.left + u(14),
            layout.target_readout.top,
            (layout.target_readout.width() - u(28) - right_w).max(u(80)),
            layout.target_readout.height(),
        ),
        if binding.is_some() { TEXT } else { MUTED },
        body_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    if !target_right.is_empty() {
        draw_text_rect(
            dc,
            &target_right,
            rect(
                layout.target_readout.right - right_w - u(10),
                layout.target_readout.top,
                right_w,
                layout.target_readout.height(),
            ),
            ACCENT_TEXT,
            mono_font(),
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    // Hotkey labels
    draw_text_rect(
        dc,
        "Toggle Hotkey",
        layout.hotkey_toggle_label,
        MUTED,
        small_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        "Panic Hotkey",
        layout.hotkey_panic_label,
        MUTED,
        small_font(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text_rect(
        dc,
        "Emergency Stop",
        layout.hotkey_panic_badge,
        DANGER_TEXT,
        small_font(),
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
    );
}

const fn s_val(v: i32, dpi: i32) -> i32 {
    (v * dpi + 48) / 96
}

fn owner_draw_backing(id: i32) -> u32 {
    if matches!(id, ID_WIN_MIN | ID_WIN_MAX | ID_WIN_CLOSE | ID_TOGGLE) {
        BG_WINDOW
    } else if matches!(id, ID_TAB_ABOUT | ID_TAB_SYSTEM) || MODE_SPECS.iter().any(|s| s.id == id) {
        BG_SIDEBAR
    } else if matches!(
        id,
        ID_INTERVAL_UP | ID_INTERVAL_DOWN | ID_ACTION_SINGLE | ID_ACTION_DOUBLE | ID_ABOUT_PIX_COPY
    ) {
        BG_FIELD
    } else if matches!(
        id,
        ID_FREE_RUN_UNCAPPED | ID_POINTER_STRATEGY | ID_SYS_MIN_TO_TRAY | ID_SYS_AUTOSTART
    ) {
        BG_SUBCARD
    } else {
        BG_CARD
    }
}

pub(super) fn paint_owner_draw_button(draw: &DrawItem, window: Hwnd) {
    let id = draw.control_id as i32;
    let dpi = window_dpi(window);
    let r = draw.rect;
    let disabled = draw.state & ODS_DISABLED != 0;
    let hovered = !disabled && HOVERED.load(Ordering::Relaxed) == id;
    // SAFETY: GetFocus takes no pointers and returns the currently focused HWND or 0.
    let focused = unsafe { GetFocus() } == draw.window;
    let backing = owner_draw_backing(id);

    if r.left == 0 && r.top == 0 && r.width() > 0 && r.height() > 0 {
        paint_double_buffered_with(&BUTTON_BACKBUFFER, draw.dc, r.width(), r.height(), |dc| {
            fill_rect_solid(dc, r, backing);
            draw_owner_draw_button(dc, id, r, window, dpi, disabled, hovered, focused);
        });
    } else {
        fill_rect_solid(draw.dc, r, backing);
        draw_owner_draw_button(draw.dc, id, r, window, dpi, disabled, hovered, focused);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_owner_draw_button(
    dc: isize,
    id: i32,
    r: Rect,
    window: Hwnd,
    dpi: i32,
    disabled: bool,
    hovered: bool,
    focused: bool,
) {
    let u = |v: i32| px(v, dpi);

    // 1. Titlebar window controls
    if matches!(id, ID_WIN_MIN | ID_WIN_MAX | ID_WIN_CLOSE) {
        let fill = if hovered {
            if id == ID_WIN_CLOSE {
                DANGER
            } else {
                BG_BTN_HOVER
            }
        } else {
            BG_WINDOW
        };
        fill_rect_solid(dc, r, fill);
        let stroke = if hovered { TEXT } else { MUTED };
        let cx = (r.left + r.right) / 2;
        let cy = (r.top + r.bottom) / 2;
        // SAFETY: dc is live and temporary pen is restored and deleted below.
        unsafe {
            let pen = CreatePen(0, u(1).max(1), stroke);
            let old_pen = SelectObject(dc, pen);
            let old_brush = SelectObject(dc, null_brush());
            match id {
                ID_WIN_MIN => {
                    draw_line(dc, cx - u(5), cy, cx + u(5), cy);
                }
                ID_WIN_MAX => {
                    Rectangle(dc, cx - u(5), cy - u(5), cx + u(5), cy + u(5));
                }
                ID_WIN_CLOSE => {
                    draw_line(dc, cx - u(4), cy - u(4), cx + u(5), cy + u(5));
                    draw_line(dc, cx + u(4), cy - u(4), cx - u(5), cy + u(5));
                }
                _ => {}
            }
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            DeleteObject(pen);
        }
        // Keep header bottom hairline continuous
        // SAFETY: dc is live; stock DC pen is restored.
        unsafe {
            let old_pen = SelectObject(dc, GetStockObject(DC_PEN_STOCK));
            SetDCPenColor(dc, BORDER_DIVIDER);
            draw_line(dc, r.left, r.bottom - 1, r.right, r.bottom - 1);
            SelectObject(dc, old_pen);
        }
        return;
    }

    // 2. Sidebar mode tabs, System tab & About tab
    if id == ID_TAB_SYSTEM || id == ID_TAB_ABOUT {
        let is_system = id == ID_TAB_SYSTEM;
        let selected = if is_system {
            system_open()
        } else {
            about_open()
        };
        let fill = if selected {
            BG_TAB_ACTIVE
        } else if hovered {
            BG_TAB_HOVER
        } else {
            BG_SIDEBAR
        };
        let border = if selected {
            Some(BORDER_ACTIVE)
        } else if hovered {
            Some(BORDER_SUBTLE)
        } else {
            None
        };
        fill_round_rect(dc, r, u(8), fill, border);
        if focused {
            draw_focus_ring(dc, r, u(8), ACCENT_TEXT, u(2));
        }

        let fg = if selected {
            TEXT
        } else if disabled {
            DIM
        } else if hovered {
            TEXT_SOFT
        } else {
            MUTED
        };
        if is_system {
            draw_tray_icon(dc, r.left + u(16), (r.top + r.bottom) / 2, dpi, fg);
        } else {
            draw_info_icon(dc, r.left + u(16), (r.top + r.bottom) / 2, dpi, fg);
        }

        let badge = if is_system { "TRAY" } else { "GPLv3" };
        let label = if is_system { "System" } else { "About" };
        let badge_sz = measure_text(dc, badge, badge_font());
        let badge_w = badge_sz.cx + u(12);
        let badge_h = u(20);
        let badge_r = rect(
            r.right - u(10) - badge_w,
            r.top + (r.height() - badge_h) / 2,
            badge_w,
            badge_h,
        );
        fill_round_rect(
            dc,
            badge_r,
            u(6),
            if selected { BG_BADGE_ACTIVE } else { BG_BADGE },
            Some(if selected {
                BORDER_BADGE_ACTIVE
            } else {
                BORDER_SUBTLE
            }),
        );
        draw_text_rect(
            dc,
            badge,
            badge_r,
            if selected { ACCENT_TEXT } else { DIM },
            badge_font(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            dc,
            label,
            rect(
                r.left + u(31),
                r.top,
                (badge_r.left - u(6) - (r.left + u(31))).max(u(40)),
                r.height(),
            ),
            fg,
            if selected {
                section_font()
            } else {
                body_font()
            },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        return;
    }

    if let Some(spec) = MODE_SPECS.iter().find(|s| s.id == id) {
        let selected = !about_open() && !system_open() && active_mode() == spec.mode;
        let fill = if selected {
            BG_TAB_ACTIVE
        } else if hovered {
            BG_TAB_HOVER
        } else {
            BG_SIDEBAR
        };
        let border = if selected {
            Some(BORDER_ACTIVE)
        } else if hovered {
            Some(BORDER_SUBTLE)
        } else {
            None
        };
        fill_round_rect(dc, r, u(8), fill, border);
        if focused {
            draw_focus_ring(dc, r, u(8), ACCENT_TEXT, u(2));
        }

        let fg = if selected {
            TEXT
        } else if disabled {
            DIM
        } else if hovered {
            TEXT_SOFT
        } else {
            MUTED
        };
        draw_mode_icon(
            dc,
            &spec.mode,
            r.left + u(16),
            (r.top + r.bottom) / 2,
            dpi,
            fg,
        );

        let badge_sz = measure_text(dc, spec.badge, badge_font());
        let badge_w = badge_sz.cx + u(12);
        let badge_h = u(20);
        let badge_r = rect(
            r.right - u(10) - badge_w,
            r.top + (r.height() - badge_h) / 2,
            badge_w,
            badge_h,
        );
        fill_round_rect(
            dc,
            badge_r,
            u(6),
            if selected { BG_BADGE_ACTIVE } else { BG_BADGE },
            Some(if selected {
                BORDER_BADGE_ACTIVE
            } else {
                BORDER_SUBTLE
            }),
        );
        draw_text_rect(
            dc,
            spec.badge,
            badge_r,
            if selected { ACCENT_TEXT } else { DIM },
            badge_font(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            dc,
            spec.label,
            rect(
                r.left + u(31),
                r.top,
                (badge_r.left - u(6) - (r.left + u(31))).max(u(40)),
                r.height(),
            ),
            fg,
            if selected {
                section_font()
            } else {
                body_font()
            },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        return;
    }

    // 3. Interval stepper arrows
    if id == ID_INTERVAL_UP || id == ID_INTERVAL_DOWN {
        let fill = if disabled {
            BG_SUBCARD
        } else if hovered {
            BG_BTN_HOVER
        } else {
            BG_BTN_MUTED
        };
        let border = if disabled {
            BORDER_DIVIDER
        } else if hovered {
            BORDER_BTN
        } else {
            BORDER_SUBTLE
        };
        fill_round_rect(dc, r, u(4), fill, Some(border));
        if focused {
            draw_focus_ring(dc, r, u(4), ACCENT_TEXT, u(2));
        }
        let color = if disabled {
            DIM
        } else if hovered {
            TEXT
        } else {
            TEXT_SOFT
        };
        let cx = (r.left + r.right) / 2;
        let cy = (r.top + r.bottom) / 2;
        let pts = if id == ID_INTERVAL_UP {
            [
                WinPoint {
                    x: cx,
                    y: cy - u(2),
                },
                WinPoint {
                    x: cx - u(3),
                    y: cy + u(2),
                },
                WinPoint {
                    x: cx + u(3),
                    y: cy + u(2),
                },
            ]
        } else {
            [
                WinPoint {
                    x: cx - u(3),
                    y: cy - u(2),
                },
                WinPoint {
                    x: cx + u(3),
                    y: cy - u(2),
                },
                WinPoint {
                    x: cx,
                    y: cy + u(2),
                },
            ]
        };
        // SAFETY: dc is live; stock DC brush and null pen are restored.
        unsafe {
            let old_b = SelectObject(dc, GetStockObject(DC_BRUSH_STOCK));
            let old_p = SelectObject(dc, null_pen());
            SetDCBrushColor(dc, color);
            Polygon(dc, pts.as_ptr(), 3);
            SelectObject(dc, old_p);
            SelectObject(dc, old_b);
        }
        return;
    }

    // 4. Click action segmented toggle (Single | Double)
    if id == ID_ACTION_SINGLE || id == ID_ACTION_DOUBLE {
        let selected = (id == ID_ACTION_DOUBLE) == free_run_double();
        let fill = if selected {
            if disabled {
                BG_BADGE_ACTIVE
            } else if hovered {
                ACCENT_HOVER
            } else {
                ACCENT
            }
        } else if hovered && !disabled {
            BG_BTN
        } else {
            BG_FIELD
        };
        fill_round_rect(dc, r, u(6), fill, None);
        if focused {
            draw_focus_ring(dc, r, u(6), if selected { TEXT } else { ACCENT_TEXT }, u(2));
        }
        draw_text_rect(
            dc,
            if id == ID_ACTION_SINGLE {
                "Single"
            } else {
                "Double"
            },
            r,
            if selected {
                TEXT
            } else if disabled {
                DIM
            } else {
                MUTED
            },
            if selected {
                section_font()
            } else {
                body_font()
            },
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        return;
    }

    // 5. Toggle switches (Uncapped, Physical Cursor, Minimize to Tray, Start with Windows)
    if matches!(
        id,
        ID_FREE_RUN_UNCAPPED | ID_POINTER_STRATEGY | ID_SYS_MIN_TO_TRAY | ID_SYS_AUTOSTART
    ) {
        let on = match id {
            ID_FREE_RUN_UNCAPPED => uncapped_enabled(),
            ID_POINTER_STRATEGY => !pointer_independent(),
            ID_SYS_MIN_TO_TRAY => minimize_to_tray(),
            ID_SYS_AUTOSTART => autostart_enabled(),
            _ => false,
        };
        let track_color = if on {
            if hovered {
                ACCENT_HOVER
            } else {
                ACCENT
            }
        } else if hovered {
            BG_BTN_HOVER
        } else {
            BG_SWITCH_OFF
        };
        let radius = r.height() / 2;
        fill_round_rect(dc, r, radius, track_color, None);
        if focused {
            draw_focus_ring(dc, r, radius, TEXT, u(2));
        }
        let pad = u(3);
        let knob_r = (r.height() - pad * 2) / 2;
        let knob_cx = if on {
            r.right - pad - knob_r
        } else {
            r.left + pad + knob_r
        };
        let knob_cy = (r.top + r.bottom) / 2;
        fill_circle(
            dc,
            knob_cx,
            knob_cy,
            knob_r,
            if disabled { MUTED } else { TEXT },
        );
        return;
    }

    // 6. Hotkey Bind controls
    if id == ID_HOTKEY_TOGGLE || id == ID_HOTKEY_PANIC {
        let capturing = is_capturing_slot(id);
        let border = if capturing || focused {
            if id == ID_HOTKEY_PANIC {
                DANGER
            } else {
                ACCENT
            }
        } else if id == ID_HOTKEY_PANIC {
            BORDER_DANGER
        } else {
            BORDER_SUBTLE
        };
        fill_round_rect(dc, r, u(8), BG_FIELD, Some(border));
        if capturing || focused {
            draw_focus_ring(dc, r, u(8), border, u(2));
        }

        let bind_w = u(46);
        let bind_h = u(26);
        let bind_r = rect(
            r.right - u(8) - bind_w,
            r.top + (r.height() - bind_h) / 2,
            bind_w,
            bind_h,
        );
        fill_round_rect(
            dc,
            bind_r,
            u(6),
            if capturing {
                ACCENT
            } else if hovered {
                BG_BTN_HOVER
            } else {
                BG_BTN
            },
            Some(if id == ID_HOTKEY_PANIC && !capturing {
                BORDER_DANGER
            } else {
                BORDER_BTN
            }),
        );
        draw_text_rect(
            dc,
            if capturing { "..." } else { "Bind" },
            bind_r,
            if capturing || hovered { TEXT } else { MUTED },
            small_font(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let chord_text = if capturing {
            "Press shortcut...".to_string()
        } else {
            get_text(window, id)
        };
        draw_text_rect(
            dc,
            &chord_text,
            rect(
                r.left + u(12),
                r.top,
                bind_r.left - u(8) - (r.left + u(12)),
                r.height(),
            ),
            if capturing {
                ACCENT_TEXT
            } else if disabled {
                DIM
            } else {
                TEXT
            },
            mono_font(),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        return;
    }

    // 7. Primary Start / Stop button
    if id == ID_TOGGLE {
        let running = engine().is_running();
        let fill = if running {
            if hovered {
                DANGER_HOVER
            } else {
                DANGER
            }
        } else if hovered {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        fill_round_rect(dc, r, u(10), fill, None);
        if focused {
            draw_focus_ring(dc, r, u(10), TEXT, u(2));
        }
        let hotkey = get_text(window, ID_HOTKEY_TOGGLE);
        let label = if running {
            if hotkey.is_empty() {
                "Stop".to_string()
            } else {
                format!("Stop ({hotkey})")
            }
        } else if hotkey.is_empty() {
            "Start".to_string()
        } else {
            format!("Start ({hotkey})")
        };
        let txt_sz = measure_text(dc, &label, section_font());
        let icon_w = u(12);
        let gap = u(8);
        let total_w = icon_w + gap + txt_sz.cx;
        let start_x = r.left + (r.width() - total_w) / 2;
        let cy = (r.top + r.bottom) / 2;
        if running {
            fill_round_rect(
                dc,
                rect(start_x + u(1), cy - u(5), u(10), u(10)),
                u(2),
                TEXT,
                None,
            );
        } else {
            let pts = [
                WinPoint {
                    x: start_x + u(2),
                    y: cy - u(6),
                },
                WinPoint {
                    x: start_x + u(2),
                    y: cy + u(6),
                },
                WinPoint {
                    x: start_x + u(11),
                    y: cy,
                },
            ];
            // SAFETY: dc is live; stock DC brush and null pen are restored.
            unsafe {
                let old_b = SelectObject(dc, GetStockObject(DC_BRUSH_STOCK));
                let old_p = SelectObject(dc, null_pen());
                SetDCBrushColor(dc, TEXT);
                Polygon(dc, pts.as_ptr(), 3);
                SelectObject(dc, old_p);
                SelectObject(dc, old_b);
            }
        }
        draw_text_rect(
            dc,
            &label,
            rect(start_x + icon_w + gap, r.top, txt_sz.cx + u(8), r.height()),
            TEXT,
            section_font(),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        return;
    }

    // 8. About & Author specialized buttons (Sponsors highlight, Pix copy, Donate hub)
    if id == ID_ABOUT_SPONSORS {
        let fill = if hovered { ACCENT_HOVER } else { BG_TAB_ACTIVE };
        let border = if hovered { ACCENT_HOVER } else { BORDER_ACTIVE };
        fill_round_rect(dc, r, u(7), fill, Some(border));
        if focused {
            draw_focus_ring(dc, r, u(7), TEXT, u(2));
        }
        draw_text_rect(
            dc,
            "GitHub Sponsors",
            r,
            TEXT,
            section_font(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        return;
    }
    if id == ID_ABOUT_PIX_COPY {
        let copied = pix_copied_active();
        let fill = if copied {
            SUCCESS
        } else if hovered {
            BG_BTN_HOVER
        } else {
            BG_BADGE_ACTIVE
        };
        let border = if copied {
            SUCCESS
        } else if hovered {
            BORDER_ACTIVE
        } else {
            BORDER_BADGE_ACTIVE
        };
        fill_round_rect(dc, r, u(6), fill, Some(border));
        if focused {
            draw_focus_ring(dc, r, u(6), TEXT, u(2));
        }
        draw_text_rect(
            dc,
            if copied { "Copied!" } else { "Copy Pix" },
            r,
            if copied { BG_WINDOW } else { TEXT },
            section_font(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        return;
    }
    if id == ID_ABOUT_DONATE_HUB {
        let fill = if hovered { BG_BTN_HOVER } else { BG_SUBCARD };
        let border = if hovered {
            BORDER_ACTIVE
        } else {
            BORDER_SUBTLE
        };
        fill_round_rect(dc, r, u(7), fill, Some(border));
        if focused {
            draw_focus_ring(dc, r, u(7), ACCENT_TEXT, u(2));
        }
        draw_text_rect(
            dc,
            "All support options — protoncracker.com/donate",
            r,
            if hovered { TEXT } else { ACCENT_TEXT },
            small_font(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        return;
    }

    // 9. Secondary action buttons (Auto-detect, Select, Clear, Macro/Replay, About links)
    let recording_active = (id == ID_MACRO_RECORD || id == ID_REPLAY_RECORD)
        && crate::recorder::windows::is_recording();
    let fill = if disabled {
        BG_SUBCARD
    } else if recording_active {
        if hovered {
            DANGER_HOVER
        } else {
            DANGER
        }
    } else if hovered {
        BG_BTN_HOVER
    } else if id == ID_TARGET_CLEAR {
        BG_BTN_MUTED
    } else {
        BG_BTN
    };
    let border = if disabled {
        BORDER_DIVIDER
    } else if recording_active {
        DANGER
    } else {
        BORDER_BTN
    };
    fill_round_rect(dc, r, u(7), fill, Some(border));
    if focused {
        draw_focus_ring(dc, r, u(7), ACCENT_TEXT, u(2));
    }

    let label = super::controller::button_text(id);
    let fg = if disabled { DIM } else { TEXT };
    let cy = (r.top + r.bottom) / 2;
    if id == ID_TARGET_AUTO || id == ID_TARGET_SELECT {
        let txt_sz = measure_text(dc, &label, small_font());
        let icon_w = u(12);
        let gap = u(6);
        let start_x = r.left + (r.width() - (icon_w + gap + txt_sz.cx)) / 2;
        if id == ID_TARGET_AUTO {
            draw_sparkle_icon(dc, start_x + u(5), cy, dpi, fg);
        } else {
            draw_crosshair_icon(dc, start_x + u(5), cy, dpi, fg);
        }
        draw_text_rect(
            dc,
            &label,
            rect(start_x + icon_w + gap, r.top, txt_sz.cx + u(6), r.height()),
            fg,
            small_font(),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    } else {
        draw_text_rect(
            dc,
            &label,
            r,
            fg,
            small_font(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
}

pub(super) fn hovered_control(window: Hwnd) -> i32 {
    let mut point = WinPoint { x: 0, y: 0 };
    // SAFETY: point is writable WinPoint storage and window is the live UI HWND.
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return 0;
        }
        ScreenToClient(window, &mut point);
    }
    let layout = StudioLayout::for_window(window);
    let mut candidates: Vec<(i32, Rect)> = vec![
        (ID_WIN_MIN, layout.win_min),
        (ID_WIN_MAX, layout.win_max),
        (ID_WIN_CLOSE, layout.win_close),
        (ID_TAB_SYSTEM, layout.system_tab),
        (ID_TAB_ABOUT, layout.about_tab),
        (ID_TOGGLE, layout.toggle_btn),
    ];
    for (spec, r) in MODE_SPECS.iter().zip(layout.mode_tabs.iter()) {
        candidates.push((spec.id, *r));
    }
    if about_open() {
        candidates.extend_from_slice(&[
            (ID_ABOUT_WEBSITE, layout.about_website),
            (ID_ABOUT_GITHUB, layout.about_github),
            (ID_ABOUT_DISCORD, layout.about_discord),
            (ID_ABOUT_SPONSORS, layout.about_sponsors),
            (ID_ABOUT_PATREON, layout.about_patreon),
            (ID_ABOUT_KOFI, layout.about_kofi),
            (ID_ABOUT_COFFEE, layout.about_coffee),
            (ID_ABOUT_PAYPAL, layout.about_paypal),
            (ID_ABOUT_MONERO, layout.about_monero),
            (ID_ABOUT_PIX_COPY, layout.about_pix_copy),
            (ID_ABOUT_DONATE_HUB, layout.about_donate_hub),
        ]);
    } else if system_open() {
        candidates.extend_from_slice(&[
            (ID_SYS_MIN_TO_TRAY, layout.sys_tray_switch),
            (ID_SYS_AUTOSTART, layout.sys_autostart_switch),
            (ID_SYS_HIDE_NOW, layout.sys_hide_btn),
            (ID_TARGET_AUTO, layout.target_auto),
            (ID_TARGET_SELECT, layout.target_select),
            (ID_TARGET_CLEAR, layout.target_clear),
            (ID_HOTKEY_TOGGLE, layout.hotkey_toggle),
            (ID_HOTKEY_PANIC, layout.hotkey_panic),
        ]);
    } else {
        candidates.extend_from_slice(&[
            (ID_TARGET_AUTO, layout.target_auto),
            (ID_TARGET_SELECT, layout.target_select),
            (ID_TARGET_CLEAR, layout.target_clear),
            (ID_HOTKEY_TOGGLE, layout.hotkey_toggle),
            (ID_HOTKEY_PANIC, layout.hotkey_panic),
        ]);
        match active_mode() {
            ClickMode::FreeRun => {
                candidates.push((ID_INTERVAL_UP, layout.interval_up));
                candidates.push((ID_INTERVAL_DOWN, layout.interval_down));
                candidates.push((ID_ACTION_SINGLE, layout.action_single));
                candidates.push((ID_ACTION_DOUBLE, layout.action_double));
                candidates.push((ID_FREE_RUN_UNCAPPED, layout.uncapped_switch));
                candidates.push((ID_POINTER_STRATEGY, layout.pointer_switch));
            }
            ClickMode::Macro => {
                candidates.push((ID_MACRO_LOAD, layout.macro_load));
                candidates.push((ID_MACRO_RECORD, layout.macro_record));
                candidates.push((ID_MACRO_SAVE_AS, layout.macro_save));
            }
            ClickMode::Replay => {
                candidates.push((ID_REPLAY_RECORD, layout.replay_record));
            }
            _ => {}
        }
    }
    for (id, r) in candidates {
        if pt_in_rect(r, point.x, point.y) {
            return id;
        }
    }
    0
}

pub(super) fn relayout_controls(window: Hwnd, layout: &StudioLayout) {
    let move_ctrl = |id: i32, r: Rect| {
        let hwnd = control(window, id);
        if hwnd != 0 {
            // SAFETY: hwnd is a live child control owned by this UI thread.
            unsafe {
                MoveWindow(hwnd, r.left, r.top, r.width(), r.height(), 1);
            }
        }
    };
    move_ctrl(ID_WIN_MIN, layout.win_min);
    move_ctrl(ID_WIN_MAX, layout.win_max);
    move_ctrl(ID_WIN_CLOSE, layout.win_close);

    for (spec, r) in MODE_SPECS.iter().zip(layout.mode_tabs.iter()) {
        move_ctrl(spec.id, *r);
    }
    move_ctrl(ID_TAB_SYSTEM, layout.system_tab);
    move_ctrl(ID_TAB_ABOUT, layout.about_tab);

    move_ctrl(ID_SYS_MIN_TO_TRAY, layout.sys_tray_switch);
    move_ctrl(ID_SYS_AUTOSTART, layout.sys_autostart_switch);
    move_ctrl(ID_SYS_HIDE_NOW, layout.sys_hide_btn);

    move_ctrl(ID_ABOUT_WEBSITE, layout.about_website);
    move_ctrl(ID_ABOUT_GITHUB, layout.about_github);
    move_ctrl(ID_ABOUT_DISCORD, layout.about_discord);
    move_ctrl(ID_ABOUT_SPONSORS, layout.about_sponsors);
    move_ctrl(ID_ABOUT_PATREON, layout.about_patreon);
    move_ctrl(ID_ABOUT_KOFI, layout.about_kofi);
    move_ctrl(ID_ABOUT_COFFEE, layout.about_coffee);
    move_ctrl(ID_ABOUT_PAYPAL, layout.about_paypal);
    move_ctrl(ID_ABOUT_MONERO, layout.about_monero);
    move_ctrl(ID_ABOUT_PIX_COPY, layout.about_pix_copy);
    move_ctrl(ID_ABOUT_DONATE_HUB, layout.about_donate_hub);

    move_ctrl(ID_INTERVAL, layout.interval_edit);
    move_ctrl(ID_INTERVAL_UP, layout.interval_up);
    move_ctrl(ID_INTERVAL_DOWN, layout.interval_down);
    move_ctrl(ID_ACTION_SINGLE, layout.action_single);
    move_ctrl(ID_ACTION_DOUBLE, layout.action_double);
    move_ctrl(ID_FREE_RUN_UNCAPPED, layout.uncapped_switch);
    move_ctrl(ID_POINTER_STRATEGY, layout.pointer_switch);

    move_ctrl(ID_MACRO_LOAD, layout.macro_load);
    move_ctrl(ID_MACRO_RECORD, layout.macro_record);
    move_ctrl(ID_MACRO_SAVE_AS, layout.macro_save);
    move_ctrl(ID_REPLAY_RECORD, layout.replay_record);

    move_ctrl(ID_MP_POINTS, layout.field1_edit);
    move_ctrl(ID_MP_INTERVAL, layout.field2_edit);
    move_ctrl(ID_SYNC_BUTTONS, layout.field1_edit);
    move_ctrl(ID_SYNC_INTERVAL, layout.field2_edit);
    move_ctrl(ID_LONG_BUTTON, layout.field1_edit);
    move_ctrl(ID_SLIDE_PATH, layout.field1_edit);
    move_ctrl(ID_SLIDE_PARAMS, layout.field2_edit);

    move_ctrl(ID_TARGET_AUTO, layout.target_auto);
    move_ctrl(ID_TARGET_SELECT, layout.target_select);
    move_ctrl(ID_TARGET_CLEAR, layout.target_clear);
    move_ctrl(ID_HOTKEY_TOGGLE, layout.hotkey_toggle);
    move_ctrl(ID_HOTKEY_PANIC, layout.hotkey_panic);
    move_ctrl(ID_TOGGLE, layout.toggle_btn);
}

pub(super) struct InitialView<'a> {
    pub(super) instance: isize,
    pub(super) small_icon: isize,
    pub(super) large_icon: isize,
    pub(super) author_icon: isize,
    pub(super) start_in_tray: bool,
    pub(super) toggle_text: &'a str,
    pub(super) panic_text: &'a str,
    pub(super) target_text: &'a str,
    pub(super) settings_warning: Option<&'a str>,
}

pub(super) fn initialize_window(window: Hwnd, initial: InitialView<'_>) {
    let InitialView {
        instance,
        small_icon,
        large_icon,
        author_icon,
        start_in_tray,
        toggle_text,
        panic_text,
        target_text,
        settings_warning,
    } = initial;
    let dpi = window_dpi(window);
    FONT_DPI.store(dpi, Ordering::Relaxed);
    APP_SMALL_ICON.store(small_icon as u64, Ordering::Relaxed);
    AUTHOR_ICON.store(author_icon as u64, Ordering::Relaxed);

    // SAFETY: window is live and each attribute pointer references an initialized scalar.
    unsafe {
        let dark: i32 = 1;
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let corner: u32 = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let border: u32 = BORDER_SUBTLE;
        DwmSetWindowAttribute(
            window,
            DWMWA_BORDER_COLOR,
            &border as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }

    // SAFETY: window is live and icon handles are shared resources owned by the module.
    unsafe {
        SendMessageW(window, WM_SETICON, 0, small_icon);
        SendMessageW(window, WM_SETICON, 1, large_icon);
    }

    let layout = StudioLayout::for_window(window);
    let label = wide("STATIC");
    let edit = wide("EDIT");
    let button = wide("BUTTON");

    let create_btn = |id: i32, text: &str, r: Rect, tabstop: bool, visible: bool| {
        let mut style = WS_CHILD | BS_OWNERDRAW;
        if visible {
            style |= WS_VISIBLE;
        }
        if tabstop {
            style |= WS_TABSTOP;
        }
        let hwnd = create_control!(
            0,
            button.as_ptr(),
            wide(text).as_ptr(),
            style,
            r.left,
            r.top,
            r.width(),
            r.height(),
            window,
            id as isize,
            instance,
            core::ptr::null(),
        );
        set_font(hwnd, body_font());
    };
    let create_edit = |id: i32, text: &str, r: Rect, visible: bool| {
        let mut style = WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL;
        if visible {
            style |= WS_VISIBLE;
        }
        let hwnd = create_control!(
            0,
            edit.as_ptr(),
            wide(text).as_ptr(),
            style,
            r.left,
            r.top,
            r.width(),
            r.height(),
            window,
            id as isize,
            instance,
            core::ptr::null(),
        );
        set_font(hwnd, body_font());
    };

    // Titlebar window buttons (after main controls in tab order? No, keep non-tabstop or last)
    create_btn(ID_WIN_MIN, "Minimize", layout.win_min, false, true);
    create_btn(ID_WIN_MAX, "Maximize", layout.win_max, false, true);
    create_btn(ID_WIN_CLOSE, "Close", layout.win_close, false, true);

    // Sidebar mode tabs, System tab & About tab
    for (spec, r) in MODE_SPECS.iter().zip(layout.mode_tabs.iter()) {
        create_btn(spec.id, spec.label, *r, true, true);
    }
    create_btn(ID_TAB_SYSTEM, "System", layout.system_tab, true, true);
    create_btn(ID_TAB_ABOUT, "About", layout.about_tab, true, true);

    // System & Startup controls (initially hidden)
    create_btn(
        ID_SYS_MIN_TO_TRAY,
        "Minimize to tray",
        layout.sys_tray_switch,
        true,
        false,
    );
    create_btn(
        ID_SYS_AUTOSTART,
        "Start with Windows",
        layout.sys_autostart_switch,
        true,
        false,
    );
    create_btn(
        ID_SYS_HIDE_NOW,
        "Hide to System Tray Now",
        layout.sys_hide_btn,
        true,
        false,
    );

    // About & Author workspace buttons (initially hidden)
    create_btn(
        ID_ABOUT_WEBSITE,
        "Website",
        layout.about_website,
        true,
        false,
    );
    create_btn(ID_ABOUT_GITHUB, "GitHub", layout.about_github, true, false);
    create_btn(
        ID_ABOUT_DISCORD,
        "Discord",
        layout.about_discord,
        true,
        false,
    );
    create_btn(
        ID_ABOUT_SPONSORS,
        "GitHub Sponsors",
        layout.about_sponsors,
        true,
        false,
    );
    create_btn(
        ID_ABOUT_PATREON,
        "Patreon",
        layout.about_patreon,
        true,
        false,
    );
    create_btn(ID_ABOUT_KOFI, "Ko-fi", layout.about_kofi, true, false);
    create_btn(ID_ABOUT_COFFEE, "Coffee", layout.about_coffee, true, false);
    create_btn(ID_ABOUT_PAYPAL, "PayPal", layout.about_paypal, true, false);
    create_btn(ID_ABOUT_MONERO, "Monero", layout.about_monero, true, false);
    create_btn(
        ID_ABOUT_PIX_COPY,
        "Copy Pix",
        layout.about_pix_copy,
        true,
        false,
    );
    create_btn(
        ID_ABOUT_DONATE_HUB,
        "All support options",
        layout.about_donate_hub,
        true,
        false,
    );

    // Free Run controls
    create_edit(ID_INTERVAL, "10", layout.interval_edit, true);
    create_btn(
        ID_INTERVAL_UP,
        "Increase interval",
        layout.interval_up,
        false,
        true,
    );
    create_btn(
        ID_INTERVAL_DOWN,
        "Decrease interval",
        layout.interval_down,
        false,
        true,
    );
    create_btn(ID_ACTION_SINGLE, "Single", layout.action_single, true, true);
    create_btn(ID_ACTION_DOUBLE, "Double", layout.action_double, true, true);
    create_btn(
        ID_FREE_RUN_UNCAPPED,
        "Uncapped: Off",
        layout.uncapped_switch,
        true,
        true,
    );
    create_btn(
        ID_POINTER_STRATEGY,
        "Physical cursor",
        layout.pointer_switch,
        true,
        true,
    );

    // Other mode controls (initially hidden)
    create_btn(ID_MACRO_LOAD, "Load Macro", layout.macro_load, true, false);
    create_btn(
        ID_MACRO_RECORD,
        "Record New",
        layout.macro_record,
        true,
        false,
    );
    create_btn(ID_MACRO_SAVE_AS, "Save As", layout.macro_save, true, false);
    create_btn(
        ID_REPLAY_RECORD,
        "Record",
        layout.replay_record,
        true,
        false,
    );

    create_edit(ID_MP_POINTS, "100,200;300,400", layout.field1_edit, false);
    create_edit(ID_MP_INTERVAL, "500", layout.field2_edit, false);
    create_edit(ID_SYNC_BUTTONS, "left,right", layout.field1_edit, false);
    create_edit(ID_SYNC_INTERVAL, "200", layout.field2_edit, false);
    create_edit(ID_LONG_BUTTON, "left", layout.field1_edit, false);
    create_edit(ID_SLIDE_PATH, "0,0 -> 400,400", layout.field1_edit, false);
    create_edit(
        ID_SLIDE_PARAMS,
        "400,20,bezier:0.3,left",
        layout.field2_edit,
        false,
    );

    // Target & Hotkey controls
    create_btn(
        ID_TARGET_AUTO,
        "Auto-detect",
        layout.target_auto,
        true,
        true,
    );
    create_btn(ID_TARGET_SELECT, "Select", layout.target_select, true, true);
    create_btn(ID_TARGET_CLEAR, "Clear", layout.target_clear, true, true);
    create_btn(
        ID_HOTKEY_TOGGLE,
        toggle_text,
        layout.hotkey_toggle,
        true,
        true,
    );
    create_btn(ID_HOTKEY_PANIC, panic_text, layout.hotkey_panic, true, true);

    // Primary Start/Stop CTA
    create_btn(ID_TOGGLE, "Start", layout.toggle_btn, true, true);

    // Hidden compatibility STATIC controls for screen-reader/status text storage
    create_control!(
        0,
        label.as_ptr(),
        wide(target_text).as_ptr(),
        WS_CHILD,
        0,
        0,
        0,
        0,
        window,
        ID_TARGET_SPEC as isize,
        instance,
        core::ptr::null(),
    );
    create_control!(
        0,
        label.as_ptr(),
        wide("Ready.").as_ptr(),
        WS_CHILD,
        0,
        0,
        0,
        0,
        window,
        ID_STATUS as isize,
        instance,
        core::ptr::null(),
    );

    let (tm, tk) = crate::hotkeys::parse(toggle_text).unwrap_or((0, 0x75));
    let (pm, pk) = crate::hotkeys::parse(panic_text).unwrap_or((2 | 4, 0x7B));
    if !super::controller::replace_hotkeys_transactional(window, tm, tk, pm, pk) {
        set_status(
            window,
            "A configured hotkey is unavailable. The Start/Stop button still works.",
        );
    }
    if let Some(warning) = settings_warning {
        set_status(window, warning);
    }

    // SAFETY: window is live on its owning thread; timer ID 1 is process-owned.
    unsafe {
        SetTimer(window, 1, UI_POLL_MS, 0);
        if start_in_tray {
            ShowWindow(window, SW_HIDE);
        } else {
            ShowWindow(window, SW_SHOW);
            UpdateWindow(window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Point, RuntimeWindowIdentity, Size, TargetAnchor};

    #[test]
    fn mode_specs_pin_ids_mapping_order_and_badges() {
        let actual: Vec<_> = MODE_SPECS
            .iter()
            .map(|s| (s.id, s.mode.clone(), s.label, s.badge))
            .collect();
        assert_eq!(
            actual,
            vec![
                (ID_MODE_FREE, ClickMode::FreeRun, "Free Run", "CPS"),
                (ID_MODE_MACRO, ClickMode::Macro, "Macro", "SEQ"),
                (ID_MODE_REPLAY, ClickMode::Replay, "Replay", "REC"),
                (
                    ID_MODE_SLIDE,
                    ClickMode::SlidingClick,
                    "Sliding Click",
                    "VEC"
                ),
                (ID_MODE_MP, ClickMode::Multipoint, "Multipoint", "PTS"),
                (ID_MODE_SYNC, ClickMode::Synchronous, "Synchronous", "SYNC"),
                (ID_MODE_LONG, ClickMode::LongClick, "Long Click", "HOLD"),
            ]
        );
    }

    #[test]
    fn studio_layout_has_no_overlapping_regions_across_dpi_scales() {
        for dpi in [96, 120, 144, 168, 192] {
            let l =
                StudioLayout::compute(px(BASE_WINDOW_WIDTH, dpi), px(BASE_WINDOW_HEIGHT, dpi), dpi);
            assert!(l.sidebar_w < l.card1.left);
            assert!(l.card1.bottom < l.card2.top);
            assert!(l.card2.bottom < l.toggle_btn.top);
            assert!(l.interval_edit.right < l.interval_up.left);
            assert!(l.action_single.right < l.action_double.left);
            assert!(l.uncapped_card.right < l.pointer_card.left);
            assert!(l.hotkey_toggle.right < l.hotkey_panic.left);
            assert!(l.target_eyebrow.right < l.target_auto.left);
            assert!(l.target_auto.right < l.target_select.left);
            assert!(l.target_select.right < l.target_clear.left);
            assert!(l.hotkey_panic.right <= l.card2.right);
            assert!(l.status_primary.right < l.toggle_btn.left);
            for pair in l.mode_tabs.windows(2) {
                assert!(pair[0].bottom < pair[1].top);
            }
            assert!(l.mode_tabs[6].bottom < l.about_divider_y);
            assert!(l.about_divider_y < l.system_tab.top);
            assert!(l.system_tab.bottom < l.about_tab.top);
            assert!(l.about_tab.bottom < l.sync_card.top);
            assert!(l.sys_tray_card.right < l.sys_autostart_card.left);
            assert!(l.sys_tray_card.bottom < l.sys_hide_btn.top);
            assert!(l.sys_hide_btn.bottom < l.card1.bottom);
            assert!(l.about_card1.bottom < l.about_card2.top);
            assert_eq!(l.about_card2.bottom, l.card2.bottom);
            assert!(l.about_monogram.bottom < l.about_website.top);
            assert!(l.about_website.right < l.about_github.left);
            assert!(l.about_github.right < l.about_discord.left);
            assert!(l.about_discord.right <= l.about_card1.right);
            assert!(l.about_sponsors.right < l.about_patreon.left);
            assert!(l.about_sponsors.bottom < l.about_kofi.top);
            assert!(l.about_kofi.right < l.about_coffee.left);
            assert!(l.about_coffee.right < l.about_paypal.left);
            assert!(l.about_paypal.right < l.about_monero.left);
            assert!(l.about_kofi.bottom < l.about_pix_bar.top);
            assert!(l.about_pix_bar.bottom < l.about_donate_hub.top);
            assert!(l.about_donate_hub.bottom < l.about_card2.bottom);
        }
        let max_l = StudioLayout::compute(1920, 1020, 120);
        assert!(max_l.card1.width() <= px(660, 120));
        assert_eq!(max_l.card1.left, max_l.card2.left);
        assert_eq!(max_l.card1.right, max_l.card2.right);
    }

    #[test]
    fn status_banner_keeps_mode_and_free_run_messages_concise() {
        let (_, p1, _) = classify_status("No macro yet — Load an existing one or Record New.");
        assert_eq!(p1, "No macro loaded");
        let (_, p2, _) =
            classify_status("Enter a path and params, then press Start to run the drag once.");
        assert_eq!(p2, "Ready — Sliding Click");
        let (_, p3, _) = classify_status("Click action set to Double (two clicks per interval).");
        assert_eq!(p3, "Click action: Double");
        let (_, p4, _) =
            classify_status("Uncapped Free Run enabled. Windows and this PC set the limit.");
        assert_eq!(p4, "Uncapped mode enabled");
        let (t5, p5, _) = classify_status("Running.");
        assert_eq!(t5, StatusTone::Active);
        assert_eq!(p5, "Running.");
        let (t6, p6, _) = classify_status("Press the new shortcut now...");
        assert_eq!(t6, StatusTone::Capturing);
        assert_eq!(p6, "Capturing shortcut...");
        let (t7, p7, s7) = classify_status("Target ready: javaw.exe (X:10 Y:20)");
        assert_eq!(t7, StatusTone::Idle);
        assert_eq!(p7, "Target locked");
        assert_eq!(s7, "javaw.exe (X:10 Y:20)");
    }

    #[test]
    fn cps_badge_formats_timed_double_and_uncapped_cleanly() {
        assert_eq!(format_cps_badge("10", false, false), "100 CPS");
        assert_eq!(format_cps_badge("10", false, true), "200 CPS");
        assert_eq!(format_cps_badge("10", true, false), "UNCAPPED");
        assert_eq!(format_cps_badge("0", false, false), "-- CPS");
        assert_eq!(format_cps_badge("abc", false, false), "-- CPS");
    }

    #[test]
    fn target_readout_formats_runtime_binding_legacy_and_empty_states() {
        let binding = TargetBinding {
            identity: RuntimeWindowIdentity {
                root_id: 0x004A1F20,
                process_id: 1234,
                process_name: "javaw.exe".into(),
                title: "Minecraft 1.21.4 — LWJGL".into(),
            },
            anchor: TargetAnchor {
                client_point: Point { x: 640, y: 360 },
                reference_size: Size {
                    width: 1280,
                    height: 720,
                },
            },
        };
        assert_eq!(
            format_target_readout(Some(&binding), None),
            (
                "Minecraft 1.21.4 — LWJGL (0x004A1F20)".to_string(),
                "X:640 Y:360".to_string()
            )
        );
        assert_eq!(
            format_target_readout(None, None),
            (
                "No target locked — Anywhere (follows cursor)".to_string(),
                String::new()
            )
        );
    }

    #[test]
    fn compatibility_control_ids_remain_stable() {
        assert_eq!(
            [
                ID_INTERVAL,
                ID_TOGGLE,
                ID_STATUS,
                ID_FREE_RUN_UNCAPPED,
                ID_INTERVAL_UP,
                ID_INTERVAL_DOWN,
                ID_ACTION_SINGLE,
                ID_ACTION_DOUBLE
            ],
            [1001, 1002, 1003, 1004, 1005, 1006, 1007, 1008]
        );
        assert_eq!(
            [
                ID_HOTKEY_TOGGLE,
                ID_HOTKEY_PANIC,
                ID_HOTKEY_APPLY,
                ID_TARGET_SPEC,
                ID_TARGET_AUTO,
                ID_TARGET_SELECT,
                ID_TARGET_CLEAR,
                ID_POINTER_STRATEGY
            ],
            [1301, 1302, 1303, 1304, 1305, 1306, 1307, 1308]
        );
    }
}
