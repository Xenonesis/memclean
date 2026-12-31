pub mod dashboard;
pub mod icon;

pub use dashboard::calculate_memory_bar_segments;
pub use icon::{
    create_percent_icon, create_percent_icon_with_config, format_tray_tooltip, load_embedded_icon,
};

use crate::config::{AppConfig, TrayClickAction};
use crate::core::memory;
use crate::core::process::get_top_memory_processes;
use crate::engine::cleaner;
use crate::ui::theme::{
    apply_dark_titlebar, dpi_for_window, scale_px, system_dpi, COLOR_ACCENT, COLOR_ACCENT_DARK,
    COLOR_ACCENT_HOVER, COLOR_BG, COLOR_BORDER, COLOR_BORDER_HOVER, COLOR_CARD, COLOR_DANGER,
    COLOR_DIVIDER, COLOR_STANDBY, COLOR_SUCCESS, COLOR_SURFACE, COLOR_SURFACE_HOVER,
    COLOR_SURFACE_PRESSED, COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY, COLOR_TEXT_SECONDARY,
    COLOR_WARNING,
};
use std::sync::Mutex;
use std::time::Instant;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject,
    InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject, SetBkMode, SetTextColor, HBITMAP,
    HBRUSH, HDC, HFONT, HGDIOBJ, HPEN, PAINTSTRUCT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, NULL_PEN, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, TrackMouseEvent, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP,
    NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, ChildWindowFromPoint, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyWindow, DispatchMessageW, DrawIconEx, FindWindowW, GetClientRect, GetCursorPos,
    GetDlgCtrlID, GetDlgItem, GetMessageW, GetWindowTextW, IsWindowVisible, LoadCursorW,
    LoadIconW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SendMessageW, SetForegroundWindow, SetTimer, SetWindowTextW, ShowWindow, SystemParametersInfoW,
    TrackPopupMenu, BM_SETCHECK, BS_OWNERDRAW, DI_NORMAL, HICON, IDC_ARROW, IDNO, IDYES,
    MB_ICONINFORMATION, MB_YESNOCANCEL, MSG, SC_MINIMIZE, SPI_GETWORKAREA, SW_HIDE,
    SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_RIGHTALIGN, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLORBTN, WM_CTLCOLORDLG, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_ERASEBKGND,
    WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETFONT,
    WM_SETICON, WM_SYSCOMMAND, WM_TIMER, WM_USER, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const SS_RIGHT: u32 = 0x0002;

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

const ODS_SELECTED: u32 = 0x0001;
const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

static mut G_DPI: i32 = 96;
static mut G_HOVER_ID: i32 = 0;
static mut G_POLICY_CHECKED: [bool; 7] = [false; 7];

// Reusable offscreen back-buffer for flicker-free paints
static mut G_MEM_DC: HDC = std::ptr::null_mut();
static mut G_MEM_BMP: HBITMAP = std::ptr::null_mut();
static mut G_OLD_BMP: HGDIOBJ = std::ptr::null_mut();
static mut G_BUF_W: i32 = 0;
static mut G_BUF_H: i32 = 0;

// Pre-created GDI resources (Obsidian Dark Mode)
static mut G_BG_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_CARD_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_SURFACE_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_SURFACE_HOVER_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_SURFACE_PRESSED_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_ACCENT_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_ACCENT_HOVER_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_ACCENT_DARK_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_BAR_STANDBY_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_BAR_MODIFIED_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_BAR_DANGER_BRUSH: HBRUSH = std::ptr::null_mut();
static mut G_BORDER_PEN: HPEN = std::ptr::null_mut();
static mut G_BORDER_HOVER_PEN: HPEN = std::ptr::null_mut();
static mut G_DIVIDER_PEN: HPEN = std::ptr::null_mut();
static mut G_ACCENT_PEN: HPEN = std::ptr::null_mut();
static mut G_ACCENT_HOVER_PEN: HPEN = std::ptr::null_mut();
static mut G_ACCENT_DARK_PEN: HPEN = std::ptr::null_mut();
static mut G_CHECK_PEN: HPEN = std::ptr::null_mut();

static mut G_LOGO_ICON_24: HICON = std::ptr::null_mut();
static mut G_SMALL_ICON: HICON = std::ptr::null_mut();
static mut G_BIG_ICON: HICON = std::ptr::null_mut();
static mut G_FONT_UI: HFONT = std::ptr::null_mut();
static mut G_FONT_BOLD: HFONT = std::ptr::null_mut();
static mut G_FONT_SUBHEADER: HFONT = std::ptr::null_mut();
static mut G_FONT_DESC: HFONT = std::ptr::null_mut();
static mut G_FONT_BADGE: HFONT = std::ptr::null_mut();
static mut G_FONT_STATS: HFONT = std::ptr::null_mut();

static mut G_USED_PERCENT: u32 = 0;
static mut G_LAST_TRAY_PERCENT: Option<u32> = None;
static mut G_LAST_TRAY_STANDBY_MB: Option<u64> = None;
static mut G_LAST_TRAY_RES_TENTHS: Option<u32> = None;
static mut WM_TASKBAR_CREATED: u32 = 0;

const TRAY_ICON_UID: u32 = 1;
const WM_TRAYICON: u32 = WM_USER + 1;
const WM_UPDATE_CHECK_RESULT: u32 = WM_USER + 2;
const NIN_BALLOONUSERCLICK: u32 = 0x0405;
const HOTKEY_ID: i32 = 2001;
const HOTKEY_HUD_ID: i32 = 2002;
const PROCESS_TIMER_ID: usize = 1002;
const TIMER_ID: usize = 1001;

#[inline]
unsafe fn s(px: i32) -> i32 {
    scale_px(px, G_DPI)
}

unsafe fn ensure_backbuffer(hdc: HDC, w: i32, h: i32) -> HDC {
    if !G_MEM_DC.is_null() && G_BUF_W == w && G_BUF_H == h {
        return G_MEM_DC;
    }
    release_backbuffer();
    G_MEM_DC = CreateCompatibleDC(hdc);
    G_MEM_BMP = CreateCompatibleBitmap(hdc, w, h);
    G_OLD_BMP = SelectObject(G_MEM_DC, G_MEM_BMP);
    G_BUF_W = w;
    G_BUF_H = h;
    G_MEM_DC
}

unsafe fn release_backbuffer() {
    if !G_MEM_DC.is_null() {
        if !G_OLD_BMP.is_null() {
            SelectObject(G_MEM_DC, G_OLD_BMP);
            G_OLD_BMP = std::ptr::null_mut();
        }
        if !G_MEM_BMP.is_null() {
            DeleteObject(G_MEM_BMP);
            G_MEM_BMP = std::ptr::null_mut();
        }
        DeleteDC(G_MEM_DC);
        G_MEM_DC = std::ptr::null_mut();
    }
    G_BUF_W = 0;
    G_BUF_H = 0;
}

unsafe fn set_text(hwnd: HWND, id: i32, text: &str) {
    let ctrl = GetDlgItem(hwnd, id);
    if !ctrl.is_null() {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        SetWindowTextW(ctrl, wide.as_ptr());
        InvalidateRect(ctrl, std::ptr::null(), 1);
    }
}

unsafe fn set_checked(hwnd: HWND, id: i32, checked: bool) {
    if (301..=307).contains(&id) {
        G_POLICY_CHECKED[(id - 301) as usize] = checked;
    }
    let ctrl = GetDlgItem(hwnd, id);
    if !ctrl.is_null() {
        let state = if checked { BST_CHECKED } else { BST_UNCHECKED };
        SendMessageW(ctrl, BM_SETCHECK, state as WPARAM, 0);
        InvalidateRect(ctrl, std::ptr::null(), 1);
    }
}

unsafe fn is_checked(_hwnd: HWND, id: i32) -> bool {
    if (301..=307).contains(&id) {
        G_POLICY_CHECKED[(id - 301) as usize]
    } else {
        false
    }
}

