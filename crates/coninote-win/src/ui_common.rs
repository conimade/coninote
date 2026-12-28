#![allow(non_snake_case, dead_code, clippy::all)]
//! Common helpers shared by every window: UTF-8/UTF-16 conversion, text
//! trimming, note title/body splitting, DPI scaling, rounded-rect drawing,
//! text drawing, font/GDI resource lifetime and vector icons.
//!
//! Ported from `windows/src/ui_common.cpp`.

use coninote_core::Note;
use windows_sys::Win32::Foundation::{FILETIME, RECT, SYSTEMTIME};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HFONT, OUT_DEFAULT_PRECIS,
};

use crate::gdi::{
    font_create, font_delete, font_family_create, font_family_delete, rgb, Color, Font, Graphics,
    GraphicsPath, Pen, PointF, RectF, SolidBrush, StringFormat, ALIGN_CENTER, ALIGN_FAR, ALIGN_NEAR,
    FONT_STYLE_BOLD, FONT_STYLE_ITALIC, FONT_STYLE_REGULAR, FORMAT_FLAGS_MEASURE_TRAILING_SPACES,
    FORMAT_FLAGS_NO_WRAP, HOTKEY_PREFIX_NONE, LINE_CAP_ROUND, LINE_JOIN_ROUND,
    TRIMMING_ELLIPSIS_CHARACTER, TRIMMING_NONE,
};
use crate::ui::{
    ff_math, ff_mono, ff_semibold, ff_ui, fonts, g, set_ff_math, set_ff_mono, set_ff_semibold,
    set_ff_ui, TitleBody, BR_SEARCH, BR_SIDEBAR, BR_TOOLBAR, BR_WHITE, HF_BODY, HF_DIALOG_TITLE,
    HF_SEARCH, HF_SMALL, HF_TITLE, HF_UI, ICON_CHECKLIST, ICON_CLOUD, ICON_COMPOSE, ICON_EYE,
    ICON_FOLDER, ICON_FOLDER_PLUS, ICON_LINK, ICON_LOCK, ICON_MORE, ICON_NOTE, ICON_PENCIL,
    ICON_PHOTO, ICON_PIN, ICON_PLUS, ICON_RESTORE, ICON_SEARCH, ICON_SHARE, ICON_SIDEBAR,
    ICON_SIGMA, ICON_TABLE, ICON_TAG, ICON_TRASH, ICON_UNLOCK,
};

// ---------------- string conversion ----------------

/// UTF-8 -> UTF-16 with a trailing NUL (usable as `PCWSTR`).
pub fn utf8_to_wide(s: &str) -> Vec<u16> {
    let mut w: Vec<u16> = s.encode_utf16().collect();
    w.push(0);
    w
}

/// UTF-8 -> UTF-16 without a trailing NUL.
pub fn to_utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// UTF-16 -> UTF-8, stopping at the first NUL.
pub fn from_utf16(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

/// UTF-16 -> UTF-8, stopping at the first NUL (C++ name kept for parity).
pub fn wide_to_utf8(w: &[u16]) -> String {
    from_utf16(w)
}

fn is_ascii_space(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\r' || c == '\n'
}

pub fn trim_ascii(s: &str) -> String {
    s.trim_matches(is_ascii_space).to_string()
}

pub fn lower_ascii(s: &str) -> String {
    s.to_ascii_lowercase()
}

pub fn normalize_lf(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c != '\r' {
            out.push(c);
        }
    }
    out
}

pub fn lf_to_wide_crlf(s: &str) -> Vec<u16> {
    let mut out = String::with_capacity(s.len() + 32);
    let mut prev = '\0';
    for c in s.chars() {
        if c == '\n' && prev != '\r' {
            out.push('\r');
        }
        out.push(c);
        prev = c;
    }
    utf8_to_wide(&out)
}

