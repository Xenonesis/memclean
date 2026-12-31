pub mod common;
pub mod tab_kernel;
pub mod tab_shortcuts;
pub mod tab_system;
pub mod tab_triggers;

use crate::config::AppConfig;
use crate::ui::theme::{
    apply_dark_titlebar, dpi_for_window, scale_px, system_dpi, COLOR_DANGER, COLOR_SUCCESS,
    COLOR_SURFACE, COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY, COLOR_TEXT_SECONDARY, COLOR_WARNING,
};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect, LineTo, MoveToEx, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
    DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, GetClassNameW, GetClientRect, GetDlgCtrlID, GetDlgItem, GetMessageW,
    IsDialogMessageW, IsWindow, KillTimer, LoadCursorW, LoadIconW, MessageBoxW, RegisterClassW,
    SendMessageW, SetTimer, ShowWindow, SystemParametersInfoW, BS_OWNERDRAW, HICON, IDCANCEL,
    IDC_ARROW, IDI_APPLICATION, IDYES, MB_ICONQUESTION, MB_YESNO, MSG, SPI_GETWORKAREA, SW_HIDE,
    SW_SHOW, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_DRAWITEM, WM_ERASEBKGND, WM_KEYDOWN, WM_MOUSEMOVE, WM_PAINT, WM_SETFONT,
    WM_SETICON, WM_TIMER, WNDCLASSW, WS_CHILD, WS_MAXIMIZEBOX, WS_OVERLAPPEDWINDOW, WS_TABSTOP,
    WS_THICKFRAME, WS_VISIBLE,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

use self::common::{
    accent_brush, accent_pen, bg_brush, border_pen, card_brush, divider_pen, draw_action_btn,
    draw_rounded_card, draw_segmented_btn, draw_toggle_row, draw_tray_preview_card, font_badge,
    font_bold, font_desc, font_stats_big, font_subheader, font_title, font_ui, free_resources,
    get_live_cpu_usage, init_resources, is_checked, s, set_checked, surface_brush,
    surface_hover_brush, ODS_SELECTED,
};

static mut D_BIG_ICON: HICON = std::ptr::null_mut();
static mut D_SM_ICON: HICON = std::ptr::null_mut();
static mut D_SAVED: bool = false;

// Reusable offscreen back-buffer for flicker-free 1-second telemetry updates
static mut D_MEM_DC: HDC = std::ptr::null_mut();
static mut D_MEM_BMP: HBITMAP = std::ptr::null_mut();
static mut D_OLD_BMP: HGDIOBJ = std::ptr::null_mut();
static mut D_BUF_W: i32 = 0;
static mut D_BUF_H: i32 = 0;

static CACHED_CPU_SUBTITLE_W: OnceLock<Vec<u16>> = OnceLock::new();

fn cached_cpu_subtitle_wide() -> &'static [u16] {
    CACHED_CPU_SUBTITLE_W
        .get_or_init(|| {
            let topo = crate::core::cpu::get_cpu_topology();
            let text = if topo.is_hybrid && topo.p_cores_count > 0 && topo.e_cores_count > 0 {
                format!(
                    "{}P+{}E Cores · {} Threads\0",
                    topo.p_cores_count, topo.e_cores_count, topo.total_logical_processors
                )
            } else if topo.total_physical_cores > 0 {
                format!(
                    "{} Cores · {} Threads\0",
                    topo.total_physical_cores, topo.total_logical_processors
                )
            } else {
                "Hardware Scheduler Active\0".to_string()
            };
            text.encode_utf16().collect()
        })
        .as_slice()
}

#[repr(C)]
#[allow(non_snake_case, dead_code)]
struct DRAWITEMSTRUCT {
    pub CtlType: u32,
    pub CtlID: u32,
    pub itemID: u32,
    pub itemAction: u32,
    pub itemState: u32,
    pub hwndItem: HWND,
    pub hDC: HDC,
    pub rcItem: RECT,
    pub itemData: usize,
}

static mut CURRENT_TAB: usize = 0;
static mut HOVERED_BTN: i32 = 0;
const MONITOR_TIMER_ID: usize = 9999;

unsafe fn ensure_backbuffer(hdc: HDC, w: i32, h: i32) -> HDC {
    if !D_MEM_DC.is_null() && D_BUF_W == w && D_BUF_H == h {
        return D_MEM_DC;
    }
    release_backbuffer();
    D_MEM_DC = CreateCompatibleDC(hdc);
    D_MEM_BMP = CreateCompatibleBitmap(hdc, w, h);
    D_OLD_BMP = SelectObject(D_MEM_DC, D_MEM_BMP);
    D_BUF_W = w;
    D_BUF_H = h;
    D_MEM_DC
}

unsafe fn release_backbuffer() {
    if !D_MEM_DC.is_null() {
        if !D_OLD_BMP.is_null() {
            SelectObject(D_MEM_DC, D_OLD_BMP);
            D_OLD_BMP = std::ptr::null_mut();
        }
        if !D_MEM_BMP.is_null() {
            DeleteObject(D_MEM_BMP);
            D_MEM_BMP = std::ptr::null_mut();
        }
        DeleteDC(D_MEM_DC);
        D_MEM_DC = std::ptr::null_mut();
    }
    D_BUF_W = 0;
    D_BUF_H = 0;
}

unsafe fn is_edit_focused() -> bool {
    let focused = GetFocus();
    if focused.is_null() {
        return false;
    }
    let mut cls = [0u16; 16];
    let len = GetClassNameW(focused, cls.as_mut_ptr(), cls.len() as i32);
    if len == 4 {
        let eq = |a: u16, b: u8| (a as u8).eq_ignore_ascii_case(&b);
        cls[0] < 128
            && cls[1] < 128
            && cls[2] < 128
            && cls[3] < 128
            && eq(cls[0], b'E')
            && eq(cls[1], b'D')
            && eq(cls[2], b'I')
            && eq(cls[3], b'T')
    } else {
        false
    }
}

