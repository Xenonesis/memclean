use std::sync::OnceLock;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, LOGPIXELSY};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};

// Unified Obsidian Dark Mode Color System (Win32 COLORREF = 0x00BBGGRR)
pub const COLOR_BG: u32 = 0x00120D0B; // #0B0D12 Deep obsidian canvas
pub const COLOR_CARD: u32 = 0x00211814; // #141821 Elevated card
pub const COLOR_SURFACE: u32 = 0x0030221C; // #1C2230 Surface / track / input
pub const COLOR_SURFACE_HOVER: u32 = 0x003D2E26; // #262E3D Hover surface
pub const COLOR_SURFACE_PRESSED: u32 = 0x00271D17; // #171D27 Pressed secondary
pub const COLOR_ACCENT: u32 = 0x00FF7C8B; // #8B7CFF Violet primary CTA
pub const COLOR_ACCENT_HOVER: u32 = 0x00FF909D; // #9D90FF Hover violet
pub const COLOR_ACCENT_DARK: u32 = 0x00E66A7A; // #7A6AE6 Pressed violet
pub const COLOR_SUCCESS: u32 = 0x009AD335; // #35D39A Emerald
pub const COLOR_STANDBY: u32 = 0x00F6A560; // #60A5F6 Sky blue (standby RAM)
pub const COLOR_WARNING: u32 = 0x0054B4FF; // #FFB454 Amber
pub const COLOR_DANGER: u32 = 0x005454FF; // #FF5454 Coral red
pub const COLOR_TEXT_PRIMARY: u32 = 0x00FCF6F4; // #F4F6FC Primary ink
pub const COLOR_TEXT_SECONDARY: u32 = 0x00AD9B92; // #929BAD Slate secondary ink
pub const COLOR_TEXT_MUTED: u32 = 0x0080746C; // #6C7480 Muted label ink
pub const COLOR_BORDER: u32 = 0x003B2B23; // #232B3B Hairline card border
pub const COLOR_BORDER_HOVER: u32 = 0x00554035; // #354055 Hover border
pub const COLOR_BORDER_ACCENT: u32 = 0x00FF7C8B; // #8B7CFF Active border
pub const COLOR_DIVIDER: u32 = 0x002D221C; // #1C222D Inner card divider

type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
type GetDpiForSystemFn = unsafe extern "system" fn() -> u32;
type DwmSetWindowAttributeFn =
    unsafe extern "system" fn(HWND, u32, *const std::ffi::c_void, u32) -> i32;

static GET_DPI_FOR_WINDOW: OnceLock<Option<GetDpiForWindowFn>> = OnceLock::new();
static GET_DPI_FOR_SYSTEM: OnceLock<Option<GetDpiForSystemFn>> = OnceLock::new();
static DWM_SET_WINDOW_ATTRIBUTE: OnceLock<Option<DwmSetWindowAttributeFn>> = OnceLock::new();

fn resolve_get_dpi_for_window() -> Option<GetDpiForWindowFn> {
    *GET_DPI_FOR_WINDOW.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(windows_sys::w!("user32.dll"));
        if user32.is_null() {
            return None;
        }
        let proc = GetProcAddress(user32, b"GetDpiForWindow\0".as_ptr())?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            GetDpiForWindowFn,
        >(proc))
    })
}

fn resolve_get_dpi_for_system() -> Option<GetDpiForSystemFn> {
    *GET_DPI_FOR_SYSTEM.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(windows_sys::w!("user32.dll"));
        if user32.is_null() {
            return None;
        }
        let proc = GetProcAddress(user32, b"GetDpiForSystem\0".as_ptr())?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            GetDpiForSystemFn,
        >(proc))
    })
}