pub fn split_lines(s: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c == '\n' {
            if cur.ends_with('\r') {
                cur.pop();
            }
            lines.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    if cur.ends_with('\r') {
        cur.pop();
    }
    lines.push(cur);
    lines
}

// ---------------- time ----------------

#[link(name = "kernel32")]
extern "system" {
    fn FileTimeToSystemTime(lpFileTime: *const FILETIME, lpSystemTime: *mut SYSTEMTIME) -> i32;
    fn SystemTimeToTzSpecificLocalTime(
        lpTimeZoneInformation: *const core::ffi::c_void,
        lpUniversalTime: *const SYSTEMTIME,
        lpLocalTime: *mut SYSTEMTIME,
    ) -> i32;
}

/// "Month D, YYYY at HH:MM" in local time (macOS Notes style).
pub fn macos_timestamp(epoch_ms: i64) -> String {
    if epoch_ms <= 0 {
        return String::new();
    }
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let secs = epoch_ms / 1000;
    // 100ns ticks since 1601-01-01.
    let ft100 = secs as i128 * 10_000_000 + 116_444_736_000_000_000i128;
    if ft100 < 0 || ft100 > u64::MAX as i128 {
        return String::new();
    }
    let ft = FILETIME {
        dwLowDateTime: (ft100 as u64 & 0xFFFF_FFFF) as u32,
        dwHighDateTime: (ft100 as u64 >> 32) as u32,
    };
    let mut utc = SYSTEMTIME {
        wYear: 0,
        wMonth: 0,
        wDayOfWeek: 0,
        wDay: 0,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };
    let mut local = utc;
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0 {
            return String::new();
        }
        if SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0 {
            local = utc;
        }
    }
    let mon = (((local.wMonth as i32) - 1) % 12 + 12) % 12;
    format!(
        "{} {}, {} at {:02}:{:02}",
        MONTHS[mon as usize], local.wDay, local.wYear, local.wHour, local.wMinute
    )
}

// ---------------- note title / body ----------------

fn strip_title_markers(t: &str) -> String {
    let mut s = coninote_core::BlockDocument::inline_to_plain(t);
    s = s.replace("++", "");
    trim_ascii(&s)
}

pub fn split_note(note: &Note) -> TitleBody {
    let lines = split_lines(&normalize_lf(&note.body));
    let mut idx = 0usize;
    while idx < lines.len() && trim_ascii(&lines[idx]).is_empty() {
        idx += 1;
    }

    let mut title = String::new();
    if idx < lines.len() {
        let mut t = trim_ascii(&lines[idx]);
        let bytes = t.as_bytes();
        let mut p = 0usize;
        while p < bytes.len() && bytes[p] == b'#' {
            p += 1;
        }
        if p > 0 && (p == bytes.len() || bytes[p] == b' ') {
            t = trim_ascii(&t[p..]);
        }
        if t.starts_with("- [ ] ") || t.starts_with("- [x] ") || t.starts_with("- [X] ") {
            t = trim_ascii(&t[6..]);
        } else if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
            t = trim_ascii(&t[2..]);
        } else {
            let tb = t.as_bytes();
            let mut q = 0usize;
            while q < tb.len() && tb[q].is_ascii_digit() {
                q += 1;
            }
            if q > 0 && q + 1 < tb.len() && tb[q] == b'.' && tb[q + 1] == b' ' {
                t = trim_ascii(&t[q + 2..]);
            }
        }
        title = strip_title_markers(&t);
        idx += 1;
    }

    while idx < lines.len() && trim_ascii(&lines[idx]).is_empty() {
        idx += 1;
    }
    let mut rest = String::new();
    if idx < lines.len() {
        rest = lines[idx..].join("\n");
    }

    if title.is_empty() {
        title = if note.title.is_empty() {
            "New Note".to_string()
        } else {
            strip_title_markers(&note.title)
        };
    }
    TitleBody { title, rest }
}

pub fn join_note_body(title: &str, rest: &str) -> String {
    let mut t = trim_ascii(title);
    if t.is_empty() {
        t = "New Note".to_string();
    }
    let mut body = String::with_capacity(t.len() + rest.len() + 8);
    body.push_str("# ");
    body.push_str(&t);
    body.push_str("\n\n");
    body.push_str(rest);
    body
}

// ---------------- scaling / rects ----------------

pub fn S(v: i32) -> i32 {
    (v as f32 * g().scale).round() as i32
}

pub fn SF(v: f32) -> f32 {
    v * g().scale
}

pub fn to_rect(r: &RectF) -> RECT {
    RECT {
        left: r.X.floor() as i32,
        top: r.Y.floor() as i32,
        right: (r.X + r.Width).ceil() as i32,
        bottom: (r.Y + r.Height).ceil() as i32,
    }
}

pub fn from_rect(r: RECT) -> RectF {
    RectF::from_rect(r)
}

// ---------------- rounded rectangles ----------------

pub fn add_round_rect(path: &GraphicsPath, r: &RectF, radius: f32) {
    let maxr = r.Width.min(r.Height) / 2.0;
    let rad = if radius < maxr { radius } else { maxr }.max(0.0);
    if rad <= 0.5 {
        path.add_rectangle(r);
        return;
    }
    let d = rad * 2.0;
    path.add_arc(r.X, r.Y, d, d, 180.0, 90.0);
    path.add_arc(r.X + r.Width - d, r.Y, d, d, 270.0, 90.0);
    path.add_arc(r.X + r.Width - d, r.Y + r.Height - d, d, d, 0.0, 90.0);
    path.add_arc(r.X, r.Y + r.Height - d, d, d, 90.0, 90.0);
    path.close_figure();
}

