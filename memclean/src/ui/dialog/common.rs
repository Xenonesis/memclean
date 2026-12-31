use crate::ui::theme::{
    scale_px, COLOR_ACCENT, COLOR_ACCENT_DARK, COLOR_ACCENT_HOVER, COLOR_BG, COLOR_BORDER,
    COLOR_BORDER_HOVER, COLOR_CARD, COLOR_DIVIDER, COLOR_SUCCESS, COLOR_SURFACE,
    COLOR_SURFACE_HOVER, COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY, COLOR_TEXT_SECONDARY, COLOR_WARNING,
};
use windows_sys::Win32::Foundation::{HWND, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, GetStockObject, RoundRect,
    SelectObject, SetBkMode, SetTextColor, HBRUSH, HDC, HFONT, HPEN, DT_CENTER, DT_END_ELLIPSIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetDlgItem, SendMessageW, BM_GETCHECK, BM_SETCHECK, BS_OWNERDRAW, WM_SETFONT,
    WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};

pub const ODS_SELECTED: u32 = 0x0001;
pub const BST_CHECKED: usize = 1;
pub const BST_UNCHECKED: usize = 0;

// Re-export unified dark theme tokens so dialog modules stay concise
pub use crate::ui::theme::{
    COLOR_ACCENT as DLG_COLOR_ACCENT, COLOR_DANGER as DLG_COLOR_DANGER,
    COLOR_SUCCESS as DLG_COLOR_SUCCESS, COLOR_SURFACE as DLG_COLOR_SURFACE,
    COLOR_TEXT_MUTED as DLG_COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY as DLG_COLOR_TEXT_PRIMARY,
    COLOR_TEXT_SECONDARY as DLG_COLOR_TEXT_SECONDARY, COLOR_WARNING as DLG_COLOR_WARNING,
};

pub static mut D_DPI: i32 = 96;

pub static mut D_BG_BRUSH: HBRUSH = std::ptr::null_mut();
pub static mut D_CARD_BRUSH: HBRUSH = std::ptr::null_mut();
pub static mut D_SURFACE_BRUSH: HBRUSH = std::ptr::null_mut();
pub static mut D_SURFACE_HOVER_BRUSH: HBRUSH = std::ptr::null_mut();
pub static mut D_ACCENT_BRUSH: HBRUSH = std::ptr::null_mut();
pub static mut D_SUCCESS_BRUSH: HBRUSH = std::ptr::null_mut();
pub static mut D_PREVIEW_TB_BRUSH: HBRUSH = std::ptr::null_mut();
pub static mut D_PREVIEW_CAP_BRUSH: HBRUSH = std::ptr::null_mut();
pub static mut D_THUMB_ON_BRUSH: HBRUSH = std::ptr::null_mut();
pub static mut D_THUMB_OFF_BRUSH: HBRUSH = std::ptr::null_mut();

pub static mut D_BORDER_PEN: HPEN = std::ptr::null_mut();
pub static mut D_BORDER_HOVER_PEN: HPEN = std::ptr::null_mut();
pub static mut D_ACCENT_PEN: HPEN = std::ptr::null_mut();
pub static mut D_ACCENT_PEN_THICK: HPEN = std::ptr::null_mut();
pub static mut D_DIVIDER_PEN: HPEN = std::ptr::null_mut();
pub static mut D_PREVIEW_TB_PEN: HPEN = std::ptr::null_mut();
pub static mut D_PREVIEW_CAP_PEN: HPEN = std::ptr::null_mut();
pub static mut D_ACCENT_HOVER_PEN: HPEN = std::ptr::null_mut();

pub static mut D_FONT_TITLE: HFONT = std::ptr::null_mut();
pub static mut D_FONT_HEADER: HFONT = std::ptr::null_mut();
pub static mut D_FONT_UI: HFONT = std::ptr::null_mut();
pub static mut D_FONT_BOLD: HFONT = std::ptr::null_mut();
pub static mut D_FONT_BOLD_SM: HFONT = std::ptr::null_mut();
pub static mut D_FONT_SUBHEADER: HFONT = std::ptr::null_mut();
pub static mut D_FONT_DESC: HFONT = std::ptr::null_mut();
pub static mut D_FONT_BADGE: HFONT = std::ptr::null_mut();
pub static mut D_FONT_STATS_BIG: HFONT = std::ptr::null_mut();