unsafe fn apply_stats_to_dashboard(
    hwnd: HWND,
    ext: Option<&memory::ExtendedMemoryStats>,
    base: Option<&memory::MemoryStats>,
) {
    if let Some(stats) = ext {
        if let Ok(mut lock) = G_EXT_STATS.lock() {
            *lock = Some(*stats);
        }
        G_USED_PERCENT = stats.used_percent;
        if IsWindowVisible(hwnd) == 0 {
            return;
        }
        let used_gb = stats.used_phys_mb as f64 / 1024.0;
        let total_gb = stats.total_phys_mb as f64 / 1024.0;
        let used_str = format!(
            "RAM Used: {:.1} / {:.1} GB ({}%)",
            used_gb, total_gb, stats.used_percent
        );
        let (hf, risk) = crate::core::telemetry::get_instant_fault_telemetry();
        let risk_tag = match risk {
            crate::core::telemetry::StutterRiskLevel::Smooth => "Smooth",
            crate::core::telemetry::StutterRiskLevel::Moderate => "Minor",
            crate::core::telemetry::StutterRiskLevel::Elevated => "Stutter",
            crate::core::telemetry::StutterRiskLevel::Severe => "Thrashing",
        };
        let legend_str = format!(
            "Standby: {} MB · Free: {} MB · Faults: {}/s ({})",
            stats.standby_total_mb, stats.free_phys_mb, hf, risk_tag
        );
        set_text(hwnd, 101, &used_str);
        set_text(hwnd, 102, &legend_str);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    } else if let Some(stats) = base {
        G_USED_PERCENT = stats.used_percent;
        if IsWindowVisible(hwnd) == 0 {
            return;
        }
        let used_gb = stats.used_phys_mb as f64 / 1024.0;
        let total_gb = stats.total_phys_mb as f64 / 1024.0;
        let used_str = format!(
            "RAM Used: {:.1} / {:.1} GB ({}%)",
            used_gb, total_gb, stats.used_percent
        );
        let avail_str = format!("Available Physical Memory: {} MB", stats.avail_phys_mb);
        set_text(hwnd, 101, &used_str);
        set_text(hwnd, 102, &avail_str);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

unsafe fn update_stats_display(hwnd: HWND) {
    if let Ok(stats) = memory::get_extended_memory_stats() {
        apply_stats_to_dashboard(hwnd, Some(&stats), None);
    } else if let Ok(stats) = memory::get_memory_stats() {
        apply_stats_to_dashboard(hwnd, None, Some(&stats));
    }
}

unsafe fn update_top_processes(hwnd: HWND) {
    let top = get_top_memory_processes(5);

    for index in 0..5 {
        let name_id = 105 + index as i32;
        let mem_id = 115 + index as i32;
        let trim_btn_id = 601 + index as i32;
        let eco_btn_id = 701 + index as i32;
        if let Some(process) = top.get(index) {
            let name = process.name.chars().take(24).collect::<String>();
            set_text(hwnd, name_id, &name);
            set_text(hwnd, mem_id, &format!("{} MB", process.working_set_mb));
            ShowWindow(GetDlgItem(hwnd, trim_btn_id), SW_SHOW);
            ShowWindow(GetDlgItem(hwnd, eco_btn_id), SW_SHOW);
        } else {
            set_text(hwnd, name_id, "");
            set_text(hwnd, mem_id, "");
            ShowWindow(GetDlgItem(hwnd, trim_btn_id), SW_HIDE);
            ShowWindow(GetDlgItem(hwnd, eco_btn_id), SW_HIDE);
        }
    }

    if let Ok(mut cached) = TOP_PROCESSES.lock() {
        *cached = top;
    }
}

unsafe fn sync_global_hotkey(hwnd: HWND, enabled: bool) -> bool {
    UnregisterHotKey(hwnd, HOTKEY_ID);
    let ok1 =
        !enabled || RegisterHotKey(hwnd, HOTKEY_ID, MOD_ALT | MOD_CONTROL | MOD_NOREPEAT, 0x4D) != 0;
    UnregisterHotKey(hwnd, HOTKEY_HUD_ID);
    let ok2 = RegisterHotKey(hwnd, HOTKEY_HUD_ID, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 0x4F) != 0;
    ok1 && ok2
}

static CACHED_CONFIG: Mutex<Option<AppConfig>> = Mutex::new(None);
static LAST_AUTO_CLEAN: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_PERIODIC_CLEAN: Mutex<Option<Instant>> = Mutex::new(None);
static TOP_PROCESSES: Mutex<Vec<crate::core::process::ProcessMemUsage>> = Mutex::new(Vec::new());
static G_EXT_STATS: Mutex<Option<crate::core::memory::ExtendedMemoryStats>> = Mutex::new(None);
static G_TIMER_GUARD: Mutex<Option<crate::core::timer_res::TimerResolutionGuard>> =
    Mutex::new(None);
static G_IDLE_CLEANED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static G_PENDING_UPDATE: Mutex<Option<crate::core::updater::ReleaseInfo>> = Mutex::new(None);
static LAST_UPDATE_CHECK: Mutex<Option<Instant>> = Mutex::new(None);
static G_UPDATE_IN_PROGRESS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn trigger_update_check(hwnd: HWND, is_manual: bool) {
    let hwnd_val = hwnd as usize;
    if let Ok(mut lock) = LAST_UPDATE_CHECK.lock() {
        *lock = Some(Instant::now());
    }
    std::thread::spawn(move || {
        if !is_manual {
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        match crate::core::updater::check_for_update() {
            Ok(Some(info)) => {
                if let Ok(mut lock) = G_PENDING_UPDATE.lock() {
                    *lock = Some(info);
                }
                unsafe {
                    PostMessageW(hwnd_val as _, WM_UPDATE_CHECK_RESULT, 1, is_manual as _);
                }
            }
            Ok(None) => {
                if is_manual {
                    unsafe {
                        PostMessageW(hwnd_val as _, WM_UPDATE_CHECK_RESULT, 0, 1);
                    }
                }
            }
            Err(_e) => {
                if is_manual {
                    unsafe {
                        PostMessageW(hwnd_val as _, WM_UPDATE_CHECK_RESULT, 2, 1);
                    }
                }
            }
        }
    });
}

unsafe fn prompt_pending_update(hwnd: HWND) {
    if G_UPDATE_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }

    let pending = G_PENDING_UPDATE.lock().ok().and_then(|guard| guard.clone());
    if let Some(release) = pending {
        let install_mode = crate::core::updater::current_install_mode();
        let yes_desc = match install_mode {
            crate::core::updater::InstallMode::Portable => {
                "• Click [Yes] for instant in-place self-update & auto-restart."
            }
            crate::core::updater::InstallMode::Installed => {
                "• Click [Yes] for one-click silent update & auto-restart."
            }
        };
        let msg = format!(
            "A new version of MemClean is available!\n\n\
            Current version: v{}\n\
            Latest version: {}\n\n\
            Would you like to update automatically now?\n\n\
            {}\n\
            • Click [No] to view the release notes on GitHub.\n\
            • Click [Cancel] to update later.",
            env!("CARGO_PKG_VERSION"),
            release.tag_name,
            yes_desc
        );
        let title = format!("MemClean Update Available - {}", release.tag_name);
        let msg_w: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
        let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();

        let res = MessageBoxW(
            hwnd,
            msg_w.as_ptr(),
            title_w.as_ptr(),
            MB_YESNOCANCEL | MB_ICONINFORMATION,
        );

        if res == IDYES {
            if release.setup_download_url.is_some() || release.portable_download_url.is_some() {
                if G_UPDATE_IN_PROGRESS.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                let start_hidden = IsWindowVisible(hwnd) == 0;
                show_tray_notification(
                    hwnd,
                    "MemClean Update",
                    &format!("Downloading {} in background...", release.tag_name),
                );
                set_text(
                    hwnd,
                    103,
                    &format!("Status: Downloading update {}...", release.tag_name),
                );
                let hwnd_val = hwnd as usize;
                std::thread::spawn(move || {
                    match crate::core::updater::perform_one_click_update(&release) {
                        Ok(crate::core::updater::UpdateOutcome::PortableReplaced { exe_path }) => {
                            let path_w: Vec<u16> = exe_path
                                .to_string_lossy()
                                .encode_utf16()
                                .chain(std::iter::once(0))
                                .collect();
                            let params_w: Vec<u16> = if start_hidden {
                                "--minimized\0".encode_utf16().collect()
                            } else {
                                Vec::new()
                            };
                            let params_ptr = if params_w.is_empty() {
                                std::ptr::null()
                            } else {
                                params_w.as_ptr()
                            };
                            ShellExecuteW(
                                0 as _,
                                windows_sys::w!("open"),
                                path_w.as_ptr(),
                                params_ptr,
                                std::ptr::null(),
                                SW_SHOWNORMAL as i32,
                            );
                            PostMessageW(hwnd_val as _, WM_CLOSE, 0, 0);
                        }
                        Ok(crate::core::updater::UpdateOutcome::SilentInstallerReady {
                            installer_path,
                        }) => {
                            let path_w: Vec<u16> = installer_path
                                .to_string_lossy()
                                .encode_utf16()
                                .chain(std::iter::once(0))
                                .collect();
                            let args_w: Vec<u16> = crate::core::updater::SILENT_INSTALLER_ARGS
                                .encode_utf16()
                                .chain(std::iter::once(0))
                                .collect();
                            ShellExecuteW(
                                0 as _,
                                windows_sys::w!("open"),
                                path_w.as_ptr(),
                                args_w.as_ptr(),
                                std::ptr::null(),
                                SW_HIDE as i32,
                            );
                            PostMessageW(hwnd_val as _, WM_CLOSE, 0, 0);
                        }
                        Err(_) => {
                            G_UPDATE_IN_PROGRESS.store(false, std::sync::atomic::Ordering::SeqCst);
                            let url_w: Vec<u16> = release
                                .html_url
                                .encode_utf16()
                                .chain(std::iter::once(0))
                                .collect();
                            ShellExecuteW(
                                0 as _,
                                windows_sys::w!("open"),
                                url_w.as_ptr(),
                                std::ptr::null(),
                                std::ptr::null(),
                                SW_SHOWNORMAL as i32,
                            );
                        }
                    }
                });
            } else {
                let url_w: Vec<u16> = release
                    .html_url
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                ShellExecuteW(
                    0 as _,
                    windows_sys::w!("open"),
                    url_w.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOWNORMAL as i32,
                );
            }
        } else if res == IDNO {
            let url_w: Vec<u16> = release
                .html_url
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            ShellExecuteW(
                0 as _,
                windows_sys::w!("open"),
                url_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL as i32,
            );
        }
    }
}

fn with_config<R, F: FnOnce(&AppConfig) -> R>(f: F) -> R {
    let mut lock = CACHED_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = lock.get_or_insert_with(AppConfig::load);
    f(cfg)
}

fn get_config() -> AppConfig {
    with_config(|cfg| cfg.clone())
}

fn update_config<F: FnOnce(&mut AppConfig)>(f: F) {
    let mut lock = CACHED_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = lock.get_or_insert_with(AppConfig::load);
    f(cfg);
    let _ = cfg.save();
}

unsafe fn load_config_to_controls(hwnd: HWND) {
    let config = get_config();
    set_checked(hwnd, 301, config.policy.purge_standby);
    set_checked(hwnd, 302, config.policy.purge_low_priority_standby);
    set_checked(hwnd, 303, config.policy.flush_modified);
    set_checked(hwnd, 304, config.policy.trim_file_cache);
    set_checked(hwnd, 305, config.policy.trim_working_sets);
    set_checked(hwnd, 306, config.policy.game_guard_enabled);
    set_checked(hwnd, 307, config.triggers.auto_threshold_enabled);
    let thresh_label = format!(
        "Auto-optimize when RAM exceeds {}%",
        config.triggers.threshold_percent
    );
    set_text(hwnd, 307, &thresh_label);
}

unsafe fn save_config_from_controls(hwnd: HWND) {
    let purge_standby = is_checked(hwnd, 301);
    let purge_low_standby = is_checked(hwnd, 302);
    let flush_mod = is_checked(hwnd, 303);
    let trim_cache = is_checked(hwnd, 304);
    let trim_ws = is_checked(hwnd, 305);
    let game_guard = is_checked(hwnd, 306);
    let auto_thresh = is_checked(hwnd, 307);

    update_config(|cfg| {
        cfg.policy.purge_standby = purge_standby;
        cfg.policy.purge_low_priority_standby = purge_low_standby;
        cfg.policy.flush_modified = flush_mod;
        cfg.policy.trim_file_cache = trim_cache;
        cfg.policy.trim_working_sets = trim_ws;
        cfg.policy.game_guard_enabled = game_guard;
        cfg.triggers.auto_threshold_enabled = auto_thresh;
        cfg.policy.preset = crate::config::Preset::Custom;
    });
}

unsafe fn show_tray_notification(hwnd: HWND, title: &str, message: &str) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_UID;
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;

    let title_wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let msg_wide: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let copy_title_len = title_wide.len().min(nid.szInfoTitle.len());
    nid.szInfoTitle[..copy_title_len].copy_from_slice(&title_wide[..copy_title_len]);
    let copy_msg_len = msg_wide.len().min(nid.szInfo.len());
    nid.szInfo[..copy_msg_len].copy_from_slice(&msg_wide[..copy_msg_len]);

    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

/// Updates the dynamic system tray icon and tooltip using already-queried memory stats.
unsafe fn update_tray_icon_with_stats(
    hwnd: HWND,
    cur_percent: u32,
    standby_mb: u64,
    force_refresh: bool,
) {
    let cur_res = crate::core::timer_res::TimerResolutionGuard::get_current_resolution_ms();
    let res_tenths = (cur_res * 10.0).round() as u32;

    let percent_changed = G_LAST_TRAY_PERCENT != Some(cur_percent);
    let tooltip_changed = percent_changed
        || G_LAST_TRAY_STANDBY_MB != Some(standby_mb)
        || G_LAST_TRAY_RES_TENTHS != Some(res_tenths);

    if !force_refresh && !tooltip_changed {
        return;
    }

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_UID;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.uFlags = NIF_MESSAGE | NIF_TIP;

    let tip = format!("{}\0", format_tray_tooltip(cur_percent, standby_mb, cur_res));
    let tip_wide: Vec<u16> = tip.encode_utf16().collect();
    let copy_len = tip_wide.len().min(nid.szTip.len());
    nid.szTip[..copy_len].copy_from_slice(&tip_wide[..copy_len]);

    let mut new_icon: HICON = std::ptr::null_mut();
    if force_refresh || percent_changed {
        new_icon = with_config(|cfg| create_percent_icon_with_config(cur_percent, &cfg.tray));
        nid.hIcon = new_icon;
        nid.uFlags |= NIF_ICON;
    }

    if Shell_NotifyIconW(NIM_MODIFY, &nid) == 0 {
        if new_icon.is_null() {
            new_icon = with_config(|cfg| create_percent_icon_with_config(cur_percent, &cfg.tray));
        }
        nid.hIcon = new_icon;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        Shell_NotifyIconW(NIM_ADD, &nid);
    }

    G_LAST_TRAY_PERCENT = Some(cur_percent);
    G_LAST_TRAY_STANDBY_MB = Some(standby_mb);
    G_LAST_TRAY_RES_TENTHS = Some(res_tenths);

    if !new_icon.is_null() {
        DestroyIcon(new_icon);
    }
}

unsafe fn update_tray_icon(hwnd: HWND, force_refresh: bool) {
    let stats = match memory::get_memory_stats() {
        Ok(s) => s,
        Err(_) => return,
    };
    let standby_mb = G_EXT_STATS
        .lock()
        .ok()
        .and_then(|lock| *lock)
        .map_or(0, |s| s.standby_total_mb);
    update_tray_icon_with_stats(hwnd, stats.used_percent, standby_mb, force_refresh);
}

pub fn run_tray_application() {
    run_application(false);
}

pub fn run_application(start_minimized: bool) {
    unsafe {
        let class_name = windows_sys::w!("MemCleanMainClass");
        let window_title = windows_sys::w!("MemClean - Memory Optimizer");

        let existing = FindWindowW(class_name, window_title);
        if !existing.is_null() {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }

        let hinstance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let mut app_icon = LoadIconW(hinstance, 1 as _);
        if app_icon.is_null() {
            app_icon = load_embedded_icon(32);
        }

        G_DPI = system_dpi();
        G_HOVER_ID = 0;

        G_BG_BRUSH = CreateSolidBrush(COLOR_BG);
        G_CARD_BRUSH = CreateSolidBrush(COLOR_CARD);
        G_SURFACE_BRUSH = CreateSolidBrush(COLOR_SURFACE);
        G_SURFACE_HOVER_BRUSH = CreateSolidBrush(COLOR_SURFACE_HOVER);
        G_SURFACE_PRESSED_BRUSH = CreateSolidBrush(COLOR_SURFACE_PRESSED);
        G_ACCENT_BRUSH = CreateSolidBrush(COLOR_ACCENT);
        G_ACCENT_HOVER_BRUSH = CreateSolidBrush(COLOR_ACCENT_HOVER);
        G_ACCENT_DARK_BRUSH = CreateSolidBrush(COLOR_ACCENT_DARK);
        G_BAR_STANDBY_BRUSH = CreateSolidBrush(COLOR_STANDBY);
        G_BAR_MODIFIED_BRUSH = CreateSolidBrush(COLOR_WARNING);
        G_BAR_DANGER_BRUSH = CreateSolidBrush(COLOR_DANGER);
        G_BORDER_PEN = CreatePen(PS_SOLID as i32, 1, COLOR_BORDER);
        G_BORDER_HOVER_PEN = CreatePen(PS_SOLID as i32, 1, COLOR_BORDER_HOVER);
        G_DIVIDER_PEN = CreatePen(PS_SOLID as i32, 1, COLOR_DIVIDER);
        G_ACCENT_PEN = CreatePen(PS_SOLID as i32, 1, COLOR_ACCENT);
        G_ACCENT_HOVER_PEN = CreatePen(PS_SOLID as i32, 1, COLOR_ACCENT_HOVER);
        G_ACCENT_DARK_PEN = CreatePen(PS_SOLID as i32, 1, COLOR_ACCENT_DARK);
        G_CHECK_PEN = CreatePen(PS_SOLID as i32, scale_px(2, G_DPI).max(1), 0x00FFFFFF);
        G_LOGO_ICON_24 = load_embedded_icon(32);

        let mk_font = |pt: i32, weight: i32| -> HFONT {
            CreateFontW(
                scale_px(-pt, G_DPI),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                windows_sys::w!("Segoe UI"),
            )
        };
        G_FONT_UI = mk_font(13, 400);
        G_FONT_BOLD = mk_font(13, 600);
        G_FONT_SUBHEADER = mk_font(11, 700);
        G_FONT_DESC = mk_font(11, 400);
        G_FONT_BADGE = mk_font(10, 700);
        G_FONT_STATS = mk_font(16, 700);

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(main_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: app_icon,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: G_BG_BRUSH,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name,
        };
        RegisterClassW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let client_w = s(440);
        let client_h = s(636);
        let mut adj = RECT {
            left: 0,
            top: 0,
            right: client_w,
            bottom: client_h,
        };
        AdjustWindowRectEx(&mut adj, style, 0, 0);
        let width = adj.right - adj.left;
        let height = adj.bottom - adj.top;

        let mut work_area: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work_area as *mut _ as _, 0);
        let work_w = work_area.right - work_area.left;
        let work_h = work_area.bottom - work_area.top;
        let x = work_area.left + ((work_w - width) / 2).max(0);
        let y = work_area.top + ((work_h - height) / 2).max(0);

        let hwnd = CreateWindowExW(
            0,
            class_name,
            window_title,
            style,
            x,
            y,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null_mut(),
        );

        if hwnd.is_null() {
            return;
        }

        G_DPI = dpi_for_window(hwnd);
        apply_dark_titlebar(hwnd);

        G_SMALL_ICON = load_embedded_icon(16);
        G_BIG_ICON = load_embedded_icon(32);
        if !G_SMALL_ICON.is_null() {
            SendMessageW(hwnd, WM_SETICON, 0 as _, G_SMALL_ICON as _);
        } else if !app_icon.is_null() {
            SendMessageW(hwnd, WM_SETICON, 0 as _, app_icon as _);
        }
        if !G_BIG_ICON.is_null() {
            SendMessageW(hwnd, WM_SETICON, 1 as _, G_BIG_ICON as _);
        } else if !app_icon.is_null() {
            SendMessageW(hwnd, WM_SETICON, 1 as _, app_icon as _);
        }

        let create_ctrl = |class: *const u16,
                           text: *const u16,
                           ctrl_style: u32,
                           cx: i32,
                           cy: i32,
                           cw: i32,
                           ch: i32,
                           id: i32,
                           font: HFONT|
         -> HWND {
            let ctrl = CreateWindowExW(
                0,
                class,
                text,
                WS_CHILD | WS_VISIBLE | ctrl_style,
                s(cx),
                s(cy),
                s(cw),
                s(ch),
                hwnd,
                id as _,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if !ctrl.is_null() && !font.is_null() {
                SendMessageW(ctrl, WM_SETFONT, font as WPARAM, 1);
            }
            ctrl
        };

        // Card 1: Telemetry stats labels (inside y=12..152)
        create_ctrl(
            windows_sys::w!("STATIC"),
            windows_sys::w!("RAM Used: Calculating..."),
            0,
            26,
            46,
            388,
            22,
            101,
            G_FONT_STATS,
        );
        create_ctrl(
            windows_sys::w!("STATIC"),
            windows_sys::w!("Standby: — · Free: —"),
            0,
            26,
            106,
            388,
            18,
            102,
            G_FONT_DESC,
        );
        create_ctrl(
            windows_sys::w!("STATIC"),
            windows_sys::w!("Status: Ready"),
            0,
            26,
            126,
            388,
            18,
            103,
            G_FONT_DESC,
        );

        // Action Ribbon (y=162..196, x=14..426)
        create_ctrl(
            windows_sys::w!("BUTTON"),
            windows_sys::w!("Optimize All"),
            WS_TABSTOP | BS_OWNERDRAW as u32,
            14,
            162,
            154,
            34,
            201,
            G_FONT_BOLD,
        );
        create_ctrl(
            windows_sys::w!("BUTTON"),
            windows_sys::w!("Purge Standby"),
            WS_TABSTOP | BS_OWNERDRAW as u32,
            176,
            162,
            121,
            34,
            202,
            G_FONT_UI,
        );
        create_ctrl(
            windows_sys::w!("BUTTON"),
            windows_sys::w!("Combine Pages"),
            WS_TABSTOP | BS_OWNERDRAW as u32,
            305,
            162,
            121,
            34,
            203,
            G_FONT_UI,
        );

        // Card 2: Top 5 RAM Consumers rows (y=242, 268, 294, 320, 346 — spacious 26px pitch, 22px buttons -> 4px gap!)
        for idx in 0..5 {
            let row_y = 242 + idx * 26;
            let initial_name = if idx == 0 {
                windows_sys::w!("Loading...")
            } else {
                windows_sys::w!("")
            };
            create_ctrl(
                windows_sys::w!("STATIC"),
                initial_name,
                0,
                26,
                row_y + 2,
                198,
                20,
                105 + idx,
                G_FONT_UI,
            );
            create_ctrl(
                windows_sys::w!("STATIC"),
                windows_sys::w!(""),
                SS_RIGHT,
                226,
                row_y + 2,
                82,
                20,
                115 + idx,
                G_FONT_BOLD,
            );
            create_ctrl(
                windows_sys::w!("BUTTON"),
                windows_sys::w!("Trim"),
                WS_TABSTOP | BS_OWNERDRAW as u32,
                316,
                row_y,
                46,
                22,
                601 + idx,
                G_FONT_DESC,
            );
            create_ctrl(
                windows_sys::w!("BUTTON"),
                windows_sys::w!("Eco"),
                WS_TABSTOP | BS_OWNERDRAW as u32,
                368,
                row_y,
                46,
                22,
                701 + idx,
                G_FONT_DESC,
            );
        }

        // Card 3: Optimization Pipeline — 7 dark owner-drawn checkbox rows (auto-save on click!)
        let policy_labels: [(i32, *const u16); 7] = [
            (301, windows_sys::w!("Purge Standby Page List")),
            (302, windows_sys::w!("Low-Priority Standby Purge")),
            (303, windows_sys::w!("Flush Modified Page List")),
            (304, windows_sys::w!("Trim System File Cache")),
            (305, windows_sys::w!("Trim Background Working Sets")),
            (306, windows_sys::w!("Enable Game & Foreground Shield")),
            (307, windows_sys::w!("Auto-optimize when RAM exceeds 80%")),
        ];
        for (idx, &(ctrl_id, label)) in policy_labels.iter().enumerate() {
            create_ctrl(
                windows_sys::w!("BUTTON"),
                label,
                WS_TABSTOP | BS_OWNERDRAW as u32,
                24,
                419 + (idx as i32) * 23,
                392,
                22,
                ctrl_id,
                G_FONT_UI,
            );
        }

        // Footer action buttons (y=592..624, x=14..426)
        create_ctrl(
            windows_sys::w!("BUTTON"),
            windows_sys::w!("Settings..."),
            WS_TABSTOP | BS_OWNERDRAW as u32,
            14,
            592,
            132,
            32,
            401,
            G_FONT_UI,
        );
        create_ctrl(
            windows_sys::w!("BUTTON"),
            windows_sys::w!("Minimize to Tray"),
            WS_TABSTOP | BS_OWNERDRAW as u32,
            154,
            592,
            136,
            32,
            402,
            G_FONT_UI,
        );
        create_ctrl(
            windows_sys::w!("BUTTON"),
            windows_sys::w!("Exit"),
            WS_TABSTOP | BS_OWNERDRAW as u32,
            298,
            592,
            128,
            32,
            403,
            G_FONT_UI,
        );

        load_config_to_controls(hwnd);
        update_stats_display(hwnd);
        update_top_processes(hwnd);

        WM_TASKBAR_CREATED = RegisterWindowMessageW(windows_sys::w!("TaskbarCreated"));

        let stats = memory::get_memory_stats().unwrap_or(memory::MemoryStats {
            total_phys_mb: 0,
            avail_phys_mb: 0,
            used_phys_mb: 0,
            used_percent: 50,
        });

        let config = get_config();
        let hicon = create_percent_icon_with_config(stats.used_percent, &config.tray);
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_ICON_UID;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_INFO;
        nid.uCallbackMessage = WM_TRAYICON;
        nid.hIcon = hicon;
        nid.dwInfoFlags = NIIF_INFO;

        let cur_res = crate::core::timer_res::TimerResolutionGuard::get_current_resolution_ms();
        let standby_mb = G_EXT_STATS
            .lock()
            .ok()
            .and_then(|lock| *lock)
            .map_or(0, |s| s.standby_total_mb);
        let tip = format!(
            "{}\0",
            format_tray_tooltip(stats.used_percent, standby_mb, cur_res)
        );
        let tip_wide: Vec<u16> = tip.encode_utf16().collect();
        let copy_len = tip_wide.len().min(nid.szTip.len());
        nid.szTip[..copy_len].copy_from_slice(&tip_wide[..copy_len]);

        let title = "MemClean Active\0";
        let title_wide: Vec<u16> = title.encode_utf16().collect();
        let copy_title_len = title_wide.len().min(nid.szInfoTitle.len());
        nid.szInfoTitle[..copy_title_len].copy_from_slice(&title_wide[..copy_title_len]);

        let info = "MemClean is running. Click icon to show or right-click to optimize.\0";
        let info_wide: Vec<u16> = info.encode_utf16().collect();
        let copy_info_len = info_wide.len().min(nid.szInfo.len());
        nid.szInfo[..copy_info_len].copy_from_slice(&info_wide[..copy_info_len]);

        Shell_NotifyIconW(NIM_ADD, &nid);
        DestroyIcon(hicon);
        G_LAST_TRAY_PERCENT = Some(stats.used_percent);

        if !start_minimized {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }

        // Restore Gaming HUD automatically on startup if user enabled it
        if config.general.gaming_hud_enabled {
            crate::ui::hud::show_hud();
        }

        let interval_ms = config.general.tray_update_interval_sec.clamp(1, 10) * 1000;
        SetTimer(hwnd, TIMER_ID, interval_ms, None);
        SetTimer(hwnd, PROCESS_TIMER_ID, 5000, None);
        if let Ok(mut lock) = LAST_PERIODIC_CLEAN.lock() {
            *lock = Some(Instant::now());
        }
        if let Ok(mut lock) = LAST_AUTO_CLEAN.lock() {
            *lock = Some(Instant::now());
        }

        if !sync_global_hotkey(hwnd, config.general.global_hotkey_enabled) {
            set_text(hwnd, 103, "Status: Ctrl+Alt+M is already in use.");
        } else if !crate::core::privileges::is_elevated() {
            set_text(
                hwnd,
                103,
                "Status: Ready (Standard User — Standby/Combine need Admin).",
            );
        }
        if config.updates.check_on_startup {
            trigger_update_check(hwnd, false);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }

        let mut del_nid: NOTIFYICONDATAW = std::mem::zeroed();
        del_nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        del_nid.hWnd = hwnd;
        del_nid.uID = TRAY_ICON_UID;
        Shell_NotifyIconW(NIM_DELETE, &del_nid);
    }
}

unsafe fn draw_policy_checkbox_row(
    hdc: HDC,
    rc: &RECT,
    ctrl_hwnd: HWND,
    ctrl_id: i32,
    is_hover: bool,
) {
    let checked = is_checked(std::ptr::null_mut(), ctrl_id);
    let is_admin = crate::core::privileges::is_elevated();
    let needs_admin = matches!(ctrl_id, 301 | 302 | 303 | 304) && !is_admin;

    // Row background (card bg or subtle hover surface)
    let bg_brush = if is_hover {
        G_SURFACE_HOVER_BRUSH
    } else {
        G_CARD_BRUSH
    };
    let null_pen = GetStockObject(NULL_PEN as i32);
    let old_brush = SelectObject(hdc, bg_brush);
    let old_pen = SelectObject(hdc, null_pen);
    if is_hover {
        RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, s(5), s(5));
    } else {
        FillRect(hdc, rc, G_CARD_BRUSH);
    }

    // Custom 14x14 rounded checkbox square
    let box_sz = s(14);
    let box_x = rc.left + s(6);
    let box_y = rc.top + (rc.bottom - rc.top - box_sz) / 2;
    let box_brush = if checked {
        G_ACCENT_BRUSH
    } else {
        G_SURFACE_BRUSH
    };
    let box_pen = if checked {
        G_ACCENT_PEN
    } else if is_hover {
        G_BORDER_HOVER_PEN
    } else {
        G_BORDER_PEN
    };
    SelectObject(hdc, box_brush);
    SelectObject(hdc, box_pen);
    RoundRect(
        hdc,
        box_x,
        box_y,
        box_x + box_sz,
        box_y + box_sz,
        s(4),
        s(4),
    );

    // Crisp vector checkmark inside checked box
    if checked {
        SelectObject(hdc, G_CHECK_PEN);
        let x1 = box_x + s(3);
        let y1 = box_y + s(7);
        let x2 = box_x + s(6);
        let y2 = box_y + s(10);
        let x3 = box_x + s(11);
        let y3 = box_y + s(4);
        MoveToEx(hdc, x1, y1, std::ptr::null_mut());
        LineTo(hdc, x2, y2);
        LineTo(hdc, x3, y3);
    }

    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);

    // Label text read directly from control so dynamic threshold (ID 307) always matches
    let mut text_buf = [0u16; 96];
    let len = GetWindowTextW(ctrl_hwnd, text_buf.as_mut_ptr(), text_buf.len() as i32);
    let right_limit = if needs_admin {
        rc.right - s(54)
    } else {
        rc.right - s(8)
    };
    SetBkMode(hdc, TRANSPARENT as i32);
    let old_font = SelectObject(hdc, G_FONT_UI);
    SetTextColor(
        hdc,
        if checked {
            COLOR_TEXT_PRIMARY
        } else {
            COLOR_TEXT_SECONDARY
        },
    );
    let mut txt_rc = RECT {
        left: box_x + box_sz + s(9),
        top: rc.top,
        right: right_limit,
        bottom: rc.bottom,
    };
    if len > 0 {
        DrawTextW(
            hdc,
            text_buf.as_ptr(),
            len,
            &mut txt_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
    }

    if needs_admin {
        SelectObject(hdc, G_FONT_BADGE);
        SetTextColor(hdc, COLOR_WARNING);
        let mut pill_rc = RECT {
            left: rc.right - s(48),
            top: rc.top,
            right: rc.right - s(6),
            bottom: rc.bottom,
        };
        DrawTextW(
            hdc,
            windows_sys::w!("ADMIN"),
            -1,
            &mut pill_rc,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }

    SelectObject(hdc, old_font);
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if WM_TASKBAR_CREATED != 0 && msg == WM_TASKBAR_CREATED {
        G_LAST_TRAY_PERCENT = None;
        update_tray_icon(hwnd, true);
        return 0;
    }
    match msg {
        WM_TRAYICON => {
            let event = lparam as u32;
            if event == WM_RBUTTONUP {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                SetForegroundWindow(hwnd);
                show_tray_menu(hwnd, pt.x, pt.y);
            } else if event == WM_LBUTTONDBLCLK {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
                update_stats_display(hwnd);
                update_top_processes(hwnd);
            } else if event == WM_LBUTTONUP {
                let click_action = with_config(|cfg| cfg.tray.click_action.clone());
                if click_action == TrayClickAction::QuickOptimize {
                    let cfg = get_config();
                    let before = memory::get_memory_stats()
                        .map(|s| s.avail_phys_mb)
                        .unwrap_or(0);
                    let _ = cleaner::perform_clean(&cfg, false);
                    let after = memory::get_memory_stats()
                        .map(|s| s.avail_phys_mb)
                        .unwrap_or(0);
                    let freed = after.saturating_sub(before);
                    show_tray_notification(
                        hwnd,
                        "MemClean Optimization",
                        &format!("Freed {} MB physical RAM.", freed),
                    );
                    update_stats_display(hwnd);
                    update_tray_icon(hwnd, true);
                } else if IsWindowVisible(hwnd) != 0 {
                    ShowWindow(hwnd, SW_HIDE);
                } else {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                    update_stats_display(hwnd);
                    update_top_processes(hwnd);
                }
            } else if event == NIN_BALLOONUSERCLICK {
                prompt_pending_update(hwnd);
            }
            0
        }
        WM_UPDATE_CHECK_RESULT => {
            let status = wparam as u32;
            let is_manual = lparam != 0;
            if status == 1 {
                let tag = G_PENDING_UPDATE
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|r| r.tag_name.clone()))
                    .unwrap_or_else(|| "new version".to_string());
                show_tray_notification(
                    hwnd,
                    "MemClean Update Available",
                    &format!(
                        "Version {} is available! Click this notification to update.",
                        tag
                    ),
                );
                set_text(hwnd, 103, &format!("Status: Update available ({}).", tag));
                if is_manual {
                    prompt_pending_update(hwnd);
                }
            } else if status == 0 {
                if is_manual {
                    show_tray_notification(
                        hwnd,
                        "MemClean",
                        &format!(
                            "You are running the latest version (v{}).",
                            env!("CARGO_PKG_VERSION")
                        ),
                    );
                    set_text(hwnd, 103, "Status: MemClean is up to date.");
                }
            } else if status == 2 && is_manual {
                show_tray_notification(
                    hwnd,
                    "MemClean Update Check",
                    "Could not reach GitHub Releases. Check your internet connection.",
                );
                set_text(hwnd, 103, "Status: Update check failed.");
            }
            0
        }
        WM_HOTKEY => {
            let hotkey_id = wparam as i32;
            if hotkey_id == HOTKEY_ID {
                let cfg = get_config();
                let before = memory::get_memory_stats()
                    .map(|s| s.avail_phys_mb)
                    .unwrap_or(0);
                let _ = cleaner::perform_clean(&cfg, false);
                let after = memory::get_memory_stats()
                    .map(|s| s.avail_phys_mb)
                    .unwrap_or(0);
                let freed = after.saturating_sub(before);
                let status = format!("Status: Hotkey optimized; freed {} MB.", freed);
                set_text(hwnd, 103, &status);
                show_tray_notification(
                    hwnd,
                    "MemClean Hotkey",
                    &format!("Freed {} MB RAM.", freed),
                );
                update_stats_display(hwnd);
                update_tray_icon(hwnd, true);
            } else if hotkey_id == HOTKEY_HUD_ID {
                crate::ui::hud::toggle_hud();
                let visible = crate::ui::hud::is_hud_visible();
                let msg = if visible {
                    "Gaming HUD Enabled (Ctrl+Shift+O to toggle)"
                } else {
                    "Gaming HUD Hidden"
                };
                set_text(hwnd, 103, &format!("Status: {}", msg));
            }
            0
        }
        WM_TIMER => {
            if wparam == PROCESS_TIMER_ID {
                if IsWindowVisible(hwnd) != 0 {
                    update_top_processes(hwnd);
                }
                return 0;
            }
            let ext_res = memory::get_extended_memory_stats().ok();
            let base_res = if ext_res.is_none() {
                memory::get_memory_stats().ok()
            } else {
                None
            };
            let (used_percent, avail_phys_mb, standby_mb) = if let Some(ref ext) = ext_res {
                (
                    ext.used_percent,
                    ext.total_phys_mb.saturating_sub(ext.used_phys_mb),
                    ext.standby_total_mb,
                )
            } else if let Some(ref base) = base_res {
                (base.used_percent, base.avail_phys_mb, 0)
            } else {
                return 0;
            };

            let (
                auto_clean_enabled,
                auto_threshold_enabled,
                threshold_percent,
                auto_timer_enabled,
                timer_seconds,
                islc_enabled,
                islc_standby_mb,
                islc_free_mb,
                idle_clean_enabled,
                idle_seconds,
                timer_mode,
                check_updates,
            ) = with_config(|cfg| {
                (
                    cfg.triggers.auto_clean_enabled,
                    cfg.triggers.auto_threshold_enabled,
                    cfg.triggers.threshold_percent,
                    cfg.triggers.auto_timer_enabled,
                    cfg.triggers.timer_seconds,
                    cfg.triggers.islc_enabled,
                    cfg.triggers.islc_standby_mb,
                    cfg.triggers.islc_free_mb,
                    cfg.triggers.idle_clean_enabled,
                    cfg.triggers.idle_seconds,
                    cfg.tuning.timer_mode_enum(),
                    cfg.updates.check_on_startup,
                )
            });

            let now = Instant::now();
            let mut force_refresh_after_clean = false;

            let can_auto_clean = {
                let lock = LAST_AUTO_CLEAN.lock().unwrap_or_else(|e| e.into_inner());
                lock.map_or(false, |last| now.duration_since(last).as_secs() >= 120)
            };
            let mut cleaned_this_tick = false;

            if auto_clean_enabled
                && auto_threshold_enabled
                && used_percent >= threshold_percent
                && can_auto_clean
            {
                let config = get_config();
                let before = avail_phys_mb;
                let _ = cleaner::perform_clean(&config, false);
                let freed = memory::get_memory_stats()
                    .map(|s| s.avail_phys_mb.saturating_sub(before))
                    .unwrap_or(0);
                if let Ok(mut lock) = LAST_AUTO_CLEAN.lock() {
                    *lock = Some(now);
                }
                cleaned_this_tick = true;
                force_refresh_after_clean = true;
                set_text(
                    hwnd,
                    103,
                    &format!(
                        "Status: Auto-cleaned (RAM {}% >= {}%): freed {} MB.",
                        used_percent, threshold_percent, freed
                    ),
                );
            }

            if auto_clean_enabled && auto_timer_enabled && !cleaned_this_tick {
                let sec = timer_seconds.max(60);
                let should_timer_clean = {
                    let lock = LAST_PERIODIC_CLEAN.lock().unwrap_or_else(|e| e.into_inner());
                    lock.map_or(false, |last| now.duration_since(last).as_secs() >= (sec as u64))
                };

                if should_timer_clean {
                    let config = get_config();
                    cleaner::perform_auto_clean(&config);
                    if let Ok(mut lock) = LAST_PERIODIC_CLEAN.lock() {
                        *lock = Some(now);
                    }
                    force_refresh_after_clean = true;
                    set_text(hwnd, 103, &format!("Status: Auto-cleaned (timer: {}s).", sec));
                }
            }

            if auto_clean_enabled && islc_enabled {
                if let Some(ref ext) = ext_res {
                    if crate::engine::islc::should_islc_purge(ext, islc_standby_mb, islc_free_mb) {
                        cleaner::purge_standby_only();
                        force_refresh_after_clean = true;
                        set_text(hwnd, 103, "Status: ISLC auto-purged standby list.");
                    }
                }
            }

            if auto_clean_enabled && idle_clean_enabled {
                let idle_sec = crate::engine::idle::get_user_idle_seconds();
                if idle_sec < 5 {
                    G_IDLE_CLEANED.store(false, std::sync::atomic::Ordering::Relaxed);
                } else if crate::engine::idle::should_idle_clean(
                    idle_seconds,
                    G_IDLE_CLEANED.load(std::sync::atomic::Ordering::Relaxed),
                ) {
                    let config = get_config();
                    let _ = cleaner::perform_clean(&config, false);
                    G_IDLE_CLEANED.store(true, std::sync::atomic::Ordering::Relaxed);
                    force_refresh_after_clean = true;
                    set_text(hwnd, 103, "Status: Auto-cleaned while idle.");
                }
            }

            if let Ok(mut guard_lock) = G_TIMER_GUARD.lock() {
                if guard_lock.is_none() {
                    let mut guard = crate::core::timer_res::TimerResolutionGuard::new();
                    let _ = guard.set_mode(timer_mode);
                    *guard_lock = Some(guard);
                } else if let Some(guard) = guard_lock.as_mut() {
                    if guard.current_mode() != timer_mode {
                        let _ = guard.set_mode(timer_mode);
                    }
                }
            }

            if check_updates {
                let should_check = {
                    let lock = LAST_UPDATE_CHECK.lock().unwrap_or_else(|e| e.into_inner());
                    lock.map_or(true, |last| now.duration_since(last).as_secs() >= 86400)
                };
                if should_check {
                    trigger_update_check(hwnd, false);
                }
            }

            if force_refresh_after_clean {
                update_stats_display(hwnd);
                update_tray_icon(hwnd, true);
            } else {
                apply_stats_to_dashboard(hwnd, ext_res.as_ref(), base_res.as_ref());
                update_tray_icon_with_stats(hwnd, used_percent, standby_mb, false);
            }
            0
        }
        WM_MOUSEMOVE => {
            let pt = POINT {
                x: (lparam & 0xFFFF) as i16 as i32,
                y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
            };
            let child = ChildWindowFromPoint(hwnd, pt);
            let new_hover = if !child.is_null() {
                GetDlgCtrlID(child)
            } else {
                0
            };
            if new_hover != G_HOVER_ID {
                let old = G_HOVER_ID;
                G_HOVER_ID = new_hover;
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
            let old = G_HOVER_ID;
            G_HOVER_ID = 0;
            if old != 0 {
                let btn = GetDlgItem(hwnd, old);
                if !btn.is_null() {
                    InvalidateRect(btn, std::ptr::null(), 1);
                }
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as u32;
            match id {
                // Instant auto-save when any dashboard pipeline policy checkbox is toggled!
                301..=307 => {
                    let ctrl_id = id as i32;
                    let next = !is_checked(hwnd, ctrl_id);
                    set_checked(hwnd, ctrl_id, next);
                    save_config_from_controls(hwnd);
                    set_text(hwnd, 103, "Status: Optimization policy saved.");
                }
                201 | 502 => {
                    if id == 201 {
                        save_config_from_controls(hwnd);
                    }
                    let before = memory::get_memory_stats()
                        .map(|s| s.avail_phys_mb)
                        .unwrap_or(0);
                    let config = get_config();
                    let _ = cleaner::perform_clean(&config, false);
                    let after = memory::get_memory_stats()
                        .map(|s| s.avail_phys_mb)
                        .unwrap_or(0);
                    let freed = after.saturating_sub(before);
                    let is_admin = crate::core::privileges::is_elevated();
                    let status_msg = if is_admin {
                        format!("Status: Optimized! Freed {} MB RAM.", freed)
                    } else {
                        format!(
                            "Status: Optimized! Freed {} MB RAM (Standby skipped — Admin needed).",
                            freed
                        )
                    };
                    set_text(hwnd, 103, &status_msg);
                    update_stats_display(hwnd);
                    update_tray_icon(hwnd, true);

                    if id == 502 {
                        show_tray_notification(
                            hwnd,
                            "MemClean Optimization",
                            &format!("Freed {} MB physical RAM.", freed),
                        );
                    }
                }
                202 | 503 => {
                    match crate::core::ntdll::purge_standby_list() {
                        Ok(()) => set_text(hwnd, 103, "Status: Standby list purged."),
                        Err(_) => {
                            if !crate::core::privileges::is_elevated() {
                                set_text(
                                    hwnd,
                                    103,
                                    "Status: Standby purge failed (Requires Administrator).",
                                );
                            } else {
                                set_text(hwnd, 103, "Status: Standby purge failed.");
                            }
                        }
                    }
                    update_stats_display(hwnd);
                    update_tray_icon(hwnd, true);
                }
                203 | 507 => {
                    match cleaner::combine_pages_only() {
                        Ok(c) => set_text(
                            hwnd,
                            103,
                            &format!(
                                "Status: Combined {} pages ({:.1} MB saved).",
                                c.pages_combined, c.mb_saved
                            ),
                        ),
                        Err(e) => {
                            if !crate::core::privileges::is_elevated() {
                                set_text(
                                    hwnd,
                                    103,
                                    "Status: Combine failed (Requires Administrator).",
                                );
                            } else {
                                set_text(hwnd, 103, &format!("Status: Combine failed: {}", e));
                            }
                        }
                    }
                    update_stats_display(hwnd);
                    update_tray_icon(hwnd, true);
                }
                508 => {
                    let cur_res =
                        crate::core::timer_res::TimerResolutionGuard::get_current_resolution_ms();
                    let target_mode = if cur_res <= 0.6 {
                        crate::core::timer_res::TimerResolutionMode::Default
                    } else {
                        crate::core::timer_res::TimerResolutionMode::HalfMs
                    };
                    if let Ok(mut guard_lock) = G_TIMER_GUARD.lock() {
                        if let Some(guard) = guard_lock.as_mut() {
                            let _ = guard.set_mode(target_mode);
                        }
                    }
                    let updated_res =
                        crate::core::timer_res::TimerResolutionGuard::get_current_resolution_ms();
                    set_text(
                        hwnd,
                        103,
                        &format!("Status: Timer resolution set to {:.3} ms.", updated_res),
                    );
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    update_tray_icon(hwnd, false);
                }
                509 => {
                    set_text(hwnd, 103, "Status: Checking for updates...");
                    trigger_update_check(hwnd, true);
                }
                401 | 506 => {
                    save_config_from_controls(hwnd);
                    let saved = crate::ui::dialog::show_settings_dialog(hwnd);
                    {
                        let mut lock = CACHED_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
                        *lock = Some(AppConfig::load());
                    }
                    load_config_to_controls(hwnd);
                    let cfg = get_config();
                    if !sync_global_hotkey(hwnd, cfg.general.global_hotkey_enabled) {
                        set_text(hwnd, 103, "Status: Ctrl+Alt+M is already in use.");
                    } else if saved {
                        set_text(hwnd, 103, "Status: Settings saved successfully.");
                    }
                    let interval_ms = cfg.general.tray_update_interval_sec.clamp(1, 10) * 1000;
                    SetTimer(hwnd, TIMER_ID, interval_ms, None);
                    update_stats_display(hwnd);
                    update_tray_icon(hwnd, true);
                }
                402 => {
                    ShowWindow(hwnd, SW_HIDE);
                }
                403 | 505 => {
                    DestroyWindow(hwnd);
                }
                501 => {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                    update_stats_display(hwnd);
                    update_top_processes(hwnd);
                }
                504 => {
                    match crate::core::ntdll::empty_system_working_sets() {
                        Ok(()) => set_text(hwnd, 103, "Status: Working sets emptied."),
                        Err(_) => {
                            if !crate::core::privileges::is_elevated() {
                                set_text(
                                    hwnd,
                                    103,
                                    "Status: Empty working sets failed (Requires Administrator).",
                                );
                            } else {
                                set_text(hwnd, 103, "Status: Empty working sets failed.");
                            }
                        }
                    }
                    update_stats_display(hwnd);
                }
                601..=605 => {
                    let index = (id - 601) as usize;
                    let proc_info = TOP_PROCESSES
                        .lock()
                        .ok()
                        .and_then(|processes| processes.get(index).cloned());
                    if let Some(p) = proc_info {
                        match crate::core::process::trim_process_working_set(p.pid) {
                            Ok(()) => set_text(
                                hwnd,
                                103,
                                &format!("Status: Trimmed {} (PID {}).", p.name, p.pid),
                            ),
                            Err(_) => set_text(
                                hwnd,
                                103,
                                &format!("Status: Could not trim {} (protected).", p.name),
                            ),
                        }
                        update_top_processes(hwnd);
                    }
                }
                701..=705 => {
                    let index = (id - 701) as usize;
                    let proc_info = TOP_PROCESSES
                        .lock()
                        .ok()
                        .and_then(|processes| processes.get(index).cloned());
                    if let Some(p) = proc_info {
                        match crate::core::process::set_process_eco_qos(p.pid, true) {
                            Ok(()) => set_text(
                                hwnd,
                                103,
                                &format!("Status: Enabled EcoQoS on {} (PID {}).", p.name, p.pid),
                            ),
                            Err(e) => set_text(
                                hwnd,
                                103,
                                &format!("Status: EcoQoS failed for {}: {}", p.name, e),
                            ),
                        }
                    }
                }
                _ => {}
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);

            let mut client_rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut client_rc);
            let w = (client_rc.right - client_rc.left).max(1);
            let h = (client_rc.bottom - client_rc.top).max(1);

            let mem_dc = ensure_backbuffer(hdc, w, h);
            FillRect(mem_dc, &client_rc, G_BG_BRUSH);

            // Card 1: Telemetry (14, 12, 426, 152)
            let old_brush = SelectObject(mem_dc, G_CARD_BRUSH);
            let old_pen = SelectObject(mem_dc, G_BORDER_PEN);
            RoundRect(mem_dc, s(14), s(12), s(426), s(152), s(12), s(12));

            SetBkMode(mem_dc, TRANSPARENT as i32);
            if !G_LOGO_ICON_24.is_null() {
                DrawIconEx(
                    mem_dc,
                    s(24),
                    s(20),
                    G_LOGO_ICON_24,
                    s(20),
                    s(20),
                    0,
                    std::ptr::null_mut(),
                    DI_NORMAL,
                );
            }

            // Disjoint header zones -> zero collision at any DPI or mode!
            let old_font = SelectObject(mem_dc, G_FONT_SUBHEADER);
            SetTextColor(mem_dc, COLOR_TEXT_SECONDARY);
            let mut h1_rc = RECT {
                left: s(50),
                top: s(22),
                right: s(238),
                bottom: s(38),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("PHYSICAL RAM TELEMETRY"),
                -1,
                &mut h1_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            let is_admin = crate::core::privileges::is_elevated();
            SelectObject(mem_dc, G_FONT_BADGE);
            SetTextColor(
                mem_dc,
                if is_admin {
                    COLOR_SUCCESS
                } else {
                    COLOR_WARNING
                },
            );
            let badge_txt = if is_admin {
                windows_sys::w!("● ADMIN")
            } else {
                windows_sys::w!("● STANDARD")
            };
            let mut badge_rc = RECT {
                left: s(238),
                top: s(22),
                right: s(324),
                bottom: s(38),
            };
            DrawTextW(
                mem_dc,
                badge_txt,
                -1,
                &mut badge_rc,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            let cur_res =
                crate::core::timer_res::TimerResolutionGuard::get_current_resolution_ms();
            SetTextColor(
                mem_dc,
                if cur_res <= 1.0 {
                    COLOR_SUCCESS
                } else {
                    COLOR_TEXT_MUTED
                },
            );
            let timer_str = format!("{:.3} ms\0", cur_res);
            let timer_wide: Vec<u16> = timer_str.encode_utf16().collect();
            let mut timer_rc = RECT {
                left: s(328),
                top: s(22),
                right: s(414),
                bottom: s(38),
            };
            DrawTextW(
                mem_dc,
                timer_wide.as_ptr(),
                -1,
                &mut timer_rc,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            // Multi-segment RAM progress bar track (x=26..414, y=73..81)
            let bar_l = s(26);
            let bar_r = s(414);
            let bar_t = s(73);
            let bar_b = s(81);
            let bar_w = bar_r - bar_l;
            let bar_rad = s(4);

            let null_pen = GetStockObject(NULL_PEN as i32);
            SelectObject(mem_dc, null_pen);
            SelectObject(mem_dc, G_SURFACE_BRUSH);
            RoundRect(mem_dc, bar_l, bar_t, bar_r, bar_b, bar_rad, bar_rad);

            let used_bar_brush = if G_USED_PERCENT > 85 {
                G_BAR_DANGER_BRUSH
            } else if G_USED_PERCENT > 75 {
                G_BAR_MODIFIED_BRUSH
            } else {
                G_ACCENT_BRUSH
            };

            let ext_stats = G_EXT_STATS.lock().ok().and_then(|lock| *lock);
            if let Some(ext) = ext_stats {
                let (in_use_w, standby_w, mod_w, _rem_w) = calculate_memory_bar_segments(
                    ext.total_phys_mb,
                    ext.used_phys_mb,
                    ext.standby_total_mb,
                    ext.modified_mb,
                    bar_w,
                );
                let mut cur_x = bar_l;
                if in_use_w > 0 {
                    SelectObject(mem_dc, used_bar_brush);
                    RoundRect(
                        mem_dc,
                        cur_x,
                        bar_t,
                        (cur_x + in_use_w).min(bar_r),
                        bar_b,
                        bar_rad,
                        bar_rad,
                    );
                    cur_x += in_use_w;
                }
                if standby_w > 0 && cur_x < bar_r {
                    SelectObject(mem_dc, G_BAR_STANDBY_BRUSH);
                    RoundRect(
                        mem_dc,
                        cur_x,
                        bar_t,
                        (cur_x + standby_w).min(bar_r),
                        bar_b,
                        bar_rad,
                        bar_rad,
                    );
                    cur_x += standby_w;
                }
                if mod_w > 0 && cur_x < bar_r {
                    SelectObject(mem_dc, G_BAR_MODIFIED_BRUSH);
                    RoundRect(
                        mem_dc,
                        cur_x,
                        bar_t,
                        (cur_x + mod_w).min(bar_r),
                        bar_b,
                        bar_rad,
                        bar_rad,
                    );
                }
            } else {
                let pct = G_USED_PERCENT.min(100);
                if pct > 0 {
                    SelectObject(mem_dc, used_bar_brush);
                    let fill_w = ((bar_w as u32 * pct) / 100) as i32;
                    RoundRect(
                        mem_dc,
                        bar_l,
                        bar_t,
                        bar_l + fill_w.max(s(6)),
                        bar_b,
                        bar_rad,
                        bar_rad,
                    );
                }
            }

            // Inline 4-swatch bar legend (y=86..102)
            SelectObject(mem_dc, G_FONT_DESC);
            SetTextColor(mem_dc, COLOR_TEXT_MUTED);
            let legend_items: [(i32, HBRUSH, *const u16); 4] = [
                (26, used_bar_brush, windows_sys::w!("In-Use")),
                (108, G_BAR_STANDBY_BRUSH, windows_sys::w!("Standby")),
                (198, G_BAR_MODIFIED_BRUSH, windows_sys::w!("Modified")),
                (292, G_SURFACE_BRUSH, windows_sys::w!("Free")),
            ];
            let dot_sz = s(7);
            let dot_y = s(91);
            for (lx, brush, label) in legend_items {
                SelectObject(mem_dc, brush);
                RoundRect(
                    mem_dc,
                    s(lx),
                    dot_y,
                    s(lx) + dot_sz,
                    dot_y + dot_sz,
                    dot_sz,
                    dot_sz,
                );
                let mut lrc = RECT {
                    left: s(lx) + dot_sz + s(5),
                    top: s(86),
                    right: s(lx) + s(78),
                    bottom: s(102),
                };
                DrawTextW(
                    mem_dc,
                    label,
                    -1,
                    &mut lrc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
            }

            // Card 2: Top 5 RAM Consumers (14, 206, 426, 374)
            SelectObject(mem_dc, G_CARD_BRUSH);
            SelectObject(mem_dc, G_BORDER_PEN);
            RoundRect(mem_dc, s(14), s(206), s(426), s(374), s(12), s(12));
            SelectObject(mem_dc, G_FONT_SUBHEADER);
            SetTextColor(mem_dc, COLOR_TEXT_SECONDARY);
            let mut top_hdr_rc = RECT {
                left: s(26),
                top: s(215),
                right: s(230),
                bottom: s(231),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("TOP 5 RAM CONSUMERS"),
                -1,
                &mut top_hdr_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(mem_dc, G_FONT_BADGE);
            SetTextColor(mem_dc, COLOR_TEXT_MUTED);
            let mut ws_hdr_rc = RECT {
                left: s(226),
                top: s(215),
                right: s(308),
                bottom: s(231),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("WORKING SET"),
                -1,
                &mut ws_hdr_rc,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(mem_dc, G_DIVIDER_PEN);
            MoveToEx(mem_dc, s(26), s(236), std::ptr::null_mut());
            LineTo(mem_dc, s(414), s(236));

            // Card 3: Optimization Pipeline (14, 384, 426, 584)
            SelectObject(mem_dc, G_CARD_BRUSH);
            SelectObject(mem_dc, G_BORDER_PEN);
            RoundRect(mem_dc, s(14), s(384), s(426), s(584), s(12), s(12));
            SelectObject(mem_dc, G_FONT_SUBHEADER);
            SetTextColor(mem_dc, COLOR_TEXT_SECONDARY);
            let mut pipe_hdr_rc = RECT {
                left: s(26),
                top: s(393),
                right: s(260),
                bottom: s(409),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("OPTIMIZATION PIPELINE"),
                -1,
                &mut pipe_hdr_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(mem_dc, G_FONT_BADGE);
            SetTextColor(mem_dc, COLOR_TEXT_MUTED);
            let mut save_hint_rc = RECT {
                left: s(290),
                top: s(393),
                right: s(414),
                bottom: s(409),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("AUTO-SAVES"),
                -1,
                &mut save_hint_rc,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(mem_dc, G_DIVIDER_PEN);
            MoveToEx(mem_dc, s(26), s(414), std::ptr::null_mut());
            LineTo(mem_dc, s(414), s(414));

            SelectObject(mem_dc, old_brush);
            SelectObject(mem_dc, old_pen);
            SelectObject(mem_dc, old_font);

            BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            SetBkMode(hdc, TRANSPARENT as i32);
            let ctrl_id = GetDlgCtrlID(lparam as HWND);
            if ctrl_id == 101 {
                SetTextColor(hdc, COLOR_TEXT_PRIMARY);
            } else if ctrl_id == 102 {
                SetTextColor(hdc, COLOR_TEXT_SECONDARY);
            } else if ctrl_id == 103 {
                SetTextColor(hdc, COLOR_TEXT_MUTED);
            } else if (115..=119).contains(&ctrl_id) {
                SetTextColor(hdc, COLOR_TEXT_SECONDARY);
            } else {
                SetTextColor(hdc, COLOR_TEXT_PRIMARY);
            }
            G_CARD_BRUSH as LRESULT
        }
        WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, COLOR_TEXT_PRIMARY);
            G_CARD_BRUSH as LRESULT
        }
        WM_CTLCOLORDLG => G_BG_BRUSH as LRESULT,
        WM_DRAWITEM => {
            let dis = &*(lparam as *const DRAWITEMSTRUCT);
            let ctrl_id = dis.CtlID as i32;
            let is_selected = (dis.itemState & ODS_SELECTED) != 0;
            let is_hover = ctrl_id == G_HOVER_ID;

            if (301..=307).contains(&ctrl_id) {
                draw_policy_checkbox_row(dis.hDC, &dis.rcItem, dis.hwndItem, ctrl_id, is_hover);
                return 1;
            }

            if ctrl_id == 201 {
                // Primary CTA: Electric Violet (#8B7CFF)
                let (brush, pen) = if is_selected {
                    (G_ACCENT_DARK_BRUSH, G_ACCENT_DARK_PEN)
                } else if is_hover {
                    (G_ACCENT_HOVER_BRUSH, G_ACCENT_HOVER_PEN)
                } else {
                    (G_ACCENT_BRUSH, G_ACCENT_PEN)
                };
                let old_brush = SelectObject(dis.hDC, brush);
                let old_pen = SelectObject(dis.hDC, pen);
                RoundRect(
                    dis.hDC,
                    dis.rcItem.left,
                    dis.rcItem.top,
                    dis.rcItem.right,
                    dis.rcItem.bottom,
                    s(8),
                    s(8),
                );
                SelectObject(dis.hDC, old_pen);
                SelectObject(dis.hDC, old_brush);

                SetBkMode(dis.hDC, TRANSPARENT as i32);
                SetTextColor(dis.hDC, 0x00FFFFFF);
                let old_font = SelectObject(dis.hDC, G_FONT_BOLD);
                let mut rc = dis.rcItem;
                DrawTextW(
                    dis.hDC,
                    windows_sys::w!("⚡ Optimize All"),
                    -1,
                    &mut rc,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                SelectObject(dis.hDC, old_font);
                1
            } else if ctrl_id == 202
                || ctrl_id == 203
                || (401..=403).contains(&ctrl_id)
                || (601..=605).contains(&ctrl_id)
                || (701..=705).contains(&ctrl_id)
            {
                let is_small_pill = (601..=605).contains(&ctrl_id) || (701..=705).contains(&ctrl_id);
                let (brush, pen) = if is_selected {
                    (G_SURFACE_PRESSED_BRUSH, G_BORDER_HOVER_PEN)
                } else if is_hover {
                    (G_SURFACE_HOVER_BRUSH, G_BORDER_HOVER_PEN)
                } else if is_small_pill {
                    (G_SURFACE_BRUSH, G_BORDER_PEN)
                } else {
                    (G_CARD_BRUSH, G_BORDER_PEN)
                };
                let radius = if is_small_pill { s(5) } else { s(8) };
                let old_brush = SelectObject(dis.hDC, brush);
                let old_pen = SelectObject(dis.hDC, pen);
                RoundRect(
                    dis.hDC,
                    dis.rcItem.left,
                    dis.rcItem.top,
                    dis.rcItem.right,
                    dis.rcItem.bottom,
                    radius,
                    radius,
                );
                SelectObject(dis.hDC, old_pen);
                SelectObject(dis.hDC, old_brush);

                SetBkMode(dis.hDC, TRANSPARENT as i32);
                SetTextColor(
                    dis.hDC,
                    if is_hover {
                        COLOR_TEXT_PRIMARY
                    } else if is_small_pill {
                        COLOR_TEXT_PRIMARY
                    } else {
                        COLOR_TEXT_SECONDARY
                    },
                );
                let old_font = SelectObject(
                    dis.hDC,
                    if is_small_pill { G_FONT_DESC } else { G_FONT_BOLD },
                );
                let text = match ctrl_id {
                    202 => windows_sys::w!("Purge Standby"),
                    203 => windows_sys::w!("Combine Pages"),
                    401 => windows_sys::w!("⚙ Settings..."),
                    402 => windows_sys::w!("Minimize to Tray"),
                    403 => windows_sys::w!("Exit"),
                    601..=605 => windows_sys::w!("Trim"),
                    701..=705 => windows_sys::w!("Eco"),
                    _ => windows_sys::w!(""),
                };
                let mut rc = dis.rcItem;
                DrawTextW(
                    dis.hDC,
                    text,
                    -1,
                    &mut rc,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                SelectObject(dis.hDC, old_font);
                1
            } else {
                0
            }
        }
        WM_SYSCOMMAND => {
            let cmd = (wparam & 0xFFF0) as u32;
            if cmd == SC_MINIMIZE {
                ShowWindow(hwnd, SW_HIDE);
                0
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_DESTROY => {
            UnregisterHotKey(hwnd, HOTKEY_ID);
            UnregisterHotKey(hwnd, HOTKEY_HUD_ID);
            release_backbuffer();
            macro_rules! del_gdi {
                ($obj:ident) => {
                    if !$obj.is_null() {
                        DeleteObject($obj as _);
                        $obj = std::ptr::null_mut();
                    }
                };
            }
            del_gdi!(G_BG_BRUSH);
            del_gdi!(G_CARD_BRUSH);
            del_gdi!(G_SURFACE_BRUSH);
            del_gdi!(G_SURFACE_HOVER_BRUSH);
            del_gdi!(G_SURFACE_PRESSED_BRUSH);
            del_gdi!(G_ACCENT_BRUSH);
            del_gdi!(G_ACCENT_HOVER_BRUSH);
            del_gdi!(G_ACCENT_DARK_BRUSH);
            del_gdi!(G_BAR_STANDBY_BRUSH);
            del_gdi!(G_BAR_MODIFIED_BRUSH);
            del_gdi!(G_BAR_DANGER_BRUSH);
            del_gdi!(G_BORDER_PEN);
            del_gdi!(G_BORDER_HOVER_PEN);
            del_gdi!(G_DIVIDER_PEN);
            del_gdi!(G_ACCENT_PEN);
            del_gdi!(G_ACCENT_HOVER_PEN);
            del_gdi!(G_ACCENT_DARK_PEN);
            del_gdi!(G_CHECK_PEN);
            del_gdi!(G_FONT_UI);
            del_gdi!(G_FONT_BOLD);
            del_gdi!(G_FONT_SUBHEADER);
            del_gdi!(G_FONT_DESC);
            del_gdi!(G_FONT_BADGE);
            del_gdi!(G_FONT_STATS);
            if !G_LOGO_ICON_24.is_null() {
                DestroyIcon(G_LOGO_ICON_24);
                G_LOGO_ICON_24 = std::ptr::null_mut();
            }
            if !G_SMALL_ICON.is_null() {
                DestroyIcon(G_SMALL_ICON);
                G_SMALL_ICON = std::ptr::null_mut();
            }
            if !G_BIG_ICON.is_null() {
                DestroyIcon(G_BIG_ICON);
                G_BIG_ICON = std::ptr::null_mut();
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_tray_menu(hwnd: HWND, x: i32, y: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, MF_SEPARATOR, MF_STRING,
    };

    let menu = CreatePopupMenu();
    AppendMenuW(menu, MF_STRING, 501, windows_sys::w!("Open MemClean"));
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    AppendMenuW(menu, MF_STRING, 502, windows_sys::w!("Quick Optimize"));
    AppendMenuW(menu, MF_STRING, 503, windows_sys::w!("Purge Standby List"));
    AppendMenuW(menu, MF_STRING, 504, windows_sys::w!("Empty Working Sets"));
    AppendMenuW(menu, MF_STRING, 507, windows_sys::w!("Combine Duplicate Pages"));
    AppendMenuW(
        menu,
        MF_STRING,
        508,
        windows_sys::w!("Toggle 0.5ms Timer Resolution"),
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    AppendMenuW(menu, MF_STRING, 509, windows_sys::w!("Check for Updates..."));
    AppendMenuW(menu, MF_STRING, 506, windows_sys::w!("Settings..."));
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    AppendMenuW(menu, MF_STRING, 505, windows_sys::w!("Exit"));

    TrackPopupMenu(
        menu,
        TPM_RIGHTALIGN | TPM_BOTTOMALIGN,
        x,
        y,
        0,
        hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_icon_not_null() {
        use crate::config::{TrayColorMode, TrayConfig, TrayStyle};
        let cfg = TrayConfig::default();
        let icon = create_percent_icon_with_config(42, &cfg);
        assert!(!icon.is_null());

        let capsule_cfg = TrayConfig {
            style: TrayStyle::Capsule,
            color_mode: TrayColorMode::Dynamic,
            click_action: TrayClickAction::OpenDashboard,
        };
        let icon_capsule = create_percent_icon_with_config(88, &capsule_cfg);
        assert!(!icon_capsule.is_null());

        let mono_cfg = TrayConfig {
            style: TrayStyle::Floating,
            color_mode: TrayColorMode::Monochrome,
            click_action: TrayClickAction::OpenDashboard,
        };
        let icon_mono = create_percent_icon_with_config(72, &mono_cfg);
        assert!(!icon_mono.is_null());

        unsafe {
            DestroyIcon(icon);
            DestroyIcon(icon_capsule);
            DestroyIcon(icon_mono);
        }
    }

    #[test]
    fn test_load_embedded_icon_frames() {
        let icon16 = load_embedded_icon(16);
        assert!(!icon16.is_null());
        let icon32 = load_embedded_icon(32);
        assert!(!icon32.is_null());
        let icon48 = load_embedded_icon(48);
        assert!(!icon48.is_null());
        unsafe {
            DestroyIcon(icon16);
            DestroyIcon(icon32);
            DestroyIcon(icon48);
        }
    }

    #[test]
    fn test_calculate_memory_bar_segments() {
        let (in_use, standby, mod_w, rem) =
            calculate_memory_bar_segments(16384, 8192, 4096, 1024, 340);
        assert_eq!(in_use, 170);
        assert_eq!(standby, 85);
        assert_eq!(mod_w, 21);
        assert!(rem > 0);
        assert_eq!(in_use + standby + mod_w + rem, 340);
    }

    #[test]
    fn test_format_tray_tooltip() {
        let tip = format_tray_tooltip(57, 4096, 0.5);
        assert_eq!(tip, "MemClean: 57% | Standby: 4096MB | Timer: 0.5ms");
    }
}
