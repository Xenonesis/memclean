use crate::config::AppConfig;
use windows_sys::Win32::Foundation::{HWND, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, SendMessageW, BS_OWNERDRAW, WM_SETFONT, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};

use super::common::{create_chk, create_radio, font_desc, font_ui, is_checked, s, set_checked};

pub const CHK_COMBINE_PAGES: i32 = 280;
pub const LBL_TIMER_DESC: i32 = 281;

pub const CTRLS: &[i32] = &[
    240,
    241,
    242,
    243,
    LBL_TIMER_DESC,
    CHK_COMBINE_PAGES,
    270,
    275,
    260,
    261,
    262,
];

/// Creates all controls for Tab 2 (Kernel & Gaming Tuning).
///
/// # Safety
/// Caller must ensure `hwnd` is a valid dialog window handle on the UI thread.
pub unsafe fn create(hwnd: HWND) {
    // --- TAB 2: KERNEL & GAMING ---
    // Left Column: Scheduler Timer Resolution Options
    create_radio(
        hwnd,
        windows_sys::w!("Default Resolution (15.6 ms - Windows Standard)"),
        34,
        206,
        364,
        240,
    );
    create_radio(
        hwnd,
        windows_sys::w!("1.0 ms Multimedia Latency (Audio / Video Sync)"),
        34,
        246,
        364,
        241,
    );
    create_radio(
        hwnd,
        windows_sys::w!("0.5 ms Competitive Gaming (500 µs Low Latency)"),
        34,
        286,
        364,
        242,
    );

    // Left Column: CPU Core Unparking Toggle Switch
    create_chk(
        hwnd,
        windows_sys::w!("Unpark 100% CPU Cores (Burst Performance)"),
        34,
        332,
        364,
        243,
    );

    let lbl_res_desc = CreateWindowExW(
        0,
        windows_sys::w!("STATIC"),
        windows_sys::w!(
            "Locks Windows kernel timer resolution to 0.5 ms and keeps CPU cores awake to eliminate wake-up latency and micro-stutters."
        ),
        WS_CHILD | WS_VISIBLE,
        s(34),
        s(388),
        s(364),
        s(46),
        hwnd,
        LBL_TIMER_DESC as _,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    let f_desc = font_desc();
    if !lbl_res_desc.is_null() && !f_desc.is_null() {
        SendMessageW(lbl_res_desc, WM_SETFONT, f_desc as WPARAM, 1);
    }

    // --- RIGHT COLUMN: Advanced Memory & Hardware Optimizations ---
    create_chk(
        hwnd,
        windows_sys::w!("Enable Kernel Page Combining (RAM De-duplication)"),
        442,
        206,
        364,
        CHK_COMBINE_PAGES,
    );
    create_chk(
        hwnd,
        windows_sys::w!("Trim GPU / VRAM Decommitment on Clean (WDDM 2.1+)"),
        442,
        256,
        364,
        270,
    );
    create_chk(
        hwnd,
        windows_sys::w!("Enable Hybrid CPU Scheduling (Game on P-Cores)"),
        442,
        306,
        364,
        275,
    );

    // Right Column: Competitive Gaming Network Stack (header painted cleanly at y=376..392)
    create_chk(
        hwnd,
        windows_sys::w!("Competitive Gaming TCP Stack (NoDelay & Fast ACK)"),
        442,
        400,
        364,
        260,
    );

    let btn_net_restore = CreateWindowExW(
        0,
        windows_sys::w!("BUTTON"),
        windows_sys::w!("↺ Restore Network Defaults"),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        s(442),
        s(454),
        s(216),
        s(32),
        hwnd,
        261 as _,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    let f_ui = font_ui();
    if !btn_net_restore.is_null() && !f_ui.is_null() {
        SendMessageW(btn_net_restore, WM_SETFONT, f_ui as WPARAM, 1);
    }

    let lbl_net_desc = CreateWindowExW(
        0,
        windows_sys::w!("STATIC"),
        windows_sys::w!(
            "Disables Nagle's algorithm and multimedia network throttling for minimal multiplayer ping."
        ),
        WS_CHILD | WS_VISIBLE,
        s(442),
        s(494),
        s(364),
        s(38),
        hwnd,
        262 as _,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if !lbl_net_desc.is_null() && !f_desc.is_null() {
        SendMessageW(lbl_net_desc, WM_SETFONT, f_desc as WPARAM, 1);
    }
}

/// Loads configuration state into Tab 2 controls.
///
/// # Safety
/// Caller must ensure `hwnd` is a valid dialog handle containing Tab 2 controls.
pub unsafe fn load(hwnd: HWND, cfg: &AppConfig) {
    match cfg.tuning.timer_mode_enum() {
        crate::core::timer_res::TimerResolutionMode::HalfMs => {
            set_checked(hwnd, 242, true);
            set_checked(hwnd, 241, false);
            set_checked(hwnd, 240, false);
        }
        crate::core::timer_res::TimerResolutionMode::OneMs => {
            set_checked(hwnd, 242, false);
            set_checked(hwnd, 241, true);
            set_checked(hwnd, 240, false);
        }
        crate::core::timer_res::TimerResolutionMode::Default => {
            set_checked(hwnd, 242, false);
            set_checked(hwnd, 241, false);
            set_checked(hwnd, 240, true);
        }
    }

    set_checked(hwnd, 243, cfg.tuning.unpark_cores_enabled);
    set_checked(hwnd, CHK_COMBINE_PAGES, cfg.tuning.combine_pages_on_clean);
    set_checked(hwnd, 270, cfg.tuning.vram_trim_on_clean);
    set_checked(hwnd, 275, cfg.tuning.hybrid_cpu_optimizer_enabled);
    set_checked(hwnd, 260, cfg.network.low_latency_enabled);
}

/// Saves Tab 2 control values back into application configuration and applies hardware changes.
///
/// # Safety
/// Caller must ensure `hwnd` is a valid dialog handle containing Tab 2 controls.
pub unsafe fn save(hwnd: HWND, cfg: &mut AppConfig) {
    if is_checked(hwnd, 242) {
        cfg.tuning.timer_resolution_enabled = true;
        cfg.tuning.timer_resolution_mode = "0.5ms".to_string();
    } else if is_checked(hwnd, 241) {
        cfg.tuning.timer_resolution_enabled = true;
        cfg.tuning.timer_resolution_mode = "1.0ms".to_string();
    } else {
        cfg.tuning.timer_resolution_enabled = false;
        cfg.tuning.timer_resolution_mode = "default".to_string();
    }

    let unpark_checked = is_checked(hwnd, 243);
    if unpark_checked != cfg.tuning.unpark_cores_enabled {
        cfg.tuning.unpark_cores_enabled = unpark_checked;
        if unpark_checked {
            let _ = crate::core::cpu::unpark_all_cores();
        } else {
            let _ = crate::core::cpu::restore_core_parking_default();
        }
    }

    cfg.tuning.combine_pages_on_clean = is_checked(hwnd, CHK_COMBINE_PAGES);
    cfg.tuning.vram_trim_on_clean = is_checked(hwnd, 270);
    cfg.tuning.hybrid_cpu_optimizer_enabled = is_checked(hwnd, 275);

    let net_opt_checked = is_checked(hwnd, 260);
    if net_opt_checked != cfg.network.low_latency_enabled {
        cfg.network.low_latency_enabled = net_opt_checked;
        if net_opt_checked {
            let _ = crate::core::network::optimize_network();
        } else {
            let _ = crate::core::network::restore_network_defaults();
        }
    }
}

/// Handles Tab 2 specific command actions like "Restore Network Defaults" (ID 261).
///
/// # Safety
/// Caller must ensure `hwnd` is a valid dialog handle.
pub unsafe fn handle_command(hwnd: HWND, id: i32, cfg: &mut AppConfig) -> bool {
    if id == 261 {
        let _ = crate::core::network::restore_network_defaults();
        set_checked(hwnd, 260, false);
        cfg.network.low_latency_enabled = false;
        let _ = cfg.save();
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_tab_kernel_ctrls_unique_and_count() {
        assert_eq!(CTRLS.len(), 11);
        let mut set = HashSet::new();
        for &id in CTRLS {
            assert!(set.insert(id), "Duplicate control ID {id} in Tab 2 CTRLS");
        }
        assert!(CTRLS.contains(&240));
        assert!(CTRLS.contains(&241));
        assert!(CTRLS.contains(&242));
        assert!(CTRLS.contains(&243));
        assert!(CTRLS.contains(&CHK_COMBINE_PAGES));
        assert!(CTRLS.contains(&LBL_TIMER_DESC));
        assert!(CTRLS.contains(&270));
        assert!(CTRLS.contains(&275));
        assert!(CTRLS.contains(&260));
        assert!(CTRLS.contains(&261));
        assert!(CTRLS.contains(&262));
    }
}
