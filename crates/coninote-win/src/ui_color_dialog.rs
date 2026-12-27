#![allow(non_snake_case, dead_code, clippy::all)]
//! Modal color-swatch picker for inline text / background colour,
//! matching the Android format sheet palettes.

use std::ffi::c_void;
use std::sync::Once;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetStockObject, ScreenToClient, HBRUSH, PAINTSTRUCT, WHITE_BRUSH,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetActiveWindow, GetFocus, SetFocus, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetMessageW, GetWindowLongPtrW, GetWindowRect, IsWindow, LoadCursorW,
    RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW, TranslateMessage,
    CS_DROPSHADOW, CREATESTRUCTW, CW_USEDEFAULT, GWLP_USERDATA, IDC_ARROW, MSG,
    WM_CLOSE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_NCCREATE, WM_PAINT, WNDCLASSEXW, WS_CAPTION,
    WS_EX_DLGMODALFRAME, WS_POPUP, WS_SYSMENU, WS_VISIBLE,
};

use crate::gdi::{
    Color, Graphics, Pen, RectF, SMOOTHING_ANTIALIAS, TEXT_RENDERING_CLEARTYPE,
};
use crate::ui::{col, fonts};
use crate::ui_common::{draw_text, fill_round, utf8_to_wide, S, SF};

/// Android `textColorPalette()` values, as GDI+ ARGB.
pub const TEXT_COLOR_PALETTE: &[u32] = &[
    0xFF1C1C1E, 0xFF8E8E93, 0xFFFF3B30, 0xFFFF9500, 0xFFE5A900,
    0xFF34C759, 0xFF30B0C7, 0xFF007AFF, 0xFF5856D6, 0xFFAF52DE,
    0xFFFF2D55,
];

/// Android `backgroundPalette()` values, as GDI+ ARGB.
pub const BG_COLOR_PALETTE: &[u32] = &[
    0xFFFFF3B0, 0xFFFFE0B2, 0xFFFFCDD2, 0xFFF8BBD0, 0xFFE1BEE7,
    0xFFBBDEFB, 0xFFB2EBF2, 0xFFC8E6C9, 0xFFF0F4C3, 0xFFE0E0E0,
];

const COLS: usize = 5;

struct ColorState {
    palette: &'static [u32],
    result: Option<u32>,
}

struct SwatchRects {
    swatches: Vec<RectF>,
    default_btn: RectF,
    cancel_btn: RectF,
}

fn geometry(w: i32, _h: i32, count: usize) -> SwatchRects {
    let margin = S(14) as f32;
    let cell_w = (w as f32 - margin * 2.0) / COLS as f32;
    let cell_h = S(52) as f32;
    let sw = S(44) as f32;
    let mut swatches = Vec::with_capacity(count);
    for i in 0..count {
        let col = (i % COLS) as f32;
        let row = (i / COLS) as f32;
        let x = margin + col * cell_w + (cell_w - sw) * 0.5;
        let y = S(16) as f32 + row * cell_h + S(4) as f32;
        swatches.push(RectF::new(x, y, sw, sw));
    }
    let rows = (count + COLS - 1) / COLS;
    let btn_y = S(16) as f32 + rows as f32 * cell_h + S(6) as f32;
    let btn_w = S(92) as f32;
    let btn_h = S(32) as f32;
    let cancel_btn = RectF::new(w as f32 - margin - btn_w, btn_y, btn_w, btn_h);
    let default_btn = RectF::new(cancel_btn.X - S(8) as f32 - btn_w, btn_y, btn_w, btn_h);
    SwatchRects { swatches, default_btn, cancel_btn }
}

fn hit(r: &RectF, pt: POINT) -> bool {
    r.contains(pt.x as f32, pt.y as f32)
}