fn resolve_dwm_set_window_attribute() -> Option<DwmSetWindowAttributeFn> {
    *DWM_SET_WINDOW_ATTRIBUTE.get_or_init(|| unsafe {
        let dwmapi = LoadLibraryW(windows_sys::w!("dwmapi.dll"));
        if dwmapi.is_null() {
            return None;
        }
        let proc = GetProcAddress(dwmapi, b"DwmSetWindowAttribute\0".as_ptr())?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            DwmSetWindowAttributeFn,
        >(proc))
    })
}

/// Returns the system primary display DPI (e.g. 96 at 100%, 120 at 125%, 144 at 150%).
pub fn system_dpi() -> i32 {
    if let Some(f) = resolve_get_dpi_for_system() {
        let dpi = unsafe { f() };
        if dpi >= 96 {
            return dpi as i32;
        }
    }
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if !hdc.is_null() {
            let dpi = GetDeviceCaps(hdc, LOGPIXELSY as i32);
            ReleaseDC(std::ptr::null_mut(), hdc);
            if dpi >= 96 {
                return dpi;
            }
        }
    }
    96
}

/// Returns the per-monitor DPI for the given window, falling back to `system_dpi()`.
pub fn dpi_for_window(hwnd: HWND) -> i32 {
    if !hwnd.is_null() {
        if let Some(f) = resolve_get_dpi_for_window() {
            let dpi = unsafe { f(hwnd) };
            if dpi >= 96 {
                return dpi as i32;
            }
        }
    }
    system_dpi()
}

/// Scales a 96-DPI logical pixel coordinate or font size to physical pixels for `dpi`.
#[inline]
pub const fn scale_px(px: i32, dpi: i32) -> i32 {
    if px >= 0 {
        (px * dpi + 48) / 96
    } else {
        (px * dpi - 48) / 96
    }
}

/// Applies Windows 10/11 immersive dark titlebar and matching caption color to a top-level window.
pub unsafe fn apply_dark_titlebar(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    if let Some(dwm_set) = resolve_dwm_set_window_attribute() {
        let dark: u32 = 1;
        // DWMWA_USE_IMMERSIVE_DARK_MODE (20 on Win10 20H1+ / Win11, 19 on older Win10)
        let hr = dwm_set(hwnd, 20, &dark as *const _ as _, 4);
        if hr != 0 {
            let _ = dwm_set(hwnd, 19, &dark as *const _ as _, 4);
        }
        // DWMWA_CAPTION_COLOR (35 on Win11) -> blend caption seamlessly with obsidian background
        let caption_color: u32 = COLOR_BG;
        let _ = dwm_set(hwnd, 35, &caption_color as *const _ as _, 4);
        // DWMWA_BORDER_COLOR (34 on Win11) -> subtle hairline border
        let border_color: u32 = COLOR_BORDER;
        let _ = dwm_set(hwnd, 34, &border_color as *const _ as _, 4);
    }
}

/// Applies native Windows 11 rounded corners (`DWMWCP_ROUND`) to popup/overlay windows like the HUD.
pub unsafe fn apply_rounded_corners(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    if let Some(dwm_set) = resolve_dwm_set_window_attribute() {
        let pref: u32 = 2; // DWMWCP_ROUND
        let _ = dwm_set(hwnd, 33, &pref as *const _ as _, 4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scale_px_positive_and_negative() {
        assert_eq!(scale_px(100, 96), 100);
        assert_eq!(scale_px(100, 144), 150);
        assert_eq!(scale_px(-14, 144), -21);
        assert_eq!(scale_px(10, 120), 13);
    }

    #[test]
    fn test_secondary_color_is_slate_not_green() {
        // #929BAD in Win32 COLORREF (0x00BBGGRR) => R=0x92, G=0x9B, B=0xAD
        assert_eq!(COLOR_TEXT_SECONDARY & 0xFF, 0x92);
        assert_eq!((COLOR_TEXT_SECONDARY >> 8) & 0xFF, 0x9B);
        assert_eq!((COLOR_TEXT_SECONDARY >> 16) & 0xFF, 0xAD);
    }
}
