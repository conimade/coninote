#![allow(non_snake_case, dead_code, clippy::all)]
//! Modal Apple-style colour picker for inline text / background colour.
//!
//! Mirrors the Android implementation (`ColorPickerDialog.kt`): a segmented
//! Grid / Wheel / Sliders control, a hue wheel with a saturation-value square,
//! RGB sliders and a persistent row of recent colours.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{Mutex, Once, OnceLock};

use coninote_core::json::Json;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EndPaint,
    GetStockObject, InvalidateRect, SelectObject, HBRUSH, HGDIOBJ, PAINTSTRUCT, SRCCOPY, WHITE_BRUSH,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetActiveWindow, GetFocus, ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetMessageW, GetWindowLongPtrW, GetWindowRect, IsWindow, LoadCursorW,
    RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW, TranslateMessage,
    CS_DROPSHADOW, CREATESTRUCTW, CW_USEDEFAULT, GWLP_USERDATA, IDC_ARROW, MSG,
    WM_CAPTURECHANGED, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WNDCLASSEXW, WS_CAPTION, WS_EX_DLGMODALFRAME, WS_POPUP,
    WS_SYSMENU, WS_VISIBLE,
};

use crate::gdi::{
    argb, Color, Graphics, GraphicsPath, Pen, RectF, SolidBrush, SMOOTHING_ANTIALIAS,
    TEXT_RENDERING_CLEARTYPE,
};
use crate::ui::{col, fonts};
use crate::ui_common::{draw_text, fill_round, stroke_round, utf8_to_wide, S, SF};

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

/// Default "Recent colors" grid (matches the reference picker).
const DEFAULT_RECENTS: [u32; 12] = [
    0xFF0A1FFF, 0xFFFFFF00, 0xFF0B1A45, 0xFFFFFFFF, 0xFFFF3B30, 0xFF1C1C1E,
    0xFF8B5A2B, 0xFFF27D72, 0xFFF4A6A6, 0xFFF5821F, 0xFF4B2BFF, 0xFF3B2416,
];

const MAX_RECENTS: usize = 32;

fn recents_path() -> Option<PathBuf> {
    let base = std::env::var("APPDATA").ok()?;
    Some(std::path::Path::new(&base).join("ConiNote").join("recent_colors.json"))
}

fn load_recents() -> Vec<u32> {
    if let Some(p) = recents_path() {
        if let Ok(s) = std::fs::read_to_string(&p) {
            let j = Json::parse_ok(&s);
            if let Json::Array(arr) = j {
                let mut out = Vec::new();
                for item in arr {
                    let c = match item {
                        Json::Number(_) => item.as_i64_or(0) as u64 as u32,
                        Json::String(ref h) => {
                            u32::from_str_radix(h.trim_start_matches('#'), 16).unwrap_or(0)
                        }
                        _ => 0,
                    };
                    if c != 0 && !out.contains(&c) {
                        out.push(c | 0xFF00_0000);
                    }
                    if out.len() >= MAX_RECENTS {
                        break;
                    }
                }
                if !out.is_empty() {
                    return out;
                }
            }
        }
    }
    DEFAULT_RECENTS.to_vec()
}

fn save_recents(list: &[u32]) {
    let Some(p) = recents_path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let json = Json::Array(list.iter().map(|&c| Json::Number(c as f64)).collect());
    let data = json.dump();
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, data.as_bytes()).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

fn recents() -> &'static Mutex<Vec<u32>> {
    static RECENTS: OnceLock<Mutex<Vec<u32>>> = OnceLock::new();
    RECENTS.get_or_init(|| Mutex::new(load_recents()))
}

fn recent_snapshot() -> Vec<u32> {
    recents().lock().map(|v| v.clone()).unwrap_or_default()
}

fn push_recent(c: u32) {
    if let Ok(mut v) = recents().lock() {
        v.retain(|&x| x != c);
        v.insert(0, c);
        v.truncate(MAX_RECENTS);
        save_recents(&v);
    }
}

// ---------------- colour maths ----------------

fn hsv_to_argb(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let hp = h / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let to = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    argb(255, to(r), to(g), to(b)).0
}