unsafe fn switch_tab(hwnd: HWND, new_tab: usize) {
    CURRENT_TAB = new_tab;

    for &id in tab_system::CTRLS {
        let ctrl = GetDlgItem(hwnd, id);
        if !ctrl.is_null() {
            ShowWindow(ctrl, if new_tab == 0 { SW_SHOW } else { SW_HIDE });
        }
    }
    for &id in tab_triggers::CTRLS {
        let ctrl = GetDlgItem(hwnd, id);
        if !ctrl.is_null() {
            ShowWindow(ctrl, if new_tab == 1 { SW_SHOW } else { SW_HIDE });
        }
    }
    for &id in tab_kernel::CTRLS {
        let ctrl = GetDlgItem(hwnd, id);
        if !ctrl.is_null() {
            ShowWindow(ctrl, if new_tab == 2 { SW_SHOW } else { SW_HIDE });
        }
    }
    for &id in tab_shortcuts::CTRLS {
        let ctrl = GetDlgItem(hwnd, id);
        if !ctrl.is_null() {
            ShowWindow(ctrl, if new_tab == 3 { SW_SHOW } else { SW_HIDE });
        }
    }

    for id in 601..=604 {
        let btn = GetDlgItem(hwnd, id);
        if !btn.is_null() {
            InvalidateRect(btn, std::ptr::null(), 1);
        }
    }

    InvalidateRect(hwnd, std::ptr::null(), 1);
}