pub const CHECKED_STATES_LEN: usize = 1000;
pub static mut CHECKED_STATES: [bool; CHECKED_STATES_LEN] = [false; CHECKED_STATES_LEN];

static mut PREV_IDLE: u64 = 0;
static mut PREV_KERNEL: u64 = 0;
static mut PREV_USER: u64 = 0;
static mut CACHED_CPU_PERCENT: u32 = 0;

/// Scales a 96-DPI logical pixel value using the active Settings dialog DPI.
#[inline]
pub unsafe fn s(px: i32) -> i32 {
    scale_px(px, D_DPI)
}

/// Query live system CPU usage using Win32 GetSystemTimes.
pub fn get_live_cpu_usage() -> u32 {
    unsafe {
        let mut idle = std::mem::zeroed();
        let mut kernel = std::mem::zeroed();
        let mut user = std::mem::zeroed();
        if windows_sys::Win32::System::Threading::GetSystemTimes(&mut idle, &mut kernel, &mut user)
            != 0
        {
            let idle_u64 = ((idle.dwHighDateTime as u64) << 32) | (idle.dwLowDateTime as u64);
            let kernel_u64 =
                ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
            let user_u64 = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);

            if PREV_KERNEL != 0 || PREV_USER != 0 {
                let diff_idle = idle_u64.saturating_sub(PREV_IDLE);
                let diff_kernel = kernel_u64.saturating_sub(PREV_KERNEL);
                let diff_user = user_u64.saturating_sub(PREV_USER);
                let total = diff_kernel + diff_user;
                if total > 0 && total >= diff_idle {
                    let pct = ((total - diff_idle) * 100) / total;
                    CACHED_CPU_PERCENT = (pct as u32).min(100);
                }
            }
            PREV_IDLE = idle_u64;
            PREV_KERNEL = kernel_u64;
            PREV_USER = user_u64;
        }
        CACHED_CPU_PERCENT
    }
}

/// Initializes shared dialog dark theme fonts, brushes, and pens scaled to `dpi`.
pub unsafe fn init_resources(dpi: i32) {
    D_DPI = dpi.max(96);

    D_BG_BRUSH = CreateSolidBrush(COLOR_BG);
    D_CARD_BRUSH = CreateSolidBrush(COLOR_CARD);
    D_SURFACE_BRUSH = CreateSolidBrush(COLOR_SURFACE);
    D_SURFACE_HOVER_BRUSH = CreateSolidBrush(COLOR_SURFACE_HOVER);
    D_ACCENT_BRUSH = CreateSolidBrush(COLOR_ACCENT);
    D_SUCCESS_BRUSH = CreateSolidBrush(COLOR_SUCCESS);
    D_PREVIEW_TB_BRUSH = CreateSolidBrush(0x000F0D0B);
    D_PREVIEW_CAP_BRUSH = CreateSolidBrush(0x00241A14);
    D_THUMB_ON_BRUSH = CreateSolidBrush(COLOR_TEXT_PRIMARY);
    D_THUMB_OFF_BRUSH = CreateSolidBrush(COLOR_TEXT_SECONDARY);

    D_BORDER_PEN = CreatePen(PS_SOLID, 1, COLOR_BORDER);
    D_BORDER_HOVER_PEN = CreatePen(PS_SOLID, 1, COLOR_BORDER_HOVER);
    D_ACCENT_PEN = CreatePen(PS_SOLID, 1, COLOR_ACCENT);
    D_ACCENT_PEN_THICK = CreatePen(PS_SOLID, scale_px(2, D_DPI).max(1), COLOR_ACCENT);
    D_DIVIDER_PEN = CreatePen(PS_SOLID, 1, COLOR_DIVIDER);
    D_PREVIEW_TB_PEN = CreatePen(PS_SOLID, 1, 0x00261D17);
    D_PREVIEW_CAP_PEN = CreatePen(PS_SOLID, 1, 0x00453326);
    D_ACCENT_HOVER_PEN = CreatePen(PS_SOLID, 1, COLOR_ACCENT_HOVER);

    let font_name = windows_sys::w!("Segoe UI");
    let mk_font = |pt: i32, weight: i32| -> HFONT {
        CreateFontW(
            scale_px(-pt, D_DPI),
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
            font_name,
        )
    };

    D_FONT_TITLE = mk_font(18, 700);
    D_FONT_HEADER = mk_font(15, 600);
    D_FONT_UI = mk_font(13, 400);
    D_FONT_BOLD = mk_font(13, 600);
    D_FONT_BOLD_SM = mk_font(11, 600);
    D_FONT_SUBHEADER = mk_font(11, 700);
    D_FONT_DESC = mk_font(11, 400);
    D_FONT_BADGE = mk_font(10, 700);
    D_FONT_STATS_BIG = mk_font(14, 700);
}