pub fn fill_round(g: &Graphics, r: &RectF, radius: f32, c: Color) {
    let path = GraphicsPath::new();
    add_round_rect(&path, r, radius);
    let br = SolidBrush::new(c);
    g.fill_path(&br, &path);
}

pub fn stroke_round(g: &Graphics, r: &RectF, radius: f32, c: Color, width: f32) {
    let path = GraphicsPath::new();
    add_round_rect(&path, r, radius);
    let pen = Pen::new(c, width);
    g.draw_path(&pen, &path);
}

// ---------------- text ----------------

pub fn text_w(g: &Graphics, s: &str, f: Font) -> f32 {
    if s.is_empty() || f.is_null() {
        return 0.0;
    }
    let fmt = StringFormat::typographic();
    fmt.set_flags(fmt.get_flags() | FORMAT_FLAGS_NO_WRAP | FORMAT_FLAGS_MEASURE_TRAILING_SPACES);
    fmt.set_hotkey_prefix(HOTKEY_PREFIX_NONE);
    let layout = RectF::new(0.0, 0.0, 20000.0, 2000.0);
    g.measure_string(s, f, &layout, &fmt).Width
}

pub fn draw_text(
    g: &Graphics,
    s: &str,
    f: Font,
    r: &RectF,
    c: Color,
    align: i32,
    ellipsis: bool,
    vcenter: bool,
) {
    if f.is_null() {
        return;
    }
    let fmt = StringFormat::new();
    fmt.set_flags(FORMAT_FLAGS_NO_WRAP);
    fmt.set_hotkey_prefix(HOTKEY_PREFIX_NONE);
    if ellipsis {
        fmt.set_trimming(TRIMMING_ELLIPSIS_CHARACTER);
    }
    fmt.set_alignment(if align == 1 {
        ALIGN_CENTER
    } else if align == 2 {
        ALIGN_FAR
    } else {
        ALIGN_NEAR
    });
    fmt.set_line_alignment(if vcenter { ALIGN_CENTER } else { ALIGN_NEAR });
    let br = SolidBrush::new(c);
    g.draw_string(s, f, r, &fmt, &br);
}

pub fn draw_text_wrap(g: &Graphics, s: &str, f: Font, r: &RectF, c: Color, align: i32) {
    if f.is_null() {
        return;
    }
    let fmt = StringFormat::new();
    fmt.set_hotkey_prefix(HOTKEY_PREFIX_NONE);
    fmt.set_trimming(TRIMMING_NONE);
    fmt.set_alignment(if align == 1 {
        ALIGN_CENTER
    } else if align == 2 {
        ALIGN_FAR
    } else {
        ALIGN_NEAR
    });
    let br = SolidBrush::new(c);
    g.draw_string(s, f, r, &fmt, &br);
}

// ---------------- GDI+ resources ----------------

pub fn init_gfx(scale: f32) {
    g().scale = if scale > 0.1 { scale } else { 1.0 };
    destroy_gfx();

    set_ff_ui(font_family_create("Segoe UI"));
    let mut semi = font_family_create("Segoe UI Semibold");
    if semi.is_null() {
        semi = font_family_create("Segoe UI");
    }
    set_ff_semibold(semi);
    set_ff_mono(font_family_create("Consolas"));
    set_ff_math(font_family_create("Cambria Math"));

    let sc = g().scale;
    let mk = |fam: crate::gdi::FontFamily, px: f32, style: i32| font_create(fam, px * sc, style);
    let f = fonts();
    f.ui13 = mk(ff_ui(), 13.0, FONT_STYLE_REGULAR);
    f.ui11 = mk(ff_ui(), 11.5, FONT_STYLE_REGULAR);
    f.semi13 = mk(ff_semibold(), 13.0, FONT_STYLE_REGULAR);
    f.semi11 = mk(ff_semibold(), 11.5, FONT_STYLE_REGULAR);
    f.semi14 = mk(ff_semibold(), 14.0, FONT_STYLE_REGULAR);
    f.title20 = mk(ff_semibold(), 20.0, FONT_STYLE_REGULAR);
    f.title24 = mk(ff_semibold(), 25.0, FONT_STYLE_REGULAR);
    f.h3 = mk(ff_semibold(), 18.0, FONT_STYLE_REGULAR);
    f.body = mk(ff_ui(), 15.5, FONT_STYLE_REGULAR);
    f.body_b = mk(ff_ui(), 15.5, FONT_STYLE_BOLD);
    f.body_i = mk(ff_ui(), 15.5, FONT_STYLE_ITALIC);
    f.body_bi = mk(ff_ui(), 15.5, FONT_STYLE_BOLD | FONT_STYLE_ITALIC);
    f.mono = mk(ff_mono(), 13.5, FONT_STYLE_REGULAR);
    f.math = mk(ff_math(), 19.0, FONT_STYLE_ITALIC);
    f.date = mk(ff_ui(), 11.5, FONT_STYLE_REGULAR);
    f.sized.clear();
}

