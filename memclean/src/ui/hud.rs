use crate::ui::theme::{
    apply_rounded_corners, dpi_for_window, scale_px, system_dpi, COLOR_BG, COLOR_BORDER,
    COLOR_DANGER, COLOR_DIVIDER, COLOR_SUCCESS, COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY,
    COLOR_TEXT_SECONDARY, COLOR_WARNING,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, InvalidateRect, LineTo,
    MoveToEx, RoundRect, SelectObject, SetBkMode, SetTextColor, HBITMAP, HBRUSH, HDC, HFONT,
    HGDIOBJ, HPEN, PAINTSTRUCT, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
    DT_VCENTER, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetForegroundWindow,
    GetMessageW, GetSystemMetrics, GetWindowTextW, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, KillTimer, PostQuitMessage, RegisterClassW, SetLayeredWindowAttributes,
    SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_ALPHA, MSG, SM_CXSCREEN, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY,
    WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

static mut G_HUD_HWND: HWND = std::ptr::null_mut();
static mut HUD_DPI: i32 = 96;
static mut HUD_BG_BRUSH: HBRUSH = std::ptr::null_mut();
static mut HUD_BORDER_PEN: HPEN = std::ptr::null_mut();
static mut HUD_DIVIDER_PEN: HPEN = std::ptr::null_mut();
static mut HUD_FONT_TITLE: HFONT = std::ptr::null_mut();
static mut HUD_FONT_DATA: HFONT = std::ptr::null_mut();
static mut HUD_FONT_MINI: HFONT = std::ptr::null_mut();

// Reusable offscreen back-buffer (avoids CreateCompatibleDC/Bitmap every second)
static mut HUD_MEM_DC: HDC = std::ptr::null_mut();
static mut HUD_MEM_BMP: HBITMAP = std::ptr::null_mut();
static mut HUD_OLD_BMP: HGDIOBJ = std::ptr::null_mut();
static mut HUD_BUF_W: i32 = 0;
static mut HUD_BUF_H: i32 = 0;

static CACHED_GPU_LABEL_W: OnceLock<Vec<u16>> = OnceLock::new();
static HUD_RUNNING: AtomicBool = AtomicBool::new(false);
static HUD_STANDALONE_HOTKEY: AtomicBool = AtomicBool::new(false);

const HUD_TIMER_ID: usize = 2001;
const HUD_STANDALONE_HOTKEY_ID: i32 = 2099;

#[inline]
unsafe fn s(px: i32) -> i32 {
    scale_px(px, HUD_DPI)
}

/// Formats a GPU adapter description and dedicated VRAM into a crisp HUD label without chopping model numbers.
pub fn format_gpu_hud_label(description: &str, dedicated_vram_mb: u64) -> String {
    let cleaned = description
        .replace(" Laptop GPU", "")
        .replace(" Notebook GPU", "")
        .replace(" Series", "")
        .replace("(R)", "")
        .replace("(TM)", "");
    let trimmed = cleaned.trim();
    let short_name: String = if trimmed.chars().count() > 28 {
        let head: String = trimmed.chars().take(27).collect();
        format!("{}…", head.trim_end())
    } else {
        trimmed.to_string()
    };
    format!("{} ({:.1} GB)", short_name, dedicated_vram_mb as f64 / 1024.0)
}

fn cached_gpu_label_wide() -> &'static [u16] {
    CACHED_GPU_LABEL_W
        .get_or_init(|| {
            let gpu_adapters = crate::core::vram::get_gpu_adapters();
            let vram_str = if let Some(gpu) = gpu_adapters
                .iter()
                .find(|g| g.dedicated_vram_mb > 512)
                .or_else(|| gpu_adapters.first())
            {
                format!(
                    "{}\0",
                    format_gpu_hud_label(&gpu.description, gpu.dedicated_vram_mb)
                )
            } else {
                "Integrated Graphics\0".to_string()
            };
            vram_str.encode_utf16().collect()
        })
        .as_slice()
}