fn rgb_to_hsv(c: u32) -> (f32, f32, f32) {
    let r = ((c >> 16) & 0xFF) as f32 / 255.0;
    let g = ((c >> 8) & 0xFF) as f32 / 255.0;
    let b = (c & 0xFF) as f32 / 255.0;
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let h = if d <= 1e-6 {
        0.0
    } else if mx == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if mx == g {
        60.0 * (((b - r) / d) + 2.0)
    } else {
        60.0 * (((r - g) / d) + 4.0)
    };
    let s = if mx <= 1e-6 { 0.0 } else { d / mx };
    (h.rem_euclid(360.0), s, mx)
}

// ---------------- geometry ----------------

const MODE_GRID: usize = 0;
const MODE_WHEEL: usize = 1;
const MODE_SLIDERS: usize = 2;

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    Hue,
    Sv,
    Slider(usize),
}

struct Geo {
    u: f32,
    w: f32,
    cur_cx: f32,
    cur_cy: f32,
    cur_r: f32,
    drop_cx: f32,
    drop_cy: f32,
    tabs_bg: RectF,
    tabs: [RectF; 3],
    content: RectF,
    wheel_cx: f32,
    wheel_cy: f32,
    outer_r: f32,
    inner_r: f32,
    ring_w: f32,
    sv: RectF,
    track_x1: f32,
    track_x2: f32,
    slider_y: [f32; 3],
    recent_label: RectF,
    recents: [RectF; MAX_RECENTS],
    btn_default: RectF,
    btn_cancel: RectF,
    btn_apply: RectF,
}

fn geometry(w: f32, h: f32) -> Geo {
    let u = SF(1.0);
    let margin = 16.0 * u;
    let content_w = w - margin * 2.0;
    let content = RectF::new(margin, 98.0 * u, content_w, 230.0 * u);
    let wheel_cx = w * 0.5;
    let wheel_cy = content.Y + content.Height * 0.5;
    let outer_r = 112.0 * u;
    let ring_w = 22.0 * u;
    let inner_r = outer_r - ring_w;
    let sv_side = 120.0 * u;
    let sv = RectF::new(
        wheel_cx - sv_side * 0.5,
        wheel_cy - sv_side * 0.5,
        sv_side,
        sv_side,
    );
    let tabs_bg = RectF::new(margin, 58.0 * u, content_w, 30.0 * u);
    let tab_w = content_w / 3.0;
    let mk_tab = |i: usize| RectF::new(margin + i as f32 * tab_w, 58.0 * u, tab_w, 30.0 * u);

    let track_x1 = 42.0 * u;
    let track_x2 = w - margin - 46.0 * u;
    let slider_y = [150.0 * u, 213.0 * u, 276.0 * u];

    let gap_x = 4.0 * u;
    let cell = (content_w - gap_x * 7.0) / 8.0;
    let gap_y = 5.0 * u;
    let rec_y0 = 356.0 * u;
    let mut recents = [RectF::new(0.0, 0.0, 0.0, 0.0); MAX_RECENTS];
    for i in 0..MAX_RECENTS {
        let cx = i % 8;
        let cy = i / 8;
        recents[i] = RectF::new(
            margin + cx as f32 * (cell + gap_x),
            rec_y0 + cy as f32 * (cell + gap_y),
            cell,
            cell,
        );
    }
    let btn_w = 84.0 * u;
    let btn_h = 34.0 * u;
    let btn_y = 507.0 * u;
    let btn_apply = RectF::new(w - margin - btn_w, btn_y, btn_w, btn_h);
    let btn_cancel = RectF::new(btn_apply.X - 8.0 * u - btn_w, btn_y, btn_w, btn_h);
    let btn_default = RectF::new(margin, btn_y, 92.0 * u, btn_h);

    let _ = h;
    Geo {
        u,
        w,
        cur_cx: margin + 14.0 * u,
        cur_cy: 32.0 * u,
        cur_r: 13.0 * u,
        drop_cx: w - margin - 14.0 * u,
        drop_cy: 32.0 * u,
        tabs_bg,
        tabs: [mk_tab(0), mk_tab(1), mk_tab(2)],
        content,
        wheel_cx,
        wheel_cy,
        outer_r,
        inner_r,
        ring_w,
        sv,
        track_x1,
        track_x2,
        slider_y,
        recent_label: RectF::new(margin, 334.0 * u, content_w, 18.0 * u),
        recents,
        btn_default,
        btn_cancel,
        btn_apply,
    }
}