/// GDI+ font for an explicit inline `[size=N]` run.
/// `kind`: 0 = UI (Segoe UI), 1 = Semibold, 2 = Mono, 3 = Math.
/// `size` is in the same CSS-pixel/sp unit used by `[size=N]` in the core
/// and Android, scaled by the current display scale.
pub fn sized_font(kind: u8, size: i32, style: i32) -> Font {
    let size = size.clamp(8, 96);
    let f = fonts();
    if let Some(&(_, _, _, font)) = f.sized.iter().find(|e| e.0 == kind && e.1 == size && e.2 == style) {
        return font;
    }
    let family = match kind {
        1 => ff_semibold(),
        2 => ff_mono(),
        3 => ff_math(),
        _ => ff_ui(),
    };
    let font = font_create(family, size as f32 * g().scale, style);
    if !font.is_null() {
        f.sized.push((kind, size, style, font));
    }
    font
}

pub fn destroy_gfx() {
    {
        let f = fonts();
        for &(_, _, _, sf) in &f.sized {
            font_delete(sf);
        }
        f.sized.clear();
        font_delete(f.ui13);
        f.ui13 = std::ptr::null_mut();
        font_delete(f.ui11);
        f.ui11 = std::ptr::null_mut();
        font_delete(f.semi13);
        f.semi13 = std::ptr::null_mut();
        font_delete(f.semi11);
        f.semi11 = std::ptr::null_mut();
        font_delete(f.semi14);
        f.semi14 = std::ptr::null_mut();
        font_delete(f.title20);
        f.title20 = std::ptr::null_mut();
        font_delete(f.title24);
        f.title24 = std::ptr::null_mut();
        font_delete(f.h3);
        f.h3 = std::ptr::null_mut();
        font_delete(f.body);
        f.body = std::ptr::null_mut();
        font_delete(f.body_b);
        f.body_b = std::ptr::null_mut();
        font_delete(f.body_i);
        f.body_i = std::ptr::null_mut();
        font_delete(f.body_bi);
        f.body_bi = std::ptr::null_mut();
        font_delete(f.mono);
        f.mono = std::ptr::null_mut();
        font_delete(f.math);
        f.math = std::ptr::null_mut();
        font_delete(f.date);
        f.date = std::ptr::null_mut();
    }
    font_family_delete(ff_ui());
    set_ff_ui(std::ptr::null_mut());
    font_family_delete(ff_semibold());
    set_ff_semibold(std::ptr::null_mut());
    font_family_delete(ff_mono());
    set_ff_mono(std::ptr::null_mut());
    font_family_delete(ff_math());
    set_ff_math(std::ptr::null_mut());
}

// ---------------- Win32 GDI resources ----------------