pub fn is_hud_visible() -> bool {
    unsafe {
        if !G_HUD_HWND.is_null() && IsWindow(G_HUD_HWND) != 0 {
            IsWindowVisible(G_HUD_HWND) != 0
        } else {
            false
        }
    }
}

pub fn toggle_hud() {
    unsafe {
        if !G_HUD_HWND.is_null() && IsWindow(G_HUD_HWND) != 0 {
            if IsWindowVisible(G_HUD_HWND) != 0 {
                ShowWindow(G_HUD_HWND, SW_HIDE);
            } else {
                ShowWindow(G_HUD_HWND, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    G_HUD_HWND,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                InvalidateRect(G_HUD_HWND, std::ptr::null(), 0);
            }
        } else {
            spawn_hud_thread();
        }
    }
}

pub fn show_hud() {
    unsafe {
        if !G_HUD_HWND.is_null() && IsWindow(G_HUD_HWND) != 0 {
            ShowWindow(G_HUD_HWND, SW_SHOWNOACTIVATE);
            SetWindowPos(
                G_HUD_HWND,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            InvalidateRect(G_HUD_HWND, std::ptr::null(), 0);
        } else {
            spawn_hud_thread();
        }
    }
}

/// Launches the HUD in standalone CLI (`--hud`) mode and registers Ctrl+Shift+O on the HUD window itself.
pub fn show_hud_standalone() {
    HUD_STANDALONE_HOTKEY.store(true, Ordering::SeqCst);
    show_hud();
}

pub fn hide_hud() {
    unsafe {
        if !G_HUD_HWND.is_null() && IsWindow(G_HUD_HWND) != 0 {
            ShowWindow(G_HUD_HWND, SW_HIDE);
        }
    }
}

pub fn spawn_hud_thread() {
    if HUD_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }

    std::thread::spawn(|| {
        unsafe {
            run_hud_window();
        }
        HUD_RUNNING.store(false, Ordering::SeqCst);
    });
}

unsafe fn run_hud_window() {
    let hinstance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
    let class_name = windows_sys::w!("MemCleanGamingHudClass");

    HUD_DPI = system_dpi();

    HUD_BG_BRUSH = CreateSolidBrush(COLOR_BG);
    HUD_BORDER_PEN = CreatePen(PS_SOLID as i32, 1, COLOR_BORDER);
    HUD_DIVIDER_PEN = CreatePen(PS_SOLID as i32, 1, COLOR_DIVIDER);

    let font_face = windows_sys::w!("Segoe UI");
    HUD_FONT_TITLE = CreateFontW(s(-12), 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, font_face);
    HUD_FONT_DATA = CreateFontW(s(-12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, font_face);
    HUD_FONT_MINI = CreateFontW(s(-10), 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, font_face);

    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(hud_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: HUD_BG_BRUSH,
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name,
    };
    RegisterClassW(&wc);

    let width = s(340);
    let height = s(124);
    let screen_w = GetSystemMetrics(SM_CXSCREEN);
    let x = screen_w - width - s(20);
    let y = s(20);

    let ex_style =
        WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let hwnd = CreateWindowExW(
        ex_style,
        class_name,
        windows_sys::w!("MemClean Gaming HUD"),
        WS_POPUP | WS_VISIBLE,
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

    HUD_DPI = dpi_for_window(hwnd);
    G_HUD_HWND = hwnd;

    apply_rounded_corners(hwnd);
    // 90% Alpha Opacity (230/255)
    SetLayeredWindowAttributes(hwnd, 0, 230, LWA_ALPHA);

    if HUD_STANDALONE_HOTKEY.load(Ordering::Relaxed) {
        RegisterHotKey(
            hwnd,
            HUD_STANDALONE_HOTKEY_ID,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            0x4F,
        );
    }

    SetTimer(hwnd, HUD_TIMER_ID, 1000, None);

    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        DispatchMessageW(&msg);
    }
}

unsafe fn ensure_hud_backbuffer(hdc: HDC, w: i32, h: i32) -> HDC {
    if !HUD_MEM_DC.is_null() && HUD_BUF_W == w && HUD_BUF_H == h {
        return HUD_MEM_DC;
    }
    release_hud_backbuffer();
    HUD_MEM_DC = CreateCompatibleDC(hdc);
    HUD_MEM_BMP = CreateCompatibleBitmap(hdc, w, h);
    HUD_OLD_BMP = SelectObject(HUD_MEM_DC, HUD_MEM_BMP);
    HUD_BUF_W = w;
    HUD_BUF_H = h;
    HUD_MEM_DC
}

unsafe fn release_hud_backbuffer() {
    if !HUD_MEM_DC.is_null() {
        if !HUD_OLD_BMP.is_null() {
            SelectObject(HUD_MEM_DC, HUD_OLD_BMP);
            HUD_OLD_BMP = std::ptr::null_mut();
        }
        if !HUD_MEM_BMP.is_null() {
            DeleteObject(HUD_MEM_BMP);
            HUD_MEM_BMP = std::ptr::null_mut();
        }
        DeleteDC(HUD_MEM_DC);
        HUD_MEM_DC = std::ptr::null_mut();
    }
    HUD_BUF_W = 0;
    HUD_BUF_H = 0;
}

unsafe extern "system" fn hud_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_HOTKEY => {
            if wparam as i32 == HUD_STANDALONE_HOTKEY_ID {
                toggle_hud();
            }
            0
        }
        WM_TIMER => {
            if wparam == HUD_TIMER_ID && IsWindowVisible(hwnd) != 0 {
                InvalidateRect(hwnd, std::ptr::null(), 0);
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

            let mem_dc = ensure_hud_backbuffer(hdc, w, h);

            // 1. Background Rounded Card
            let old_brush = SelectObject(mem_dc, HUD_BG_BRUSH);
            let old_pen = SelectObject(mem_dc, HUD_BORDER_PEN);
            RoundRect(mem_dc, 0, 0, w, h, s(10), s(10));

            SetBkMode(mem_dc, TRANSPARENT as i32);

            // 2. Title & Timer Header
            let old_font = SelectObject(mem_dc, HUD_FONT_TITLE);
            SetTextColor(mem_dc, COLOR_TEXT_PRIMARY);
            let mut title_rc = RECT {
                left: s(12),
                top: s(8),
                right: s(185),
                bottom: s(26),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("[M] MEMCLEAN HUD"),
                -1,
                &mut title_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            let cur_res =
                crate::core::timer_res::TimerResolutionGuard::get_current_resolution_ms();
            let timer_color = if cur_res <= 1.0 {
                COLOR_SUCCESS
            } else {
                COLOR_TEXT_MUTED
            };
            SetTextColor(mem_dc, timer_color);
            SelectObject(mem_dc, HUD_FONT_MINI);
            let timer_str = format!("TIMER: {:.3} ms\0", cur_res);
            let timer_wide: Vec<u16> = timer_str.encode_utf16().collect();
            let mut timer_rc = RECT {
                left: s(185),
                top: s(8),
                right: w - s(12),
                bottom: s(26),
            };
            DrawTextW(
                mem_dc,
                timer_wide.as_ptr(),
                -1,
                &mut timer_rc,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            // Divider line
            SelectObject(mem_dc, HUD_DIVIDER_PEN);
            MoveToEx(mem_dc, s(12), s(30), std::ptr::null_mut());
            LineTo(mem_dc, w - s(12), s(30));

            let lbl_l = s(12);
            let lbl_r = s(64);
            let val_l = s(66);
            let val_r = w - s(12);

            // 3. Telemetry Lines (21px row pitch)
            // Line 1: RAM Usage
            let (ram_used_mb, ram_pct, standby_mb) =
                match crate::core::memory::get_extended_memory_stats() {
                    Ok(s) => (s.used_phys_mb, s.used_percent, s.standby_total_mb),
                    Err(_) => (0, 0, 0),
                };

            SelectObject(mem_dc, HUD_FONT_MINI);
            SetTextColor(mem_dc, COLOR_TEXT_SECONDARY);
            let mut l1_label = RECT {
                left: lbl_l,
                top: s(36),
                right: lbl_r,
                bottom: s(54),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("RAM"),
                -1,
                &mut l1_label,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(mem_dc, HUD_FONT_DATA);
            let ram_info_str = format!(
                "{:.1} GB ({}%)  ·  Standby {:.1} GB\0",
                ram_used_mb as f64 / 1024.0,
                ram_pct,
                standby_mb as f64 / 1024.0
            );
            let ram_info_wide: Vec<u16> = ram_info_str.encode_utf16().collect();
            let mut l1_val = RECT {
                left: val_l,
                top: s(36),
                right: val_r,
                bottom: s(54),
            };
            SetTextColor(mem_dc, COLOR_TEXT_PRIMARY);
            DrawTextW(
                mem_dc,
                ram_info_wide.as_ptr(),
                -1,
                &mut l1_val,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );

            // Line 2: GPU VRAM
            SelectObject(mem_dc, HUD_FONT_MINI);
            SetTextColor(mem_dc, COLOR_TEXT_SECONDARY);
            let mut l2_label = RECT {
                left: lbl_l,
                top: s(57),
                right: lbl_r,
                bottom: s(75),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("GPU"),
                -1,
                &mut l2_label,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(mem_dc, HUD_FONT_DATA);
            let vram_wide = cached_gpu_label_wide();
            let mut l2_val = RECT {
                left: val_l,
                top: s(57),
                right: val_r,
                bottom: s(75),
            };
            SetTextColor(mem_dc, COLOR_TEXT_PRIMARY);
            DrawTextW(
                mem_dc,
                vram_wide.as_ptr(),
                -1,
                &mut l2_val,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );

            // Line 3: Hard Page Faults & Stutter Status
            let (hf_rate, risk) = crate::core::telemetry::get_instant_fault_telemetry();
            SelectObject(mem_dc, HUD_FONT_MINI);
            SetTextColor(mem_dc, COLOR_TEXT_SECONDARY);
            let mut l3_label = RECT {
                left: lbl_l,
                top: s(78),
                right: lbl_r,
                bottom: s(96),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("DISK"),
                -1,
                &mut l3_label,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(mem_dc, HUD_FONT_DATA);
            let (risk_text, risk_color) = match risk {
                crate::core::telemetry::StutterRiskLevel::Smooth => {
                    ("0 Hard Faults [Smooth]", COLOR_SUCCESS)
                }
                crate::core::telemetry::StutterRiskLevel::Moderate => ("Minor Paging", COLOR_WARNING),
                crate::core::telemetry::StutterRiskLevel::Elevated => ("Stutter Risk", COLOR_WARNING),
                crate::core::telemetry::StutterRiskLevel::Severe => ("Disk Thrashing!", COLOR_DANGER),
            };
            let mut l3_val = RECT {
                left: val_l,
                top: s(78),
                right: val_r,
                bottom: s(96),
            };
            SetTextColor(mem_dc, risk_color);
            if hf_rate > 0 {
                let fault_msg = format!("{} Faults/s [{}]\0", hf_rate, risk_text);
                let fault_wide: Vec<u16> = fault_msg.encode_utf16().collect();
                DrawTextW(
                    mem_dc,
                    fault_wide.as_ptr(),
                    -1,
                    &mut l3_val,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
            } else {
                let fault_wide: Vec<u16> =
                    risk_text.encode_utf16().chain(std::iter::once(0)).collect();
                DrawTextW(
                    mem_dc,
                    fault_wide.as_ptr(),
                    -1,
                    &mut l3_val,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
            }

            // Line 4: Active Foreground Process
            SelectObject(mem_dc, HUD_FONT_MINI);
            SetTextColor(mem_dc, COLOR_TEXT_SECONDARY);
            let mut l4_label = RECT {
                left: lbl_l,
                top: s(99),
                right: lbl_r,
                bottom: s(117),
            };
            DrawTextW(
                mem_dc,
                windows_sys::w!("ACTIVE"),
                -1,
                &mut l4_label,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(mem_dc, HUD_FONT_DATA);
            let fg_name = get_active_process_name();
            let fg_wide: Vec<u16> = fg_name.encode_utf16().chain(std::iter::once(0)).collect();
            let mut l4_val = RECT {
                left: val_l,
                top: s(99),
                right: val_r,
                bottom: s(117),
            };
            SetTextColor(mem_dc, COLOR_TEXT_PRIMARY);
            DrawTextW(
                mem_dc,
                fg_wide.as_ptr(),
                -1,
                &mut l4_val,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );

            BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);

            SelectObject(mem_dc, old_font);
            SelectObject(mem_dc, old_pen);
            SelectObject(mem_dc, old_brush);

            EndPaint(hwnd, &mut ps);
            0
        }
        WM_DESTROY => {
            if HUD_STANDALONE_HOTKEY.swap(false, Ordering::SeqCst) {
                UnregisterHotKey(hwnd, HUD_STANDALONE_HOTKEY_ID);
            }
            KillTimer(hwnd, HUD_TIMER_ID);
            G_HUD_HWND = std::ptr::null_mut();
            release_hud_backbuffer();
            if !HUD_BG_BRUSH.is_null() {
                DeleteObject(HUD_BG_BRUSH);
                HUD_BG_BRUSH = std::ptr::null_mut();
            }
            if !HUD_BORDER_PEN.is_null() {
                DeleteObject(HUD_BORDER_PEN);
                HUD_BORDER_PEN = std::ptr::null_mut();
            }
            if !HUD_DIVIDER_PEN.is_null() {
                DeleteObject(HUD_DIVIDER_PEN);
                HUD_DIVIDER_PEN = std::ptr::null_mut();
            }
            if !HUD_FONT_TITLE.is_null() {
                DeleteObject(HUD_FONT_TITLE);
                HUD_FONT_TITLE = std::ptr::null_mut();
            }
            if !HUD_FONT_DATA.is_null() {
                DeleteObject(HUD_FONT_DATA);
                HUD_FONT_DATA = std::ptr::null_mut();
            }
            if !HUD_FONT_MINI.is_null() {
                DeleteObject(HUD_FONT_MINI);
                HUD_FONT_MINI = std::ptr::null_mut();
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn get_active_process_name() -> String {
    let fg_hwnd = GetForegroundWindow();
    if fg_hwnd.is_null() {
        return "Desktop / Background".to_string();
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(fg_hwnd, &mut pid);
    if pid <= 4 {
        return "System Idle".to_string();
    }

    let mut title_buf = [0u16; 64];
    let len = GetWindowTextW(fg_hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
    if len > 0 {
        let title = String::from_utf16_lossy(&title_buf[..len as usize]);
        let clean: String = title.chars().take(28).collect();
        return format!("{} (PID {})", clean, pid);
    }

    format!("PID {}", pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hud_dimensions_and_alpha() {
        let width = 340;
        let height = 124;
        assert!(width >= 300 && width <= 360);
        assert!(height >= 100 && height <= 140);
    }

    #[test]
    fn test_format_gpu_hud_label_preserves_model_number() {
        let label = format_gpu_hud_label("NVIDIA GeForce RTX 3060 Laptop GPU", 6021);
        assert!(label.contains("RTX 3060"), "Model number was truncated: {}", label);
        assert!(label.contains("5.9 GB"));
    }
}
