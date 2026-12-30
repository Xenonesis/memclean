use std::sync::OnceLock;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
};

pub struct ForegroundContext {
    pub pid: u32,
    pub is_fullscreen: bool,
}

static OWN_PID: OnceLock<u32> = OnceLock::new();

#[inline]
fn own_pid() -> u32 {
    *OWN_PID.get_or_init(|| unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessId() })
}

const SYSTEM_WHITELIST: &[&str] = &[
    "system",
    "registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "memclean.exe",
    "explorer.exe",
    "svchost.exe",
    "audiodg.exe",
    "sihost.exe",
    "taskhostw.exe",
    "ctfmon.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "searchindexer.exe",
];

pub fn get_foreground_context() -> Option<ForegroundContext> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }

        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == own_pid() {
            return None;
        }

        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
        if len > 0 {
            let wide = &class_buf[..len as usize];
            if crate::core::utf16_eq_ascii(wide, "Progman")
                || crate::core::utf16_eq_ascii(wide, "WorkerW")
                || crate::core::utf16_eq_ascii(wide, "Shell_TrayWnd")
            {
                return None;
            }
        }

        let mut win_rect: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut win_rect);

        let h_monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut is_fullscreen = false;
        if !h_monitor.is_null() {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(h_monitor, &mut mi) != 0 {
                is_fullscreen = win_rect.left <= mi.rcMonitor.left
                    && win_rect.top <= mi.rcMonitor.top
                    && win_rect.right >= mi.rcMonitor.right
                    && win_rect.bottom >= mi.rcMonitor.bottom;
            }
        }

        Some(ForegroundContext {
            pid,
            is_fullscreen,
        })
    }
}

/// Zero-allocation protection check directly on a UTF-16 process name slice.
#[inline]
pub(crate) fn is_protected_process_wide(
    wide_name: &[u16],
    pid: u32,
    fg_pid: Option<u32>,
    custom_exclusions: &[String],
) -> bool {
    if pid == own_pid() || fg_pid == Some(pid) {
        return true;
    }

    if SYSTEM_WHITELIST
        .iter()
        .any(|&w| crate::core::utf16_eq_ignore_ascii_case(wide_name, w))
    {
        return true;
    }

    crate::core::utf16_matches_any_exclusion(wide_name, custom_exclusions)
}

pub fn is_protected_process(
    name: &str,
    pid: u32,
    fg_pid: Option<u32>,
    custom_exclusions: &[String],
) -> bool {
    // 0. Always protect self and active foreground process first (O(1) integer checks)
    if pid == own_pid() || fg_pid == Some(pid) {
        return true;
    }

    // 1. Whitelist of Windows core system & shell critical processes (zero allocation)
    if SYSTEM_WHITELIST
        .iter()
        .any(|&w| name.eq_ignore_ascii_case(w))
    {
        return true;
    }

    // 2. User configured exclusion list (zero allocation)
    custom_exclusions
        .iter()
        .any(|ex| ex.trim().eq_ignore_ascii_case(name))
}