/// Frees shared GDI objects allocated for the dialog.
pub unsafe fn free_resources() {
    macro_rules! free_gdi {
        ($obj:expr) => {
            if !$obj.is_null() {
                DeleteObject($obj as _);
                $obj = std::ptr::null_mut();
            }
        };
    }

    free_gdi!(D_BG_BRUSH);
    free_gdi!(D_CARD_BRUSH);
    free_gdi!(D_SURFACE_BRUSH);
    free_gdi!(D_SURFACE_HOVER_BRUSH);
    free_gdi!(D_ACCENT_BRUSH);
    free_gdi!(D_SUCCESS_BRUSH);
    free_gdi!(D_PREVIEW_TB_BRUSH);
    free_gdi!(D_PREVIEW_CAP_BRUSH);
    free_gdi!(D_THUMB_ON_BRUSH);
    free_gdi!(D_THUMB_OFF_BRUSH);

    free_gdi!(D_BORDER_PEN);
    free_gdi!(D_BORDER_HOVER_PEN);
    free_gdi!(D_ACCENT_PEN);
    free_gdi!(D_ACCENT_PEN_THICK);
    free_gdi!(D_DIVIDER_PEN);
    free_gdi!(D_PREVIEW_TB_PEN);
    free_gdi!(D_PREVIEW_CAP_PEN);
    free_gdi!(D_ACCENT_HOVER_PEN);

    free_gdi!(D_FONT_TITLE);
    free_gdi!(D_FONT_HEADER);
    free_gdi!(D_FONT_UI);
    free_gdi!(D_FONT_BOLD);
    free_gdi!(D_FONT_BOLD_SM);
    free_gdi!(D_FONT_SUBHEADER);
    free_gdi!(D_FONT_DESC);
    free_gdi!(D_FONT_BADGE);
    free_gdi!(D_FONT_STATS_BIG);
}

pub unsafe fn font_title() -> HFONT {
    D_FONT_TITLE
}
pub unsafe fn font_header() -> HFONT {
    D_FONT_HEADER
}
pub unsafe fn font_ui() -> HFONT {
    D_FONT_UI
}
pub unsafe fn font_bold() -> HFONT {
    D_FONT_BOLD
}
pub unsafe fn font_bold_sm() -> HFONT {
    D_FONT_BOLD_SM
}
pub unsafe fn font_subheader() -> HFONT {
    D_FONT_SUBHEADER
}
pub unsafe fn font_desc() -> HFONT {
    D_FONT_DESC
}
pub unsafe fn font_badge() -> HFONT {
    D_FONT_BADGE
}
pub unsafe fn font_stats_big() -> HFONT {
    D_FONT_STATS_BIG
}
pub unsafe fn bg_brush() -> HBRUSH {
    D_BG_BRUSH
}
pub unsafe fn card_brush() -> HBRUSH {
    D_CARD_BRUSH
}
pub unsafe fn surface_brush() -> HBRUSH {
    D_SURFACE_BRUSH
}
pub unsafe fn surface_hover_brush() -> HBRUSH {
    D_SURFACE_HOVER_BRUSH
}
pub unsafe fn accent_brush() -> HBRUSH {
    D_ACCENT_BRUSH
}
pub unsafe fn border_pen() -> HPEN {
    D_BORDER_PEN
}
pub unsafe fn accent_pen() -> HPEN {
    D_ACCENT_PEN
}
pub unsafe fn divider_pen() -> HPEN {
    D_DIVIDER_PEN
}