/// Displays the MemClean Settings modal dialog window.
/// Returns `true` if the user clicked "Save Changes", `false` if cancelled/closed.
pub fn show_settings_dialog(parent: HWND) -> bool {
    unsafe {
        D_SAVED = false;
        HOVERED_BTN = 0;

        let class_name = windows_sys::w!("MemCleanSettingsDialog");
        let wnd_class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(dialog_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: std::ptr::null_mut(),
            hIcon: LoadIconW(std::ptr::null_mut(), IDI_APPLICATION),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name,
        };
        RegisterClassW(&wnd_class);

        let dpi = if !parent.is_null() {
            dpi_for_window(parent)
        } else {
            system_dpi()
        };

        let style = (WS_OVERLAPPEDWINDOW & !(WS_MAXIMIZEBOX | WS_THICKFRAME)) | WS_VISIBLE;
        let client_w = scale_px(840, dpi);
        let client_h = scale_px(656, dpi);
        let mut adj = RECT {
            left: 0,
            top: 0,
            right: client_w,
            bottom: client_h,
        };
        AdjustWindowRectEx(&mut adj, style, 0, 0);
        let win_w = adj.right - adj.left;
        let win_h = adj.bottom - adj.top;

        let mut work_area: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work_area as *mut _ as _, 0);
        let work_w = work_area.right - work_area.left;
        let work_h = work_area.bottom - work_area.top;
        let pos_x = work_area.left + ((work_w - win_w) / 2).max(0);
        let pos_y = work_area.top + ((work_h - win_h) / 2).max(0);

        let hwnd = CreateWindowExW(
            0,
            class_name,
            windows_sys::w!("MemClean – Settings & Optimization Policy"),
            style,
            pos_x,
            pos_y,
            win_w,
            win_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );

        if hwnd.is_null() {
            return false;
        }

        apply_dark_titlebar(hwnd);

        D_BIG_ICON = crate::ui::tray::load_embedded_icon(32);
        D_SM_ICON = crate::ui::tray::load_embedded_icon(16);
        if !D_BIG_ICON.is_null() {
            SendMessageW(hwnd, WM_SETICON, 1, D_BIG_ICON as LPARAM);
        }
        if !D_SM_ICON.is_null() {
            SendMessageW(hwnd, WM_SETICON, 0, D_SM_ICON as LPARAM);
        }

        init_resources(dpi_for_window(hwnd));

        // Top Navigation Tab Buttons (BS_OWNERDRAW) - 4 Tabs spanning x=20..820
        let create_tab_btn = |text: *const u16, cx: i32, cy: i32, cw: i32, id: i32| -> HWND {
            let btn = CreateWindowExW(
                0,
                windows_sys::w!("BUTTON"),
                text,
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
                s(cx),
                s(cy),
                s(cw),
                s(36),
                hwnd,
                id as _,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            let f_ui = font_ui();
            if !btn.is_null() && !f_ui.is_null() {
                SendMessageW(btn, WM_SETFONT, f_ui as WPARAM, 1);
            }
            btn
        };

        create_tab_btn(windows_sys::w!("⚙ General"), 20, 122, 194, 601);
        create_tab_btn(windows_sys::w!("⚡ Automation"), 222, 122, 194, 602);
        create_tab_btn(windows_sys::w!("🎮 Kernel & Gaming"), 424, 122, 194, 603);
        create_tab_btn(windows_sys::w!("⌨ Shortcuts"), 626, 122, 194, 604);

        // Instantiate controls for all 4 tab pages
        tab_system::create(hwnd);
        tab_triggers::create(hwnd);
        tab_kernel::create(hwnd);
        tab_shortcuts::create(hwnd);

        // Load configuration into controls
        let cfg = AppConfig::load();
        tab_system::load(hwnd, &cfg);
        tab_triggers::load(hwnd, &cfg);
        tab_kernel::load(hwnd, &cfg);
        tab_shortcuts::load(hwnd, &cfg);

        // Switch to Tab 0 as initial view
        switch_tab(hwnd, 0);

        // Footer Action Buttons (y=606..642)
        CreateWindowExW(
            0,
            windows_sys::w!("BUTTON"),
            windows_sys::w!("↺ Restore Defaults"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            s(20),
            s(606),
            s(152),
            s(36),
            hwnd,
            303 as _,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );

        CreateWindowExW(
            0,
            windows_sys::w!("BUTTON"),
            windows_sys::w!("Cancel"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            s(544),
            s(606),
            s(112),
            s(36),
            hwnd,
            302 as _,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );

        CreateWindowExW(
            0,
            windows_sys::w!("BUTTON"),
            windows_sys::w!("Save Changes"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            s(666),
            s(606),
            s(154),
            s(36),
            hwnd,
            301 as _,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );

        SetTimer(hwnd, MONITOR_TIMER_ID, 1000, None);
        ShowWindow(hwnd, SW_SHOW);

        let mut msg: MSG = std::mem::zeroed();
        while IsWindow(hwnd) != 0 && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN {
                let vk = msg.wParam as u16;
                if vk == VK_ESCAPE {
                    DestroyWindow(hwnd);
                    continue;
                }
                if (b'1' as u16..=b'4' as u16).contains(&vk) && !is_edit_focused() {
                    switch_tab(hwnd, (vk - b'1' as u16) as usize);
                    continue;
                }
            }
            if IsDialogMessageW(hwnd, &msg) == 0 {
                DispatchMessageW(&msg);
            }
        }

        D_SAVED
    }
}

unsafe fn paint_monitoring_section(hdc: HDC) {
    let card_rc = RECT {
        left: s(20),
        top: s(48),
        right: s(820),
        bottom: s(112),
    };
    draw_rounded_card(hdc, &card_rc, s(10), card_brush(), border_pen());

    let col_w = (card_rc.right - card_rc.left) / 4;

    let old_pen = SelectObject(hdc, divider_pen());
    for i in 1..4 {
        let div_x = card_rc.left + i * col_w;
        MoveToEx(hdc, div_x, card_rc.top + s(10), std::ptr::null_mut());
        LineTo(hdc, div_x, card_rc.bottom - s(10));
    }
    SelectObject(hdc, old_pen);

    let cpu_percent = get_live_cpu_usage();
    let (hf, risk) = crate::core::telemetry::get_instant_fault_telemetry();

    let (used_mb, total_mb, used_pct, free_mb, standby_mb) =
        if let Ok(s) = crate::core::memory::get_extended_memory_stats() {
            (
                s.used_phys_mb,
                s.total_phys_mb,
                s.used_percent,
                s.free_phys_mb,
                s.standby_total_mb,
            )
        } else if let Ok(s) = crate::core::memory::get_memory_stats() {
            (
                s.used_phys_mb,
                s.total_phys_mb,
                s.used_percent,
                s.avail_phys_mb,
                0,
            )
        } else {
            (0, 0, 0, 0, 0)
        };

    SetBkMode(hdc, TRANSPARENT as i32);
    let pad_x = s(14);
    let inner_w = col_w - s(24);

    // --- Col 0: RAM IN USE ---
    let col0_x = card_rc.left + pad_x;
    SelectObject(hdc, font_badge());
    SetTextColor(hdc, COLOR_TEXT_MUTED);
    let mut lbl_rc0 = RECT {
        left: col0_x,
        top: card_rc.top + s(7),
        right: col0_x + inner_w,
        bottom: card_rc.top + s(21),
    };
    DrawTextW(
        hdc,
        windows_sys::w!("RAM IN USE"),
        -1,
        &mut lbl_rc0,
        DT_SINGLELINE | DT_NOPREFIX,
    );

    SelectObject(hdc, font_stats_big());
    SetTextColor(hdc, COLOR_TEXT_PRIMARY);
    let used_gb = (used_mb as f64) / 1024.0;
    let total_gb = (total_mb as f64) / 1024.0;
    let ram_str = format!("{:.1} GB / {:.1} GB ({}%)", used_gb, total_gb, used_pct);
    let wide_ram: Vec<u16> = ram_str.encode_utf16().chain(std::iter::once(0)).collect();
    let mut val_rc0 = RECT {
        left: col0_x,
        top: card_rc.top + s(21),
        right: col0_x + inner_w,
        bottom: card_rc.top + s(40),
    };
    DrawTextW(
        hdc,
        wide_ram.as_ptr(),
        -1,
        &mut val_rc0,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    let bar_w = inner_w - s(4);
    let bar_h = s(5).max(3);
    let bar_x = col0_x;
    let bar_y = card_rc.top + s(46);
    let bar_bg = RECT {
        left: bar_x,
        top: bar_y,
        right: bar_x + bar_w,
        bottom: bar_y + bar_h,
    };
    FillRect(hdc, &bar_bg, surface_brush());

    let fill_w = ((bar_w as u32 * used_pct.min(100)) / 100) as i32;
    let bar_fill = RECT {
        left: bar_x,
        top: bar_y,
        right: bar_x + fill_w,
        bottom: bar_y + bar_h,
    };
    if used_pct <= 75 {
        FillRect(hdc, &bar_fill, accent_brush());
    } else {
        let bar_color = if used_pct > 85 {
            COLOR_DANGER
        } else {
            COLOR_WARNING
        };
        let fill_br = CreateSolidBrush(bar_color);
        FillRect(hdc, &bar_fill, fill_br);
        DeleteObject(fill_br);
    }

    // --- Col 1: AVAILABLE MEMORY ---
    let col1_x = card_rc.left + col_w + pad_x;
    SelectObject(hdc, font_badge());
    SetTextColor(hdc, COLOR_TEXT_MUTED);
    let mut lbl_rc1 = RECT {
        left: col1_x,
        top: card_rc.top + s(7),
        right: col1_x + inner_w,
        bottom: card_rc.top + s(21),
    };
    DrawTextW(
        hdc,
        windows_sys::w!("AVAILABLE MEMORY"),
        -1,
        &mut lbl_rc1,
        DT_SINGLELINE | DT_NOPREFIX,
    );

    SelectObject(hdc, font_stats_big());
    SetTextColor(hdc, COLOR_TEXT_PRIMARY);
    let avail_gb = ((total_mb.saturating_sub(used_mb)) as f64) / 1024.0;
    let avail_str = format!("{:.1} GB Free", avail_gb);
    let wide_avail: Vec<u16> = avail_str.encode_utf16().chain(std::iter::once(0)).collect();
    let mut val_rc1 = RECT {
        left: col1_x,
        top: card_rc.top + s(21),
        right: col1_x + inner_w,
        bottom: card_rc.top + s(40),
    };
    DrawTextW(
        hdc,
        wide_avail.as_ptr(),
        -1,
        &mut val_rc1,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    SelectObject(hdc, font_desc());
    SetTextColor(hdc, COLOR_TEXT_SECONDARY);
    let sb_str = format!("Standby: {} MB · Free: {} MB", standby_mb, free_mb);
    let wide_sb: Vec<u16> = sb_str.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sub_rc1 = RECT {
        left: col1_x,
        top: card_rc.top + s(41),
        right: col1_x + inner_w,
        bottom: card_rc.bottom - s(6),
    };
    DrawTextW(
        hdc,
        wide_sb.as_ptr(),
        -1,
        &mut sub_rc1,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    // --- Col 2: CPU UTILIZATION ---
    let col2_x = card_rc.left + 2 * col_w + pad_x;
    SelectObject(hdc, font_badge());
    SetTextColor(hdc, COLOR_TEXT_MUTED);
    let mut lbl_rc2 = RECT {
        left: col2_x,
        top: card_rc.top + s(7),
        right: col2_x + inner_w,
        bottom: card_rc.top + s(21),
    };
    DrawTextW(
        hdc,
        windows_sys::w!("CPU UTILIZATION"),
        -1,
        &mut lbl_rc2,
        DT_SINGLELINE | DT_NOPREFIX,
    );

    SelectObject(hdc, font_stats_big());
    SetTextColor(hdc, COLOR_TEXT_PRIMARY);
    let cpu_str = format!("{}% System Load", cpu_percent);
    let wide_cpu: Vec<u16> = cpu_str.encode_utf16().chain(std::iter::once(0)).collect();
    let mut val_rc2 = RECT {
        left: col2_x,
        top: card_rc.top + s(21),
        right: col2_x + inner_w,
        bottom: card_rc.top + s(40),
    };
    DrawTextW(
        hdc,
        wide_cpu.as_ptr(),
        -1,
        &mut val_rc2,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    SelectObject(hdc, font_desc());
    SetTextColor(hdc, COLOR_TEXT_SECONDARY);
    let mut sub_rc2 = RECT {
        left: col2_x,
        top: card_rc.top + s(41),
        right: col2_x + inner_w,
        bottom: card_rc.bottom - s(6),
    };
    DrawTextW(
        hdc,
        cached_cpu_subtitle_wide().as_ptr(),
        -1,
        &mut sub_rc2,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    // --- Col 3: SYSTEM HEALTH ---
    let col3_x = card_rc.left + 3 * col_w + pad_x;
    SelectObject(hdc, font_badge());
    SetTextColor(hdc, COLOR_TEXT_MUTED);
    let mut lbl_rc3 = RECT {
        left: col3_x,
        top: card_rc.top + s(7),
        right: col3_x + inner_w,
        bottom: card_rc.top + s(21),
    };
    DrawTextW(
        hdc,
        windows_sys::w!("SYSTEM HEALTH"),
        -1,
        &mut lbl_rc3,
        DT_SINGLELINE | DT_NOPREFIX,
    );

    SelectObject(hdc, font_stats_big());
    let (health_tag, health_color) = match risk {
        crate::core::telemetry::StutterRiskLevel::Smooth => ("● Smooth (0 Thrash)", COLOR_SUCCESS),
        crate::core::telemetry::StutterRiskLevel::Moderate => ("● Minor Faults", COLOR_WARNING),
        crate::core::telemetry::StutterRiskLevel::Elevated => ("● Stutter Risk", COLOR_WARNING),
        crate::core::telemetry::StutterRiskLevel::Severe => ("● High Thrashing", COLOR_DANGER),
    };
    SetTextColor(hdc, health_color);
    let wide_health: Vec<u16> = health_tag
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut val_rc3 = RECT {
        left: col3_x,
        top: card_rc.top + s(21),
        right: col3_x + inner_w,
        bottom: card_rc.top + s(40),
    };
    DrawTextW(
        hdc,
        wide_health.as_ptr(),
        -1,
        &mut val_rc3,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    SelectObject(hdc, font_desc());
    SetTextColor(hdc, COLOR_TEXT_SECONDARY);
    let fault_str = format!("Disk Faults: {}/s", hf);
    let wide_fault: Vec<u16> = fault_str.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sub_rc3 = RECT {
        left: col3_x,
        top: card_rc.top + s(41),
        right: col3_x + inner_w,
        bottom: card_rc.bottom - s(6),
    };
    DrawTextW(
        hdc,
        wide_fault.as_ptr(),
        -1,
        &mut sub_rc3,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
}

unsafe extern "system" fn dialog_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            if wparam == MONITOR_TIMER_ID {
                let mon_rc = RECT {
                    left: s(20),
                    top: s(48),
                    right: s(820),
                    bottom: s(112),
                };
                InvalidateRect(hwnd, &mon_rc, 0);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);

            let mut client_rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut client_rc);
            let w = (client_rc.right - client_rc.left).max(1);
            let h = (client_rc.bottom - client_rc.top).max(1);

            let mem_dc = ensure_backbuffer(hdc, w, h);

            // Background Fill #0B0D12
            FillRect(mem_dc, &client_rc, bg_brush());

            // Header Brand Area
            SetBkMode(mem_dc, TRANSPARENT as i32);
            SelectObject(mem_dc, font_title());
            SetTextColor(mem_dc, COLOR_TEXT_PRIMARY);
            let mut title_rc = RECT {
                left: s(20),
                top: s(12),
                right: s(130),
                bottom: s(38),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("MemClean"),
                -1,
                &mut title_rc,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );

            SelectObject(mem_dc, font_desc());
            SetTextColor(mem_dc, COLOR_TEXT_SECONDARY);
            let mut sub_rc = RECT {
                left: s(124),
                top: s(15),
                right: s(480),
                bottom: s(38),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("Settings & Optimization Policy"),
                -1,
                &mut sub_rc,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );

            // Admin Status Badge & Version Tag
            let is_admin = crate::core::privileges::is_elevated();
            let admin_str = if is_admin {
                windows_sys::w!("● Administrator Mode")
            } else {
                windows_sys::w!("● Standard User")
            };
            SelectObject(mem_dc, font_badge());
            SetTextColor(
                mem_dc,
                if is_admin {
                    COLOR_SUCCESS
                } else {
                    COLOR_WARNING
                },
            );
            let mut badge_rc = RECT {
                left: s(540),
                top: s(16),
                right: s(748),
                bottom: s(36),
            };
            DrawTextW(
                mem_dc,
                admin_str,
                -1,
                &mut badge_rc,
                DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );

            SetTextColor(mem_dc, COLOR_TEXT_MUTED);
            let ver_str = format!("v{}\0", env!("CARGO_PKG_VERSION"));
            let ver_wide: Vec<u16> = ver_str.encode_utf16().collect();
            let mut ver_rc = RECT {
                left: s(756),
                top: s(16),
                right: s(820),
                bottom: s(36),
            };
            DrawTextW(
                mem_dc,
                ver_wide.as_ptr(),
                -1,
                &mut ver_rc,
                DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );

            // Live System Monitoring Section
            paint_monitoring_section(mem_dc);

            // Two main column cards (X: 20..412, X: 428..820, Y: 168..592)
            let card_left = RECT {
                left: s(20),
                top: s(168),
                right: s(412),
                bottom: s(592),
            };
            let card_right = RECT {
                left: s(428),
                top: s(168),
                right: s(820),
                bottom: s(592),
            };

            draw_rounded_card(mem_dc, &card_left, s(12), card_brush(), border_pen());
            draw_rounded_card(mem_dc, &card_right, s(12), card_brush(), border_pen());

            // Helper to draw a subtle horizontal divider inside a card
            let draw_div = |dc: HDC, x1: i32, x2: i32, y: i32| {
                let p = SelectObject(dc, divider_pen());
                MoveToEx(dc, s(x1), s(y), std::ptr::null_mut());
                LineTo(dc, s(x2), s(y));
                SelectObject(dc, p);
            };

            // Card Section Headers based on CURRENT_TAB (all with DT_NOPREFIX!)
            SelectObject(mem_dc, font_subheader());
            SetTextColor(mem_dc, COLOR_TEXT_PRIMARY);

            match CURRENT_TAB {
                0 => {
                    let mut h1 = RECT {
                        left: s(34),
                        top: s(182),
                        right: s(398),
                        bottom: s(198),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("TRAY ICON STYLE & PREVIEWS"),
                        -1,
                        &mut h1,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    let mut h2 = RECT {
                        left: s(34),
                        top: s(316),
                        right: s(398),
                        bottom: s(332),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("COLOR PALETTE MODE"),
                        -1,
                        &mut h2,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    let mut h3 = RECT {
                        left: s(34),
                        top: s(394),
                        right: s(398),
                        bottom: s(410),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("TRAY CLICK ACTION"),
                        -1,
                        &mut h3,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    draw_div(mem_dc, 34, 398, 468);
                    SelectObject(mem_dc, font_desc());
                    SetTextColor(mem_dc, COLOR_TEXT_MUTED);
                    let mut tip_rc = RECT {
                        left: s(34),
                        top: s(480),
                        right: s(398),
                        bottom: s(548),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!(
                            "Tip: Hover the system tray badge anytime to inspect live RAM usage, Standby cache size, and kernel timer resolution. Right-click for instant one-click purges."
                        ),
                        -1,
                        &mut tip_rc,
                        DT_WORDBREAK | DT_NOPREFIX,
                    );

                    SelectObject(mem_dc, font_subheader());
                    SetTextColor(mem_dc, COLOR_TEXT_PRIMARY);
                    let mut hr1 = RECT {
                        left: s(442),
                        top: s(182),
                        right: s(806),
                        bottom: s(198),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("SYSTEM BEHAVIOR & STARTUP"),
                        -1,
                        &mut hr1,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    draw_div(mem_dc, 442, 806, 464);

                    let mut hr2 = RECT {
                        left: s(442),
                        top: s(476),
                        right: s(806),
                        bottom: s(492),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("STORAGE HARDWARE PRESET"),
                        -1,
                        &mut hr2,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
                1 => {
                    let mut h1 = RECT {
                        left: s(34),
                        top: s(182),
                        right: s(398),
                        bottom: s(198),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("RAM AUTO-OPTIMIZATION THRESHOLD"),
                        -1,
                        &mut h1,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    draw_div(mem_dc, 34, 398, 278);

                    let mut h2 = RECT {
                        left: s(34),
                        top: s(292),
                        right: s(398),
                        bottom: s(308),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("PERIODIC AUTO-CLEAN TIMER"),
                        -1,
                        &mut h2,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    let mut hr1 = RECT {
                        left: s(442),
                        top: s(182),
                        right: s(806),
                        bottom: s(198),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("INTELLIGENT STANDBY LIST CLEANER (ISLC)"),
                        -1,
                        &mut hr1,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    draw_div(mem_dc, 442, 806, 304);

                    let mut hr2 = RECT {
                        left: s(442),
                        top: s(318),
                        right: s(806),
                        bottom: s(334),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("USER INACTIVITY & AFK TRIGGER"),
                        -1,
                        &mut hr2,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
                2 => {
                    let mut h1 = RECT {
                        left: s(34),
                        top: s(182),
                        right: s(238),
                        bottom: s(198),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("KERNEL TIMER RESOLUTION LOCK"),
                        -1,
                        &mut h1,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    let cur_res =
                        crate::core::timer_res::TimerResolutionGuard::get_current_resolution_ms();
                    let res_label = format!("Live Timer: {:.3} ms", cur_res);
                    let wide_res: Vec<u16> =
                        res_label.encode_utf16().chain(std::iter::once(0)).collect();
                    SelectObject(mem_dc, font_desc());
                    SetTextColor(mem_dc, COLOR_SUCCESS);
                    let mut res_rc = RECT {
                        left: s(240),
                        top: s(182),
                        right: s(398),
                        bottom: s(198),
                    };
                    DrawTextW(
                        mem_dc,
                        wide_res.as_ptr(),
                        -1,
                        &mut res_rc,
                        DT_RIGHT | DT_SINGLELINE | DT_NOPREFIX,
                    );

                    SelectObject(mem_dc, font_subheader());
                    SetTextColor(mem_dc, COLOR_TEXT_PRIMARY);

                    let mut hr1 = RECT {
                        left: s(442),
                        top: s(182),
                        right: s(806),
                        bottom: s(198),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("ADVANCED HARDWARE OPTIMIZATIONS"),
                        -1,
                        &mut hr1,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    draw_div(mem_dc, 442, 806, 364);

                    let mut hr2 = RECT {
                        left: s(442),
                        top: s(376),
                        right: s(806),
                        bottom: s(392),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("COMPETITIVE GAMING NETWORK STACK"),
                        -1,
                        &mut hr2,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
                _ => {
                    let mut h1 = RECT {
                        left: s(34),
                        top: s(182),
                        right: s(398),
                        bottom: s(198),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("GLOBAL APPLICATION SHORTCUTS"),
                        -1,
                        &mut h1,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );

                    let mut hr1 = RECT {
                        left: s(442),
                        top: s(182),
                        right: s(806),
                        bottom: s(198),
                    };
                    DrawTextW(
                        mem_dc,
                        windows_sys::w!("KEYBOARD NAVIGATION & CHEATSHEET"),
                        -1,
                        &mut hr1,
                        DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
            }

            // Footer Version Info (fits cleanly with generous margin)
            SelectObject(mem_dc, font_desc());
            SetTextColor(mem_dc, COLOR_TEXT_MUTED);
            let foot_str = format!(
                "MemClean v{} · Native Rust Kernel Engine\0",
                env!("CARGO_PKG_VERSION")
            );
            let foot_wide: Vec<u16> = foot_str.encode_utf16().collect();
            let mut foot_rc = RECT {
                left: s(186),
                top: s(614),
                right: s(532),
                bottom: s(634),
            };
            DrawTextW(
                mem_dc,
                foot_wide.as_ptr(),
                -1,
                &mut foot_rc,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );

            BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_CTLCOLORDLG => bg_brush() as LRESULT,
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            SetBkMode(hdc, TRANSPARENT as i32);
            let ctrl_id = GetDlgCtrlID(lparam as HWND);
            // Description / range notes use softer secondary slate ink; primary labels stay crisp white
            let is_secondary = matches!(
                ctrl_id,
                208 | 213 | 233 | 251 | 262 | tab_kernel::LBL_TIMER_DESC | tab_shortcuts::LBL_HOTKEY_STATUS
            );
            SetTextColor(
                hdc,
                if is_secondary {
                    COLOR_TEXT_SECONDARY
                } else {
                    COLOR_TEXT_PRIMARY
                },
            );
            card_brush() as LRESULT
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, COLOR_TEXT_PRIMARY);
            SetBkColor(hdc, COLOR_SURFACE);
            surface_brush() as LRESULT
        }
        WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, COLOR_TEXT_PRIMARY);
            card_brush() as LRESULT
        }
        WM_DRAWITEM => {
            let dis = &*(lparam as *const DRAWITEMSTRUCT);
            let is_selected = (dis.itemState & ODS_SELECTED) != 0;
            let is_hover = dis.CtlID as i32 == HOVERED_BTN;

            // Navigation Tabs (601..=604)
            if dis.CtlID >= 601 && dis.CtlID <= 604 {
                let tab_idx = (dis.CtlID - 601) as usize;
                let is_active = tab_idx == CURRENT_TAB;
                let brush = if is_active {
                    surface_brush()
                } else if is_hover {
                    surface_hover_brush()
                } else {
                    card_brush()
                };
                let pen = if is_active {
                    accent_pen()
                } else {
                    border_pen()
                };
                let text_color = if is_active {
                    COLOR_TEXT_PRIMARY
                } else {
                    COLOR_TEXT_SECONDARY
                };

                draw_rounded_card(dis.hDC, &dis.rcItem, s(8), brush, pen);

                if is_active {
                    let ind_rc = RECT {
                        left: dis.rcItem.left + s(24),
                        top: dis.rcItem.bottom - s(3).max(2),
                        right: dis.rcItem.right - s(24),
                        bottom: dis.rcItem.bottom,
                    };
                    FillRect(dis.hDC, &ind_rc, accent_brush());
                }

                SetBkMode(dis.hDC, TRANSPARENT as i32);
                SetTextColor(dis.hDC, text_color);
                let old_font =
                    SelectObject(dis.hDC, if is_active { font_bold() } else { font_ui() });

                let title = match tab_idx {
                    0 => windows_sys::w!("⚙ General"),
                    1 => windows_sys::w!("⚡ Automation"),
                    2 => windows_sys::w!("🎮 Kernel & Gaming"),
                    _ => windows_sys::w!("⌨ Shortcuts"),
                };
                let mut rc = dis.rcItem;
                DrawTextW(
                    dis.hDC,
                    title,
                    -1,
                    &mut rc,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                SelectObject(dis.hDC, old_font);
                return 1;
            }

            // Footer Action Buttons
            if dis.CtlID == 301 {
                draw_action_btn(
                    dis.hDC,
                    &dis.rcItem,
                    "Save Changes",
                    true,
                    false,
                    is_hover,
                    is_selected,
                );
                return 1;
            } else if dis.CtlID == 302 {
                draw_action_btn(
                    dis.hDC,
                    &dis.rcItem,
                    "Cancel",
                    false,
                    false,
                    is_hover,
                    is_selected,
                );
                return 1;
            } else if dis.CtlID == 303 {
                draw_action_btn(
                    dis.hDC,
                    &dis.rcItem,
                    "↺ Restore Defaults",
                    false,
                    true,
                    is_hover,
                    is_selected,
                );
                return 1;
            }

            // Tray Style Preview Cards (101, 102, 103)
            if dis.CtlID >= 101 && dis.CtlID <= 103 {
                let style_idx = (dis.CtlID - 101) as usize;
                let active = is_checked(hwnd, dis.CtlID as i32);
                let title = match style_idx {
                    0 => "Floating Number",
                    1 => "Capsule Badge",
                    _ => "Monogram Logo",
                };
                draw_tray_preview_card(dis.hDC, &dis.rcItem, style_idx, title, active, is_hover);
                return 1;
            }

            // Color Palette Segmented Buttons (104, 105)
            if dis.CtlID == 104 || dis.CtlID == 105 {
                let active = is_checked(hwnd, dis.CtlID as i32);
                let text = if dis.CtlID == 104 {
                    "● Dynamic Color"
                } else {
                    "○ Monochrome"
                };
                draw_segmented_btn(dis.hDC, &dis.rcItem, text, active, is_hover);
                return 1;
            }

            // Tray Click Action Segmented Buttons (201, 202)
            if dis.CtlID == 201 || dis.CtlID == 202 {
                let active = is_checked(hwnd, dis.CtlID as i32);
                let text = if dis.CtlID == 201 {
                    "Open Dashboard"
                } else {
                    "⚡ Quick Optimize"
                };
                draw_segmented_btn(dis.hDC, &dis.rcItem, text, active, is_hover);
                return 1;
            }

            // Timer Resolution Segmented Buttons (240, 241, 242)
            if dis.CtlID >= 240 && dis.CtlID <= 242 {
                let active = is_checked(hwnd, dis.CtlID as i32);
                let text = match dis.CtlID {
                    240 => "Default (15.6 ms - Windows Standard)",
                    241 => "1.0 ms Multimedia Sync (Audio / Video)",
                    _ => "0.5 ms Competitive Gaming (500 µs)",
                };
                draw_segmented_btn(dis.hDC, &dis.rcItem, text, active, is_hover);
                return 1;
            }

            // Tab Action Buttons (unique IDs!)
            if dis.CtlID == tab_system::BTN_BEST_DEVICE as u32 {
                draw_action_btn(
                    dis.hDC,
                    &dis.rcItem,
                    "⚡ Apply Best Defaults for Your Device",
                    false,
                    false,
                    is_hover,
                    is_selected,
                );
                return 1;
            } else if dis.CtlID == 261 {
                draw_action_btn(
                    dis.hDC,
                    &dis.rcItem,
                    "↺ Restore Network Defaults",
                    false,
                    true,
                    is_hover,
                    is_selected,
                );
                return 1;
            } else if dis.CtlID == tab_shortcuts::BTN_TEST_HOTKEY as u32 {
                draw_action_btn(
                    dis.hDC,
                    &dis.rcItem,
                    "⚡ Test Quick Optimization Now",
                    false,
                    false,
                    is_hover,
                    is_selected,
                );
                return 1;
            }

            // Toggle Switches (concise, crystal-clear descriptions that never collide with ON/OFF)
            let (title, desc) = match dis.CtlID as i32 {
                216 => (
                    "Run at Windows Startup",
                    "Launch automatically when signing in",
                ),
                203 => (
                    "Start Minimized",
                    "Start silently in the system tray",
                ),
                214 => (
                    "Check for Updates",
                    "Check GitHub for new releases at launch",
                ),
                204 => (
                    "Global Quick Clean Hotkey",
                    "Press Ctrl+Alt+M to clean RAM anytime",
                ),
                215 => (
                    "Gaming HUD Overlay",
                    "Press Ctrl+Shift+O for live telemetry HUD",
                ),
                209 => (
                    "Periodic Auto-Clean Timer",
                    "Run automatic clean on a fixed interval",
                ),
                220 => (
                    "ISLC Standby List Cleaner",
                    "Purge standby when cache high & free low",
                ),
                230 => (
                    "Auto-Clean on Inactivity",
                    "Gentle working-set trim while PC is idle",
                ),
                243 => (
                    "Unpark 100% CPU Cores",
                    "Keep all CPU cores active for burst loads",
                ),
                tab_kernel::CHK_COMBINE_PAGES => (
                    "Kernel Page Combining",
                    "Deduplicate identical RAM pages (W10/11)",
                ),
                270 => (
                    "Trim GPU / VRAM Allocations",
                    "Decommit orphaned GPU buffers (WDDM 2.1+)",
                ),
                275 => (
                    "Hybrid CPU Scheduling",
                    "Pin games to P-Cores, background to E-Cores",
                ),
                260 => (
                    "Competitive Gaming TCP Stack",
                    "Disable Nagle & throttling for low ping",
                ),
                tab_shortcuts::BTN_HOTKEY_MEM => (
                    "Global Quick Clean Hotkey",
                    "Ctrl+Alt+M — Instant kernel memory clean",
                ),
                tab_shortcuts::BTN_HOTKEY_HUD => (
                    "Gaming HUD Micro-Overlay",
                    "Ctrl+Shift+O — Toggle live telemetry HUD",
                ),
                _ => ("", ""),
            };

            if !title.is_empty() {
                let on = is_checked(hwnd, dis.CtlID as i32);
                draw_toggle_row(dis.hDC, &dis.rcItem, title, desc, on, is_hover);
                return 1;
            }

            0
        }
        WM_MOUSEMOVE => {
            let pt = POINT {
                x: (lparam & 0xFFFF) as i16 as i32,
                y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
            };
            let child =
                windows_sys::Win32::UI::WindowsAndMessaging::ChildWindowFromPoint(hwnd, pt);
            let new_hover = if !child.is_null() {
                GetDlgCtrlID(child)
            } else {
                0
            };
            if new_hover != HOVERED_BTN {
                let old = HOVERED_BTN;
                HOVERED_BTN = new_hover;
                if old != 0 {
                    let btn = GetDlgItem(hwnd, old);
                    if !btn.is_null() {
                        InvalidateRect(btn, std::ptr::null(), 1);
                    }
                }
                if new_hover != 0 {
                    let btn = GetDlgItem(hwnd, new_hover);
                    if !btn.is_null() {
                        InvalidateRect(btn, std::ptr::null(), 1);
                    }
                }
            }
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut tme);
            0
        }
        WM_MOUSELEAVE => {
            let old = HOVERED_BTN;
            HOVERED_BTN = 0;
            if old != 0 {
                let btn = GetDlgItem(hwnd, old);
                if !btn.is_null() {
                    InvalidateRect(btn, std::ptr::null(), 1);
                }
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;

            // Navigation tabs switching
            if (601..=604).contains(&id) {
                switch_tab(hwnd, (id - 601) as usize);
                return 0;
            }

            // Restore Defaults Confirmation Dialog (ID 303)
            if id == 303 {
                let confirm = MessageBoxW(
                    hwnd,
                    windows_sys::w!(
                        "Are you sure you want to restore all optimization settings to factory defaults?\n\nThis will reset auto-clean triggers, kernel policies, and tray styling."
                    ),
                    windows_sys::w!("MemClean – Restore Defaults"),
                    MB_YESNO | MB_ICONQUESTION,
                );
                if confirm == IDYES {
                    let cfg = AppConfig::default();
                    let _ = cfg.save();
                    tab_system::load(hwnd, &cfg);
                    tab_triggers::load(hwnd, &cfg);
                    tab_kernel::load(hwnd, &cfg);
                    tab_shortcuts::load(hwnd, &cfg);
                    InvalidateRect(hwnd, std::ptr::null(), 1);
                }
                return 0;
            }

            // Cancel Button (ID 302) or Esc / IDCANCEL
            if id == 302 || id == IDCANCEL {
                D_SAVED = false;
                DestroyWindow(hwnd);
                return 0;
            }

            // Best for Device Button (Tab 0)
            if id == tab_system::BTN_BEST_DEVICE {
                let mut cfg = AppConfig::load();
                let is_ssd = matches!(
                    crate::core::disk::detect_system_drive_type(),
                    crate::core::disk::DriveType::Ssd
                );
                cfg.apply_device_defaults(is_ssd);
                let _ = cfg.save();
                tab_system::load(hwnd, &cfg);
                tab_triggers::load(hwnd, &cfg);
                tab_kernel::load(hwnd, &cfg);
                tab_shortcuts::load(hwnd, &cfg);
                InvalidateRect(hwnd, std::ptr::null(), 1);
                return 0;
            }

            // Tray Style Radio Group (101..=103)
            if (101..=103).contains(&id) {
                for i in 101..=103 {
                    set_checked(hwnd, i, i == id);
                }
                return 0;
            }

            // Color Palette Radio Group (104, 105)
            if id == 104 || id == 105 {
                set_checked(hwnd, 104, id == 104);
                set_checked(hwnd, 105, id == 105);
                return 0;
            }

            // Tray Click Action Radio Group (201, 202)
            if id == 201 || id == 202 {
                set_checked(hwnd, 201, id == 201);
                set_checked(hwnd, 202, id == 202);
                return 0;
            }

            // Timer Resolution Radio Group (240..=242)
            if (240..=242).contains(&id) {
                for i in 240..=242 {
                    set_checked(hwnd, i, i == id);
                }
                return 0;
            }

            // Toggle Switches
            let toggle_ids = [
                203,
                204,
                214,
                215,
                216,
                209,
                220,
                230,
                243,
                tab_kernel::CHK_COMBINE_PAGES,
                270,
                275,
                260,
                tab_shortcuts::BTN_HOTKEY_MEM,
                tab_shortcuts::BTN_HOTKEY_HUD,
            ];
            if toggle_ids.contains(&id) {
                let cur = is_checked(hwnd, id);
                set_checked(hwnd, id, !cur);

                // Mirror hotkey state between Tab 0 and Tab 3
                if id == 204 || id == tab_shortcuts::BTN_HOTKEY_MEM {
                    set_checked(hwnd, 204, !cur);
                    set_checked(hwnd, tab_shortcuts::BTN_HOTKEY_MEM, !cur);
                }
                if id == 215 || id == tab_shortcuts::BTN_HOTKEY_HUD {
                    set_checked(hwnd, 215, !cur);
                    set_checked(hwnd, tab_shortcuts::BTN_HOTKEY_HUD, !cur);
                }

                let ctrl = GetDlgItem(hwnd, id);
                if !ctrl.is_null() {
                    InvalidateRect(ctrl, std::ptr::null(), 1);
                }
                return 0;
            }

            // Save Changes (ID 301) or Tab-specific actions
            let mut cfg = AppConfig::load();
            if id == 301 {
                tab_system::save(hwnd, &mut cfg);
                tab_triggers::save(hwnd, &mut cfg);
                tab_kernel::save(hwnd, &mut cfg);
                tab_shortcuts::save(hwnd, &mut cfg);

                let _ = cfg.save();
                D_SAVED = true;
                DestroyWindow(hwnd);
                return 0;
            }
            if tab_kernel::handle_command(hwnd, id, &mut cfg) {
                InvalidateRect(hwnd, std::ptr::null(), 1);
                return 0;
            }
            if tab_shortcuts::handle_command(hwnd, id, &mut cfg) {
                return 0;
            }

            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, MONITOR_TIMER_ID);
            release_backbuffer();
            if !D_BIG_ICON.is_null() {
                DestroyIcon(D_BIG_ICON);
                D_BIG_ICON = std::ptr::null_mut();
            }
            if !D_SM_ICON.is_null() {
                DestroyIcon(D_SM_ICON);
                D_SM_ICON = std::ptr::null_mut();
            }
            free_resources();
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_all_dialog_control_ids_globally_unique() {
        let mut seen = HashSet::new();
        let groups: &[(&str, &[i32])] = &[
            ("nav_tabs", &[601, 602, 603, 604]),
            ("footer", &[301, 302, 303]),
            ("tab_system", tab_system::CTRLS),
            ("tab_triggers", tab_triggers::CTRLS),
            ("tab_kernel", tab_kernel::CTRLS),
            ("tab_shortcuts", tab_shortcuts::CTRLS),
        ];

        for (name, ids) in groups {
            for &id in *ids {
                assert!(
                    seen.insert(id),
                    "Control ID collision across Settings tabs! Duplicate ID {} in {}",
                    id,
                    name
                );
            }
        }
    }
}