unsafe extern "system" fn ColorDialogWndProc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ColorState;
    match msg {
        WM_NCCREATE => {
            let cs = lp as *const CREATESTRUCTW;
            if !cs.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
            }
            return 1;
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(hwnd, &mut rc);
            let gr = Graphics::from_hdc(hdc);
            gr.set_smoothing_mode(SMOOTHING_ANTIALIAS);
            gr.set_text_rendering_hint(TEXT_RENDERING_CLEARTYPE);
            let palette = if state.is_null() { TEXT_COLOR_PALETTE } else { (*state).palette };
            let geo = geometry(rc.right, rc.bottom, palette.len());
            for (i, r) in geo.swatches.iter().enumerate() {
                fill_round(
                    &gr,
                    &RectF::new(r.X - SF(0.8), r.Y - SF(0.8), r.Width + SF(1.6), r.Height + SF(1.6)),
                    SF(10.0),
                    col::HAIR,
                );
                fill_round(&gr, r, SF(9.0), Color(palette[i]));
            }
            fill_round(&gr, &geo.default_btn, SF(6.0), col::TOOLBAR);
            fill_round(&gr, &geo.cancel_btn, SF(6.0), col::TOOLBAR);
            let pen = Pen::new(col::HAIR, SF(1.0));
            gr.draw_rectangle(&pen, geo.default_btn.X, geo.default_btn.Y, geo.default_btn.Width, geo.default_btn.Height);
            gr.draw_rectangle(&pen, geo.cancel_btn.X, geo.cancel_btn.Y, geo.cancel_btn.Width, geo.cancel_btn.Height);
            draw_text(&gr, "Default", fonts().ui13, &geo.default_btn, col::TEXT, 1, false, true);
            draw_text(&gr, "Cancel", fonts().ui13, &geo.cancel_btn, col::TEXT, 1, false, true);
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_LBUTTONDOWN => {
            if !state.is_null() {
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                let palette: &'static [u32] = (*state).palette;
                let geo = geometry(rc.right, rc.bottom, palette.len());
                let mut pt = POINT {
                    x: ((wp as usize) & 0xFFFF) as i32,
                    y: (((wp as usize) >> 16) & 0xFFFF) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                for (i, r) in geo.swatches.iter().enumerate() {
                    if hit(r, pt) {
                        (*state).result = Some((*state).palette[i]);
                        DestroyWindow(hwnd);
                        return 0;
                    }
                }
                if hit(&geo.default_btn, pt) || hit(&geo.cancel_btn, pt) {
                    (*state).result = None;
                    DestroyWindow(hwnd);
                    return 0;
                }
            }
            return 0;
        }
        WM_KEYDOWN => {
            if wp == VK_ESCAPE as usize {
                if !state.is_null() {
                    (*state).result = None;
                }
                DestroyWindow(hwnd);
                return 0;
            }
        }
        WM_CLOSE => {
            if !state.is_null() {
                (*state).result = None;
            }
            DestroyWindow(hwnd);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn register_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.style = CS_DROPSHADOW;
        wc.lpfnWndProc = Some(ColorDialogWndProc);
        wc.hInstance = GetModuleHandleW(std::ptr::null());
        wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        wc.hbrBackground = GetStockObject(WHITE_BRUSH) as HBRUSH;
        let cls = utf8_to_wide("ConiNoteColorDialog");
        wc.lpszClassName = cls.as_ptr();
        RegisterClassExW(&wc);
    });
}

/// Show the palette picker. Returns `Some(argb)` for a swatch,
/// or `None` for Default / Cancel.
pub fn pick_color(title: &str, palette: &'static [u32]) -> Option<u32> {
    register_class();
    unsafe {
        let mut state = Box::new(ColorState { palette, result: None });
        let ps: *mut ColorState = &mut *state;
        let prev_focus = GetFocus();
        let mut owner = GetActiveWindow();
        if owner.is_null() {
            owner = crate::ui::g().hwnd;
        }
        let rows = (palette.len() + COLS - 1) / COLS;
        let cw = S((14 * 2 + COLS * 52) as i32);
        let ch = S((16 + rows * 52 + 6 + 32 + 14) as i32);
        let mut rc = RECT { left: 0, top: 0, right: cw, bottom: ch };
        AdjustWindowRectEx(&mut rc, WS_POPUP | WS_CAPTION | WS_SYSMENU, 0, 0);
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        let mut orc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if !owner.is_null() {
            GetWindowRect(owner, &mut orc);
        }
        let x = if !owner.is_null() {
            orc.left + ((orc.right - orc.left) - w) / 2
        } else {
            CW_USEDEFAULT
        };
        let y = if !owner.is_null() {
            orc.top + ((orc.bottom - orc.top) - h) / 2
        } else {
            CW_USEDEFAULT
        };
        let cls = utf8_to_wide("ConiNoteColorDialog");
        let title_w = utf8_to_wide(title);
        let dlg = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls.as_ptr(),
            title_w.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            x,
            y,
            w,
            h,
            owner,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            ps as *const c_void,
        );
        if dlg.is_null() {
            return None;
        }
        if !owner.is_null() {
            EnableWindow(owner, 0);
        }
        let mut msg: MSG = std::mem::zeroed();
        while IsWindow(dlg) != 0 && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !owner.is_null() {
            EnableWindow(owner, 1);
            SetForegroundWindow(owner);
            if !prev_focus.is_null() && IsWindow(prev_focus) != 0 {
                SetFocus(prev_focus);
            } else if !crate::ui::g().hwnd.is_null() {
                SetFocus(crate::ui::g().hwnd);
            }
        }
        state.result
    }
}