/// Creates a DPI-scaled owner-drawn toggle switch control (height 44 logical px).
pub unsafe fn create_chk(hwnd: HWND, text: *const u16, x: i32, y: i32, w: i32, id: i32) -> HWND {
    let ctrl = CreateWindowExW(
        0,
        windows_sys::w!("BUTTON"),
        text,
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        s(x),
        s(y),
        s(w),
        s(44),
        hwnd,
        id as _,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if !ctrl.is_null() && !D_FONT_UI.is_null() {
        SendMessageW(ctrl, WM_SETFONT, D_FONT_UI as WPARAM, 1);
    }
    ctrl
}

/// Creates a DPI-scaled owner-drawn segmented radio button control (height 34 logical px).
pub unsafe fn create_radio(hwnd: HWND, text: *const u16, x: i32, y: i32, w: i32, id: i32) -> HWND {
    let ctrl = CreateWindowExW(
        0,
        windows_sys::w!("BUTTON"),
        text,
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        s(x),
        s(y),
        s(w),
        s(34),
        hwnd,
        id as _,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if !ctrl.is_null() && !D_FONT_UI.is_null() {
        SendMessageW(ctrl, WM_SETFONT, D_FONT_UI as WPARAM, 1);
    }
    ctrl
}

/// Sets the check state of a button control by ID.
pub unsafe fn set_checked(hwnd: HWND, id: i32, checked: bool) {
    if id >= 0 && (id as usize) < CHECKED_STATES_LEN {
        CHECKED_STATES[id as usize] = checked;
    }
    let ctrl = GetDlgItem(hwnd, id);
    if !ctrl.is_null() {
        let state = if checked { BST_CHECKED } else { BST_UNCHECKED };
        SendMessageW(ctrl, BM_SETCHECK, state as WPARAM, 0);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(ctrl, std::ptr::null(), 1);
    }
}

/// Queries the check state of a button control by ID.
pub unsafe fn is_checked(hwnd: HWND, id: i32) -> bool {
    let ctrl = GetDlgItem(hwnd, id);
    if !ctrl.is_null() {
        let win_chk = SendMessageW(ctrl, BM_GETCHECK, 0, 0) == BST_CHECKED as LRESULT;
        if win_chk {
            return true;
        }
    }
    if id >= 0 && (id as usize) < CHECKED_STATES_LEN {
        CHECKED_STATES[id as usize]
    } else {
        false
    }
}

/// Helper to render a rounded rectangle with custom brush and pen.
pub unsafe fn draw_rounded_card(
    hdc: HDC,
    rc: &RECT,
    r: i32,
    bg_brush: HBRUSH,
    border_pen: HPEN,
) {
    let old_brush = SelectObject(hdc, bg_brush);
    let old_pen = SelectObject(hdc, border_pen);
    RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, r, r);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
}

/// Draws a modern Windows 11-style toggle switch row with generous text clearance (zero badge collision).
pub unsafe fn draw_toggle_row(
    hdc: HDC,
    rc: &RECT,
    title: &str,
    desc: &str,
    is_on: bool,
    is_hover: bool,
) {
    let card_bg = if is_hover {
        D_SURFACE_HOVER_BRUSH
    } else {
        D_CARD_BRUSH
    };
    let border = if is_hover {
        D_BORDER_HOVER_PEN
    } else {
        D_BORDER_PEN
    };

    draw_rounded_card(hdc, rc, s(8), card_bg, border);

    SetBkMode(hdc, TRANSPARENT as i32);

    // Reserve clean right lane: 12px pad + 40px switch + 6px gap + 28px ON/OFF badge + 8px gutter = 94px
    let text_right = rc.right - s(94);

    // Title
    SetTextColor(hdc, COLOR_TEXT_PRIMARY);
    let old_font = SelectObject(hdc, font_bold());
    let wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let mut title_rc = RECT {
        left: rc.left + s(12),
        top: rc.top + s(5),
        right: text_right,
        bottom: rc.top + s(23),
    };
    DrawTextW(
        hdc,
        wide_title.as_ptr(),
        -1,
        &mut title_rc,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    // Description
    SetTextColor(hdc, COLOR_TEXT_SECONDARY);
    SelectObject(hdc, font_desc());
    let wide_desc: Vec<u16> = desc.encode_utf16().chain(std::iter::once(0)).collect();
    let mut desc_rc = RECT {
        left: rc.left + s(12),
        top: rc.top + s(23),
        right: text_right,
        bottom: rc.bottom - s(4),
    };
    DrawTextW(
        hdc,
        wide_desc.as_ptr(),
        -1,
        &mut desc_rc,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    // Switch Track on Right: (Width: 40, Height: 20 logical px)
    let track_w = s(40);
    let track_h = s(20);
    let track_x = rc.right - track_w - s(12);
    let track_y = rc.top + (rc.bottom - rc.top - track_h) / 2;
    let track_rc = RECT {
        left: track_x,
        top: track_y,
        right: track_x + track_w,
        bottom: track_y + track_h,
    };

    let track_brush = if is_on {
        D_ACCENT_BRUSH
    } else {
        D_SURFACE_BRUSH
    };
    let track_pen = if is_on {
        D_ACCENT_PEN
    } else {
        D_BORDER_PEN
    };
    draw_rounded_card(hdc, &track_rc, track_h, track_brush, track_pen);

    // Switch Thumb: 14x14 logical circle (reuses pre-created brushes)
    let thumb_size = s(14);
    let thumb_inset = s(3);
    let thumb_x = if is_on {
        track_x + track_w - thumb_size - thumb_inset
    } else {
        track_x + thumb_inset
    };
    let thumb_y = track_y + (track_h - thumb_size) / 2;
    let thumb_rc = RECT {
        left: thumb_x,
        top: thumb_y,
        right: thumb_x + thumb_size,
        bottom: thumb_y + thumb_size,
    };

    let thumb_brush = if is_on {
        D_THUMB_ON_BRUSH
    } else {
        D_THUMB_OFF_BRUSH
    };
    let old_brush = SelectObject(hdc, thumb_brush);
    let old_pen = SelectObject(
        hdc,
        GetStockObject(windows_sys::Win32::Graphics::Gdi::NULL_PEN as i32),
    );
    RoundRect(
        hdc,
        thumb_rc.left,
        thumb_rc.top,
        thumb_rc.right,
        thumb_rc.bottom,
        thumb_size,
        thumb_size,
    );
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);

    // Status Badge label ("ON" / "OFF")
    SelectObject(hdc, font_badge());
    SetTextColor(hdc, if is_on { COLOR_SUCCESS } else { COLOR_TEXT_MUTED });
    let state_text: *const u16 = if is_on {
        windows_sys::w!("ON")
    } else {
        windows_sys::w!("OFF")
    };
    let mut badge_rc = RECT {
        left: track_x - s(34),
        top: track_y,
        right: track_x - s(6),
        bottom: track_y + track_h,
    };
    DrawTextW(
        hdc,
        state_text,
        -1,
        &mut badge_rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );

    SelectObject(hdc, old_font);
}

/// Draws an interactive Tray Icon Preview Card with live mini taskbar preview.
pub unsafe fn draw_tray_preview_card(
    hdc: HDC,
    rc: &RECT,
    style_idx: usize,
    title: &str,
    is_active: bool,
    is_hover: bool,
) {
    let bg = if is_active {
        D_SURFACE_BRUSH
    } else if is_hover {
        D_SURFACE_HOVER_BRUSH
    } else {
        D_CARD_BRUSH
    };
    let pen = if is_active {
        D_ACCENT_PEN_THICK
    } else if is_hover {
        D_BORDER_HOVER_PEN
    } else {
        D_BORDER_PEN
    };

    draw_rounded_card(hdc, rc, s(10), bg, pen);

    // Mini Taskbar Preview Area (Top half)
    let preview_rc = RECT {
        left: rc.left + s(8),
        top: rc.top + s(8),
        right: rc.right - s(8),
        bottom: rc.top + s(48),
    };
    draw_rounded_card(hdc, &preview_rc, s(6), D_PREVIEW_TB_BRUSH, D_PREVIEW_TB_PEN);

    SetBkMode(hdc, TRANSPARENT as i32);

    match style_idx {
        0 => {
            // Floating Number (42)
            let old_font = SelectObject(hdc, font_stats_big());
            SetTextColor(hdc, COLOR_SUCCESS);
            let mut num_rc = preview_rc;
            DrawTextW(
                hdc,
                windows_sys::w!("42"),
                -1,
                &mut num_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(hdc, old_font);
        }
        1 => {
            // Capsule Badge: Rounded pill with "42%"
            let cap_w = s(46);
            let cap_h = s(22);
            let cap_x = preview_rc.left + (preview_rc.right - preview_rc.left - cap_w) / 2;
            let cap_y = preview_rc.top + (preview_rc.bottom - preview_rc.top - cap_h) / 2;
            let cap_rc = RECT {
                left: cap_x,
                top: cap_y,
                right: cap_x + cap_w,
                bottom: cap_y + cap_h,
            };
            draw_rounded_card(hdc, &cap_rc, s(10), D_PREVIEW_CAP_BRUSH, D_PREVIEW_CAP_PEN);

            let old_font = SelectObject(hdc, font_badge());
            SetTextColor(hdc, COLOR_TEXT_PRIMARY);
            let mut text_rc = cap_rc;
            DrawTextW(
                hdc,
                windows_sys::w!("42%"),
                -1,
                &mut text_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(hdc, old_font);
        }
        _ => {
            // Monogram Logo Icon: 'M' Emblem
            let m_w = s(26);
            let m_h = s(26);
            let m_x = preview_rc.left + (preview_rc.right - preview_rc.left - m_w) / 2;
            let m_y = preview_rc.top + (preview_rc.bottom - preview_rc.top - m_h) / 2;
            let m_rc = RECT {
                left: m_x,
                top: m_y,
                right: m_x + m_w,
                bottom: m_y + m_h,
            };
            draw_rounded_card(hdc, &m_rc, s(6), D_ACCENT_BRUSH, D_ACCENT_HOVER_PEN);

            let old_font = SelectObject(hdc, font_bold());
            SetTextColor(hdc, 0x000F0D0B);
            let mut letter_rc = m_rc;
            DrawTextW(
                hdc,
                windows_sys::w!("M"),
                -1,
                &mut letter_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(hdc, old_font);
        }
    }

    // Bottom title using compact bold font so full text fits inside 116px card with zero clipping
    let old_font = SelectObject(hdc, font_bold_sm());
    SetTextColor(
        hdc,
        if is_active {
            COLOR_TEXT_PRIMARY
        } else {
            COLOR_TEXT_SECONDARY
        },
    );
    let wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let mut title_rc = RECT {
        left: rc.left + s(4),
        top: preview_rc.bottom + s(4),
        right: rc.right - s(4),
        bottom: preview_rc.bottom + s(22),
    };
    DrawTextW(
        hdc,
        wide_title.as_ptr(),
        -1,
        &mut title_rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    // Active status label
    SelectObject(hdc, font_badge());
    SetTextColor(hdc, if is_active { COLOR_ACCENT } else { COLOR_TEXT_MUTED });
    let mut badge_rc = RECT {
        left: rc.left + s(4),
        top: title_rc.bottom,
        right: rc.right - s(4),
        bottom: rc.bottom - s(4),
    };
    let badge_text: *const u16 = if is_active {
        windows_sys::w!("● Active")
    } else {
        windows_sys::w!("Select")
    };
    DrawTextW(
        hdc,
        badge_text,
        -1,
        &mut badge_rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(hdc, old_font);
}

/// Draws modern segmented option controls.
pub unsafe fn draw_segmented_btn(
    hdc: HDC,
    rc: &RECT,
    text: &str,
    is_active: bool,
    is_hover: bool,
) {
    let bg = if is_active {
        D_SURFACE_BRUSH
    } else if is_hover {
        D_SURFACE_HOVER_BRUSH
    } else {
        D_CARD_BRUSH
    };
    let pen = if is_active {
        D_ACCENT_PEN
    } else if is_hover {
        D_BORDER_HOVER_PEN
    } else {
        D_BORDER_PEN
    };

    draw_rounded_card(hdc, rc, s(6), bg, pen);

    SetBkMode(hdc, TRANSPARENT as i32);
    let old_font = SelectObject(hdc, if is_active { font_bold() } else { font_ui() });
    SetTextColor(
        hdc,
        if is_active {
            COLOR_TEXT_PRIMARY
        } else {
            COLOR_TEXT_SECONDARY
        },
    );

    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let mut text_rc = RECT {
        left: rc.left + s(8),
        top: rc.top,
        right: rc.right - s(8),
        bottom: rc.bottom,
    };
    DrawTextW(
        hdc,
        wide.as_ptr(),
        -1,
        &mut text_rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(hdc, old_font);
}

/// Draws prominent action buttons.
pub unsafe fn draw_action_btn(
    hdc: HDC,
    rc: &RECT,
    text: &str,
    is_primary: bool,
    is_danger: bool,
    is_hover: bool,
    is_pressed: bool,
) {
    let (bg_color, border_color, text_color) = if is_primary {
        if is_pressed {
            (COLOR_ACCENT_DARK, COLOR_ACCENT_DARK, 0x00FFFFFF)
        } else if is_hover {
            (COLOR_ACCENT_HOVER, COLOR_ACCENT_HOVER, 0x00FFFFFF)
        } else {
            (COLOR_ACCENT, COLOR_ACCENT, 0x00FFFFFF)
        }
    } else if is_danger {
        if is_hover {
            (COLOR_SURFACE_HOVER, COLOR_WARNING, COLOR_WARNING)
        } else {
            (COLOR_CARD, COLOR_BORDER, COLOR_WARNING)
        }
    } else if is_hover {
        (COLOR_SURFACE_HOVER, COLOR_BORDER_HOVER, COLOR_TEXT_PRIMARY)
    } else {
        (COLOR_CARD, COLOR_BORDER, COLOR_TEXT_SECONDARY)
    };

    let brush = CreateSolidBrush(bg_color);
    let pen = CreatePen(PS_SOLID, 1, border_color);
    draw_rounded_card(hdc, rc, s(8), brush, pen);
    DeleteObject(pen);
    DeleteObject(brush);

    SetBkMode(hdc, TRANSPARENT as i32);
    let old_font = SelectObject(hdc, font_bold());
    SetTextColor(hdc, text_color);
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let mut text_rc = RECT {
        left: rc.left + s(8),
        top: rc.top,
        right: rc.right - s(8),
        bottom: rc.bottom,
    };
    DrawTextW(
        hdc,
        wide.as_ptr(),
        -1,
        &mut text_rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(hdc, old_font);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_constants() {
        assert_eq!(ODS_SELECTED, 0x0001);
        assert_eq!(BST_CHECKED, 1);
        assert_eq!(BST_UNCHECKED, 0);
        assert_eq!(DLG_COLOR_DANGER, crate::ui::theme::COLOR_DANGER);
    }
}