fn hit(r: &RectF, p: POINT) -> bool {
    r.contains(p.x as f32, p.y as f32)
}

// ---------------- state ----------------

struct ColorState {
    palette: &'static [u32],
    mode: usize,
    h: f32,
    s: f32,
    v: f32,
    drag: Drag,
    /// Outer `None` = cancelled (Escape / Cancel / close), `Some(None)` = Default,
    /// `Some(Some(argb))` = a chosen colour.
    result: Option<Option<u32>>,
}

impl ColorState {
    fn current(&self) -> u32 {
        hsv_to_argb(self.h, self.s, self.v)
    }
    fn set_from_color(&mut self, c: u32) {
        let (h, s, v) = rgb_to_hsv(c);
        self.h = h;
        self.s = s;
        self.v = v;
    }
    fn rgb(&self) -> (u8, u8, u8) {
        let c = self.current();
        (((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8)
    }
    fn set_channel(&mut self, ch: usize, value: f32) {
        let (mut r, mut g, mut b) = self.rgb();
        let v = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        match ch {
            0 => r = v,
            1 => g = v,
            _ => b = v,
        }
        self.set_from_color(argb(255, r, g, b).0);
    }
}

// ---------------- painting ----------------

fn inside_rounded_cell(x: f32, y: f32, side: f32, radius: f32) -> bool {
    let cx = if x < radius {
        radius
    } else if x > side - radius {
        side - radius
    } else {
        return true;
    };
    let cy = if y < radius {
        radius
    } else if y > side - radius {
        side - radius
    } else {
        return true;
    };
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= radius * radius
}

fn paint_wheel(gr: &Graphics, st: &ColorState, geo: &Geo) {
    let u = geo.u;
    // Hue ring: draw overlapping arc segments with per-segment colour.
    let mid_r = (geo.outer_r + geo.inner_r) * 0.5;
    let d = mid_r * 2.0;
    let segs = 180;
    let step = 360.0 / segs as f32;
    for i in 0..segs {
        let start = i as f32 * step;
        let path = GraphicsPath::new();
        path.add_arc(
            geo.wheel_cx - mid_r,
            geo.wheel_cy - mid_r,
            d,
            d,
            start,
            step + 0.8,
        );
        let pen = Pen::new(Color(hsv_to_argb(start + step * 0.5, 1.0, 1.0)), geo.ring_w);
        gr.draw_path(&pen, &path);
    }

    // Saturation / value square.
    let side = geo.sv.Width;
    let n = 44usize;
    let cell = side / n as f32;
    let radius = 10.0 * u;
    for iy in 0..n {
        for ix in 0..n {
            let lx = (ix as f32 + 0.5) * cell;
            let ly = (iy as f32 + 0.5) * cell;
            if !inside_rounded_cell(lx, ly, side, radius) {
                continue;
            }
            let s = lx / side;
            let v = 1.0 - ly / side;
            let c = hsv_to_argb(st.h, s, v);
            let br = SolidBrush::new(Color(c));
            gr.fill_rectangle(
                &br,
                geo.sv.X + ix as f32 * cell,
                geo.sv.Y + iy as f32 * cell,
                cell + 0.6,
                cell + 0.6,
            );
        }
    }
    // Subtle border around the SV square.
    stroke_round(gr, &geo.sv, radius, argb(36, 0, 0, 0), 1.0 * u);

    // Hue marker on the ring.
    let ang = st.h.to_radians();
    let mx = geo.wheel_cx + ang.cos() * mid_r;
    let my = geo.wheel_cy + ang.sin() * mid_r;
    let mr = 8.0 * u;
    {
        let br = SolidBrush::new(Color(hsv_to_argb(st.h, 1.0, 1.0)));
        gr.fill_ellipse(&br, mx - mr, my - mr, mr * 2.0, mr * 2.0);
        let outer = Pen::new(argb(70, 0, 0, 0), 1.5 * u);
        gr.draw_ellipse(&outer, mx - mr - 0.5 * u, my - mr - 0.5 * u, mr * 2.0 + u, mr * 2.0 + u);
        let white = Pen::new(argb(255, 255, 255, 255), 2.5 * u);
        gr.draw_ellipse(&white, mx - mr, my - mr, mr * 2.0, mr * 2.0);
    }

    // SV marker.
    let sx = geo.sv.X + st.s * side;
    let sy = geo.sv.Y + (1.0 - st.v) * side;
    let sr = 7.0 * u;
    {
        let br = SolidBrush::new(Color(st.current()));
        gr.fill_ellipse(&br, sx - sr, sy - sr, sr * 2.0, sr * 2.0);
        let outer = Pen::new(argb(80, 0, 0, 0), 1.5 * u);
        gr.draw_ellipse(&outer, sx - sr - 0.5 * u, sy - sr - 0.5 * u, sr * 2.0 + u, sr * 2.0 + u);
        let white = Pen::new(argb(255, 255, 255, 255), 2.5 * u);
        gr.draw_ellipse(&white, sx - sr, sy - sr, sr * 2.0, sr * 2.0);
    }
}

fn paint_sliders(gr: &Graphics, st: &ColorState, geo: &Geo) {
    let u = geo.u;
    let (r, g, b) = st.rgb();
    let vals = [r, g, b];
    let labels = ["R", "G", "B"];
    let x1 = geo.track_x1;
    let x2 = geo.track_x2;
    let tw = x2 - x1;
    let th = 10.0 * u;
    for i in 0..3 {
        let cy = geo.slider_y[i];
        // Label.
        draw_text(
            gr,
            labels[i],
            fonts().semi13,
            &RectF::new(16.0 * u, cy - 11.0 * u, 18.0 * u, 22.0 * u),
            col::TEXT,
            0,
            false,
            true,
        );
        // Track background.
        let track = RectF::new(x1, cy - th * 0.5, tw, th);
        fill_round(gr, &track, th * 0.5, col::HAIR);
        // Gradient segments for this channel.
        let segs = 48usize;
        let seg_w = tw / segs as f32;
        for k in 0..segs {
            let f = (k as f32 + 0.5) / segs as f32;
            let mut rr = r;
            let mut gg = g;
            let mut bb = b;
            let ch = (f * 255.0).round() as u8;
            match i {
                0 => rr = ch,
                1 => gg = ch,
                _ => bb = ch,
            }
            let br = SolidBrush::new(argb(255, rr, gg, bb));
            let inset = 2.0 * u;
            let sh = th - inset * 2.0;
            gr.fill_rectangle(
                &br,
                x1 + k as f32 * seg_w,
                cy - sh * 0.5,
                seg_w + 0.5,
                sh,
            );
        }
        // Thumb.
        let frac = vals[i] as f32 / 255.0;
        let tx = x1 + frac * tw;
        let tr = 9.0 * u;
        let br = SolidBrush::new(Color(0xFFFFFFFF));
        gr.fill_ellipse(&br, tx - tr, cy - tr, tr * 2.0, tr * 2.0);
        let pen = Pen::new(argb(255, 174, 174, 178), 1.5 * u);
        gr.draw_ellipse(&pen, tx - tr, cy - tr, tr * 2.0, tr * 2.0);
        // Numeric value.
        let val = format!("{}", vals[i]);
        draw_text(
            gr,
            &val,
            fonts().ui13,
            &RectF::new(x2 + 8.0 * u, cy - 11.0 * u, 38.0 * u, 22.0 * u),
            col::TEXT2,
            2,
            false,
            true,
        );
    }
}

fn paint_grid(gr: &Graphics, palette: &[u32], geo: &Geo) {
    let count = palette.len();
    if count == 0 {
        return;
    }
    let cols = 4usize;
    let rows = (count + cols - 1) / cols;
    let sw = 46.0 * geo.u;
    let gap = 14.0 * geo.u;
    let area = &geo.content;
    let total_w = cols as f32 * sw + (cols - 1) as f32 * gap;
    let total_h = rows as f32 * sw + (rows - 1) as f32 * gap;
    let x0 = area.X + (area.Width - total_w) * 0.5;
    let y0 = area.Y + (area.Height - total_h) * 0.5;
    for (i, &c) in palette.iter().enumerate() {
        let cx = i % cols;
        let cy = i / cols;
        let r = RectF::new(x0 + cx as f32 * (sw + gap), y0 + cy as f32 * (sw + gap), sw, sw);
        stroke_round(gr, &r, 11.0 * geo.u, col::HAIR, 1.0 * geo.u);
        let inner = RectF::new(r.X + 1.5 * geo.u, r.Y + 1.5 * geo.u, sw - 3.0 * geo.u, sw - 3.0 * geo.u);
        fill_round(gr, &inner, 10.0 * geo.u, Color(c));
    }
}

fn paint_dropper(gr: &Graphics, cx: f32, cy: f32, u: f32) {
    let pen = Pen::new(col::TEXT2, 1.8 * u);
    // Diagonal dropper body + tip + top bulb.
    gr.draw_line(&pen, cx - 6.0 * u, cy + 6.0 * u, cx + 4.0 * u, cy - 4.0 * u);
    gr.draw_line(&pen, cx - 6.0 * u, cy + 6.0 * u, cx - 4.0 * u, cy + 2.0 * u);
    let br = SolidBrush::new(Color(0xFF6E6E73));
    gr.fill_ellipse(&br, cx + 1.0 * u, cy - 7.0 * u, 6.0 * u, 6.0 * u);
    let pen2 = Pen::new(col::TEXT2, 1.4 * u);
    gr.draw_line(&pen2, cx + 0.5 * u, cy - 2.0 * u, cx + 3.0 * u, cy + 0.5 * u);
}

fn paint_dialog(gr: &Graphics, hwnd: HWND, st: &ColorState) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let geo = geometry(rc.right as f32, rc.bottom as f32);
    let u = geo.u;

    // Card background.
    let br = SolidBrush::new(Color(0xFFFFFFFF));
    gr.fill_rectangle(&br, 0.0, 0.0, rc.right as f32, rc.bottom as f32);

    // Current colour circle (click to apply).
    let cur = Color(st.current());
    let cur_br = SolidBrush::new(cur);
    gr.fill_ellipse(
        &cur_br,
        geo.cur_cx - geo.cur_r,
        geo.cur_cy - geo.cur_r,
        geo.cur_r * 2.0,
        geo.cur_r * 2.0,
    );
    let cur_pen = Pen::new(col::HAIR, 1.0 * u);
    gr.draw_ellipse(
        &cur_pen,
        geo.cur_cx - geo.cur_r,
        geo.cur_cy - geo.cur_r,
        geo.cur_r * 2.0,
        geo.cur_r * 2.0,
    );
    paint_dropper(gr, geo.drop_cx, geo.drop_cy, u);

    // Segmented control.
    fill_round(gr, &geo.tabs_bg, 10.0 * u, Color(0xFFECECF0));
    let labels = ["Grid", "Wheel", "Sliders"];
    for i in 0..3 {
        let r = &geo.tabs[i];
        if st.mode == i {
            let pill = RectF::new(r.X + 2.0 * u, r.Y + 2.0 * u, r.Width - 4.0 * u, r.Height - 4.0 * u);
            fill_round(gr, &pill, 8.0 * u, Color(0xFFFFFFFF));
            stroke_round(gr, &pill, 8.0 * u, argb(28, 0, 0, 0), 1.0 * u);
            draw_text(gr, labels[i], fonts().semi13, r, col::TEXT, 1, false, true);
        } else {
            draw_text(gr, labels[i], fonts().ui13, r, col::TEXT2, 1, false, true);
        }
    }

    // Content for the selected tab.
    match st.mode {
        MODE_GRID => paint_grid(gr, st.palette, &geo),
        MODE_WHEEL => paint_wheel(gr, st, &geo),
        _ => paint_sliders(gr, st, &geo),
    }

    // Recent colours.
    draw_text(
        gr,
        "Recent colors",
        fonts().ui13,
        &geo.recent_label,
        col::TEXT2,
        0,
        false,
        true,
    );
    let recent = recent_snapshot();
    for (i, r) in geo.recents.iter().enumerate() {
        let c = recent.get(i).copied();
        match c {
            Some(c) => {
                fill_round(gr, r, 6.0 * u, Color(c));
                stroke_round(gr, r, 6.0 * u, col::HAIR, 1.0 * u);
            }
            None => {
                // Empty slot placeholder so the 8x4 grid looks tidy.
                stroke_round(gr, r, 6.0 * u, col::HAIR_SOFT, 1.0 * u);
            }
        }
    }

    // Buttons.
    fill_round(gr, &geo.btn_default, 8.0 * u, col::TOOLBAR);
    stroke_round(gr, &geo.btn_default, 8.0 * u, col::HAIR, 1.0 * u);
    draw_text(gr, "Default", fonts().ui13, &geo.btn_default, col::TEXT, 1, false, true);

    fill_round(gr, &geo.btn_cancel, 8.0 * u, col::TOOLBAR);
    stroke_round(gr, &geo.btn_cancel, 8.0 * u, col::HAIR, 1.0 * u);
    draw_text(gr, "Cancel", fonts().ui13, &geo.btn_cancel, col::TEXT, 1, false, true);

    fill_round(gr, &geo.btn_apply, 8.0 * u, Color(0xFF007AFF));
    draw_text(gr, "Apply", fonts().semi13, &geo.btn_apply, Color(0xFFFFFFFF), 1, false, true);
}

// ---------------- interaction helpers ----------------

fn update_wheel_drag(st: &mut ColorState, geo: &Geo, pt: POINT) {
    let dx = pt.x as f32 - geo.wheel_cx;
    let dy = pt.y as f32 - geo.wheel_cy;
    let dist = (dx * dx + dy * dy).sqrt();
    match st.drag {
        Drag::Hue => {
            let mut ang = dy.atan2(dx).to_degrees();
            if ang < 0.0 {
                ang += 360.0;
            }
            st.h = ang;
        }
        Drag::Sv => {
            let _ = dist;
            st.s = ((pt.x as f32 - geo.sv.X) / geo.sv.Width).clamp(0.0, 1.0);
            st.v = (1.0 - (pt.y as f32 - geo.sv.Y) / geo.sv.Height).clamp(0.0, 1.0);
        }
        Drag::Slider(ch) => {
            let t = ((pt.x as f32 - geo.track_x1) / (geo.track_x2 - geo.track_x1)).clamp(0.0, 1.0);
            st.set_channel(ch, t);
        }
        Drag::None => {}
    }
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
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(hwnd, &mut rc);
            let w = rc.right.max(1);
            let h = rc.bottom.max(1);
            // Double-buffer the whole dialog so live dragging never flickers.
            let memdc = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old = SelectObject(memdc, bmp as HGDIOBJ);
            {
                let gr = Graphics::from_hdc(memdc);
                gr.set_smoothing_mode(SMOOTHING_ANTIALIAS);
                gr.set_text_rendering_hint(TEXT_RENDERING_CLEARTYPE);
                if !state.is_null() {
                    paint_dialog(&gr, hwnd, &*state);
                }
            }
            BitBlt(hdc, 0, 0, w, h, memdc, 0, 0, SRCCOPY);
            SelectObject(memdc, old);
            if !bmp.is_null() {
                DeleteObject(bmp as HGDIOBJ);
            }
            if !memdc.is_null() {
                DeleteDC(memdc);
            }
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_LBUTTONDOWN => {
            if !state.is_null() {
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                let geo = geometry(rc.right as f32, rc.bottom as f32);
                let u = geo.u;
                let pt = POINT {
                    x: (lp & 0xFFFF) as i16 as i32,
                    y: ((lp >> 16) & 0xFFFF) as i16 as i32,
                };
                let st = &mut *state;
                let px = pt.x as f32;
                let py = pt.y as f32;

                // Top-left current colour circle = Apply.
                let cdx = px - geo.cur_cx;
                let cdy = py - geo.cur_cy;
                if cdx * cdx + cdy * cdy <= (geo.cur_r + 4.0 * u) * (geo.cur_r + 4.0 * u) {
                    let c = st.current();
                    push_recent(c);
                    st.result = Some(Some(c));
                    DestroyWindow(hwnd);
                    return 0;
                }
                // Segmented tabs.
                for i in 0..3 {
                    if hit(&geo.tabs[i], pt) {
                        st.mode = i;
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        return 0;
                    }
                }
                // Buttons.
                if hit(&geo.btn_default, pt) {
                    st.result = Some(None);
                    DestroyWindow(hwnd);
                    return 0;
                }
                if hit(&geo.btn_cancel, pt) {
                    st.result = None;
                    DestroyWindow(hwnd);
                    return 0;
                }
                if hit(&geo.btn_apply, pt) {
                    let c = st.current();
                    push_recent(c);
                    st.result = Some(Some(c));
                    DestroyWindow(hwnd);
                    return 0;
                }
                // Recent colours (apply immediately).
                for (i, r) in geo.recents.iter().enumerate() {
                    if hit(r, pt) {
                        if let Some(&c) = recent_snapshot().get(i) {
                            push_recent(c);
                            st.result = Some(Some(c));
                            DestroyWindow(hwnd);
                            return 0;
                        }
                    }
                }
                match st.mode {
                    MODE_GRID => {
                        let palette = st.palette;
                        let count = palette.len();
                        if count > 0 {
                            let cols = 4usize;
                            let rows = (count + cols - 1) / cols;
                            let sw = 46.0 * u;
                            let gap = 14.0 * u;
                            let total_w = cols as f32 * sw + (cols - 1) as f32 * gap;
                            let total_h = rows as f32 * sw + (rows - 1) as f32 * gap;
                            let x0 = geo.content.X + (geo.content.Width - total_w) * 0.5;
                            let y0 = geo.content.Y + (geo.content.Height - total_h) * 0.5;
                            for i in 0..count {
                                let cx = i % cols;
                                let cy = i / cols;
                                let r = RectF::new(
                                    x0 + cx as f32 * (sw + gap),
                                    y0 + cy as f32 * (sw + gap),
                                    sw,
                                    sw,
                                );
                                if hit(&r, pt) {
                                    let c = palette[i];
                                    push_recent(c);
                                    st.result = Some(Some(c));
                                    DestroyWindow(hwnd);
                                    return 0;
                                }
                            }
                        }
                    }
                    MODE_WHEEL => {
                        if hit(&geo.sv, pt) {
                            st.drag = Drag::Sv;
                            SetCapture(hwnd);
                            update_wheel_drag(st, &geo, pt);
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            return 0;
                        }
                        let dx = px - geo.wheel_cx;
                        let dy = py - geo.wheel_cy;
                        let dist = (dx * dx + dy * dy).sqrt();
                        if dist >= geo.inner_r - 4.0 * u && dist <= geo.outer_r + 4.0 * u {
                            st.drag = Drag::Hue;
                            SetCapture(hwnd);
                            update_wheel_drag(st, &geo, pt);
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            return 0;
                        }
                    }
                    _ => {
                        for i in 0..3 {
                            if px >= geo.track_x1 - 14.0 * u
                                && px <= geo.track_x2 + 14.0 * u
                                && (py - geo.slider_y[i]).abs() <= 20.0 * u
                            {
                                st.drag = Drag::Slider(i);
                                SetCapture(hwnd);
                                update_wheel_drag(st, &geo, pt);
                                InvalidateRect(hwnd, std::ptr::null(), 0);
                                return 0;
                            }
                        }
                    }
                }
            }
            return 0;
        }
        WM_MOUSEMOVE => {
            if !state.is_null() && (*state).drag != Drag::None {
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                let geo = geometry(rc.right as f32, rc.bottom as f32);
                let pt = POINT {
                    x: (lp & 0xFFFF) as i16 as i32,
                    y: ((lp >> 16) & 0xFFFF) as i16 as i32,
                };
                update_wheel_drag(&mut *state, &geo, pt);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if !state.is_null() && (*state).drag != Drag::None {
                (*state).drag = Drag::None;
                if msg == WM_LBUTTONUP {
                    ReleaseCapture();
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

/// Show the colour picker.
/// - `Some(Some(argb))`: a colour was chosen
/// - `Some(None)`: Default was clicked (reset the style)
/// - `None`: cancelled / closed without applying anything
pub fn pick_color(title: &str, palette: &'static [u32]) -> Option<Option<u32>> {
    register_class();
    unsafe {
        let mut state = Box::new(ColorState {
            palette,
            mode: MODE_WHEEL,
            h: 225.0,
            s: 1.0,
            v: 1.0,
            drag: Drag::None,
            result: None,
        });
        let ps: *mut ColorState = &mut *state;
        let prev_focus = GetFocus();
        let mut owner = GetActiveWindow();
        if owner.is_null() {
            owner = crate::ui::g().hwnd;
        }
        let cw = S(300);
        let ch = S(557);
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
        SetFocus(dlg);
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