/// COLORREF is 0x00BBGGRR.
fn colorref(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

pub fn init_gdi_resources(_scale: f32) {
    destroy_gdi_resources();
    unsafe {
        let mkfont = |px: i32, weight: i32, face: &str| -> HFONT {
            let w = utf8_to_wide(face);
            CreateFontW(
                -S(px),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                (DEFAULT_PITCH | FF_DONTCARE) as u32,
                w.as_ptr(),
            )
        };
        HF_UI = mkfont(15, FW_NORMAL as i32, "Segoe UI");
        HF_SMALL = mkfont(13, FW_NORMAL as i32, "Segoe UI");
        HF_SEARCH = mkfont(14, FW_NORMAL as i32, "Segoe UI");
        HF_TITLE = mkfont(25, FW_SEMIBOLD as i32, "Segoe UI");
        HF_BODY = mkfont(16, FW_NORMAL as i32, "Segoe UI");
        HF_DIALOG_TITLE = mkfont(18, FW_SEMIBOLD as i32, "Segoe UI");
        BR_WHITE = CreateSolidBrush(colorref(255, 255, 255));
        BR_SEARCH = CreateSolidBrush(colorref(233, 233, 237));
        BR_SIDEBAR = CreateSolidBrush(colorref(245, 245, 247));
        BR_TOOLBAR = CreateSolidBrush(colorref(250, 250, 252));
    }
}

pub fn destroy_gdi_resources() {
    unsafe {
        if !HF_UI.is_null() {
            DeleteObject(HF_UI);
            HF_UI = std::ptr::null_mut();
        }
        if !HF_SMALL.is_null() {
            DeleteObject(HF_SMALL);
            HF_SMALL = std::ptr::null_mut();
        }
        if !HF_SEARCH.is_null() {
            DeleteObject(HF_SEARCH);
            HF_SEARCH = std::ptr::null_mut();
        }
        if !HF_TITLE.is_null() {
            DeleteObject(HF_TITLE);
            HF_TITLE = std::ptr::null_mut();
        }
        if !HF_BODY.is_null() {
            DeleteObject(HF_BODY);
            HF_BODY = std::ptr::null_mut();
        }
        if !HF_DIALOG_TITLE.is_null() {
            DeleteObject(HF_DIALOG_TITLE);
            HF_DIALOG_TITLE = std::ptr::null_mut();
        }
        if !BR_WHITE.is_null() {
            DeleteObject(BR_WHITE);
            BR_WHITE = std::ptr::null_mut();
        }
        if !BR_SEARCH.is_null() {
            DeleteObject(BR_SEARCH);
            BR_SEARCH = std::ptr::null_mut();
        }
        if !BR_SIDEBAR.is_null() {
            DeleteObject(BR_SIDEBAR);
            BR_SIDEBAR = std::ptr::null_mut();
        }
        if !BR_TOOLBAR.is_null() {
            DeleteObject(BR_TOOLBAR);
            BR_TOOLBAR = std::ptr::null_mut();
        }
    }
}

// ---------------- vector icons ----------------

pub fn draw_chevron(g: &Graphics, r: &RectF, c: Color, dir: i32, stroke: f32) {
    let pen = Pen::new(c, SF(stroke));
    pen.set_start_cap(LINE_CAP_ROUND);
    pen.set_end_cap(LINE_CAP_ROUND);
    pen.set_line_join(LINE_JOIN_ROUND);
    let (x, y, w, h) = (r.X, r.Y, r.Width, r.Height);
    if dir == 0 {
        g.draw_line(&pen, x + w * 0.66, y + h * 0.18, x + w * 0.32, y + h * 0.5);
        g.draw_line(&pen, x + w * 0.32, y + h * 0.5, x + w * 0.66, y + h * 0.82);
    } else if dir == 1 {
        g.draw_line(&pen, x + w * 0.34, y + h * 0.18, x + w * 0.68, y + h * 0.5);
        g.draw_line(&pen, x + w * 0.68, y + h * 0.5, x + w * 0.34, y + h * 0.82);
    } else {
        g.draw_line(&pen, x + w * 0.2, y + h * 0.4, x + w * 0.5, y + h * 0.68);
        g.draw_line(&pen, x + w * 0.5, y + h * 0.68, x + w * 0.8, y + h * 0.4);
    }
}

pub fn draw_icon(g: &Graphics, kind: i32, r: &RectF, c: Color, stroke: f32) {
    let (x, y, w, h) = (r.X, r.Y, r.Width, r.Height);
    let sw = SF(stroke);
    let pen = Pen::new(c, sw);
    pen.set_start_cap(LINE_CAP_ROUND);
    pen.set_end_cap(LINE_CAP_ROUND);
    pen.set_line_join(LINE_JOIN_ROUND);
    let br = SolidBrush::new(c);

    match kind {
        ICON_NOTE => {
            let p = GraphicsPath::new();
            p.add_line(x + w * 0.24, y + h * 0.08, x + w * 0.62, y + h * 0.08);
            p.add_line(x + w * 0.62, y + h * 0.08, x + w * 0.82, y + h * 0.3);
            p.add_line(x + w * 0.82, y + h * 0.3, x + w * 0.82, y + h * 0.92);
            p.add_line(x + w * 0.82, y + h * 0.92, x + w * 0.24, y + h * 0.92);
            p.close_figure();
            g.draw_path(&pen, &p);
            g.draw_line(&pen, x + w * 0.62, y + h * 0.08, x + w * 0.62, y + h * 0.3);
            g.draw_line(&pen, x + w * 0.62, y + h * 0.3, x + w * 0.82, y + h * 0.3);
            g.draw_line(&pen, x + w * 0.36, y + h * 0.55, x + w * 0.68, y + h * 0.55);
            g.draw_line(&pen, x + w * 0.36, y + h * 0.72, x + w * 0.58, y + h * 0.72);
        }
        ICON_FOLDER | ICON_FOLDER_PLUS => {
            let tab = GraphicsPath::new();
            add_round_rect(
                &tab,
                &RectF::new(x + w * 0.06, y + h * 0.14, w * 0.44, h * 0.3),
                h * 0.1,
            );
            g.fill_path(&br, &tab);
            let body = GraphicsPath::new();
            add_round_rect(
                &body,
                &RectF::new(x + w * 0.04, y + h * 0.28, w * 0.92, h * 0.62),
                h * 0.14,
            );
            g.fill_path(&br, &body);
            if kind == ICON_FOLDER_PLUS {
                let wp = Pen::new(rgb(255, 255, 255), SF(1.7));
                wp.set_start_cap(LINE_CAP_ROUND);
                wp.set_end_cap(LINE_CAP_ROUND);
                g.draw_line(&wp, x + w * 0.5, y + h * 0.46, x + w * 0.5, y + h * 0.74);
                g.draw_line(&wp, x + w * 0.36, y + h * 0.6, x + w * 0.64, y + h * 0.6);
            }
        }
        ICON_TRASH => {
            g.draw_line(&pen, x + w * 0.16, y + h * 0.24, x + w * 0.84, y + h * 0.24);
            g.draw_line(&pen, x + w * 0.38, y + h * 0.24, x + w * 0.4, y + h * 0.14);
            g.draw_line(&pen, x + w * 0.4, y + h * 0.14, x + w * 0.6, y + h * 0.14);
            g.draw_line(&pen, x + w * 0.6, y + h * 0.14, x + w * 0.62, y + h * 0.24);
            let p = GraphicsPath::new();
            p.add_line(x + w * 0.24, y + h * 0.3, x + w * 0.3, y + h * 0.9);
            p.add_line(x + w * 0.3, y + h * 0.9, x + w * 0.7, y + h * 0.9);
            p.add_line(x + w * 0.7, y + h * 0.9, x + w * 0.76, y + h * 0.3);
            g.draw_path(&pen, &p);
            g.draw_line(&pen, x + w * 0.42, y + h * 0.42, x + w * 0.43, y + h * 0.78);
            g.draw_line(&pen, x + w * 0.58, y + h * 0.42, x + w * 0.57, y + h * 0.78);
        }
        ICON_LOCK | ICON_UNLOCK => {
            let body = GraphicsPath::new();
            add_round_rect(
                &body,
                &RectF::new(x + w * 0.2, y + h * 0.46, w * 0.6, h * 0.44),
                h * 0.08,
            );
            g.fill_path(&br, &body);
            let sh = GraphicsPath::new();
            if kind == ICON_LOCK {
                sh.add_arc(x + w * 0.28, y + h * 0.12, w * 0.44, h * 0.5, 180.0, 180.0);
                g.draw_path(&pen, &sh);
                g.draw_line(&pen, x + w * 0.28, y + h * 0.37, x + w * 0.28, y + h * 0.5);
                g.draw_line(&pen, x + w * 0.72, y + h * 0.37, x + w * 0.72, y + h * 0.5);
            } else {
                sh.add_arc(x + w * 0.28, y + h * 0.12, w * 0.44, h * 0.5, 180.0, 130.0);
                g.draw_path(&pen, &sh);
                g.draw_line(&pen, x + w * 0.28, y + h * 0.37, x + w * 0.28, y + h * 0.5);
            }
            let hole = SolidBrush::new(rgb(255, 255, 255));
            g.fill_ellipse(&hole, x + w * 0.44, y + h * 0.6, w * 0.12, w * 0.12);
        }
        ICON_TAG => {
            g.draw_line(&pen, x + w * 0.36, y + h * 0.18, x + w * 0.3, y + h * 0.82);
            g.draw_line(&pen, x + w * 0.64, y + h * 0.18, x + w * 0.58, y + h * 0.82);
            g.draw_line(&pen, x + w * 0.2, y + h * 0.38, x + w * 0.8, y + h * 0.34);
            g.draw_line(&pen, x + w * 0.22, y + h * 0.66, x + w * 0.82, y + h * 0.62);
        }
        ICON_PIN => {
            let p2 = Pen::new(c, SF(1.5));
            p2.set_start_cap(LINE_CAP_ROUND);
            p2.set_end_cap(LINE_CAP_ROUND);
            g.fill_ellipse(&br, x + w * 0.3, y + h * 0.12, w * 0.4, h * 0.34);
            g.draw_line(&p2, x + w * 0.5, y + h * 0.4, x + w * 0.5, y + h * 0.66);
            g.draw_line(&p2, x + w * 0.5, y + h * 0.66, x + w * 0.4, y + h * 0.92);
        }
        ICON_SEARCH => {
            g.draw_ellipse(&pen, x + w * 0.14, y + h * 0.12, w * 0.56, h * 0.56);
            g.draw_line(&pen, x + w * 0.62, y + h * 0.64, x + w * 0.86, y + h * 0.88);
        }
        ICON_COMPOSE => {
            let sq = GraphicsPath::new();
            add_round_rect(
                &sq,
                &RectF::new(x + w * 0.08, y + h * 0.16, w * 0.76, h * 0.76),
                h * 0.14,
            );
            g.draw_path(&pen, &sq);
            let pts = [
                PointF::new(x + w * 0.42, y + h * 0.62),
                PointF::new(x + w * 0.5, y + h * 0.7),
                PointF::new(x + w * 0.82, y + h * 0.3),
                PointF::new(x + w * 0.7, y + h * 0.2),
            ];
            let pencil = GraphicsPath::new();
            pencil.add_polygon(&pts);
            g.fill_path(&br, &pencil);
        }
        ICON_SHARE => {
            let p = GraphicsPath::new();
            p.add_line(x + w * 0.24, y + h * 0.4, x + w * 0.24, y + h * 0.88);
            p.add_line(x + w * 0.24, y + h * 0.88, x + w * 0.76, y + h * 0.88);
            p.add_line(x + w * 0.76, y + h * 0.88, x + w * 0.76, y + h * 0.4);
            g.draw_path(&pen, &p);
            g.draw_line(&pen, x + w * 0.5, y + h * 0.66, x + w * 0.5, y + h * 0.1);
            let p2 = Pen::new(c, SF(stroke));
            p2.set_start_cap(LINE_CAP_ROUND);
            p2.set_end_cap(LINE_CAP_ROUND);
            g.draw_line(&p2, x + w * 0.34, y + h * 0.26, x + w * 0.5, y + h * 0.1);
            g.draw_line(&p2, x + w * 0.66, y + h * 0.26, x + w * 0.5, y + h * 0.1);
        }
        ICON_MORE => {
            let rr = w * 0.1;
            g.fill_ellipse(&br, x + w * 0.12, y + h * 0.44, rr * 2.0, rr * 2.0);
            g.fill_ellipse(&br, x + w * 0.44, y + h * 0.44, rr * 2.0, rr * 2.0);
            g.fill_ellipse(&br, x + w * 0.76, y + h * 0.44, rr * 2.0, rr * 2.0);
        }
        ICON_SIDEBAR => {
            let p = GraphicsPath::new();
            add_round_rect(
                &p,
                &RectF::new(x + w * 0.08, y + h * 0.16, w * 0.84, h * 0.68),
                h * 0.12,
            );
            g.draw_path(&pen, &p);
            g.draw_line(&pen, x + w * 0.38, y + h * 0.16, x + w * 0.38, y + h * 0.84);
        }
        ICON_CLOUD => {
            let p = GraphicsPath::new();
            p.add_arc(x + w * 0.04, y + h * 0.38, w * 0.4, h * 0.44, 140.0, 220.0);
            p.add_arc(x + w * 0.24, y + h * 0.16, w * 0.44, h * 0.5, 190.0, 170.0);
            p.add_arc(x + w * 0.52, y + h * 0.32, w * 0.42, h * 0.46, 250.0, 160.0);
            g.draw_path(&pen, &p);
        }
        ICON_PLUS => {
            g.draw_line(&pen, x + w * 0.5, y + h * 0.16, x + w * 0.5, y + h * 0.84);
            g.draw_line(&pen, x + w * 0.16, y + h * 0.5, x + w * 0.84, y + h * 0.5);
        }
        ICON_CHECKLIST => {
            let p = GraphicsPath::new();
            add_round_rect(
                &p,
                &RectF::new(x + w * 0.08, y + h * 0.2, w * 0.34, h * 0.34),
                h * 0.08,
            );
            g.draw_path(&pen, &p);
            let cp = Pen::new(c, SF(stroke));
            cp.set_start_cap(LINE_CAP_ROUND);
            cp.set_end_cap(LINE_CAP_ROUND);
            g.draw_line(&cp, x + w * 0.15, y + h * 0.37, x + w * 0.2, y + h * 0.43);
            g.draw_line(&cp, x + w * 0.2, y + h * 0.43, x + w * 0.31, y + h * 0.29);
            g.draw_line(&cp, x + w * 0.52, y + h * 0.3, x + w * 0.9, y + h * 0.3);
            g.draw_line(&cp, x + w * 0.52, y + h * 0.52, x + w * 0.9, y + h * 0.52);
        }
        ICON_TABLE => {
            let p = GraphicsPath::new();
            add_round_rect(
                &p,
                &RectF::new(x + w * 0.08, y + h * 0.14, w * 0.84, h * 0.72),
                h * 0.08,
            );
            g.draw_path(&pen, &p);
            g.draw_line(&pen, x + w * 0.08, y + h * 0.38, x + w * 0.92, y + h * 0.38);
            g.draw_line(&pen, x + w * 0.08, y + h * 0.62, x + w * 0.92, y + h * 0.62);
            g.draw_line(&pen, x + w * 0.38, y + h * 0.14, x + w * 0.38, y + h * 0.86);
            g.draw_line(&pen, x + w * 0.66, y + h * 0.14, x + w * 0.66, y + h * 0.86);
        }
        ICON_PHOTO => {
            let p = GraphicsPath::new();
            add_round_rect(
                &p,
                &RectF::new(x + w * 0.08, y + h * 0.14, w * 0.84, h * 0.72),
                h * 0.12,
            );
            g.draw_path(&pen, &p);
            g.fill_ellipse(&br, x + w * 0.24, y + h * 0.28, w * 0.14, h * 0.14);
            let mt = GraphicsPath::new();
            mt.add_line(x + w * 0.14, y + h * 0.78, x + w * 0.42, y + h * 0.46);
            mt.add_line(x + w * 0.42, y + h * 0.46, x + w * 0.58, y + h * 0.66);
            mt.add_line(x + w * 0.58, y + h * 0.66, x + w * 0.68, y + h * 0.54);
            mt.add_line(x + w * 0.68, y + h * 0.54, x + w * 0.88, y + h * 0.78);
            g.draw_path(&pen, &mt);
        }
        ICON_LINK => {
            let st = g.save();
            g.translate(x + w * 0.5, y + h * 0.5);
            g.rotate(-45.0);
            let lp = Pen::new(c, SF(1.7));
            lp.set_start_cap(LINE_CAP_ROUND);
            lp.set_end_cap(LINE_CAP_ROUND);
            let a = GraphicsPath::new();
            add_round_rect(&a, &RectF::new(-w * 0.36, -h * 0.1, w * 0.38, h * 0.2), h * 0.1);
            g.draw_path(&lp, &a);
            let b = GraphicsPath::new();
            add_round_rect(&b, &RectF::new(-w * 0.02, -h * 0.1, w * 0.38, h * 0.2), h * 0.1);
            g.draw_path(&lp, &b);
            g.draw_line(&lp, -w * 0.02, 0.0, w * 0.02, 0.0);
            g.restore(st);
        }
        ICON_SIGMA => {
            draw_text(
                g,
                "\u{03A3}",
                fonts().semi14,
                &RectF::new(x, y - h * 0.06, w, h),
                c,
                1,
                false,
                true,
            );
        }
        ICON_EYE => {
            let p = GraphicsPath::new();
            p.add_bezier(
                x + w * 0.06,
                y + h * 0.5,
                x + w * 0.3,
                y + h * 0.16,
                x + w * 0.7,
                y + h * 0.16,
                x + w * 0.94,
                y + h * 0.5,
            );
            p.add_bezier(
                x + w * 0.94,
                y + h * 0.5,
                x + w * 0.7,
                y + h * 0.84,
                x + w * 0.3,
                y + h * 0.84,
                x + w * 0.06,
                y + h * 0.5,
            );
            g.draw_path(&pen, &p);
            g.fill_ellipse(&br, x + w * 0.4, y + h * 0.4, w * 0.2, h * 0.2);
        }
        ICON_PENCIL => {
            let pts = [
                PointF::new(x + w * 0.18, y + h * 0.82),
                PointF::new(x + w * 0.26, y + h * 0.56),
                PointF::new(x + w * 0.74, y + h * 0.08),
                PointF::new(x + w * 0.92, y + h * 0.26),
            ];
            let p = GraphicsPath::new();
            p.add_polygon(&pts);
            g.fill_path(&br, &p);
            let tip = [
                PointF::new(x + w * 0.18, y + h * 0.82),
                PointF::new(x + w * 0.4, y + h * 0.74),
                PointF::new(x + w * 0.26, y + h * 0.56),
            ];
            let t = GraphicsPath::new();
            t.add_polygon(&tip);
            g.fill_path(&br, &t);
        }
        ICON_RESTORE => {
            let p = GraphicsPath::new();
            p.add_arc(x + w * 0.14, y + h * 0.16, w * 0.7, h * 0.7, 40.0, 280.0);
            g.draw_path(&pen, &p);
            let p2 = Pen::new(c, SF(stroke));
            p2.set_start_cap(LINE_CAP_ROUND);
            p2.set_end_cap(LINE_CAP_ROUND);
            g.draw_line(&p2, x + w * 0.2, y + h * 0.24, x + w * 0.2, y + h * 0.52);
            g.draw_line(&p2, x + w * 0.2, y + h * 0.24, x + w * 0.48, y + h * 0.24);
        }
        _ => {}
    }
}