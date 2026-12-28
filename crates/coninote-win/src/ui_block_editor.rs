#![allow(non_snake_case, dead_code, clippy::all, unused_imports)]
//! Native block editor child window (ported from windows/src/ui_block_editor.cpp).

use std::collections::HashMap;
use std::rc::Rc;

use coninote_core::{Block, BlockDocument, BlockType, InlineRun, MarkdownShortcut};
use windows_sys::Win32::Foundation::{
    GlobalFree, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    BitBlt, EndPaint, GetDC, InvalidateRect, ReleaseDC, SRCCOPY, ScreenToClient, SelectObject,
    HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};

const CF_UNICODETEXT: u16 = 13;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow,
    ImmSetCompositionWindow, CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_POINT, COMPOSITIONFORM,
    GCS_COMPSTR, GCS_RESULTSTR,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_BACK, VK_CONTROL, VK_DELETE,
    VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR, VK_PROCESSKEY,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DefWindowProcW, DestroyMenu, GetClientRect, KillTimer,
    MoveWindow, SetTimer, TrackPopupMenu, DLGC_WANTALLKEYS, DLGC_WANTARROWS, DLGC_WANTCHARS,
    DLGC_WANTTAB, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_TOPALIGN, WHEEL_DELTA, WM_CAPTURECHANGED, WM_CHAR, WM_CONTEXTMENU, WM_CREATE, WM_DESTROY,
    WM_ERASEBKGND, WM_GETDLGCODE, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETFOCUS, WM_SIZE,
    WM_TIMER,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::anim::{mix_color, Animated, Easing, SmoothScroll};
use crate::gdi::{
    argb, font_height, Color, Font, Graphics, Image, Pen, RectF,
    SolidBrush, StringFormat, ALIGN_CENTER, ALIGN_FAR, ALIGN_NEAR, FONT_STYLE_REGULAR,
    FORMAT_FLAGS_MEASURE_TRAILING_SPACES, FORMAT_FLAGS_NO_WRAP, HOTKEY_PREFIX_NONE, LINE_CAP_ROUND,
    PIXEL_OFFSET_HALF, SMOOTHING_ANTIALIAS, TEXT_RENDERING_CLEARTYPE,
};
use crate::ui::{col, fonts, g};
use crate::ui_common::{
    draw_text, fill_round, from_utf16, from_rect, lower_ascii, macos_timestamp, stroke_round, text_w,
    to_rect, to_utf16, trim_ascii, utf8_to_wide, wide_to_utf8, S, SF,
};

// ---------------------------------------------------------------------------
// Inline styled text model (UTF-16) used for WYSIWYG editing
// ---------------------------------------------------------------------------

const IF_BOLD: u16 = 1;
const IF_ITALIC: u16 = 2;
const IF_STRIKE: u16 = 4;
const IF_CODE: u16 = 8;
const IF_LINK: u16 = 16;
const IF_WIKI: u16 = 32;
const IF_TAG: u16 = 64;
const IF_MATH: u16 = 128;
const IF_IMAGE: u16 = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
struct CharStyle {
    flags: u16,
    link: i32,
    color: u32,
    bg: u32,
    font_size: i32,
}
impl Default for CharStyle {
    fn default() -> CharStyle {
        CharStyle { flags: 0, link: -1, color: 0, bg: 0, font_size: 0 }
    }
}

fn parse_hex_color(s: &str) -> u32 {
    let t = s.trim();
    if !t.starts_with('#') || (t.len() != 7 && t.len() != 9) {
        return 0;
    }
    let Ok(v) = u32::from_str_radix(&t[1..], 16) else {
        return 0;
    };
    if t.len() == 7 {
        0xFF00_0000 | v
    } else {
        v
    }
}

fn format_hex_color(c: u32) -> String {
    if c == 0 {
        String::new()
    } else {
        format!("#{:06X}", c & 0x00FF_FFFF)
    }
}

#[derive(Clone, Default)]
struct StyledText {
    text: Vec<u16>,
    st: Vec<CharStyle>,
    links: Vec<Vec<u16>>,
}

fn is_high_surrogate(c: u16) -> bool {
    c >= 0xD800 && c <= 0xDBFF
}
fn is_low_surrogate(c: u16) -> bool {
    c >= 0xDC00 && c <= 0xDFFF
}
fn is_cjk_wide(c: u16) -> bool {
    (c >= 0x2E80 && c <= 0x9FFF)
        || (c >= 0xAC00 && c <= 0xD7AF)
        || (c >= 0xF900 && c <= 0xFAFF)
        || (c >= 0xFF00 && c <= 0xFFEF)
}

fn styled_plain(s: &[u16]) -> StyledText {
    StyledText {
        text: s.to_vec(),
        st: vec![CharStyle::default(); s.len()],
        links: Vec::new(),
    }
}

fn styled_raw(s: &str) -> StyledText {
    styled_plain(&to_utf16(s))
}

fn styled_from_markdown(md: &str) -> StyledText {
    let mut out = StyledText::default();
    let runs = BlockDocument::parse_inline(md);
    for r in &runs {
        let mut f: u16 = 0;
        let mut lid: i32 = -1;
        if r.bold {
            f |= IF_BOLD;
        }
        if r.italic {
            f |= IF_ITALIC;
        }
        if r.strike {
            f |= IF_STRIKE;
        }
        if r.code {
            f |= IF_CODE;
        }
        if r.link {
            f |= IF_LINK;
        }
        if r.wiki {
            f |= IF_WIKI;
        }
        if r.tag {
            f |= IF_TAG;
        }
        if r.math {
            f |= IF_MATH;
        }
        if r.image {
            f |= IF_IMAGE;
        }
        if r.link || r.image {
            let target = to_utf16(if r.image { &r.src } else { &r.href });
            for (k, l) in out.links.iter().enumerate() {
                if *l == target {
                    lid = k as i32;
                    break;
                }
            }
            if lid < 0 {
                lid = out.links.len() as i32;
                out.links.push(target);
            }
        }
        let w = to_utf16(&r.text);
        let color = parse_hex_color(&r.color);
        let bg = parse_hex_color(&r.bg);
        for ch in w {
            out.text.push(ch);
            out.st.push(CharStyle { flags: f, link: lid, color, bg, font_size: r.font_size });
        }
    }
    out
}

fn styled_to_markdown(st: &StyledText) -> String {
    let mut runs: Vec<InlineRun> = Vec::new();
    let mut i = 0usize;
    while i < st.text.len() {
        let mut j = i + 1;
        while j < st.text.len()
            && st.st[j].flags == st.st[i].flags
            && st.st[j].link == st.st[i].link
            && st.st[j].color == st.st[i].color
            && st.st[j].bg == st.st[i].bg
            && st.st[j].font_size == st.st[i].font_size
        {
            j += 1;
        }
        let mut r = InlineRun::default();
        r.text = wide_to_utf8(&st.text[i..j]);
        let f = st.st[i].flags;
        let lid = st.st[i].link;
        r.color = format_hex_color(st.st[i].color);
        r.bg = format_hex_color(st.st[i].bg);
        r.font_size = st.st[i].font_size;
        let link_target = || -> String {
            if lid >= 0 && (lid as usize) < st.links.len() {
                return wide_to_utf8(&st.links[lid as usize]);
            }
            String::new()
        };
        if f & IF_IMAGE != 0 {
            r.image = true;
            r.src = link_target();
        } else if f & IF_MATH != 0 {
            r.math = true;
        } else if f & IF_WIKI != 0 {
            r.wiki = true;
        } else if f & IF_TAG != 0 {
            r.tag = true;
        } else {
            r.bold = f & IF_BOLD != 0;
            r.italic = f & IF_ITALIC != 0;
            r.strike = f & IF_STRIKE != 0;
            r.code = f & IF_CODE != 0;
            if f & IF_LINK != 0 {
                r.link = true;
                r.href = link_target();
            }
        }
        runs.push(r);
        i = j;
    }
    BlockDocument::serialize_inline(&runs)
}

fn styled_slice(st: &StyledText, a: i32, b: i32) -> StyledText {
    let n = st.text.len() as i32;
    let a = a.max(0).min(n);
    let b = b.max(a).min(n);
    let (a, b) = (a as usize, b as usize);
    StyledText {
        text: st.text[a..b].to_vec(),
        st: st.st[a..b].to_vec(),
        links: st.links.clone(),
    }
}

// ---------------------------------------------------------------------------
// Fonts / text measurement / layout
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum FK {
    Body,
    BodyBold,
    H1,
    H2,
    H3,
    Title,
    ListTitle,
    Mono,
    Math,
}

fn font_for(base: FK, flags: u16) -> Font {
    let f = fonts();
    if flags & IF_MATH != 0 {
        return if !f.math.is_null() { f.math } else { f.body };
    }
    if flags & IF_CODE != 0 {
        return if !f.mono.is_null() { f.mono } else { f.body };
    }
    match base {
        FK::H1 => {
            if !f.title24.is_null() {
                f.title24
            } else {
                f.body
            }
        }
        FK::H2 => {
            if !f.title20.is_null() {
                f.title20
            } else {
                f.body
            }
        }
        FK::H3 => {
            if !f.h3.is_null() {
                f.h3
            } else {
                f.semi14
            }
        }
        FK::Title => {
            if !f.title24.is_null() {
                f.title24
            } else {
                f.body
            }
        }
        FK::ListTitle => {
            if !f.semi14.is_null() {
                f.semi14
            } else {
                f.body
            }
        }
        FK::Mono => {
            if !f.mono.is_null() {
                f.mono
            } else {
                f.body
            }
        }
        FK::Math => {
            if !f.math.is_null() {
                f.math
            } else {
                f.body
            }
        }
        FK::BodyBold => {
            if flags & IF_ITALIC != 0 {
                f.body_bi
            } else {
                f.body_b
            }
        }
        FK::Body => {
            if (flags & IF_BOLD) != 0 && (flags & IF_ITALIC) != 0 {
                f.body_bi
            } else if flags & IF_BOLD != 0 {
                f.body_b
            } else if flags & IF_ITALIC != 0 {
                f.body_i
            } else {
                f.body
            }
        }
    }
}

/// Font for a character style; honours explicit `[size=N]` inline runs.
fn font_for_style(base: FK, cs: &CharStyle) -> Font {
    let f = font_for(base, cs.flags);
    if cs.font_size <= 0 {
        return f;
    }
    let kind: u8 = if cs.flags & IF_MATH != 0 {
        3
    } else if cs.flags & IF_CODE != 0 {
        2
    } else {
        match base {
            FK::H1 | FK::Title | FK::H2 | FK::H3 | FK::ListTitle => 1,
            _ => 0,
        }
    };
    let style = match base {
        FK::H1 | FK::Title | FK::H2 | FK::H3 | FK::ListTitle => {
            if cs.flags & (IF_BOLD | IF_ITALIC) != 0 {
                crate::gdi::FONT_STYLE_BOLD_ITALIC
            } else {
                crate::gdi::FONT_STYLE_REGULAR
            }
        }
        _ => {
            let bold = cs.flags & IF_BOLD != 0 || matches!(base, FK::BodyBold);
            let italic = cs.flags & IF_ITALIC != 0;
            if bold && italic {
                crate::gdi::FONT_STYLE_BOLD_ITALIC
            } else if bold {
                crate::gdi::FONT_STYLE_BOLD
            } else if italic {
                crate::gdi::FONT_STYLE_ITALIC
            } else {
                crate::gdi::FONT_STYLE_REGULAR
            }
        }
    };
    crate::ui_common::sized_font(kind, cs.font_size, style)
}

fn measure_str(gr: &Graphics, s: &[u16], f: Font) -> f32 {
    if s.is_empty() || f.is_null() {
        return 0.0;
    }
    let e = ed();
    if s.len() == 1 {
        let key = (f as usize as u64)
            .wrapping_mul(1099511628211u64)
            ^ ((s[0] & 0xff) as u64)
            ^ ((s[0] as u64) << 48);
        if let Some(w) = e.chars_cache.get(&key) {
            return *w;
        }
        let w = text_w(gr, &from_utf16(s), f);
        e.chars_cache.insert(key, w);
        return w;
    }
    let key = (f as usize, s.to_vec());
    if let Some(w) = e.words_cache.get(&key) {
        return *w;
    }
    let w = text_w(gr, &from_utf16(s), f);
    e.words_cache.insert(key, w);
    w
}

fn measure_range(gr: &Graphics, st: &StyledText, a: i32, b: i32, base: FK) -> f32 {
    let n = st.text.len() as i32;
    let a = a.max(0).min(n);
    let b = b.max(a).min(n);
    let mut total = 0.0f32;
    let mut i = a;
    while i < b {
        let f = font_for_style(base, &st.st[i as usize]);
        let mut j = i + 1;
        while j < b && font_for_style(base, &st.st[j as usize]) == f {
            j += 1;
        }
        total += measure_str(gr, &st.text[i as usize..j as usize], f);
        i = j;
    }
    total
}

#[derive(Clone, Default)]
struct TextLine {
    start: i32,
    end: i32,
    y: f32,
    w: f32,
}

#[derive(Clone, Default)]
struct TextLayout {
    lines: Vec<TextLine>,
}

fn build_text_layout(gr: &Graphics, st: &StyledText, maxw: f32, base: FK, line_h: f32) -> TextLayout {
    let mut out = TextLayout::default();
    let t = &st.text;
    let n = t.len() as i32;
    let mut maxw = maxw;
    if maxw < SF(24.0) {
        maxw = SF(24.0);
    }
    let mut line_start = 0i32;
    let mut x = 0.0f32;
    let mut cur_y = 0.0f32;
    let mut i = 0i32;
    while i < n {
        let c = t[i as usize];
        if c == 10 {
            out.lines.push(TextLine {
                start: line_start,
                end: line_start.max(i),
                y: cur_y,
                w: x,
            });
            cur_y += line_h;
            x = 0.0;
            i += 1;
            line_start = i;
            continue;
        }
        let space = c == 32 || c == 9;
        let mut j = i + 1;
        let f = font_for_style(base, &st.st[i as usize]);
        if !space && !is_cjk_wide(c) {
            while j < n {
                let d = t[j as usize];
                if d == 10 || d == 32 || d == 9 || is_cjk_wide(d) {
                    break;
                }
                if font_for_style(base, &st.st[j as usize]) != f {
                    break;
                }
                j += 1;
            }
        }
        let tw = if c == 9 {
            measure_str(gr, &[32u16, 32, 32, 32], f)
        } else {
            measure_str(gr, &t[i as usize..j as usize], f)
        };
        if space {
            x += tw;
            i = j;
            continue;
        }
        if x > 0.0 && x + tw > maxw + 0.5 {
            out.lines.push(TextLine {
                start: line_start,
                end: line_start.max(i),
                y: cur_y,
                w: x,
            });
            cur_y += line_h;
            x = 0.0;
            line_start = i;
        }
        if tw > maxw + 0.5 && maxw > SF(8.0) {
            let mut k = i;
            while k < j {
                let cw = measure_str(
                    gr,
                    &t[k as usize..k as usize + 1],
                    font_for_style(base, &st.st[k as usize]),
                );
                if x > 0.0 && x + cw > maxw + 0.5 {
                    out.lines.push(TextLine {
                        start: line_start,
                        end: line_start.max(k),
                        y: cur_y,
                        w: x,
                    });
                    cur_y += line_h;
                    x = 0.0;
                    line_start = k;
                }
                x += cw;
                k += 1;
            }
            i = j;
            continue;
        }
        x += tw;
        i = j;
    }
    out.lines.push(TextLine {
        start: line_start,
        end: line_start.max(n),
        y: cur_y,
        w: x,
    });
    out
}

fn line_index_for_caret(l: &TextLayout, caret: i32) -> i32 {
    if l.lines.is_empty() {
        return 0;
    }
    let mut li = 0i32;
    for (i, ln) in l.lines.iter().enumerate() {
        if caret >= ln.start {
            li = i as i32;
        }
    }
    li
}

fn hit_pos_in_lines(
    gr: &Graphics,
    st: &StyledText,
    base: FK,
    l: &TextLayout,
    line_h: f32,
    rel_x: f32,
    rel_y: f32,
) -> i32 {
    if l.lines.is_empty() {
        return 0;
    }
    let mut li = (rel_y / line_h.max(1.0)).floor() as i32;
    li = li.max(0).min(l.lines.len() as i32 - 1);
    let ln = &l.lines[li as usize];
    let mut lo = ln.start;
    let mut hi = ln.end;
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let w = measure_range(gr, st, ln.start, mid, base);
        if w <= rel_x {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut pos = lo;
    if pos < ln.end {
        let w0 = measure_range(gr, st, ln.start, pos, base);
        let w1 = measure_range(gr, st, ln.start, pos + 1, base);
        if rel_x - w0 > (w1 - w0) * 0.5 {
            pos += 1;
        }
    }
    pos
}

// ---------------------------------------------------------------------------
// Scratch graphics
// ---------------------------------------------------------------------------

struct ScratchGfx {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    gr: Graphics,
}

impl ScratchGfx {
    fn new() -> ScratchGfx {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, 4, 4);
            if !screen.is_null() {
                ReleaseDC(std::ptr::null_mut(), screen);
            }
            let mut old: HGDIOBJ = std::ptr::null_mut();
            if !dc.is_null() && !bmp.is_null() {
                old = SelectObject(dc, bmp);
            }
            let gr = Graphics::from_hdc(dc);
            gr.set_text_rendering_hint(TEXT_RENDERING_CLEARTYPE);
            gr.set_smoothing_mode(SMOOTHING_ANTIALIAS);
            ScratchGfx { dc, bmp, old, gr }
        }
    }
}

static mut SCRATCH: Option<ScratchGfx> = None;

fn scratch_g() -> &'static Graphics {
    unsafe {
        let p = std::ptr::addr_of_mut!(SCRATCH);
        if (*p).is_none() {
            *p = Some(ScratchGfx::new());
        }
        &(*p).as_ref().unwrap().gr
    }
}

// ---------------------------------------------------------------------------
// Document state / layout
// ---------------------------------------------------------------------------

const TARGET_NONE: i32 = 0;
const TARGET_TITLE: i32 = 1;
const TARGET_BLOCK: i32 = 2;
const TARGET_CELL: i32 = 3;

const K_TITLE_LINE_H: f32 = 35.0;

#[derive(Clone)]
struct BlockLayout {
    valid: bool,
    width_key: i32,
    height: f32,
    est: f32,
    est_width: i32,

    styled: StyledText,
    text: TextLayout,
    base: FK,
    line_h: f32,
    top_pad: f32,
    bottom_pad: f32,
    gap: f32,
    text_x: f32,
    text_top: f32,
    text_w: f32,
    card_h: f32,

    image_ok: bool,
    image: Option<Rc<Image>>,
    image_w: f32,
    image_h: f32,
    image_x: f32,
    caption_top: f32,

    table_cols: i32,
    table_top: f32,
    table_w: f32,
    col_w: f32,
    row_y: Vec<f32>,
    row_h: Vec<f32>,
    table_total_h: f32,
    footer_top: f32,
    footer_h: f32,
    cell_styled: Vec<StyledText>,
    cell_text: Vec<TextLayout>,
}

impl BlockLayout {
    fn new() -> BlockLayout {
        BlockLayout {
            valid: false,
            width_key: 0,
            height: 0.0,
            est: -1.0,
            est_width: 0,
            styled: StyledText::default(),
            text: TextLayout::default(),
            base: FK::Body,
            line_h: 0.0,
            top_pad: 0.0,
            bottom_pad: 0.0,
            gap: 0.0,
            text_x: 0.0,
            text_top: 0.0,
            text_w: 0.0,
            card_h: 0.0,
            image_ok: false,
            image: None,
            image_w: 0.0,
            image_h: 0.0,
            image_x: 0.0,
            caption_top: 0.0,
            table_cols: 0,
            table_top: 0.0,
            table_w: 0.0,
            col_w: 0.0,
            row_y: Vec::new(),
            row_h: Vec::new(),
            table_total_h: 0.0,
            footer_top: 0.0,
            footer_h: 0.0,
            cell_styled: Vec::new(),
            cell_text: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct DocPoint {
    block: i32,
    pos: i32,
}

#[derive(Clone, Copy, Default)]
struct DocRange {
    anchor: DocPoint,
    focus: DocPoint,
}

// Word-style floating mini toolbar shown above an active text selection.
const MT_BOLD: i32 = 1;
const MT_ITALIC: i32 = 2;
const MT_STRIKE: i32 = 3;
const MT_CODE: i32 = 4;
const MT_TEXT_COLOR: i32 = 5;
const MT_BG_COLOR: i32 = 6;
const MT_SIZE: i32 = 7;
const MT_ITEMS: [i32; 7] = [
    MT_BOLD,
    MT_ITALIC,
    MT_STRIKE,
    MT_CODE,
    MT_TEXT_COLOR,
    MT_BG_COLOR,
    MT_SIZE,
];

#[derive(Clone, Copy, Default)]
struct MiniToolbarGeom {
    visible: bool,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

struct Editor {
    doc: BlockDocument,
    layouts: Vec<BlockLayout>,
    title_styled: StyledText,
    title_layout: TextLayout,
    title_width_key: i32,
    title_height: f32,
    title_pad_top: f32,
    title_pad_bottom: f32,

    buf: StyledText,
    target: i32,
    cur: usize,
    selected_block: bool,
    whole_selected: bool,
    doc_sel: Option<DocRange>,
    drag_origin: DocPoint,
    cell_row: i32,
    cell_col: i32,
    anchor: i32,
    caret: i32,
    scroll_y: i32,
    caret_visible: bool,
    focused: bool,
    hover_done: bool,
    done_anim: Animated,
    scroll_anim: SmoothScroll,
    anim_timer_on: bool,
    tracking_mouse: bool,
    drag_selecting: bool,
    dragging_scroll: bool,
    drag_scroll_off: i32,
    comp_text: Vec<u16>,
    win_w: i32,
    win_h: i32,
    content_w: f32,
    content_x: f32,
    content_w_key: i32,
    layout_dir_id: i32,
    pending_high: u16,
    cached_total_h: f32,
    chars_cache: HashMap<u64, f32>,
    words_cache: HashMap<(usize, Vec<u16>), f32>,
    mini_toolbar: MiniToolbarGeom,
    mini_toolbar_hover: i32,
}

impl Editor {
    fn new() -> Editor {
        Editor {
            doc: BlockDocument::new(),
            layouts: Vec::new(),
            title_styled: StyledText::default(),
            title_layout: TextLayout::default(),
            title_width_key: -1,
            title_height: 0.0,
            title_pad_top: 0.0,
            title_pad_bottom: 0.0,
            buf: StyledText::default(),
            target: TARGET_NONE,
            cur: 0,
            selected_block: false,
            whole_selected: false,
            doc_sel: None,
            drag_origin: DocPoint::default(),
            cell_row: -1,
            cell_col: 0,
            anchor: 0,
            caret: 0,
            scroll_y: 0,
            caret_visible: true,
            focused: false,
            hover_done: false,
            done_anim: Animated::new(0.0),
            scroll_anim: SmoothScroll::new(0.0),
            anim_timer_on: false,
            tracking_mouse: false,
            drag_selecting: false,
            dragging_scroll: false,
            drag_scroll_off: 0,
            comp_text: Vec::new(),
            win_w: 0,
            win_h: 0,
            content_w: 0.0,
            content_x: 0.0,
            content_w_key: 0,
            layout_dir_id: 0,
            pending_high: 0,
            cached_total_h: 0.0,
            chars_cache: HashMap::new(),
            words_cache: HashMap::new(),
            mini_toolbar: MiniToolbarGeom::default(),
            mini_toolbar_hover: 0,
        }
    }
}

static mut ED: Option<Editor> = None;

fn ed() -> &'static mut Editor {
    unsafe {
        let p = std::ptr::addr_of_mut!(ED);
        if (*p).is_none() {
            *p = Some(Editor::new());
        }
        (*p).as_mut().unwrap()
    }
}

fn is_text_block(t: BlockType) -> bool {
    matches!(
        t,
        BlockType::Paragraph
            | BlockType::Heading1
            | BlockType::Heading2
            | BlockType::Heading3
            | BlockType::Bullet
            | BlockType::Numbered
            | BlockType::Todo
            | BlockType::Quote
    )
}

fn is_raw_block(t: BlockType) -> bool {
    matches!(t, BlockType::Code | BlockType::Math | BlockType::Image)
}

fn is_nontext_block(t: BlockType) -> bool {
    matches!(t, BlockType::Divider | BlockType::Table | BlockType::Image)
}

fn base_for_type(t: BlockType) -> FK {
    match t {
        BlockType::Heading1 => FK::H1,
        BlockType::Heading2 => FK::H2,
        BlockType::Heading3 => FK::H3,
        BlockType::Code => FK::Mono,
        BlockType::Math => FK::Mono,
        _ => FK::Body,
    }
}

fn line_h_for_type(t: BlockType) -> f32 {
    match t {
        BlockType::Heading1 => SF(34.0),
        BlockType::Heading2 => SF(29.0),
        BlockType::Heading3 => SF(26.0),
        BlockType::Code => SF(21.0),
        BlockType::Math => SF(32.0),
        BlockType::Image => SF(22.0),
        _ => SF(26.0),
    }
}

fn block_pads(t: BlockType) -> (f32, f32, f32) {
    let mut top = SF(2.0);
    let mut bottom = SF(2.0);
    let gap = SF(2.0);
    match t {
        BlockType::Heading1 => {
            top = SF(10.0);
            bottom = SF(4.0);
        }
        BlockType::Heading2 => {
            top = SF(6.0);
            bottom = SF(3.0);
        }
        BlockType::Heading3 => {
            top = SF(4.0);
            bottom = SF(2.0);
        }
        BlockType::Paragraph => {
            top = SF(3.0);
            bottom = SF(3.0);
        }
        BlockType::Bullet | BlockType::Numbered | BlockType::Todo | BlockType::Quote => {
            top = SF(2.0);
            bottom = SF(2.0);
        }
        _ => {}
    }
    (top, bottom, gap)
}

fn content_top() -> f32 {
    S(36) as f32
}

fn update_content_metrics(w: i32) {
    let e = ed();
    e.win_w = w;
    let mut cw = SF(720.0).min(w as f32 - SF(56.0));
    if cw < SF(120.0) {
        cw = SF(120.0).max(w as f32 - SF(24.0));
    }
    e.content_w = cw;
    e.content_x = (w as f32 - cw) * 0.5;
    e.content_w_key = cw.round() as i32;
}

fn invalidate_title() {
    ed().title_width_key = -1;
}

fn invalidate_block_layout(idx: usize) {
    let e = ed();
    if idx < e.layouts.len() {
        e.layouts[idx].valid = false;
        e.layouts[idx].est = -1.0;
    }
}

fn invalidate_all_layouts() {
    let e = ed();
    let n = e.doc.blocks.len();
    e.layouts = vec![BlockLayout::new(); n];
    e.title_width_key = -1;
    e.layout_dir_id += 1;
}

fn invalidate_active_layout() {
    let e = ed();
    if e.target == TARGET_TITLE {
        e.title_width_key = -1;
    } else if e.target == TARGET_BLOCK || e.target == TARGET_CELL {
        let cur = e.cur;
        invalidate_block_layout(cur);
    }
}

fn ensure_layouts_size() {
    let e = ed();
    if e.layouts.len() != e.doc.blocks.len() {
        invalidate_all_layouts();
    }
}

fn sync_buf_to_doc() -> bool {
    let e = ed();
    if e.target == TARGET_TITLE {
        let t = styled_to_markdown(&e.buf);
        if e.doc.title == t {
            return false;
        }
        e.doc.set_title(&t);
        return true;
    }
    if e.target == TARGET_BLOCK && e.cur < e.doc.blocks.len() {
        let bt = e.doc.blocks[e.cur].block_type;
        let md = if is_text_block(bt) {
            styled_to_markdown(&e.buf)
        } else {
            wide_to_utf8(&e.buf.text)
        };
        if e.doc.blocks[e.cur].text == md {
            return false;
        }
        let cur = e.cur;
        e.doc.set_text(cur, &md);
        return true;
    }
    if e.target == TARGET_CELL && e.cur < e.doc.blocks.len() {
        let cur = e.cur;
        if e.doc.blocks[cur].block_type != BlockType::Table {
            return false;
        }
        let md = styled_to_markdown(&e.buf);
        let old: String;
        if e.cell_row < 0 {
            if e.cell_col < 0 || e.cell_col as usize >= e.doc.blocks[cur].headers.len() {
                return false;
            }
            old = e.doc.blocks[cur].headers[e.cell_col as usize].clone();
        } else {
            if e.cell_row as usize >= e.doc.blocks[cur].rows.len() {
                return false;
            }
            if e.cell_col < 0
                || e.cell_col as usize
                    >= e.doc.blocks[cur].rows[e.cell_row as usize].len()
            {
                return false;
            }
            old = e.doc.blocks[cur].rows[e.cell_row as usize][e.cell_col as usize].clone();
        }
        if old == md {
            return false;
        }
        let (row, col) = (e.cell_row, e.cell_col);
        e.doc.set_table_cell(cur, row, col, &md, row < 0);
        return true;
    }
    false
}

fn load_buf_from_doc() {
    let e = ed();
    if e.target == TARGET_TITLE {
        e.buf = styled_from_markdown(&e.doc.title);
        return;
    }
    if e.target == TARGET_BLOCK && e.cur < e.doc.blocks.len() {
        let b = &e.doc.blocks[e.cur];
        if is_text_block(b.block_type) {
            e.buf = styled_from_markdown(&b.text);
        } else {
            e.buf = styled_raw(&b.text);
        }
        return;
    }
    if e.target == TARGET_CELL && e.cur < e.doc.blocks.len() {
        let cur = e.cur;
        let b = &e.doc.blocks[cur];
        let mut md = String::new();
        if b.block_type == BlockType::Table {
            if e.cell_row < 0 {
                if e.cell_col >= 0 && (e.cell_col as usize) < b.headers.len() {
                    md = b.headers[e.cell_col as usize].clone();
                }
            } else if (e.cell_row as usize) < b.rows.len()
                && e.cell_col >= 0
                && (e.cell_col as usize) < b.rows[e.cell_row as usize].len()
            {
                md = b.rows[e.cell_row as usize][e.cell_col as usize].clone();
            }
        }
        e.buf = styled_from_markdown(&md);
        return;
    }
    e.buf = StyledText::default();
}

fn resolve_image_path(src: &str) -> String {
    if src.is_empty() {
        return String::new();
    }
    if src.starts_with("http://") || src.starts_with("https://") || src.starts_with("data:") {
        return String::new();
    }
    let p = std::path::Path::new(src);
    let filename = p
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    {
        let st = g();
        if let Some(engine) = &st.engine {
            if !filename.is_empty() {
                let att = std::path::Path::new(&engine.store().attachments_dir()).join(&filename);
                if att.exists() {
                    return att.to_string_lossy().to_string();
                }
            }
        }
    }
    if p.exists() {
        return src.to_string();
    }
    String::new()
}

fn estimate_block_height(b: &Block, content_w: f32) -> f32 {
    let bytes = b.text.len();
    let px = bytes as f32 * SF(5.5);
    let count_nl = || b.text.bytes().filter(|&c| c == b'\n').count();
    if is_text_block(b.block_type) {
        let (top, bottom, gap) = block_pads(b.block_type);
        let lh = line_h_for_type(b.block_type);
        let mut indent = 0.0f32;
        let mut marker = 0.0f32;
        if matches!(
            b.block_type,
            BlockType::Bullet | BlockType::Numbered | BlockType::Todo
        ) {
            indent = b.indent.max(0).min(6) as f32 * SF(22.0);
            marker = SF(26.0);
        } else if b.block_type == BlockType::Quote {
            marker = SF(16.0);
        }
        let tw = SF(60.0).max(content_w - indent - marker);
        let lines = 1.0f32.max((px / tw).ceil());
        return top + lines * lh + bottom + gap;
    }
    match b.block_type {
        BlockType::Code => {
            let lines = (count_nl() + 1) as f32;
            SF(10.0) * 2.0 + SF(20.0) + lines * SF(21.0) + SF(8.0)
        }
        BlockType::Math => {
            let lines = (count_nl() + 1) as f32;
            SF(14.0) * 2.0 + lines * SF(32.0) + SF(8.0)
        }
        BlockType::Divider => SF(27.0),
        BlockType::Image => SF(160.0) + SF(30.0) + SF(8.0),
        BlockType::Table => {
            let rows = (1 + b.rows.len()) as f32;
            SF(4.0) + rows * SF(34.0) + SF(2.0) + SF(26.0) + SF(4.0)
        }
        _ => SF(30.0),
    }
}

fn peek_height(idx: usize) -> f32 {
    let e = ed();
    let cw = e.content_w_key;
    {
        let l = &e.layouts[idx];
        if l.valid && l.width_key == cw {
            return l.height;
        }
        if l.est_width == cw && l.est >= 0.0 {
            return l.est;
        }
    }
    let cw_f = e.content_w;
    let est = estimate_block_height(&e.doc.blocks[idx], cw_f);
    let l = &mut e.layouts[idx];
    l.est = est;
    l.est_width = cw;
    est
}

fn build_text_block_layout(l: &mut BlockLayout, b: &Block, gr: &Graphics, active: bool) {
    l.styled = if active {
        ed().buf.clone()
    } else {
        styled_from_markdown(&b.text)
    };
    l.base = base_for_type(b.block_type);
    l.line_h = line_h_for_type(b.block_type);
    let max_size = l.styled.st.iter().map(|s| s.font_size).max().unwrap_or(0);
    if max_size > 0 {
        l.line_h = l.line_h.max(crate::ui_common::SF(max_size as f32 * 1.45 + 6.0));
    }
    let (top, bottom, gap) = block_pads(b.block_type);
    l.top_pad = top;
    l.bottom_pad = bottom;
    l.gap = gap;
    let mut indent_px = 0.0f32;
    let mut marker_w = 0.0f32;
    if matches!(
        b.block_type,
        BlockType::Bullet | BlockType::Numbered | BlockType::Todo
    ) {
        indent_px = b.indent.max(0).min(6) as f32 * SF(22.0);
        marker_w = SF(26.0);
    } else if b.block_type == BlockType::Quote {
        marker_w = SF(16.0);
    }
    l.text_x = indent_px + marker_w;
    let content_w = ed().content_w;
    l.text_w = SF(60.0).max(content_w - l.text_x);
    l.text_top = l.top_pad;
    l.text = build_text_layout(gr, &l.styled, l.text_w, l.base, l.line_h);
    l.height = l.top_pad
        + l.text.lines.len() as f32 * l.line_h
        + l.bottom_pad
        + l.gap;
}

fn build_code_layout(l: &mut BlockLayout, b: &Block, gr: &Graphics, active: bool) {
    l.styled = if active {
        ed().buf.clone()
    } else {
        styled_raw(&b.text)
    };
    l.base = FK::Mono;
    l.line_h = SF(21.0);
    let pad = SF(10.0);
    let chip_h = SF(20.0);
    l.top_pad = pad;
    l.text_top = pad + chip_h;
    l.text_x = SF(12.0);
    let content_w = ed().content_w;
    l.text_w = SF(60.0).max(content_w - SF(24.0));
    l.text = build_text_layout(gr, &l.styled, l.text_w, FK::Mono, l.line_h);
    l.card_h = pad + chip_h + l.text.lines.len() as f32 * l.line_h + pad;
    l.gap = SF(8.0);
    l.height = l.card_h + l.gap;
}

fn build_math_layout(l: &mut BlockLayout, b: &Block, gr: &Graphics, active: bool) {
    l.styled = if active {
        ed().buf.clone()
    } else {
        styled_raw(&b.text)
    };
    l.base = FK::Mono;
    l.line_h = SF(32.0);
    let pad = SF(14.0);
    l.top_pad = pad;
    l.text_top = pad;
    l.text_x = SF(16.0);
    let content_w = ed().content_w;
    l.text_w = SF(60.0).max(content_w - SF(32.0));
    l.text = build_text_layout(gr, &l.styled, l.text_w, FK::Mono, l.line_h);
    l.card_h = pad + l.text.lines.len() as f32 * l.line_h + pad;
    l.gap = SF(8.0);
    l.height = l.card_h + l.gap;
}

fn build_image_layout(l: &mut BlockLayout, b: &Block, gr: &Graphics, active: bool) {
    l.image_ok = false;
    l.image = None;
    l.image_w = 0.0;
    l.image_h = SF(64.0);
    l.image_x = 0.0;
    let path = resolve_image_path(&b.src);
    if !path.is_empty() {
        if let Some(img) = Image::load(&path) {
            let (iw, ih) = (img.width(), img.height());
            if iw > 0.0 && ih > 0.0 {
                let content_w = ed().content_w;
                let mut sc = (content_w / iw).min(SF(420.0) / ih);
                sc = sc.min(1.0);
                l.image_w = iw * sc;
                l.image_h = ih * sc;
                l.image_x = (content_w - l.image_w) * 0.5;
                l.image_ok = true;
                l.image = Some(Rc::new(img));
            }
        }
    }
    if !l.image_ok {
        l.image_w = ed().content_w;
        l.image_h = SF(64.0);
        l.image_x = 0.0;
    }
    l.styled = if active {
        ed().buf.clone()
    } else {
        styled_raw(&b.text)
    };
    l.base = FK::Body;
    l.line_h = SF(22.0);
    l.top_pad = 0.0;
    l.bottom_pad = 0.0;
    l.gap = 0.0;
    l.text_x = 0.0;
    l.caption_top = l.image_h + SF(6.0);
    l.text_top = l.caption_top;
    l.text_w = ed().content_w;
    l.text = build_text_layout(gr, &l.styled, l.text_w, FK::Body, l.line_h);
    l.height = l.image_h + SF(6.0) + l.text.lines.len() as f32 * l.line_h + SF(8.0);
}

fn build_table_layout(l: &mut BlockLayout, b: &Block, gr: &Graphics, idx: usize) {
    let (target, cur, cell_row, cell_col) = {
        let e = ed();
        (e.target, e.cur, e.cell_row, e.cell_col)
    };
    let mut cols = b.headers.len() as i32;
    if cols <= 0 {
        cols = 1;
    }
    let rows = 1 + b.rows.len() as i32;
    l.table_cols = cols;
    let content_w = ed().content_w;
    l.col_w = content_w / cols as f32;
    l.table_w = l.col_w * cols as f32;
    l.base = FK::Body;
    l.line_h = SF(21.0);
    l.top_pad = SF(4.0);
    l.bottom_pad = SF(4.0);
    l.gap = 0.0;
    l.table_top = SF(4.0);
    l.footer_h = SF(26.0);
    let cell_pad_x = SF(8.0);
    let cell_pad_y = SF(7.0);
    let inner_w = SF(30.0).max(l.col_w - 2.0 * cell_pad_x);
    let count = (rows * cols) as usize;
    l.cell_styled = vec![StyledText::default(); count];
    l.cell_text = vec![TextLayout::default(); count];
    l.row_h = vec![SF(32.0); rows as usize];
    l.row_y = vec![0.0; rows as usize];
    for r in 0..rows {
        for c in 0..cols {
            let mut md = String::new();
            if r == 0 {
                if (c as usize) < b.headers.len() {
                    md = b.headers[c as usize].clone();
                }
            } else {
                let br = (r - 1) as usize;
                if br < b.rows.len() && (c as usize) < b.rows[br].len() {
                    md = b.rows[br][c as usize].clone();
                }
            }
            let active_cell = target == TARGET_CELL
                && cur == idx
                && cell_row == if r == 0 { -1 } else { r - 1 }
                && cell_col == c;
            let st = if active_cell {
                ed().buf.clone()
            } else {
                styled_from_markdown(&md)
            };
            let fk = if r == 0 { FK::BodyBold } else { FK::Body };
            let tl = build_text_layout(gr, &st, inner_w, fk, l.line_h);
            let ci = (r * cols + c) as usize;
            l.cell_styled[ci] = st;
            l.cell_text[ci] = tl;
            let h = l.cell_text[ci].lines.len() as f32 * l.line_h + 2.0 * cell_pad_y;
            l.row_h[r as usize] = l.row_h[r as usize].max(SF(32.0).max(h));
        }
    }
    let mut yy = 0.0f32;
    for r in 0..rows {
        l.row_y[r as usize] = yy;
        yy += l.row_h[r as usize];
    }
    l.table_total_h = yy;
    l.footer_top = l.table_top + l.table_total_h + SF(2.0);
    l.height = l.table_top + l.table_total_h + SF(2.0) + l.footer_h + SF(4.0);
}

fn ensure_layout(idx: usize, gr: &Graphics) {
    ensure_layouts_size();
    let e = ed();
    let cwkey = e.content_w_key;
    if e.layouts[idx].valid && e.layouts[idx].width_key == cwkey {
        return;
    }
    ensure_title_layout(gr);
    let e = ed();
    let active_text = e.target == TARGET_BLOCK && e.cur == idx;
    let cwkey = e.content_w_key;
    let Editor { layouts, doc, .. } = e;
    let b = &doc.blocks[idx];
    let l = &mut layouts[idx];
    l.valid = false;
    match b.block_type {
        BlockType::Paragraph
        | BlockType::Heading1
        | BlockType::Heading2
        | BlockType::Heading3
        | BlockType::Bullet
        | BlockType::Numbered
        | BlockType::Todo
        | BlockType::Quote => build_text_block_layout(l, b, gr, active_text),
        BlockType::Code => build_code_layout(l, b, gr, active_text),
        BlockType::Math => build_math_layout(l, b, gr, active_text),
        BlockType::Divider => {
            l.height = SF(27.0);
        }
        BlockType::Image => build_image_layout(l, b, gr, active_text),
        BlockType::Table => build_table_layout(l, b, gr, idx),
    }
    l.valid = true;
    l.width_key = cwkey;
    l.est = l.height;
    l.est_width = cwkey;
}

fn ensure_title_layout(gr: &Graphics) {
    let e = ed();
    if e.title_width_key == e.content_w_key {
        return;
    }
    e.title_styled = styled_from_markdown(&e.doc.title);
    e.title_pad_top = SF(2.0);
    e.title_pad_bottom = SF(8.0);
    let cw = e.content_w;
    let tl = build_text_layout(gr, &e.title_styled, cw, FK::Title, SF(K_TITLE_LINE_H));
    let h = e.title_pad_top + tl.lines.len() as f32 * SF(K_TITLE_LINE_H) + e.title_pad_bottom;
    e.title_layout = tl;
    e.title_height = h;
    e.title_width_key = e.content_w_key;
}

fn content_height(gr: &Graphics) -> f32 {
    ensure_title_layout(gr);
    let mut total = ed().title_height;
    let n = ed().doc.blocks.len();
    for i in 0..n {
        // Estimates diverge from real wrapped heights; lay every block out so
        // painting, scrolling, hit-testing and the caret agree on positions.
        ensure_layout(i, gr);
        total += peek_height(i);
    }
    total + SF(48.0)
}

fn layout_block_text(md: &str) -> String {
    let mut out = String::new();
    for r in BlockDocument::parse_inline(md) {
        out.push_str(&r.text);
    }
    out
}

fn block_plain_u16(block: i32) -> Vec<u16> {
    let e = ed();
    if block < 0 {
        return to_utf16(&layout_block_text(&e.doc.title));
    }
    let idx = block as usize;
    if idx >= e.doc.blocks.len() {
        return Vec::new();
    }
    let b = &e.doc.blocks[idx];
    match b.block_type {
        BlockType::Paragraph
        | BlockType::Heading1
        | BlockType::Heading2
        | BlockType::Heading3
        | BlockType::Bullet
        | BlockType::Numbered
        | BlockType::Todo
        | BlockType::Quote => to_utf16(&layout_block_text(&b.text)),
        BlockType::Code => to_utf16(&b.text),
        BlockType::Math => {
            if e.target == TARGET_BLOCK && e.cur == idx {
                to_utf16(&b.text)
            } else {
                let text = b
                    .text
                    .split('\n')
                    .map(|l| coninote_core::pretty_latex(l))
                    .collect::<Vec<_>>()
                    .join("\r\n");
                to_utf16(&text)
            }
        }
        BlockType::Image => to_utf16(&b.text),
        BlockType::Divider => to_utf16("---"),
        BlockType::Table => {
            let mut rows: Vec<String> = Vec::new();
            if !b.headers.is_empty() {
                rows.push(
                    b.headers
                        .iter()
                        .map(|c| inline_plain_text(c))
                        .collect::<Vec<_>>()
                        .join(" | "),
                );
            }
            for row in &b.rows {
                rows.push(
                    row.iter()
                        .map(|c| inline_plain_text(c))
                        .collect::<Vec<_>>()
                        .join(" | "),
                );
            }
            to_utf16(&rows.join("\r\n"))
        }
    }
}

fn clamp_doc_point(p: DocPoint) -> DocPoint {
    let len = block_plain_u16(p.block).len() as i32;
    DocPoint {
        block: p.block,
        pos: p.pos.max(0).min(len),
    }
}

fn doc_sel_range() -> Option<(DocPoint, DocPoint)> {
    let r = ed().doc_sel?;
    let a = clamp_doc_point(r.anchor);
    let b = clamp_doc_point(r.focus);
    if (a.block, a.pos) <= (b.block, b.pos) {
        Some((a, b))
    } else {
        Some((b, a))
    }
}

fn doc_sel_range_in_block(block: i32) -> Option<(i32, i32)> {
    let (a, b) = doc_sel_range()?;
    if block < a.block || block > b.block {
        return None;
    }
    let len = block_plain_u16(block).len() as i32;
    let start = if block == a.block { a.pos } else { 0 };
    let end = if block == b.block { b.pos } else { len };
    if end > start {
        Some((start, end))
    } else {
        None
    }
}

fn doc_selected_text() -> Vec<u16> {
    let Some((a, b)) = doc_sel_range() else {
        return Vec::new();
    };
    if a.block == b.block {
        let t = block_plain_u16(a.block);
        let from = (a.pos.max(0) as usize).min(t.len());
        let to = (b.pos.max(0) as usize).min(t.len());
        if to > from {
            return t[from..to].to_vec();
        }
        return Vec::new();
    }
    let mut out: Vec<u16> = Vec::new();
    let mut first = true;
    if a.block < 0 {
        let t = block_plain_u16(-1);
        let from = (a.pos.max(0) as usize).min(t.len());
        out.extend_from_slice(&t[from..]);
        first = false;
    }
    let start_block = if a.block < 0 { 0 } else { a.block };
    for bi in start_block..=b.block {
        let t = block_plain_u16(bi);
        let from = if bi == a.block {
            (a.pos.max(0) as usize).min(t.len())
        } else {
            0
        };
        let to = if bi == b.block {
            (b.pos.max(0) as usize).min(t.len())
        } else {
            t.len()
        };
        let to = to.max(from);
        if !first {
            out.push(13);
            out.push(10);
        }
        out.extend_from_slice(&t[from..to]);
        first = false;
    }
    out
}

fn doc_point_for_hit(h: &EditorHit, origin: Option<DocPoint>) -> Option<DocPoint> {
    let blen = |b: i32| block_plain_u16(b).len() as i32;
    let pt = match h.kind {
        1 => {
            let len = blen(-1);
            DocPoint {
                block: -1,
                pos: h.pos.max(0).min(len),
            }
        }
        2 => {
            let bi = h.block as i32;
            let len = blen(bi);
            DocPoint {
                block: bi,
                pos: h.pos.max(0).min(len),
            }
        }
        3 | 4 | 5 => {
            let bi = h.block as i32;
            let len = blen(bi);
            let pos = match origin {
                Some(o) if o.block > bi => 0,
                _ => len,
            };
            DocPoint { block: bi, pos }
        }
        11 => {
            let n = ed().doc.blocks.len();
            if n == 0 {
                DocPoint {
                    block: -1,
                    pos: blen(-1),
                }
            } else {
                let bi = (n - 1) as i32;
                DocPoint {
                    block: bi,
                    pos: blen(bi),
                }
            }
        }
        _ => return None,
    };
    Some(pt)
}

fn current_selection_anchor_doc() -> Option<DocPoint> {
    let e = ed();
    if e.whole_selected {
        return None;
    }
    if let Some(r) = e.doc_sel {
        return Some(r.anchor);
    }
    match e.target {
        TARGET_TITLE => Some(DocPoint {
            block: -1,
            pos: e.anchor,
        }),
        TARGET_BLOCK => Some(DocPoint {
            block: e.cur as i32,
            pos: e.anchor,
        }),
        _ => None,
    }
}

fn collapse_doc_sel_to_focus() -> bool {
    let focus = match ed().doc_sel {
        Some(r) => r.focus,
        None => return false,
    };
    ed().doc_sel = None;
    let pt = clamp_doc_point(focus);
    if pt.block < 0 {
        focus_title_impl(false);
        let n = ed().buf.text.len() as i32;
        let p = pt.pos.max(0).min(n);
        ed().anchor = p;
        ed().caret = p;
        invalidate_editor();
        return true;
    }
    let idx = pt.block as usize;
    if idx < ed().doc.blocks.len() {
        let bt = ed().doc.blocks[idx].block_type;
        if bt == BlockType::Table {
            if !ed().doc.blocks[idx].headers.is_empty() {
                focus_cell_impl(idx, -1, 0, 0);
            } else if !ed().doc.blocks[idx].rows.is_empty() {
                focus_cell_impl(idx, 0, 0, 0);
            }
        } else if bt == BlockType::Divider {
            ed().target = TARGET_NONE;
            ed().selected_block = true;
            ed().cur = idx;
        } else {
            focus_block_impl(idx, pt.pos);
        }
    }
    invalidate_editor();
    true
}

struct TableChips {
    x: [f32; 3],
    w: [f32; 3],
}

const TABLE_CHIP_LABELS: [&str; 3] = ["+ Row", "+ Col", "Delete"];

fn table_chips(gr: &Graphics, _l: &BlockLayout) -> TableChips {
    let mut tc = TableChips {
        x: [0.0; 3],
        w: [0.0; 3],
    };
    let mut total = 0.0f32;
    for i in 0..3 {
        tc.w[i] = text_w(gr, TABLE_CHIP_LABELS[i], fonts().semi11) + SF(16.0);
        total += tc.w[i];
    }
    total += SF(6.0) * 2.0;
    let mut x = ed().content_w - total;
    for i in 0..3 {
        tc.x[i] = x;
        x += tc.w[i] + SF(6.0);
    }
    tc
}

#[derive(Clone, Copy, Default)]
struct TextActive {
    on: bool,
    sel_a: i32,
    sel_b: i32,
    caret_pos: i32,
    show_caret: bool,
}

fn make_active(on: bool) -> TextActive {
    let mut a = TextActive::default();
    if !on {
        return a;
    }
    let e = ed();
    a.on = true;
    a.sel_a = e.anchor.min(e.caret);
    a.sel_b = e.anchor.max(e.caret);
    a.caret_pos = e.caret;
    a.show_caret = e.caret_visible && e.focused;
    a
}

fn draw_styled_text(
    gr: &Graphics,
    st: &StyledText,
    l: &TextLayout,
    origin_x: f32,
    origin_y: f32,
    base: FK,
    line_h: f32,
    color: Color,
    act: &TextActive,
    comp: &[u16],
) {
    let text = &st.text;
    let n = text.len() as i32;
    let base_font = font_for(base, 0);
    let base_h = if !base_font.is_null() {
        font_height(base_font, gr)
    } else {
        line_h
    };
    let yoff = ((line_h - base_h) * 0.45).max(0.0);
    // Draw with the same generic-typographic metrics used by `text_w` /
    // `measure_range`; the default GDI+ format adds a horizontal inset that
    // shifts glyphs right of their measured x (and makes the caret overlap).
    let fmt = StringFormat::typographic();
    fmt.set_flags(fmt.get_flags() | FORMAT_FLAGS_NO_WRAP | FORMAT_FLAGS_MEASURE_TRAILING_SPACES);
    fmt.set_hotkey_prefix(HOTKEY_PREFIX_NONE);

    for li in 0..l.lines.len() {
        let ln = &l.lines[li];
        let line_x = origin_x;
        let line_y = origin_y + li as f32 * line_h;

        if act.on && act.sel_b > act.sel_a && n > 0 {
            let a = act.sel_a.max(ln.start);
            let b = act.sel_b.min(ln.end);
            let covers_newline = ln.end < n
                && text[ln.end as usize] == 10
                && act.sel_a <= ln.end
                && act.sel_b > ln.end;
            if b > a || (covers_newline && a <= b) {
                let x1 = measure_range(gr, st, ln.start, a, base);
                let mut x2 = measure_range(gr, st, ln.start, b, base);
                if covers_newline {
                    x2 += SF(7.0);
                }
                if x2 > x1 {
                    let sb = SolidBrush::new(col::SELECTION);
                    gr.fill_rectangle(&sb, line_x + x1, line_y + SF(2.0), x2 - x1, line_h - SF(4.0));
                }
            }
        }

        let mut i = ln.start;
        while i < ln.end {
            let c0 = &st.st[i as usize];
            let f = font_for_style(base, c0);
            let deco_mask = IF_LINK | IF_CODE | IF_STRIKE | IF_WIKI | IF_TAG | IF_IMAGE;
            let deco = c0.flags & deco_mask;
            let mut j = i + 1;
            while j < ln.end {
                let cj = &st.st[j as usize];
                let fj = font_for_style(base, cj);
                let dj = cj.flags & deco_mask;
                if fj != f
                    || dj != deco
                    || cj.color != c0.color
                    || cj.bg != c0.bg
                    || cj.font_size != c0.font_size
                {
                    break;
                }
                j += 1;
            }
            let x = line_x + measure_range(gr, st, ln.start, i, base);
            let w = measure_range(gr, st, i, j, base);
            let flags = c0.flags;
            let mut tc = if c0.color != 0 { Color(c0.color) } else { color };
            if c0.color == 0 {
                if deco & (IF_LINK | IF_WIKI | IF_TAG) != 0 {
                    tc = col::GOLD;
                }
                if deco & IF_IMAGE != 0 {
                    tc = col::TEXT2;
                }
            }
            if c0.bg != 0 {
                fill_round(
                    gr,
                    &RectF::new(x - SF(1.0), line_y + SF(2.0), w + SF(2.0), line_h - SF(5.0)),
                    SF(3.0),
                    Color(c0.bg),
                );
            } else if deco & IF_CODE != 0 {
                fill_round(
                    gr,
                    &RectF::new(x - SF(2.0), line_y + SF(3.0), w + SF(4.0), line_h - SF(8.0)),
                    SF(3.0),
                    col::CODE_BG,
                );
            } else if deco & IF_IMAGE != 0 {
                fill_round(
                    gr,
                    &RectF::new(x - SF(2.0), line_y + SF(3.0), w + SF(4.0), line_h - SF(8.0)),
                    SF(4.0),
                    col::IMAGE_BG,
                );
            }
            let fh = if !f.is_null() { font_height(f, gr) } else { base_h };
            let yoff_run = ((line_h - fh) * 0.45).max(0.0);
            let br = SolidBrush::new(tc);
            let sub = from_utf16(&text[i as usize..j as usize]);
            if !sub.is_empty() && !f.is_null() {
                gr.draw_string(
                    &sub,
                    f,
                    &RectF::new(x, line_y + yoff_run, 20000.0, line_h * 2.0),
                    &fmt,
                    &br,
                );
            }
            if flags & IF_STRIKE != 0 {
                let pen = Pen::new(tc, SF(1.2));
                gr.draw_line(
                    &pen,
                    x,
                    line_y + yoff_run + fh * 0.55,
                    x + w,
                    line_y + yoff_run + fh * 0.55,
                );
            }
            i = j;
        }
    }

    if !act.on {
        return;
    }
    let caret_pos = act.caret_pos.max(0).min(n);
    if l.lines.is_empty() {
        return;
    }
    let li = line_index_for_caret(l, caret_pos) as usize;
    let ln = &l.lines[li];
    let cp = caret_pos.max(ln.start).min(ln.end);
    let cx = origin_x + measure_range(gr, st, ln.start, cp, base);
    let cy = origin_y + li as f32 * line_h;
    let mut comp_w = 0.0f32;
    if !comp.is_empty() {
        let cf = font_for(base, IF_BOLD);
        comp_w = measure_str(gr, comp, cf);
        let cover = SolidBrush::new(col::WHITE);
        gr.fill_rectangle(&cover, cx, cy + SF(1.0), comp_w + SF(4.0), line_h - SF(2.0));
        let cbr = SolidBrush::new(col::TEXT);
        gr.draw_string(
            &from_utf16(comp),
            cf,
            &RectF::new(cx, cy + yoff, 20000.0, line_h * 2.0),
            &fmt,
            &cbr,
        );
        let ul = Pen::new(col::TEXT, SF(1.2));
        gr.draw_line(&ul, cx, cy + line_h - SF(4.0), cx + comp_w, cy + line_h - SF(4.0));
    }
    if act.show_caret {
        let caret_x = cx + comp_w;
        let cp_pen = Pen::new(col::TEXT, SF(1.5));
        gr.draw_line(
            &cp_pen,
            caret_x,
            cy + SF(4.0),
            caret_x,
            cy + line_h - SF(4.0),
        );
    }
}

fn numbered_marker(idx: usize) -> i32 {
    let e = ed();
    let mut number = 1i32;
    let b = &e.doc.blocks[idx];
    let mut j = idx;
    while j > 0 {
        let pb = &e.doc.blocks[j - 1];
        if pb.block_type == BlockType::Numbered && pb.indent == b.indent {
            number += 1;
        } else {
            break;
        }
        j -= 1;
    }
    number
}

fn draw_todo_box(gr: &Graphics, cx: f32, cy: f32, checked: bool) {
    let rad = SF(8.5);
    let circ = (cx - rad, cy - rad, rad * 2.0, rad * 2.0);
    if checked {
        let gold = SolidBrush::new(col::GOLD);
        gr.fill_ellipse(&gold, circ.0, circ.1, circ.2, circ.3);
        let wp = Pen::new(col::WHITE, SF(1.8));
        wp.set_start_cap(LINE_CAP_ROUND);
        wp.set_end_cap(LINE_CAP_ROUND);
        gr.draw_line(
            &wp,
            cx - rad * 0.45,
            cy + rad * 0.02,
            cx - rad * 0.1,
            cy + rad * 0.36,
        );
        gr.draw_line(
            &wp,
            cx - rad * 0.1,
            cy + rad * 0.36,
            cx + rad * 0.5,
            cy - rad * 0.34,
        );
    } else {
        let ring = Pen::new(argb(255, 199, 199, 204), SF(1.5));
        gr.draw_ellipse(&ring, circ.0, circ.1, circ.2, circ.3);
    }
}

fn draw_block(gr: &Graphics, idx: usize, top_y: f32) {
    let b = ed().doc.blocks[idx].clone();
    let x = ed().content_x;
    let content_w = ed().content_w;
    let is_active_block = ed().target == TARGET_BLOCK && ed().cur == idx;
    let is_selected = (ed().selected_block && ed().cur == idx || ed().whole_selected)
        && ed().target == TARGET_NONE;
    let doc_block_sel = if ed().doc_sel.is_some() {
        doc_sel_range_in_block(idx as i32)
    } else {
        None
    };
    let doc_selected_block = doc_block_sel.is_some();
    let mut act = make_active(is_active_block && ed().doc_sel.is_none());
    if let Some((sa, sb)) = doc_block_sel {
        let blen = block_plain_u16(idx as i32).len() as i32;
        let sa = sa.max(0).min(blen);
        let sb = sb.max(0).min(blen);
        if sb > sa {
            act.on = true;
            act.sel_a = sa;
            act.sel_b = sb;
            act.caret_pos = 0;
            act.show_caret = false;
        }
    }
    let comp: Vec<u16> = if is_active_block {
        ed().comp_text.clone()
    } else {
        Vec::new()
    };
    let lp = {
        let e = ed();
        &e.layouts[idx] as *const BlockLayout
    };
    let l: &BlockLayout = unsafe { &*lp };
    if act.on {
        let cap = l.styled.text.len() as i32;
        act.sel_a = act.sel_a.max(0).min(cap);
        act.sel_b = act.sel_b.max(0).min(cap);
        // Keep act.on set even when the selection is empty: this is also the
        // active-block state that draws the insertion caret (sel_b > sel_a is
        // checked separately before painting a highlight).
    }

    if ed().whole_selected && ed().target == TARGET_NONE {
        let hrect = RectF::new(
            x - SF(6.0),
            top_y + SF(1.0),
            content_w + SF(12.0),
            (l.height - SF(2.0)).max(SF(10.0)),
        );
        fill_round(gr, &hrect, SF(6.0), col::SIDEBAR_SEL);
    }

    match b.block_type {
        BlockType::Paragraph
        | BlockType::Heading1
        | BlockType::Heading2
        | BlockType::Heading3
        | BlockType::Bullet
        | BlockType::Numbered
        | BlockType::Todo
        | BlockType::Quote => {
            let mut indent_px = 0.0f32;
            if matches!(
                b.block_type,
                BlockType::Bullet | BlockType::Numbered | BlockType::Todo
            ) {
                indent_px = b.indent.max(0).min(6) as f32 * SF(22.0);
            }
            let text_top_y = top_y + l.top_pad;
            match b.block_type {
                BlockType::Bullet => {
                    draw_text(
                        gr,
                        "\u{2022}",
                        fonts().body,
                        &RectF::new(x + indent_px, text_top_y, SF(20.0), l.line_h),
                        col::TEXT,
                        1,
                        false,
                        true,
                    );
                }
                BlockType::Numbered => {
                    let num = format!("{}.", numbered_marker(idx));
                    draw_text(
                        gr,
                        &num,
                        fonts().body,
                        &RectF::new(x + indent_px, text_top_y, SF(24.0), l.line_h),
                        col::TEXT,
                        2,
                        false,
                        true,
                    );
                }
                BlockType::Todo => {
                    let ccx = x + indent_px + SF(10.0);
                    let ccy = text_top_y + l.line_h * 0.5;
                    draw_todo_box(gr, ccx, ccy, b.checked);
                }
                BlockType::Quote => {
                    let th = l.text.lines.len() as f32 * l.line_h;
                    let bar = SolidBrush::new(col::GOLD);
                    gr.fill_rectangle(
                        &bar,
                        x + SF(2.0),
                        text_top_y + SF(2.0),
                        SF(3.0),
                        SF(10.0).max(th - SF(4.0)),
                    );
                }
                _ => {}
            }
            if is_active_block && l.styled.text.is_empty() && b.block_type == BlockType::Paragraph {
                draw_text(
                    gr,
                    "Type '/' for commands",
                    fonts().body,
                    &RectF::new(x + l.text_x, text_top_y, l.text_w, l.line_h),
                    col::TEXT_DISABLED,
                    0,
                    false,
                    true,
                );
            }
            let tc = if b.block_type == BlockType::Todo && b.checked {
                col::TEXT2
            } else if b.block_type == BlockType::Quote {
                col::TEXT2
            } else {
                col::TEXT
            };
            draw_styled_text(
                gr,
                &l.styled,
                &l.text,
                x + l.text_x,
                text_top_y,
                l.base,
                l.line_h,
                tc,
                &act,
                &comp,
            );
        }
        BlockType::Code => {
            let card = RectF::new(x, top_y, content_w, l.card_h);
            fill_round(gr, &card, SF(10.0), col::CODE_BG);
            let lang = if b.language.is_empty() {
                "code".to_string()
            } else {
                b.language.clone()
            };
            let lang = format!("{} \u{25BE}", lang);
            draw_text(
                gr,
                &lang,
                fonts().semi11,
                &RectF::new(x + SF(12.0), top_y + SF(4.0), content_w - SF(24.0), SF(18.0)),
                col::TEXT3,
                0,
                false,
                true,
            );
            draw_styled_text(
                gr,
                &l.styled,
                &l.text,
                x + l.text_x,
                top_y + l.text_top,
                FK::Mono,
                l.line_h,
                col::TEXT,
                &act,
                &comp,
            );
        }
        BlockType::Math => {
            let card = RectF::new(x, top_y, content_w, l.card_h);
            fill_round(gr, &card, SF(10.0), col::CODE_BG);
            if is_active_block {
                draw_styled_text(
                    gr,
                    &l.styled,
                    &l.text,
                    x + l.text_x,
                    top_y + l.text_top,
                    FK::Mono,
                    l.line_h,
                    col::TEXT,
                    &act,
                    &comp,
                );
            } else {
                if doc_selected_block {
                    let line_count = l.text.lines.len().max(1) as f32;
                    fill_round(
                        gr,
                        &RectF::new(
                            x + l.text_x - SF(4.0),
                            top_y + l.top_pad - SF(2.0),
                            l.text_w + SF(8.0),
                            line_count * l.line_h + SF(4.0),
                        ),
                        SF(4.0),
                        col::SELECTION,
                    );
                }
                let raw = &l.styled.text;
                let mut lines: Vec<Vec<u16>> = Vec::new();
                let mut pos = 0usize;
                loop {
                    if let Some(rel) = raw[pos..].iter().position(|&c| c == 10) {
                        let nl = pos + rel;
                        lines.push(raw[pos..nl].to_vec());
                        pos = nl + 1;
                    } else {
                        lines.push(raw[pos..].to_vec());
                        break;
                    }
                }
                if raw.is_empty() {
                    lines = vec![Vec::new()];
                }
                let count = lines.len().min(l.text.lines.len());
                for li in 0..count {
                    let disp = if lines[li].is_empty() {
                        "E = mc^2".to_string()
                    } else {
                        coninote_core::pretty_latex(&wide_to_utf8(&lines[li]))
                    };
                    let colr = if lines[li].is_empty() {
                        col::TEXT_DISABLED
                    } else {
                        col::TEXT
                    };
                    draw_text(
                        gr,
                        &disp,
                        fonts().math,
                        &RectF::new(
                            x,
                            top_y + l.top_pad + li as f32 * l.line_h,
                            content_w,
                            l.line_h,
                        ),
                        colr,
                        1,
                        false,
                        true,
                    );
                }
            }
        }
        BlockType::Divider => {
            if is_selected || doc_selected_block {
                fill_round(
                    gr,
                    &RectF::new(x - SF(6.0), top_y + SF(5.0), content_w + SF(12.0), SF(17.0)),
                    SF(6.0),
                    col::SIDEBAR_SEL,
                );
            }
            let hr = Pen::new(argb(255, 200, 200, 205), SF(1.5));
            gr.draw_line(&hr, x, top_y + SF(13.5), x + content_w, top_y + SF(13.5));
        }
        BlockType::Image => {
            if l.image_ok && l.image.is_some() {
                let img = l.image.as_ref().unwrap();
                let ir = RectF::new(x + l.image_x, top_y, l.image_w, l.image_h);
                gr.draw_image(img, &ir);
                if is_selected {
                    stroke_round(gr, &ir, SF(4.0), col::GOLD, SF(1.8));
                }
                if doc_selected_block {
                    stroke_round(gr, &ir, SF(4.0), col::SELECTION, SF(2.5));
                }
            } else {
                let box_ = RectF::new(x, top_y, content_w, l.image_h);
                fill_round(gr, &box_, SF(10.0), col::IMAGE_BG);
                if is_selected {
                    stroke_round(gr, &box_, SF(10.0), col::GOLD, SF(1.8));
                }
                if doc_selected_block {
                    stroke_round(gr, &box_, SF(10.0), col::SELECTION, SF(2.5));
                }
                draw_text(
                    gr,
                    &format!("[image] {}", b.src),
                    fonts().ui13,
                    &box_,
                    col::TEXT2,
                    1,
                    true,
                    true,
                );
            }
            let cap = act;
            let ccomp: Vec<u16> = if is_active_block {
                ed().comp_text.clone()
            } else {
                Vec::new()
            };
            let cap_y = top_y + l.caption_top;
            if is_active_block {
                if l.styled.text.is_empty() {
                    draw_text(
                        gr,
                        "Add a caption\u{2026}",
                        fonts().body,
                        &RectF::new(x, cap_y, content_w, l.line_h),
                        col::TEXT_DISABLED,
                        0,
                        false,
                        true,
                    );
                }
                draw_styled_text(
                    gr,
                    &l.styled,
                    &l.text,
                    x,
                    cap_y,
                    FK::Body,
                    l.line_h,
                    col::TEXT2,
                    &cap,
                    &ccomp,
                );
            } else if l.styled.text.is_empty() {
                draw_text(
                    gr,
                    "Add a caption\u{2026}",
                    fonts().body,
                    &RectF::new(x, cap_y, content_w, l.line_h),
                    col::TEXT_DISABLED,
                    1,
                    false,
                    true,
                );
            } else {
                let tw = l.text.lines.first().map(|ln| ln.w).unwrap_or(0.0);
                let multi = l.text.lines.len() > 1;
                draw_styled_text(
                    gr,
                    &l.styled,
                    &l.text,
                    x + if multi { 0.0 } else { (content_w - tw) * 0.5 },
                    cap_y,
                    FK::Body,
                    l.line_h,
                    col::TEXT2,
                    &cap,
                    &[],
                );
            }
        }
        BlockType::Table => {
            let table_y = top_y + l.table_top;
            let cell_pad_x = SF(8.0);
            let cell_pad_y = SF(7.0);
            let (etarget, ecur, ecell_row, ecell_col) = {
                let e = ed();
                (e.target, e.cur, e.cell_row, e.cell_col)
            };
            let table_active =
                (etarget == TARGET_CELL && ecur == idx) || is_selected;
            if !l.row_h.is_empty() && l.table_cols > 0 {
                fill_round(
                    gr,
                    &RectF::new(x, table_y, l.table_w, l.table_total_h),
                    SF(8.0),
                    col::WHITE,
                );
                fill_round(
                    gr,
                    &RectF::new(x, table_y, l.table_w, l.row_h[0]),
                    SF(8.0),
                    col::CODE_BG,
                );
                let grid = Pen::new(col::HAIR, SF(1.0));
                for r in 1..l.row_y.len() {
                    let ly = table_y + l.row_y[r];
                    gr.draw_line(&grid, x, ly, x + l.table_w, ly);
                }
                for c in 1..l.table_cols {
                    let lx = x + c as f32 * l.col_w;
                    gr.draw_line(&grid, lx, table_y, lx, table_y + l.table_total_h);
                }
                stroke_round(
                    gr,
                    &RectF::new(x, table_y, l.table_w, l.table_total_h),
                    SF(8.0),
                    if etarget == TARGET_CELL && ecur == idx {
                        col::GOLD
                    } else {
                        col::HAIR
                    },
                    SF(1.0),
                );
                if doc_selected_block {
                    stroke_round(
                        gr,
                        &RectF::new(x, table_y, l.table_w, l.table_total_h),
                        SF(8.0),
                        col::SELECTION,
                        SF(2.2),
                    );
                }
                let rows = l.row_y.len() as i32;
                let comp_all = ed().comp_text.clone();
                for r in 0..rows {
                    for c in 0..l.table_cols {
                        let ci = (r * l.table_cols + c) as usize;
                        if ci >= l.cell_styled.len() {
                            continue;
                        }
                        let cell_x = x + c as f32 * l.col_w;
                        let cell_y = table_y + l.row_y[r as usize];
                        let active_cell = etarget == TARGET_CELL
                            && ecur == idx
                            && ecell_row == if r == 0 { -1 } else { r - 1 }
                            && ecell_col == c;
                        if active_cell {
                            let ap = Pen::new(col::GOLD, SF(1.5));
                            gr.draw_rectangle(
                                &ap,
                                cell_x + 1.0,
                                cell_y + 1.0,
                                l.col_w - 2.0,
                                l.row_h[r as usize] - 2.0,
                            );
                        }
                        let ca = make_active(active_cell && ed().doc_sel.is_none());
                        let fk = if r == 0 { FK::BodyBold } else { FK::Body };
                        let cc: &[u16] = if active_cell { &comp_all } else { &[] };
                        draw_styled_text(
                            gr,
                            &l.cell_styled[ci],
                            &l.cell_text[ci],
                            cell_x + cell_pad_x,
                            cell_y + cell_pad_y,
                            fk,
                            l.line_h,
                            col::TEXT,
                            &ca,
                            cc,
                        );
                    }
                }
            }
            if table_active {
                let tc = table_chips(gr, l);
                let fy = top_y + l.footer_top + SF(2.0);
                for i in 0..3 {
                    let chip = RectF::new(x + tc.x[i], fy, tc.w[i], SF(22.0));
                    fill_round(gr, &chip, SF(6.0), col::SEARCH_BG);
                    draw_text(
                        gr,
                        TABLE_CHIP_LABELS[i],
                        fonts().semi11,
                        &chip,
                        if i == 2 { col::RED } else { col::TEXT2 },
                        1,
                        false,
                        true,
                    );
                }
            }
        }
    }
}

/// Draw a note-list row title with inline rich-text styling (colors, background).
/// Falls back to a single line clipped to the row width.
pub fn draw_note_list_title(
    gr: &Graphics,
    markdown: &str,
    x: f32,
    y: f32,
    w: f32,
    line_h: f32,
) {
    if markdown.is_empty() {
        return;
    }
    let st = styled_from_markdown(markdown);
    if st.text.is_empty() {
        return;
    }
    let mut l = build_text_layout(gr, &st, w, FK::ListTitle, line_h);
    if l.lines.len() > 1 {
        l.lines.truncate(1);
    }
    let act = TextActive::default();
    draw_styled_text(gr, &st, &l, x, y, FK::ListTitle, line_h, col::TEXT, &act, &[]);
}

struct ScrollGeom {
    visible: bool,
    track_x: f32,
    track_y: f32,
    track_w: f32,
    track_h: f32,
    thumb_y: f32,
    thumb_h: f32,
}

fn scroll_geom(total_h: f32) -> ScrollGeom {
    let mut sg = ScrollGeom {
        visible: false,
        track_x: 0.0,
        track_y: 0.0,
        track_w: 0.0,
        track_h: 0.0,
        thumb_y: 0.0,
        thumb_h: 0.0,
    };
    let e = ed();
    let view_h = e.win_h as f32 - content_top();
    if total_h <= view_h + 0.5 || view_h < SF(30.0) {
        return sg;
    }
    sg.visible = true;
    sg.track_x = e.win_w as f32 - SF(9.0);
    sg.track_y = content_top() + SF(3.0);
    sg.track_w = SF(6.0);
    sg.track_h = SF(10.0).max(e.win_h as f32 - sg.track_y - SF(6.0));
    sg.thumb_h = SF(32.0).max(sg.track_h * view_h / total_h);
    let denom = (total_h - view_h).max(1.0);
    sg.thumb_y = sg.track_y + (sg.track_h - sg.thumb_h) * (e.scroll_y as f32 / denom);
    sg
}

fn mini_toolbar_metrics() -> (f32, f32, f32) {
    (SF(32.0), SF(34.0), SF(6.0))
}

fn mini_toolbar_button_rect(g: &MiniToolbarGeom, index: usize) -> RectF {
    let (bw, _bh, pad) = mini_toolbar_metrics();
    RectF::new(g.x + pad + index as f32 * bw, g.y, bw, g.h)
}

fn mini_toolbar_hit(g: &MiniToolbarGeom, px: i32, py: i32) -> Option<usize> {
    if !g.visible {
        return None;
    }
    let (x, y) = (px as f32, py as f32);
    if x < g.x || x > g.x + g.w || y < g.y || y > g.y + g.h {
        return None;
    }
    for i in 0..MT_ITEMS.len() {
        let r = mini_toolbar_button_rect(g, i);
        if x >= r.X && x <= r.right() && y >= r.Y && y <= r.bottom() {
            return Some(i);
        }
    }
    None
}

fn selection_line_box(
    gr: &Graphics,
    st: &StyledText,
    l: &TextLayout,
    base: FK,
    line_h: f32,
    ox: f32,
    oy: f32,
    from: i32,
    to: i32,
) -> Option<(f32, f32, f32, f32)> {
    if l.lines.is_empty() {
        return None;
    }
    let n = st.text.len() as i32;
    let from = from.max(0).min(n);
    let to = to.max(from).min(n);
    let li = line_index_for_caret(l, from)
        .max(0)
        .min(l.lines.len() as i32 - 1) as usize;
    let ln = &l.lines[li];
    let cp = from.max(ln.start).min(ln.end);
    let x1 = ox + measure_range(gr, st, ln.start, cp, base);
    let end_pos = if to >= ln.start && to <= ln.end {
        to.max(cp)
    } else {
        ln.end
    };
    let mut x2 = ox + measure_range(gr, st, ln.start, end_pos, base);
    if x2 < x1 + SF(1.0) {
        x2 = x1 + SF(1.0);
    }
    let y = oy + li as f32 * line_h;
    Some((x1, x2, y, line_h))
}

fn text_block_selection_anchor(
    gr: &Graphics,
    idx: usize,
    from: i32,
    to: i32,
) -> Option<(f32, f32, f32, f32)> {
    if idx >= ed().doc.blocks.len() || !is_text_block(ed().doc.blocks[idx].block_type) {
        return None;
    }
    let y_top = block_top_window_y(idx);
    ensure_layout(idx, gr);
    let e = ed();
    let ox = e.content_x + e.layouts[idx].text_x;
    let l = &e.layouts[idx];
    let oy = y_top + l.top_pad;
    selection_line_box(gr, &l.styled, &l.text, l.base, l.line_h, ox, oy, from, to)
}

fn mini_toolbar_anchor(gr: &Graphics) -> Option<(f32, f32, f32, f32)> {
    if ed().whole_selected || ed().drag_selecting || ed().dragging_scroll {
        return None;
    }
    ensure_layouts_size();
    if ed().doc_sel.is_some() {
        let (a, b) = doc_sel_range()?;
        if (a.block, a.pos) >= (b.block, b.pos) {
            return None;
        }
        let count = ed().doc.blocks.len() as i32;
        let start_b = a.block.max(0);
        let end_b = b.block.min(count - 1);
        if start_b > end_b {
            return None;
        }
        for bi in start_b..=end_b {
            if bi as usize >= ed().doc.blocks.len() {
                break;
            }
            if !is_text_block(ed().doc.blocks[bi as usize].block_type) {
                continue;
            }
            let len = block_plain_u16(bi).len() as i32;
            let from = if a.block == bi { a.pos } else { 0 };
            let to = if b.block == bi { b.pos } else { len };
            let from = from.max(0).min(len);
            let to = to.max(0).min(len);
            if to <= from {
                continue;
            }
            if let Some(bx) = text_block_selection_anchor(gr, bi as usize, from, to) {
                return Some(bx);
            }
        }
        return None;
    }
    let target = ed().target;
    if target == TARGET_BLOCK {
        let n = ed().buf.text.len() as i32;
        let a = ed().anchor.min(ed().caret).max(0).min(n);
        let b = ed().anchor.max(ed().caret).max(0).min(n);
        if b <= a {
            return None;
        }
        let idx = ed().cur;
        if idx >= ed().doc.blocks.len() || !is_text_block(ed().doc.blocks[idx].block_type) {
            return None;
        }
        return text_block_selection_anchor(gr, idx, a, b);
    }
    if target == TARGET_CELL {
        let n = ed().buf.text.len() as i32;
        let a = ed().anchor.min(ed().caret).max(0).min(n);
        let b = ed().anchor.max(ed().caret).max(0).min(n);
        if b <= a {
            return None;
        }
        let cur = ed().cur;
        if cur >= ed().doc.blocks.len() || ed().doc.blocks[cur].block_type != BlockType::Table {
            return None;
        }
        let y_top = block_top_window_y(cur);
        ensure_layout(cur, gr);
        let e = ed();
        let l = &e.layouts[cur];
        if l.table_cols <= 0 {
            return None;
        }
        let mut r = if e.cell_row < 0 { 0 } else { e.cell_row + 1 };
        if r < 0 || r as usize >= l.row_y.len() {
            r = 0;
        }
        let c = e.cell_col.max(0).min(l.table_cols - 1);
        let ci = (r * l.table_cols + c) as usize;
        if ci >= l.cell_text.len() || ci >= l.cell_styled.len() {
            return None;
        }
        let cell_x = e.content_x + c as f32 * l.col_w + SF(8.0);
        let cell_y = y_top + l.table_top + l.row_y[r as usize] + SF(7.0);
        let base = if r == 0 { FK::BodyBold } else { FK::Body };
        return selection_line_box(
            gr,
            &l.cell_styled[ci],
            &l.cell_text[ci],
            base,
            l.line_h,
            cell_x,
            cell_y,
            a,
            b,
        );
    }
    None
}

fn draw_mini_toolbar(gr: &Graphics, win_w: i32, win_h: i32) {
    let anchor = mini_toolbar_anchor(gr);
    let (bw, bh, pad) = mini_toolbar_metrics();
    let tw = pad * 2.0 + bw * MT_ITEMS.len() as f32;
    let mut geom = MiniToolbarGeom::default();
    if let Some((x1, x2, top, line_h)) = anchor {
        let top_clip = content_top();
        if top + line_h >= top_clip && top <= win_h as f32 {
            let center = (x1 + x2) * 0.5;
            let min_x = SF(8.0);
            let max_x = (win_w as f32 - tw - SF(8.0)).max(min_x);
            let mut x = center - tw * 0.5;
            x = x.max(min_x).min(max_x);
            let mut y = top - bh - SF(10.0);
            if y < top_clip + SF(4.0) {
                y = top + line_h + SF(8.0);
            }
            let min_y = top_clip + SF(4.0);
            let max_y = (win_h as f32 - bh - SF(4.0)).max(min_y);
            y = y.max(min_y).min(max_y);
            geom = MiniToolbarGeom {
                visible: true,
                x,
                y,
                w: tw,
                h: bh,
            };
        }
    }
    {
        let e = ed();
        e.mini_toolbar = geom;
        if !geom.visible {
            e.mini_toolbar_hover = 0;
        }
    }
    if !geom.visible {
        return;
    }
    fill_round(
        gr,
        &RectF::new(geom.x, geom.y + SF(2.0), geom.w, geom.h),
        SF(10.0),
        argb(26, 0, 0, 0),
    );
    fill_round(
        gr,
        &RectF::new(geom.x, geom.y, geom.w, geom.h),
        SF(10.0),
        col::WINDOW,
    );
    stroke_round(
        gr,
        &RectF::new(geom.x, geom.y, geom.w, geom.h),
        SF(10.0),
        col::HAIR,
        SF(1.0),
    );
    let hover = ed().mini_toolbar_hover;
    for i in 0..MT_ITEMS.len() {
        let id = MT_ITEMS[i];
        let r = mini_toolbar_button_rect(&geom, i);
        if hover == id {
            fill_round(
                gr,
                &RectF::new(
                    r.X + SF(2.0),
                    r.Y + SF(2.0),
                    r.Width - SF(4.0),
                    r.Height - SF(4.0),
                ),
                SF(7.0),
                col::HOVER,
            );
        }
        let cx = r.X + r.Width * 0.5;
        let cy = r.Y + r.Height * 0.5;
        match id {
            MT_BOLD => draw_text(gr, "B", fonts().semi13, &r, col::TEXT, 1, false, true),
            MT_ITALIC => draw_text(gr, "I", fonts().ui13, &r, col::TEXT, 1, false, true),
            MT_STRIKE => {
                draw_text(gr, "S", fonts().ui13, &r, col::TEXT, 1, false, true);
                let pen = Pen::new(col::TEXT, SF(1.2));
                let lw = SF(4.5);
                gr.draw_line(&pen, cx - lw, cy + SF(1.0), cx + lw, cy + SF(1.0));
            }
            MT_CODE => draw_text(gr, "</>", fonts().ui11, &r, col::TEXT, 1, false, true),
            MT_TEXT_COLOR => {
                draw_text(
                    gr,
                    "A",
                    fonts().semi13,
                    &RectF::new(r.X, r.Y - SF(2.0), r.Width, r.Height),
                    col::TEXT,
                    1,
                    false,
                    true,
                );
                let bar = RectF::new(cx - SF(7.0), r.bottom() - SF(8.0), SF(14.0), SF(2.5));
                fill_round(gr, &bar, SF(1.2), col::TEXT);
            }
            MT_BG_COLOR => {
                let hi = RectF::new(r.X + SF(6.0), r.Y + SF(15.0), r.Width - SF(12.0), SF(11.0));
                fill_round(gr, &hi, SF(3.0), argb(255, 255, 240, 160));
                draw_text(gr, "A", fonts().semi13, &r, col::TEXT, 1, false, true);
            }
            MT_SIZE => draw_text(gr, "A\u{25BE}", fonts().ui11, &r, col::TEXT, 1, false, true),
            _ => {}
        }
    }
}

fn mini_toolbar_click(hwnd: HWND, index: usize) {
    if index >= MT_ITEMS.len() {
        return;
    }
    match MT_ITEMS[index] {
        MT_BOLD => toggle_char_style("bold"),
        MT_ITALIC => toggle_char_style("italic"),
        MT_STRIKE => toggle_char_style("strike"),
        MT_CODE => toggle_char_style("code"),
        MT_TEXT_COLOR => {
            match crate::ui_color_dialog::pick_color(
                "Text Color",
                crate::ui_color_dialog::TEXT_COLOR_PALETTE,
            ) {
                Some(Some(c)) => set_selection_text_color(c),
                Some(None) => set_selection_text_color(0),
                None => {}
            }
        }
        MT_BG_COLOR => {
            match crate::ui_color_dialog::pick_color(
                "Background Color",
                crate::ui_color_dialog::BG_COLOR_PALETTE,
            ) {
                Some(Some(c)) => set_selection_bg_color(c),
                Some(None) => set_selection_bg_color(0),
                None => {}
            }
        }
        MT_SIZE => {
            let geom = ed().mini_toolbar;
            let r = mini_toolbar_button_rect(&geom, index);
            let mut pt = POINT {
                x: (r.X + r.Width * 0.5) as i32,
                y: r.bottom() as i32,
            };
            unsafe {
                ClientToScreen(hwnd, &mut pt);
                let menu = CreatePopupMenu();
                append_menu_str(menu, MF_STRING, 1, "Default Size");
                for (i, &size) in crate::FONT_SIZE_OPTIONS.iter().enumerate() {
                    append_menu_str(menu, MF_STRING, 2 + i, &format!("{} px", size));
                }
                let cmd = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
                    pt.x,
                    pt.y,
                    0,
                    hwnd,
                    std::ptr::null(),
                );
                DestroyMenu(menu);
                if cmd == 1 {
                    set_selection_font_size(0);
                } else if cmd >= 2 {
                    let i = (cmd - 2) as usize;
                    if i < crate::FONT_SIZE_OPTIONS.len() {
                        set_selection_font_size(crate::FONT_SIZE_OPTIONS[i]);
                    }
                }
            }
        }
        _ => {}
    }
    invalidate_editor();
}

pub fn paint_editor(hwnd: HWND, hdc: HDC) {
    let mut rc = crate::ui::zero_rect();
    unsafe {
        GetClientRect(hwnd, &mut rc);
    }
    let w = rc.right.max(1);
    let h = rc.bottom.max(1);
    let gr = Graphics::from_hdc(hdc);
    gr.set_smoothing_mode(SMOOTHING_ANTIALIAS);
    gr.set_text_rendering_hint(TEXT_RENDERING_CLEARTYPE);
    gr.set_pixel_offset_mode(PIXEL_OFFSET_HALF);
    update_content_metrics(w);
    ed().win_h = h;
    ensure_layouts_size();
    if ed().scroll_y < 0 {
        ed().scroll_y = 0;
    }

    let white = SolidBrush::new(col::WINDOW);
    gr.fill_rectangle(&white, 0.0, 0.0, w as f32, h as f32);

    {
        let st = g();
        if st.engine.is_some() && !st.note_id.is_empty() {
            let n = st.engine.as_ref().and_then(|en| en.store().get_note(&st.note_id));
            if let Some(n) = n {
                draw_text(
                    &gr,
                    &macos_timestamp(n.updated_at),
                    fonts().date,
                    &RectF::new(0.0, SF(8.0), w as f32, SF(18.0)),
                    col::TEXT3,
                    1,
                    false,
                    true,
                );
            }
        }
    }
    let done = RectF::new((w - S(16) - S(58)) as f32, SF(8.0), SF(58.0), SF(26.0));
    let done_t = ed().done_anim.get(editor_now_ms()).clamp(0.0, 1.0);
    fill_round(
        &gr,
        &done,
        SF(8.0),
        mix_color(col::SIDEBAR_SEL, col::SEARCH_BG, done_t),
    );
    draw_text(&gr, "Done", fonts().semi13, &done, col::TEXT, 1, false, true);

    let total_h = content_height(&gr);
    ed().cached_total_h = total_h;
    let view_h = h as f32 - content_top();
    let max_scroll = (total_h - view_h).max(0.0) as i32;
    if ed().scroll_y > max_scroll {
        ed().scroll_y = max_scroll;
    }

    let top_clip = content_top();
    let state = gr.save();
    gr.set_clip(&RectF::new(
        0.0,
        top_clip,
        w as f32,
        h as f32 - top_clip,
    ));

    let mut y = top_clip - ed().scroll_y as f32;
    // Title
    {
        let mut act = make_active(ed().target == TARGET_TITLE && ed().doc_sel.is_none());
        if ed().doc_sel.is_some() {
            if let Some((sa, sb)) = doc_sel_range_in_block(-1) {
                let cap = ed().title_styled.text.len() as i32;
                let sa = sa.max(0).min(cap);
                let sb = sb.max(0).min(cap);
                if sb > sa {
                    act.on = true;
                    act.sel_a = sa;
                    act.sel_b = sb;
                    act.caret_pos = 0;
                    act.show_caret = false;
                }
            }
        }
        let title_y = y + ed().title_pad_top;
        let title_empty = ed().doc.title.is_empty();
        let target_title = ed().target == TARGET_TITLE;
        if title_empty {
            draw_text(
                &gr,
                "New Note",
                fonts().title24,
                &RectF::new(
                    ed().content_x,
                    title_y,
                    ed().content_w,
                    SF(K_TITLE_LINE_H),
                ),
                col::TEXT_DISABLED,
                0,
                true,
                false,
            );
        }
        if !(title_empty && !target_title) {
            let e = ed();
            let comp = if target_title {
                e.comp_text.clone()
            } else {
                Vec::new()
            };
            draw_styled_text(
                &gr,
                &e.title_styled,
                &e.title_layout,
                e.content_x,
                title_y,
                FK::Title,
                SF(K_TITLE_LINE_H),
                col::TEXT,
                &act,
                &comp,
            );
        } else if target_title {
            let e = ed();
            let comp = e.comp_text.clone();
            draw_styled_text(
                &gr,
                &e.title_styled,
                &e.title_layout,
                e.content_x,
                title_y,
                FK::Title,
                SF(K_TITLE_LINE_H),
                col::TEXT,
                &act,
                &comp,
            );
        }
    }
    y += ed().title_height;

    let view_top = top_clip - SF(140.0);
    let view_bottom = h as f32 + SF(140.0);
    let nb = ed().doc.blocks.len();
    for i in 0..nb {
        let est = peek_height(i);
        if y + est >= view_top && y <= view_bottom {
            ensure_layout(i, &gr);
            draw_block(&gr, i, y);
            y += ed().layouts[i].height;
        } else {
            y += est;
        }
    }
    gr.restore(state);

    let sg = scroll_geom(total_h);
    if sg.visible {
        fill_round(
            &gr,
            &RectF::new(sg.track_x, sg.thumb_y, sg.track_w, sg.thumb_h),
            SF(3.0),
            argb(90, 120, 120, 128),
        );
    }
    draw_mini_toolbar(&gr, w, h);
    drop(gr);
    unsafe { crate::blend_transition_snapshot(hdc, false, w, h); }
}

// ---------------------------------------------------------------------------
// Runtime helpers / coordinates / focus
// ---------------------------------------------------------------------------

fn invalidate_editor() {
    let hwnd = g().hwnd_editor;
    if !hwnd.is_null() {
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

fn editor_now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

fn editor_ensure_anim_timer() {
    if ed().anim_timer_on {
        return;
    }
    let hwnd = g().hwnd_editor;
    if !hwnd.is_null() {
        unsafe {
            SetTimer(hwnd, 3, 16, None);
        }
        ed().anim_timer_on = true;
    }
}

fn editor_scroll_snap(y: i32) {
    let e = ed();
    e.scroll_y = y.max(0);
    e.scroll_anim.snap(e.scroll_y as f32);
}

fn editor_scroll_to_target(target: f32) {
    let ms = max_scroll().max(0) as f32;
    let target = target.max(0.0).min(ms);
    let now = editor_now_ms();
    if ed().scroll_anim.scroll_to(now, target, 210.0, Easing::EaseOutCubic) {
        editor_ensure_anim_timer();
    } else if (ed().scroll_y as f32 - target).abs() > 0.5 {
        ed().scroll_y = target.round() as i32;
        invalidate_editor();
    }
}

fn editor_scroll_by(delta: f32) {
    if delta.abs() < 0.01 {
        return;
    }
    let ms = max_scroll().max(0) as f32;
    let now = editor_now_ms();
    if !ed().scroll_anim.active
        && (ed().scroll_anim.value - ed().scroll_y as f32).abs() > 0.01
    {
        ed().scroll_anim.snap(ed().scroll_y as f32);
    }
    if ed().scroll_anim.nudge(now, delta, 0.0, ms, 190.0, Easing::EaseOutCubic) {
        editor_ensure_anim_timer();
    }
}

fn editor_set_hover_done(hd: bool) {
    if hd == ed().hover_done {
        return;
    }
    ed().hover_done = hd;
    let now = editor_now_ms();
    let e = ed();
    e.done_anim
        .set_target(now, if hd { 1.0 } else { 0.0 }, 170.0, Easing::EaseOutCubic);
    editor_ensure_anim_timer();
    invalidate_editor();
}

fn done_rect() -> RectF {
    let w = {
        let e = ed();
        if e.win_w > 0 {
            e.win_w
        } else if g().editor_w > 0 {
            g().editor_w
        } else {
            600
        }
    };
    RectF::new((w - S(16) - S(58)) as f32, SF(8.0), SF(58.0), SF(26.0))
}

struct LinePt {
    x: f32,
    y: f32,
    h: f32,
}

fn line_caret_pt(
    sg: &Graphics,
    st: &StyledText,
    l: &TextLayout,
    base: FK,
    line_h: f32,
    ox: f32,
    oy: f32,
    caret_pos: i32,
) -> LinePt {
    let mut p = LinePt {
        x: ox,
        y: oy,
        h: line_h,
    };
    let n = st.text.len() as i32;
    let cp = caret_pos.max(0).min(n);
    let mut li = line_index_for_caret(l, cp);
    if l.lines.is_empty() {
        return p;
    }
    li = li.max(0).min(l.lines.len() as i32 - 1);
    let ln = &l.lines[li as usize];
    let q = cp.max(ln.start).min(ln.end);
    p.x = ox + measure_range(sg, st, ln.start, q, base);
    p.y = oy + li as f32 * line_h;
    p.h = line_h;
    p
}

struct CaretGeom {
    ok: bool,
    x: f32,
    y: f32,
    h: f32,
}

fn caret_screen_rect() -> CaretGeom {
    let mut cg = CaretGeom {
        ok: false,
        x: 0.0,
        y: 0.0,
        h: 0.0,
    };
    let (win_w, win_h, target) = {
        let e = ed();
        (e.win_w, e.win_h, e.target)
    };
    if win_w <= 0 || win_h <= 0 {
        return cg;
    }
    if target == TARGET_NONE {
        return cg;
    }
    update_content_metrics(win_w);
    let sg = scratch_g();
    ensure_layouts_size();
    ensure_title_layout(sg);
    let base_y = content_top() - ed().scroll_y as f32;
    if target == TARGET_TITLE {
        let e = ed();
        let p = line_caret_pt(
            sg,
            &e.title_styled,
            &e.title_layout,
            FK::Title,
            SF(K_TITLE_LINE_H),
            e.content_x,
            base_y + e.title_pad_top,
            e.caret,
        );
        cg.ok = true;
        cg.x = p.x;
        cg.y = p.y;
        cg.h = p.h;
        return cg;
    }
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() {
        return cg;
    }
    let mut y_top = base_y + ed().title_height;
    for i in 0..cur {
        // Structural edits invalidate every layout; measure predecessors
        // instead of trusting estimates or the caret/scroll will jump.
        ensure_layout(i, sg);
        y_top += peek_height(i);
    }
    ensure_layout(cur, sg);
    let b_type = ed().doc.blocks[cur].block_type;
    if target == TARGET_CELL {
        let e = ed();
        if b_type != BlockType::Table || e.layouts[cur].table_cols <= 0 {
            return cg;
        }
        let mut r = if e.cell_row < 0 { 0 } else { e.cell_row + 1 };
        if r < 0 || r as usize >= e.layouts[cur].row_y.len() {
            r = 0;
        }
        let c = e.cell_col.max(0).min(e.layouts[cur].table_cols - 1);
        let ci = (r * e.layouts[cur].table_cols + c) as usize;
        if ci >= e.layouts[cur].cell_text.len() || ci >= e.layouts[cur].cell_styled.len() {
            return cg;
        }
        let cell_x = e.content_x + c as f32 * e.layouts[cur].col_w + SF(8.0);
        let cell_y =
            y_top + e.layouts[cur].table_top + e.layouts[cur].row_y[r as usize] + SF(7.0);
        let lh = e.layouts[cur].line_h;
        let p = line_caret_pt(
            sg,
            &e.layouts[cur].cell_styled[ci],
            &e.layouts[cur].cell_text[ci],
            if r == 0 { FK::BodyBold } else { FK::Body },
            lh,
            cell_x,
            cell_y,
            e.caret,
        );
        cg.ok = true;
        cg.x = p.x;
        cg.y = p.y;
        cg.h = p.h;
        return cg;
    }
    if target != TARGET_BLOCK {
        return cg;
    }
    let e = ed();
    let l = &e.layouts[cur];
    if is_text_block(b_type) {
        let p = line_caret_pt(
            sg,
            &l.styled,
            &l.text,
            l.base,
            l.line_h,
            e.content_x + l.text_x,
            y_top + l.top_pad,
            e.caret,
        );
        cg.ok = true;
        cg.x = p.x;
        cg.y = p.y;
        cg.h = p.h;
    } else if b_type == BlockType::Code || b_type == BlockType::Math {
        let p = line_caret_pt(
            sg,
            &l.styled,
            &l.text,
            FK::Mono,
            l.line_h,
            e.content_x + l.text_x,
            y_top + l.text_top,
            e.caret,
        );
        cg.ok = true;
        cg.x = p.x;
        cg.y = p.y;
        cg.h = p.h;
    } else if b_type == BlockType::Image {
        let p = line_caret_pt(
            sg,
            &l.styled,
            &l.text,
            FK::Body,
            l.line_h,
            e.content_x,
            y_top + l.caption_top,
            e.caret,
        );
        cg.ok = true;
        cg.x = p.x;
        cg.y = p.y;
        cg.h = p.h;
    }
    cg
}

fn position_ime() {
    let hwnd = g().hwnd_editor;
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.is_null() {
            return;
        }
        let cg = caret_screen_rect();
        if cg.ok {
            let cf = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: POINT {
                    x: cg.x.round() as i32,
                    y: (cg.y + cg.h).round() as i32,
                },
                rcArea: crate::ui::zero_rect(),
            };
            ImmSetCompositionWindow(himc, &cf);
            let cand = CANDIDATEFORM {
                dwIndex: 0,
                dwStyle: CFS_CANDIDATEPOS,
                ptCurrentPos: POINT {
                    x: cg.x.round() as i32,
                    y: (cg.y + cg.h + 4.0).round() as i32,
                },
                rcArea: crate::ui::zero_rect(),
            };
            ImmSetCandidateWindow(himc, &cand);
        }
        ImmReleaseContext(hwnd, himc);
    }
}

fn max_scroll() -> i32 {
    let (win_w, win_h) = {
        let e = ed();
        (e.win_w, e.win_h)
    };
    if win_w <= 0 || win_h <= 0 {
        return 0;
    }
    update_content_metrics(win_w);
    let sg = scratch_g();
    ensure_layouts_size();
    let total_h = content_height(sg);
    let view_h = win_h as f32 - content_top();
    (total_h - view_h).max(0.0) as i32
}

fn ensure_caret_visible() {
    let (win_w, win_h) = {
        let e = ed();
        (e.win_w, e.win_h)
    };
    if win_w <= 0 || win_h <= 0 {
        position_ime();
        return;
    }
    let cg = caret_screen_rect();
    if !cg.ok {
        position_ime();
        return;
    }
    let top_clip = content_top();
    let mut delta = 0.0f32;
    if cg.y < top_clip + SF(6.0) {
        delta = cg.y - (top_clip + SF(6.0));
    } else if cg.y + cg.h > win_h as f32 - SF(24.0) {
        delta = cg.y + cg.h - (win_h as f32 - SF(24.0));
    }
    if delta.abs() > 0.5 {
        let ms = max_scroll();
        let scroll_y = ed().scroll_y;
        let ns = if delta < 0.0 {
            (scroll_y as f32 + delta).floor() as i32
        } else {
            (scroll_y as f32 + delta).ceil() as i32
        };
        ed().scroll_y = ns.max(0).min(ms);
        ed().scroll_anim.snap(ed().scroll_y as f32);
    }
    position_ime();
}

fn blur_comp() {
    ed().comp_text.clear();
}

fn focus_title_impl(select_all: bool) {
    sync_buf_to_doc();
    {
        let e = ed();
        e.target = TARGET_TITLE;
        e.selected_block = false;
        e.whole_selected = false;
        e.doc_sel = None;
        e.cell_row = -1;
        e.cell_col = 0;
    }
    load_buf_from_doc();
    {
        let e = ed();
        let n = e.buf.text.len() as i32;
        if select_all {
            e.anchor = 0;
            e.caret = n;
        } else {
            e.anchor = n;
            e.caret = n;
        }
        e.comp_text.clear();
        e.title_width_key = -1;
        e.scroll_y = 0;
        e.scroll_anim.snap(0.0);
    }
    ensure_caret_visible();
    invalidate_editor();
}

fn focus_block_impl(idx: usize, pos: i32) {
    if idx >= ed().doc.blocks.len() {
        return;
    }
    sync_buf_to_doc();
    {
        let e = ed();
        e.target = TARGET_BLOCK;
        e.cur = idx;
        e.selected_block = false;
        e.whole_selected = false;
        e.doc_sel = None;
        e.cell_row = -1;
        e.cell_col = 0;
    }
    load_buf_from_doc();
    {
        let e = ed();
        let n = e.buf.text.len() as i32;
        let p = pos.max(0).min(n);
        e.anchor = p;
        e.caret = p;
        e.comp_text.clear();
    }
    invalidate_block_layout(idx);
    ensure_caret_visible();
    invalidate_editor();
}

fn focus_cell_impl(idx: usize, row: i32, col: i32, pos: i32) {
    if idx >= ed().doc.blocks.len() {
        return;
    }
    sync_buf_to_doc();
    {
        let e = ed();
        e.target = TARGET_CELL;
        e.cur = idx;
        e.selected_block = false;
        e.whole_selected = false;
        e.doc_sel = None;
        e.cell_row = row;
        e.cell_col = col;
    }
    load_buf_from_doc();
    {
        let e = ed();
        let n = e.buf.text.len() as i32;
        if row < 0 && col >= 0 {
            let def = format!("Column {}", col + 1);
            if wide_to_utf8(&e.buf.text) == def {
                e.anchor = 0;
                e.caret = n;
            } else {
                let p = pos.max(0).min(n);
                e.anchor = p;
                e.caret = p;
            }
        } else {
            let p = pos.max(0).min(n);
            e.anchor = p;
            e.caret = p;
        }
        e.comp_text.clear();
    }
    invalidate_block_layout(idx);
    ensure_caret_visible();
    invalidate_editor();
}

fn focus_end_of_doc() {
    sync_buf_to_doc();
    if ed().doc.blocks.is_empty() {
        ed().doc.insert_block(0, BlockType::Paragraph, "");
        invalidate_all_layouts();
    }
    let mut last = ed().doc.blocks.len() - 1;
    if is_nontext_block(ed().doc.blocks[last].block_type) {
        ed().doc.insert_block(last + 1, BlockType::Paragraph, "");
        invalidate_all_layouts();
        last = ed().doc.blocks.len() - 1;
        make_dirty_after_structural_change();
    }
    ed().target = TARGET_NONE;
    ed().selected_block = false;
    ed().whole_selected = false;
    focus_block_impl(last, 1000000);
}

// ---------------------------------------------------------------------------
// Hit testing
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct EditorHit {
    kind: i32,
    block: usize,
    row: i32,
    col: i32,
    pos: i32,
}

impl Default for EditorHit {
    fn default() -> EditorHit {
        EditorHit {
            kind: 0,
            block: 0,
            row: -1,
            col: 0,
            pos: 0,
        }
    }
}

fn hit_test(px: i32, py: i32) -> EditorHit {
    let mut h = EditorHit::default();
    let (win_w, win_h) = {
        let e = ed();
        (e.win_w, e.win_h)
    };
    if win_w <= 0 || win_h <= 0 {
        return h;
    }
    update_content_metrics(win_w);
    let sg = scratch_g();
    ensure_layouts_size();
    ensure_title_layout(sg);
    let top_clip = content_top();
    if (py as f32) < top_clip {
        let dr = done_rect();
        if px as f32 >= dr.X
            && px as f32 <= dr.X + dr.Width
            && py as f32 >= dr.Y
            && py as f32 <= dr.Y + dr.Height
        {
            h.kind = 10;
        }
        return h;
    }
    let cy = py as f32 - top_clip + ed().scroll_y as f32;
    let pxf = px as f32;
    let title_height = ed().title_height;
    if cy >= 0.0 && cy < title_height {
        h.kind = 1;
        let e = ed();
        h.pos = hit_pos_in_lines(
            sg,
            &e.title_styled,
            FK::Title,
            &e.title_layout,
            SF(K_TITLE_LINE_H),
            pxf - e.content_x,
            cy - e.title_pad_top,
        );
        return h;
    }
    let mut y = title_height;
    let nb = ed().doc.blocks.len();
    for i in 0..nb {
        ensure_layout(i, sg);
        let est = peek_height(i);
        if cy >= y && cy < y + est {
            ensure_layout(i, sg);
            let (l_valid, l_height) = {
                let e = ed();
                (e.layouts[i].valid, e.layouts[i].height)
            };
            let hgt = if l_valid { l_height } else { est };
            if cy >= y + hgt {
                y += hgt;
                continue;
            }
            let b_type = ed().doc.blocks[i].block_type;
            let local_y = cy - y;
            let content_x = ed().content_x;
            let content_w = ed().content_w;
            if is_text_block(b_type) {
                h.kind = 2;
                h.block = i;
                let e = ed();
                let l = &e.layouts[i];
                h.pos = hit_pos_in_lines(
                    sg,
                    &l.styled,
                    l.base,
                    &l.text,
                    l.line_h,
                    (pxf - content_x) - l.text_x,
                    local_y - l.top_pad,
                );
                return h;
            }
            if b_type == BlockType::Code {
                let lang = {
                    let e = ed();
                    if e.doc.blocks[i].language.is_empty() {
                        "code".to_string()
                    } else {
                        e.doc.blocks[i].language.clone()
                    }
                };
                let chip_w = text_w(sg, &lang, fonts().semi11) + SF(16.0);
                if local_y >= 0.0
                    && local_y <= SF(26.0)
                    && (pxf - content_x) >= SF(4.0)
                    && (pxf - content_x) <= SF(12.0) + chip_w
                {
                    h.kind = 6;
                    h.block = i;
                    return h;
                }
                h.kind = 2;
                h.block = i;
                let e = ed();
                let l = &e.layouts[i];
                h.pos = hit_pos_in_lines(
                    sg,
                    &l.styled,
                    FK::Mono,
                    &l.text,
                    l.line_h,
                    (pxf - content_x) - l.text_x,
                    local_y - l.text_top,
                );
                return h;
            }
            if b_type == BlockType::Math {
                let active_math = ed().target == TARGET_BLOCK && ed().cur == i;
                h.kind = 2;
                h.block = i;
                if active_math {
                    let e = ed();
                    let l = &e.layouts[i];
                    h.pos = hit_pos_in_lines(
                        sg,
                        &l.styled,
                        FK::Mono,
                        &l.text,
                        l.line_h,
                        (pxf - content_x) - l.text_x,
                        local_y - l.text_top,
                    );
                } else {
                    h.pos = ed().layouts[i].styled.text.len() as i32;
                }
                return h;
            }
            if b_type == BlockType::Divider {
                h.kind = 4;
                h.block = i;
                return h;
            }
            if b_type == BlockType::Image {
                let e = ed();
                let l = &e.layouts[i];
                if local_y >= 0.0
                    && local_y <= l.image_h
                    && l.image_w > 0.0
                    && (pxf - content_x) >= l.image_x
                    && (pxf - content_x) <= l.image_x + l.image_w
                {
                    h.kind = 5;
                    h.block = i;
                    return h;
                }
                let active_img = e.target == TARGET_BLOCK && e.cur == i;
                let mut rel_x = pxf - content_x;
                if !active_img && l.text.lines.len() <= 1 {
                    let tw = l.text.lines.first().map(|ln| ln.w).unwrap_or(0.0);
                    rel_x -= (content_w - tw) * 0.5;
                }
                h.kind = 2;
                h.block = i;
                h.pos = hit_pos_in_lines(
                    sg,
                    &l.styled,
                    FK::Body,
                    &l.text,
                    l.line_h,
                    rel_x,
                    local_y - l.caption_top,
                );
                return h;
            }
            if b_type == BlockType::Table {
                let (table_cols, table_top, col_w) = {
                    let e = ed();
                    let l = &e.layouts[i];
                    (l.table_cols, l.table_top, l.col_w)
                };
                let ry = local_y - table_top;
                let (row_y, row_h, table_total_h, footer_top, footer_h) = {
                    let e = ed();
                    let l = &e.layouts[i];
                    (
                        l.row_y.clone(),
                        l.row_h.clone(),
                        l.table_total_h,
                        l.footer_top,
                        l.footer_h,
                    )
                };
                if table_cols > 0 && !row_y.is_empty() && ry >= 0.0 && ry < table_total_h {
                    let rows = row_y.len() as i32;
                    let mut r = 0i32;
                    for rr in 0..rows {
                        if ry >= row_y[rr as usize] && ry < row_y[rr as usize] + row_h[rr as usize] {
                            r = rr;
                            break;
                        }
                        r = rows - 1;
                    }
                    let mut c = ((pxf - content_x) / col_w.max(1.0)) as i32;
                    c = c.max(0).min(table_cols - 1);
                    let ci = (r * table_cols + c) as usize;
                    let (cell_text_len, cell_styled_len) = {
                        let e = ed();
                        let l = &e.layouts[i];
                        (l.cell_text.len(), l.cell_styled.len())
                    };
                    if ci < cell_text_len && ci < cell_styled_len {
                        let cell_x = content_x + c as f32 * col_w + SF(8.0);
                        let cell_y = y + table_top + row_y[r as usize] + SF(7.0);
                        h.kind = 3;
                        h.block = i;
                        h.row = if r == 0 { -1 } else { r - 1 };
                        h.col = c;
                        let e = ed();
                        let l = &e.layouts[i];
                        h.pos = hit_pos_in_lines(
                            sg,
                            &l.cell_styled[ci],
                            if r == 0 { FK::BodyBold } else { FK::Body },
                            &l.cell_text[ci],
                            l.line_h,
                            pxf - cell_x,
                            cy - cell_y,
                        );
                        return h;
                    }
                }
                let table_active = {
                    let e = ed();
                    (e.target == TARGET_CELL && e.cur == i)
                        || (e.selected_block && e.cur == i && e.target == TARGET_NONE)
                };
                if table_active && local_y >= footer_top && local_y <= footer_top + footer_h + SF(6.0) {
                    let tc = {
                        let e = ed();
                        table_chips(sg, &e.layouts[i])
                    };
                    let fx = pxf - content_x;
                    for k in 0..3 {
                        if fx >= tc.x[k] && fx <= tc.x[k] + tc.w[k] {
                            h.kind = 7 + k as i32;
                            h.block = i;
                            return h;
                        }
                    }
                }
                h.kind = 0;
                return h;
            }
            return h;
        }
        y += est;
    }
    h.kind = 11;
    h
}
// ---------------------------------------------------------------------------
// Inline selection & edit helpers
// ---------------------------------------------------------------------------

fn replace_buf_range(a: i32, b: i32, ins_in: &StyledText) {
    let n = ed().buf.text.len() as i32;
    let a = a.max(0).min(n);
    let b = b.max(a).min(n);
    let (a, b) = (a as usize, b as usize);
    let mut ins = ins_in.clone();
    for cs in ins.st.iter_mut() {
        if cs.link >= 0 && (cs.link as usize) < ins.links.len() {
            let target_url = ins.links[cs.link as usize].clone();
            let mut found: i32 = -1;
            for (k, l) in ed().buf.links.iter().enumerate() {
                if *l == target_url {
                    found = k as i32;
                    break;
                }
            }
            if found < 0 {
                found = ed().buf.links.len() as i32;
                ed().buf.links.push(target_url);
            }
            cs.link = found;
        }
    }
    let e = ed();
    e.buf.text.splice(a..b, ins.text.iter().copied());
    e.buf.st.splice(a..b, ins.st.iter().copied());
    e.anchor = (a + ins.text.len()) as i32;
    e.caret = e.anchor;
}

fn select_all_buf() {
    let n = ed().buf.text.len() as i32;
    ed().anchor = 0;
    ed().caret = n;
}

fn inline_plain_text(md: &str) -> String {
    let mut out = String::new();
    for r in BlockDocument::parse_inline(md) {
        if r.image {
            if !r.text.is_empty() {
                out.push_str(&r.text);
            }
        } else if r.math {
            out.push_str(&coninote_core::pretty_latex(&r.text));
        } else {
            out.push_str(&r.text);
        }
    }
    out
}

fn note_plain_text() -> String {
    sync_buf_to_doc();
    let e = ed();
    let mut lines: Vec<String> = Vec::new();
    let mut num = 0i32;
    for b in &e.doc.blocks {
        if b.block_type != BlockType::Numbered {
            num = 0;
        }
        let text = match b.block_type {
            BlockType::Paragraph
            | BlockType::Heading1
            | BlockType::Heading2
            | BlockType::Heading3
            | BlockType::Bullet
            | BlockType::Numbered
            | BlockType::Todo
            | BlockType::Quote => {
                let mut t = inline_plain_text(&b.text);
                match b.block_type {
                    BlockType::Heading1 | BlockType::Heading2 | BlockType::Heading3 => {}
                    BlockType::Bullet => t = format!("• {}", t),
                    BlockType::Numbered => {
                        num += 1;
                        t = format!("{}. {}", num, t);
                    }
                    BlockType::Todo => {
                        t = format!("{} {}", if b.checked { "☑" } else { "☐" }, t);
                    }
                    BlockType::Quote => t = format!("> {}", t),
                    _ => {}
                }
                if b.indent > 0 {
                    t = format!("{}{}", "  ".repeat(b.indent.min(8) as usize), t);
                }
                t
            }
            BlockType::Code => b.text.clone(),
            BlockType::Math => b
                .text
                .split('\n')
                .map(|l| coninote_core::pretty_latex(l))
                .collect::<Vec<_>>()
                .join("\r\n"),
            BlockType::Image => {
                if b.text.trim().is_empty() {
                    format!("[image] {}", b.src)
                } else {
                    format!("[image] {}", b.text)
                }
            }
            BlockType::Divider => "---".to_string(),
            BlockType::Table => {
                let mut rows: Vec<String> = Vec::new();
                if !b.headers.is_empty() {
                    rows.push(
                        b.headers
                            .iter()
                            .map(|c| inline_plain_text(c))
                            .collect::<Vec<_>>()
                            .join(" | "),
                    );
                }
                for row in &b.rows {
                    rows.push(
                        row.iter()
                            .map(|c| inline_plain_text(c))
                            .collect::<Vec<_>>()
                            .join(" | "),
                    );
                }
                rows.join("\r\n")
            }
        };
        lines.push(text);
    }
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    let title = inline_plain_text(&e.doc.title)
        .trim_end_matches(|c| c == '\r' || c == '\n')
        .to_string();
    let body = lines.join("\r\n");
    let mut out = String::new();
    if !title.is_empty() {
        out.push_str(&title);
    }
    if !body.is_empty() {
        if !out.is_empty() {
            out.push_str("\r\n\r\n");
        }
        out.push_str(&body);
    }
    out
}

fn select_whole_note() {
    sync_buf_to_doc();
    let e = ed();
    e.doc_sel = None;
    e.whole_selected = true;
    e.selected_block = false;
    e.target = TARGET_NONE;
    e.comp_text.clear();
    e.anchor = 0;
    e.caret = 0;
    e.caret_visible = false;
}

fn select_all_current_or_note() {
    if ed().whole_selected {
        return;
    }
    if ed().doc_sel.is_some() || ed().target == TARGET_NONE {
        select_whole_note();
        return;
    }
    let n = ed().buf.text.len() as i32;
    let a = ed().anchor.min(ed().caret);
    let b = ed().anchor.max(ed().caret);
    if a <= 0 && b >= n {
        select_whole_note();
    } else {
        select_all_buf();
        position_ime();
    }
}

fn copy_whole_note() {
    let s = to_utf16(&note_plain_text());
    if !s.is_empty() {
        set_clipboard_text(&s);
    }
}

fn commit_current_edit() {
    sync_buf_to_doc();
    invalidate_active_layout();
    crate::ui_mark_dirty();
}

fn after_buffer_change(check_shortcut: bool) {
    sync_buf_to_doc();
    invalidate_active_layout();
    crate::ui_mark_dirty();
    if check_shortcut && try_shortcut_or_slash() {
        ensure_caret_visible();
        invalidate_editor();
        return;
    }
    ensure_caret_visible();
    invalidate_editor();
}

fn strip_newlines_w(s: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        if c == 13 {
            continue;
        }
        if c == 10 {
            out.push(32);
            continue;
        }
        out.push(c);
    }
    out
}

fn insert_plain_into_buffer(text: &[u16]) {
    let ins = StyledText {
        text: text.to_vec(),
        st: vec![CharStyle::default(); text.len()],
        links: Vec::new(),
    };
    let a = ed().anchor.min(ed().caret);
    let b = ed().anchor.max(ed().caret);
    replace_buf_range(a, b, &ins);
}

fn insert_text_input(raw: &[u16]) {
    if raw.is_empty() {
        return;
    }
    if ed().doc_sel.is_some() {
        collapse_doc_sel_to_focus();
    }
    ed().whole_selected = false;
    if ed().target == TARGET_NONE {
        let selected = ed().selected_block;
        let cur = ed().cur;
        if !selected {
            focus_end_of_doc();
        } else if cur < ed().doc.blocks.len() && is_nontext_block(ed().doc.blocks[cur].block_type) {
            ed().doc.insert_block(cur + 1, BlockType::Paragraph, "");
            invalidate_all_layouts();
            make_dirty_after_structural_change();
            focus_block_impl(cur + 1, 0);
        } else {
            focus_end_of_doc();
        }
        if ed().target == TARGET_NONE {
            return;
        }
    }
    if ed().target == TARGET_TITLE {
        let s = strip_newlines_w(raw);
        if s.is_empty() {
            return;
        }
        insert_plain_into_buffer(&s);
        after_buffer_change(false);
        return;
    }
    if ed().target == TARGET_CELL {
        let s = strip_newlines_w(raw);
        if s.is_empty() {
            return;
        }
        insert_plain_into_buffer(&s);
        after_buffer_change(false);
        return;
    }
    if ed().target != TARGET_BLOCK {
        return;
    }
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() {
        return;
    }
    let bt = ed().doc.blocks[cur].block_type;
    if is_raw_block(bt) {
        let s: Vec<u16> = if bt == BlockType::Code || bt == BlockType::Math {
            raw.to_vec()
        } else {
            strip_newlines_w(raw)
        };
        if s.is_empty() {
            return;
        }
        insert_plain_into_buffer(&s);
        after_buffer_change(false);
        return;
    }
    if raw.contains(&10u16) {
        // Multi-line input into a text block: split into blocks.
        let n = ed().buf.text.len() as i32;
        let sel_a = ed().anchor.min(ed().caret).max(0).min(n);
        let sel_b = ed().anchor.max(ed().caret).max(sel_a).min(n);
        let before = styled_slice(&ed().buf, 0, sel_a);
        let after = styled_slice(&ed().buf, sel_b, n);
        let mut parts: Vec<Vec<u16>> = Vec::new();
        let mut curp: Vec<u16> = Vec::new();
        for &c in raw {
            if c == 13 {
                continue;
            }
            if c == 10 {
                parts.push(std::mem::take(&mut curp));
            } else {
                curp.push(c);
            }
        }
        parts.push(curp);
        if parts.len() < 2 {
            return;
        }
        let mut combined = before;
        for &c in &parts[0] {
            combined.text.push(c);
            combined.st.push(CharStyle::default());
        }
        let mut tail = StyledText {
            text: parts[parts.len() - 1].clone(),
            st: vec![CharStyle::default(); parts[parts.len() - 1].len()],
            links: after.links.clone(),
        };
        tail.text.extend_from_slice(&after.text);
        tail.st.extend_from_slice(&after.st);
        let combined_md = styled_to_markdown(&combined);
        let tail_md = styled_to_markdown(&tail);
        ed().doc.split_block(cur, &combined_md, &tail_md);
        let mut insert_at = cur + 1;
        for pi in 1..parts.len() - 1 {
            let txt = wide_to_utf8(&parts[pi]);
            ed().doc.insert_block(insert_at, BlockType::Paragraph, &txt);
            insert_at += 1;
        }
        invalidate_all_layouts();
        make_dirty_after_structural_change();
        let mut focus_idx = cur + parts.len() - 1;
        if focus_idx >= ed().doc.blocks.len() {
            focus_idx = ed().doc.blocks.len().saturating_sub(1);
        }
        let end_pos = parts[parts.len() - 1].len() as i32;
        ed().target = TARGET_NONE;
        ed().selected_block = false;
        focus_block_impl(focus_idx, end_pos);
        return;
    }
    insert_plain_into_buffer(raw);
    after_buffer_change(true);
}

fn append_menu_str(menu: windows_sys::Win32::UI::WindowsAndMessaging::HMENU, flags: u32, id: usize, label: &str) {
    let w = to_utf16(label);
    let mut buf = w;
    buf.push(0);
    unsafe {
        AppendMenuW(menu, flags, id, buf.as_ptr());
    }
}

fn apply_slash_choice(idx: i32, btype: BlockType) {
    if idx < 0 || idx as usize >= ed().doc.blocks.len() {
        return;
    }
    let i = idx as usize;
    sync_buf_to_doc();
    ed().target = TARGET_NONE;
    ed().selected_block = false;
    ed().doc.set_text(i, "");
    if btype == BlockType::Table {
        ed().doc.remove_block(i);
        let ni = ed().doc.insert_table(i, 2);
        invalidate_all_layouts();
        make_dirty_after_structural_change();
        focus_cell_impl(ni, -1, 0, 1000000);
        return;
    }
    ed().doc.set_type(i, btype);
    if btype == BlockType::Divider {
        ed().doc.insert_block(i + 1, BlockType::Paragraph, "");
        invalidate_all_layouts();
        make_dirty_after_structural_change();
        focus_block_impl(i + 1, 0);
        return;
    }
    invalidate_all_layouts();
    make_dirty_after_structural_change();
    focus_block_impl(i, 0);
}

fn try_shortcut_or_slash() -> bool {
    if ed().target != TARGET_BLOCK {
        return false;
    }
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() {
        return false;
    }
    let btype = ed().doc.blocks[cur].block_type;
    if !is_text_block(btype) {
        return false;
    }
    let plain = wide_to_utf8(&ed().buf.text);
    if plain == "/" {
        let cg = caret_screen_rect();
        let mut pt = POINT { x: 0, y: 0 };
        if cg.ok {
            pt.x = cg.x as i32;
            pt.y = (cg.y + cg.h + 2.0) as i32;
        } else {
            pt.x = 40;
            pt.y = 80;
        }
        let mut client_pt = pt;
        let hwnd = g().hwnd_editor;
        unsafe {
            ClientToScreen(hwnd, &mut client_pt);
        }
        let labels = [
            "Paragraph", "Heading 1", "Heading 2", "Heading 3",
            "To-do", "Bulleted List", "Numbered List", "Quote",
            "Code Block", "Math Block", "Table", "Divider",
        ];
        unsafe {
            let menu = CreatePopupMenu();
            for i in 0..12 {
                append_menu_str(menu, MF_STRING, i + 1, labels[i]);
            }
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN | TPM_NONOTIFY,
                client_pt.x,
                client_pt.y,
                0,
                hwnd,
                std::ptr::null(),
            );
            DestroyMenu(menu);
            if cmd >= 1 && cmd <= 12 {
                let types = [
                    BlockType::Paragraph, BlockType::Heading1, BlockType::Heading2,
                    BlockType::Heading3, BlockType::Todo, BlockType::Bullet,
                    BlockType::Numbered, BlockType::Quote, BlockType::Code,
                    BlockType::Math, BlockType::Table, BlockType::Divider,
                ];
                apply_slash_choice(cur as i32, types[(cmd - 1) as usize]);
            }
        }
        return true;
    }
    let sc = BlockDocument::detect_shortcut(&plain);
    if !sc.matched {
        return false;
    }
    let consumed = (sc.consumed).min(plain.len());
    let rest = plain.get(consumed..).unwrap_or("");
    ed().doc.set_text(cur, rest);
    ed().doc.set_type(cur, sc.block_type);
    if sc.block_type == BlockType::Todo && sc.checked {
        ed().doc.set_checked(cur, true);
    }
    ed().buf = styled_from_markdown(rest);
    let n = ed().buf.text.len() as i32;
    ed().anchor = n;
    ed().caret = n;
    ed().cell_row = -1;
    ed().cell_col = 0;
    invalidate_block_layout(cur);
    invalidate_title();
    crate::ui_mark_dirty();
    true
}

// ---------------------------------------------------------------------------
// Structural operations: insert / convert / table / inline / undo
// ---------------------------------------------------------------------------

fn make_dirty_after_structural_change() {
    ensure_layouts_size();
    crate::ui_mark_dirty();
}

fn editable_type(t: BlockType) -> bool {
    is_text_block(t) || matches!(t, BlockType::Code | BlockType::Math | BlockType::Image)
}

fn find_editable_before(idx: usize) -> i32 {
    let mut j = idx as i32 - 1;
    while j >= 0 {
        if editable_type(ed().doc.blocks[j as usize].block_type) {
            return j;
        }
        j -= 1;
    }
    -1
}

fn find_editable_after(idx: usize) -> i32 {
    let n = ed().doc.blocks.len();
    for j in idx + 1..n {
        if editable_type(ed().doc.blocks[j].block_type) {
            return j as i32;
        }
    }
    -1
}

fn cur_block_for_ops() -> i32 {
    let e = ed();
    if e.cur >= e.doc.blocks.len() {
        return -1;
    }
    if e.target == TARGET_BLOCK || e.target == TARGET_CELL {
        return e.cur as i32;
    }
    if e.target == TARGET_NONE && e.selected_block {
        return e.cur as i32;
    }
    -1
}

fn type_from_name(raw: &str) -> Option<BlockType> {
    let s = lower_ascii(&trim_ascii(raw));
    match s.as_str() {
        "paragraph" | "text" | "p" => Some(BlockType::Paragraph),
        "heading1" | "h1" | "title" => Some(BlockType::Heading1),
        "heading2" | "h2" | "heading" => Some(BlockType::Heading2),
        "heading3" | "h3" | "subheading" => Some(BlockType::Heading3),
        "bullet" | "bulleted" | "ul" | "bulleted_list" => Some(BlockType::Bullet),
        "numbered" | "ordered" | "ol" | "number" => Some(BlockType::Numbered),
        "todo" | "checklist" => Some(BlockType::Todo),
        "quote" | "blockquote" => Some(BlockType::Quote),
        "code" | "codeblock" => Some(BlockType::Code),
        "math" | "mathblock" | "latex" => Some(BlockType::Math),
        "table" => Some(BlockType::Table),
        "divider" | "hr" => Some(BlockType::Divider),
        "image" | "photo" | "picture" => Some(BlockType::Image),
        _ => None,
    }
}

fn edit_code_language(idx: usize) {
    if idx >= ed().doc.blocks.len() || ed().doc.blocks[idx].block_type != BlockType::Code {
        return;
    }
    sync_buf_to_doc();
    let existing = ed().doc.blocks[idx].language.clone();
    let res = crate::prompt_text(
        "Code Block Language",
        "Language (e.g. cpp, python, kotlin)",
        false,
        &existing,
    );
    let res = match res {
        Some(v) => v,
        None => return,
    };
    let lang = lower_ascii(&trim_ascii(&res));
    ed().doc.set_code_language(idx, &lang);
    invalidate_block_layout(idx);
    crate::ui_mark_dirty();
    invalidate_editor();
}

fn remove_block_and_focus_neighbor(idx: usize) {
    if idx >= ed().doc.blocks.len() {
        return;
    }
    sync_buf_to_doc();
    ed().target = TARGET_NONE;
    ed().selected_block = false;
    ed().doc.remove_block(idx);
    if ed().doc.blocks.is_empty() {
        ed().doc.insert_block(0, BlockType::Paragraph, "");
    }
    invalidate_all_layouts();
    make_dirty_after_structural_change();
    // Find a neighbor to focus: previous editable first, then next editable.
    let mut pick: i32 = -1;
    let up = idx.min(ed().doc.blocks.len()) as i32 - 1;
    let mut j = up;
    while j >= 0 {
        if editable_type(ed().doc.blocks[j as usize].block_type) {
            pick = j;
            break;
        }
        j -= 1;
    }
    if pick < 0 {
        let start = idx.min(ed().doc.blocks.len());
        for j in start..ed().doc.blocks.len() {
            if editable_type(ed().doc.blocks[j].block_type) {
                pick = j as i32;
                break;
            }
        }
    }
    if pick < 0 {
        let at = idx.min(ed().doc.blocks.len());
        ed().doc.insert_block(at, BlockType::Paragraph, "");
        invalidate_all_layouts();
        pick = at.min(ed().doc.blocks.len() - 1) as i32;
    }
    focus_block_impl(pick as usize, 1000000);
}

fn insert_block_op(btype: BlockType) {
    if btype == BlockType::Image {
        crate::ui_import_photo();
        return;
    }
    sync_buf_to_doc();
    let cur_idx = cur_block_for_ops();
    let mut idx = ed().doc.blocks.len();
    let mut replace = false;
    if cur_idx >= 0
        && ed().doc.blocks[cur_idx as usize].block_type == BlockType::Paragraph
        && ed().doc.blocks[cur_idx as usize].text.is_empty()
    {
        idx = cur_idx as usize;
        replace = true;
    } else if cur_idx < 0
        && ed().doc.blocks.len() == 1
        && ed().doc.blocks[0].block_type == BlockType::Paragraph
        && ed().doc.blocks[0].text.is_empty()
    {
        idx = 0;
        replace = true;
    } else if cur_idx >= 0 {
        idx = cur_idx as usize + 1;
    }
    ed().target = TARGET_NONE;
    ed().selected_block = false;
    if btype == BlockType::Table {
        if replace {
            ed().doc.remove_block(idx);
        }
        let ni = ed().doc.insert_table(idx, 2);
        invalidate_all_layouts();
        make_dirty_after_structural_change();
        focus_cell_impl(ni, -1, 0, 1000000);
        return;
    }
    if btype == BlockType::Divider {
        let new_idx = if replace {
            ed().doc.set_type(idx, BlockType::Divider);
            ed().doc.set_text(idx, "");
            idx
        } else {
            ed().doc.insert_block(idx, BlockType::Divider, "")
        };
        let para = ed().doc.insert_block(new_idx + 1, BlockType::Paragraph, "");
        invalidate_all_layouts();
        make_dirty_after_structural_change();
        focus_block_impl(para, 0);
        return;
    }
    let new_idx = if replace {
        ed().doc.set_type(idx, btype);
        ed().doc.set_text(idx, "");
        idx
    } else {
        ed().doc.insert_block(idx, btype, "")
    };
    invalidate_all_layouts();
    make_dirty_after_structural_change();
    focus_block_impl(new_idx, 0);
}

fn insert_image_op(src: &str, alt: &str) {
    if src.is_empty() {
        return;
    }
    sync_buf_to_doc();
    let cur_idx = cur_block_for_ops();
    let mut idx = ed().doc.blocks.len();
    let mut replace = false;
    if cur_idx >= 0
        && ed().doc.blocks[cur_idx as usize].block_type == BlockType::Paragraph
        && ed().doc.blocks[cur_idx as usize].text.is_empty()
    {
        idx = cur_idx as usize;
        replace = true;
    } else if cur_idx < 0
        && ed().doc.blocks.len() == 1
        && ed().doc.blocks[0].block_type == BlockType::Paragraph
        && ed().doc.blocks[0].text.is_empty()
    {
        idx = 0;
        replace = true;
    } else if cur_idx >= 0 {
        idx = cur_idx as usize + 1;
    }
    ed().target = TARGET_NONE;
    ed().selected_block = false;
    if replace {
        ed().doc.remove_block(idx);
    }
    let ni = ed().doc.insert_block(idx, BlockType::Image, alt);
    ed().doc.set_image_src(ni, src);
    let para = ed().doc.insert_block(ni + 1, BlockType::Paragraph, "");
    invalidate_all_layouts();
    make_dirty_after_structural_change();
    focus_block_impl(para, 0);
}

fn convert_to_op(btype: BlockType) {
    if btype == BlockType::Image {
        crate::ui_import_photo();
        return;
    }
    sync_buf_to_doc();
    let cur_idx = cur_block_for_ops();
    if cur_idx < 0 {
        insert_block_op(btype);
        return;
    }
    let i = cur_idx as usize;
    let old_type = ed().doc.blocks[i].block_type;
    if btype == BlockType::Table {
        if old_type == BlockType::Table {
            return;
        }
        ed().target = TARGET_NONE;
        ed().selected_block = false;
        ed().doc.remove_block(i);
        let ni = ed().doc.insert_table(i, 2);
        invalidate_all_layouts();
        make_dirty_after_structural_change();
        focus_cell_impl(ni, -1, 0, 1000000);
        return;
    }
    if is_nontext_block(old_type) && btype != BlockType::Table {
        ed().target = TARGET_NONE;
        ed().selected_block = false;
        let ni = ed().doc.insert_block(i + 1, btype, "");
        invalidate_all_layouts();
        make_dirty_after_structural_change();
        focus_block_impl(ni, 0);
        return;
    }
    if old_type == btype {
        return;
    }
    let from_text = is_text_block(old_type);
    let to_text = is_text_block(btype);
    let old_text = ed().doc.blocks[i].text.clone();
    let mut plain_utf8 = String::new();
    if from_text && !to_text {
        if ed().target == TARGET_BLOCK && ed().cur == i {
            plain_utf8 = wide_to_utf8(&ed().buf.text);
        } else {
            plain_utf8 = wide_to_utf8(&styled_from_markdown(&old_text).text);
        }
    }
    let keep_pos = if ed().target == TARGET_BLOCK && ed().cur == i {
        ed().caret
    } else {
        1000000
    };
    ed().target = TARGET_NONE;
    ed().selected_block = false;
    ed().doc.set_type(i, btype);
    if from_text && !to_text {
        ed().doc.set_text(i, &plain_utf8);
    }
    invalidate_block_layout(i);
    make_dirty_after_structural_change();
    focus_block_impl(i, keep_pos);
}

fn inline_target_ok() -> bool {
    let e = ed();
    if e.target == TARGET_TITLE {
        return true;
    }
    if e.target == TARGET_CELL {
        return e.cur < e.doc.blocks.len() && e.doc.blocks[e.cur].block_type == BlockType::Table;
    }
    if e.target == TARGET_BLOCK {
        return e.cur < e.doc.blocks.len() && is_text_block(e.doc.blocks[e.cur].block_type);
    }
    false
}

/// Apply a character-style mutation to a cross-block document selection.
/// Mirrors Android's `forEachDocSelectionRange`: each formattable text block
/// is styled independently while keeping the selection intact.
fn apply_doc_selection_style(apply: &dyn Fn(&mut StyledText, usize, usize)) -> bool {
    let Some((a, b)) = doc_sel_range() else {
        return false;
    };
    sync_buf_to_doc();
    let count = ed().doc.blocks.len() as i32;
    let start_b = a.block.max(-1);
    let end_b = b.block.min(count - 1);
    if start_b > end_b {
        return false;
    }
    let mut changed = false;
    for bi in start_b..=end_b {
        let orig_md = if bi < 0 {
            ed().doc.title.clone()
        } else {
            let idx = bi as usize;
            if idx >= ed().doc.blocks.len()
                || !is_text_block(ed().doc.blocks[idx].block_type)
            {
                continue;
            }
            ed().doc.blocks[idx].text.clone()
        };
        let mut st = styled_from_markdown(&orig_md);
        let len = st.text.len();
        let from = (if a.block == bi { a.pos } else { 0 }).max(0) as usize;
        let to = (if b.block == bi { b.pos } else { len as i32 }).max(0) as usize;
        let from = from.min(len);
        let to = to.min(len);
        if to <= from {
            continue;
        }
        apply(&mut st, from, to);
        let md = styled_to_markdown(&st);
        if md != orig_md {
            if bi < 0 {
                ed().doc.set_title(&md);
                changed = true;
            } else if ed().doc.set_text(bi as usize, &md) {
                changed = true;
            }
        }
    }
    if changed {
        load_buf_from_doc();
        invalidate_all_layouts();
        crate::ui_mark_dirty();
        ensure_caret_visible();
        invalidate_editor();
    }
    changed
}

fn apply_selection_style(apply: &dyn Fn(&mut StyledText, usize, usize)) -> bool {
    if ed().doc_sel.is_some() {
        return apply_doc_selection_style(apply);
    }
    if !inline_target_ok() {
        return false;
    }
    let n = ed().buf.text.len();
    let a = ed().anchor.min(ed().caret).max(0).min(n as i32) as usize;
    let b = ed().anchor.max(ed().caret).max(a as i32).min(n as i32) as usize;
    if b <= a {
        return false;
    }
    apply(&mut ed().buf, a, b);
    commit_current_edit();
    ensure_caret_visible();
    invalidate_editor();
    true
}

fn toggle_char_style(kind: &str) {
    let bit: u16 = match kind {
        "bold" => IF_BOLD,
        "italic" => IF_ITALIC,
        "strike" | "strikethrough" => IF_STRIKE,
        "code" | "inlinecode" | "inline_code" | "code_inline" => IF_CODE,
        _ => return,
    };
    apply_selection_style(&|st, a, b| {
        let mut all = true;
        for i in a..b {
            if st.st[i].flags & bit == 0 {
                all = false;
                break;
            }
        }
        for i in a..b {
            if all {
                st.st[i].flags &= !bit;
            } else {
                st.st[i].flags |= bit;
            }
        }
    });
}

fn set_selection_font_size(size: i32) {
    let size = if size > 0 { size.clamp(8, 96) } else { 0 };
    apply_selection_style(&|st, a, b| {
        for i in a..b {
            st.st[i].font_size = size;
        }
    });
}

fn set_selection_text_color(color: u32) {
    apply_selection_style(&|st, a, b| {
        for i in a..b {
            st.st[i].color = color;
        }
    });
}

fn set_selection_bg_color(color: u32) {
    apply_selection_style(&|st, a, b| {
        for i in a..b {
            st.st[i].bg = color;
        }
    });
}

fn prompt_link_op() {
    if !inline_target_ok() {
        return;
    }
    let n = ed().buf.text.len() as i32;
    let a = ed().anchor.min(ed().caret).max(0).min(n);
    let b = ed().anchor.max(ed().caret).max(a).min(n);
    if b <= a {
        return;
    }
    let (a, b) = (a as usize, b as usize);
    let mut existing = String::new();
    if ed().buf.st[a].flags & IF_LINK != 0 {
        let lid = ed().buf.st[a].link;
        if lid >= 0 && (lid as usize) < ed().buf.links.len() {
            existing = wide_to_utf8(&ed().buf.links[lid as usize]);
        }
    }
    let res = crate::prompt_text("Add Link", "URL", false, &existing);
    let res = match res {
        Some(v) => v,
        None => return,
    };
    let url = trim_ascii(&res);
    if url.is_empty() {
        return;
    }
    let lower = lower_ascii(&url);
    if lower.starts_with("javascript:") {
        return;
    }
    let wurl = to_utf16(&url);
    let mut lid: i32 = -1;
    for (k, l) in ed().buf.links.iter().enumerate() {
        if *l == wurl {
            lid = k as i32;
            break;
        }
    }
    if lid < 0 {
        lid = ed().buf.links.len() as i32;
        ed().buf.links.push(wurl);
    }
    for i in a..b {
        ed().buf.st[i].flags |= IF_LINK;
        ed().buf.st[i].link = lid;
    }
    commit_current_edit();
    invalidate_editor();
}

fn table_add_row_op() {
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() || ed().doc.blocks[cur].block_type != BlockType::Table {
        return;
    }
    sync_buf_to_doc();
    ed().target = TARGET_NONE;
    ed().selected_block = false;
    ed().doc.add_table_row(cur);
    let new_row = ed().doc.blocks[cur].rows.len() as i32 - 1;
    invalidate_block_layout(cur);
    crate::ui_mark_dirty();
    focus_cell_impl(cur, new_row, 0, 0);
}

fn table_add_col_op() {
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() || ed().doc.blocks[cur].block_type != BlockType::Table {
        return;
    }
    sync_buf_to_doc();
    ed().doc.add_table_column(cur);
    invalidate_block_layout(cur);
    crate::ui_mark_dirty();
    invalidate_editor();
}

fn after_history_change(ok: bool) {
    if !ok {
        invalidate_editor();
        return;
    }
    ed().comp_text.clear();
    ed().selected_block = false;
    if ed().doc.blocks.is_empty() {
        ed().target = TARGET_NONE;
        ed().doc.insert_block(0, BlockType::Paragraph, "");
    }
    let nb = ed().doc.blocks.len() as i32;
    if ed().cur >= nb as usize {
        ed().cur = (nb - 1).max(0) as usize;
    }
    if ed().target == TARGET_TITLE {
        ed().title_width_key = -1;
        load_buf_from_doc();
        let n = ed().buf.text.len() as i32;
        ed().anchor = n;
        ed().caret = n;
    } else if ed().target == TARGET_BLOCK {
        let t = ed().doc.blocks[ed().cur].block_type;
        if t == BlockType::Table || t == BlockType::Divider {
            ed().target = TARGET_NONE;
            ed().selected_block = true;
        } else {
            load_buf_from_doc();
            let n = ed().buf.text.len() as i32;
            ed().anchor = n;
            ed().caret = n;
        }
    } else if ed().target == TARGET_CELL {
        let cur = ed().cur;
        let t = ed().doc.blocks[cur].block_type;
        if t != BlockType::Table {
            ed().target = TARGET_NONE;
            ed().selected_block = true;
        } else {
            let body_rows = ed().doc.blocks[cur].rows.len() as i32;
            let mut cr = ed().cell_row;
            let mut cc = ed().cell_col;
            if cr >= body_rows {
                cr = body_rows - 1;
            }
            if cr < -1 {
                cr = -1;
            }
            let cols = (ed().doc.blocks[cur].headers.len() as i32).max(1);
            if cc >= cols {
                cc = cols - 1;
            }
            if cc < 0 {
                cc = 0;
            }
            ed().cell_row = cr;
            ed().cell_col = cc;
            load_buf_from_doc();
            let n = ed().buf.text.len() as i32;
            ed().anchor = n;
            ed().caret = n;
        }
    }
    invalidate_all_layouts();
    crate::ui_mark_dirty();
    ensure_caret_visible();
    invalidate_editor();
}

fn do_undo() {
    sync_buf_to_doc();
    let ok = ed().doc.undo();
    after_history_change(ok);
}

fn do_redo() {
    sync_buf_to_doc();
    let ok = ed().doc.redo();
    after_history_change(ok);
}
// ---------------------------------------------------------------------------
// Caret navigation / editing keys
// ---------------------------------------------------------------------------

struct ActiveLayout {
    ok: bool,
    st: StyledText,
    tl: TextLayout,
    base: FK,
    line_h: f32,
    ox: f32,
    oy: f32,
}

impl Default for ActiveLayout {
    fn default() -> ActiveLayout {
        ActiveLayout {
            ok: false,
            st: StyledText::default(),
            tl: TextLayout::default(),
            base: FK::Body,
            line_h: 26.0,
            ox: 0.0,
            oy: 0.0,
        }
    }
}

fn active_layout() -> ActiveLayout {
    let mut al = ActiveLayout::default();
    let target = ed().target;
    let win_w = ed().win_w;
    if target == TARGET_NONE || win_w <= 0 {
        return al;
    }
    update_content_metrics(win_w);
    let sg = scratch_g();
    ensure_layouts_size();
    ensure_title_layout(sg);
    if target == TARGET_TITLE {
        let e = ed();
        al.ok = true;
        al.st = e.title_styled.clone();
        al.tl = e.title_layout.clone();
        al.base = FK::Title;
        al.line_h = SF(K_TITLE_LINE_H);
        al.ox = e.content_x;
        al.oy = content_top() - e.scroll_y as f32 + e.title_pad_top;
        return al;
    }
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() {
        return al;
    }
    let mut y_top = content_top() - ed().scroll_y as f32 + ed().title_height;
    for i in 0..cur {
        ensure_layout(i, sg);
        y_top += peek_height(i);
    }
    ensure_layout(cur, sg);
    let b_type = ed().doc.blocks[cur].block_type;
    if target == TARGET_CELL {
        if b_type != BlockType::Table {
            return al;
        }
        let e = ed();
        let l = &e.layouts[cur];
        if l.table_cols <= 0 {
            return al;
        }
        let mut r = if e.cell_row < 0 { 0 } else { e.cell_row + 1 };
        if r < 0 || r as usize >= l.row_y.len() {
            r = 0;
        }
        let c = e.cell_col.max(0).min(l.table_cols - 1);
        let ci = (r * l.table_cols + c) as usize;
        if ci >= l.cell_styled.len() || ci >= l.cell_text.len() {
            return al;
        }
        al.ok = true;
        al.st = l.cell_styled[ci].clone();
        al.tl = l.cell_text[ci].clone();
        al.base = if r == 0 { FK::BodyBold } else { FK::Body };
        al.line_h = l.line_h;
        al.ox = e.content_x + c as f32 * l.col_w + SF(8.0);
        al.oy = y_top + l.table_top + l.row_y[r as usize] + SF(7.0);
        return al;
    }
    if target != TARGET_BLOCK {
        return al;
    }
    let e = ed();
    let l = &e.layouts[cur];
    if is_text_block(b_type) {
        al.ok = true;
        al.st = l.styled.clone();
        al.tl = l.text.clone();
        al.base = l.base;
        al.line_h = l.line_h;
        al.ox = e.content_x + l.text_x;
        al.oy = y_top + l.top_pad;
    } else if b_type == BlockType::Code || b_type == BlockType::Math {
        al.ok = true;
        al.st = l.styled.clone();
        al.tl = l.text.clone();
        al.base = FK::Mono;
        al.line_h = l.line_h;
        al.ox = e.content_x + l.text_x;
        al.oy = y_top + l.text_top;
    } else if b_type == BlockType::Image {
        al.ok = true;
        al.st = l.styled.clone();
        al.tl = l.text.clone();
        al.base = FK::Body;
        al.line_h = l.line_h;
        al.ox = e.content_x;
        al.oy = y_top + l.caption_top;
    }
    al
}

fn is_wspace_u16(c: u16) -> bool {
    match char::from_u32(c as u32) {
        Some(ch) => ch.is_whitespace(),
        None => false,
    }
}

fn is_word_u16(c: u16) -> bool {
    is_alnum_u16(c) || c == b'_' as u16
}

fn is_alnum_u16(c: u16) -> bool {
    match char::from_u32(c as u32) {
        Some(ch) => ch.is_alphanumeric(),
        None => false,
    }
}

fn move_caret_home_end(end: bool, ctrl: bool, shift: bool) {
    if ed().target == TARGET_NONE {
        return;
    }
    let n = ed().buf.text.len() as i32;
    let mut pos = if ctrl {
        if end { n } else { 0 }
    } else {
        let al = active_layout();
        if !al.ok {
            return;
        }
        if al.tl.lines.is_empty() {
            if end { n } else { 0 }
        } else {
            let mut li = line_index_for_caret(&al.tl, ed().caret);
            li = li.max(0).min(al.tl.lines.len() as i32 - 1);
            let ln = &al.tl.lines[li as usize];
            if end { ln.end } else { ln.start }
        }
    };
    pos = pos.max(0).min(n);
    if shift {
        ed().caret = pos;
    } else {
        ed().anchor = pos;
        ed().caret = pos;
    }
    ensure_caret_visible();
    invalidate_editor();
}

fn move_caret_horizontal(dir: i32, ctrl: bool, shift: bool) {
    if ed().target == TARGET_NONE {
        return;
    }
    let n = ed().buf.text.len() as i32;
    let mut a = ed().anchor.min(ed().caret);
    let mut b = ed().anchor.max(ed().caret);
    a = a.max(0).min(n);
    b = b.max(a).min(n);
    if !shift && b > a {
        let p = if dir < 0 { a } else { b };
        ed().anchor = p;
        ed().caret = p;
        ensure_caret_visible();
        invalidate_editor();
        return;
    }
    let mut pos = ed().caret.max(0).min(n);
    if ctrl {
        if dir < 0 {
            while pos > 0 && is_wspace_u16(ed().buf.text[(pos - 1) as usize]) {
                pos -= 1;
            }
            while pos > 0 && is_word_u16(ed().buf.text[(pos - 1) as usize]) {
                pos -= 1;
            }
        } else {
            while pos < n && is_wspace_u16(ed().buf.text[pos as usize]) {
                pos += 1;
            }
            while pos < n && is_word_u16(ed().buf.text[pos as usize]) {
                pos += 1;
            }
        }
    } else if dir < 0 {
        if pos > 0 {
            pos -= 1;
            if pos > 0
                && is_low_surrogate(ed().buf.text[pos as usize])
                && is_high_surrogate(ed().buf.text[(pos - 1) as usize])
            {
                pos -= 1;
            }
        }
    } else if pos < n {
        pos += 1;
        if pos < n
            && is_low_surrogate(ed().buf.text[pos as usize])
            && is_high_surrogate(ed().buf.text[(pos - 1) as usize])
        {
            pos += 1;
        }
    }
    let cur_caret = ed().caret;
    if !shift && dir < 0 && pos == 0 && cur_caret == 0 {
        let target = ed().target;
        if target == TARGET_TITLE {
            return;
        }
        if target == TARGET_BLOCK {
            let cur = ed().cur;
            if cur == 0 {
                focus_title_impl(false);
                let bn = ed().buf.text.len() as i32;
                ed().anchor = bn;
                ed().caret = bn;
                ensure_caret_visible();
                invalidate_editor();
                return;
            }
            let pj = find_editable_before(cur);
            if pj >= 0 {
                sync_buf_to_doc();
                ed().target = TARGET_NONE;
                ed().selected_block = false;
                focus_block_impl(pj as usize, 1000000);
            }
        }
        return;
    }
    if !shift && dir > 0 && pos == n && cur_caret == n {
        let target = ed().target;
        if target == TARGET_TITLE {
            if !ed().doc.blocks.is_empty() {
                sync_buf_to_doc();
                ed().target = TARGET_NONE;
                focus_block_impl(0, 0);
            }
            return;
        }
        if target == TARGET_BLOCK {
            let cur = ed().cur;
            let nj = find_editable_after(cur);
            if nj >= 0 {
                sync_buf_to_doc();
                ed().target = TARGET_NONE;
                ed().selected_block = false;
                focus_block_impl(nj as usize, 0);
            }
        }
        return;
    }
    if shift {
        ed().caret = pos;
    } else {
        ed().anchor = pos;
        ed().caret = pos;
    }
    ensure_caret_visible();
    invalidate_editor();
}

fn move_caret_vertical(dir: i32, shift: bool) {
    let target = ed().target;
    if target == TARGET_NONE {
        return;
    }
    if target == TARGET_TITLE {
        if dir > 0 && !ed().doc.blocks.is_empty() {
            sync_buf_to_doc();
            ed().target = TARGET_NONE;
            ed().selected_block = false;
            focus_block_impl(0, 0);
        }
        return;
    }
    if target == TARGET_CELL {
        if !shift {
            table_move_cell(dir, 0, false);
        }
        return;
    }
    let al = active_layout();
    if !al.ok || al.tl.lines.is_empty() {
        return;
    }
    let sg = scratch_g();
    let n = al.st.text.len() as i32;
    let cp = ed().caret.max(0).min(n);
    let mut li = line_index_for_caret(&al.tl, cp);
    li = li.max(0).min(al.tl.lines.len() as i32 - 1);
    let ln = al.tl.lines[li as usize].clone();
    let q = cp.max(ln.start).min(ln.end);
    let cx = measure_range(sg, &al.st, ln.start, q, al.base);
    let target_line = li + dir;
    if target_line < 0 {
        if shift {
            return;
        }
        let cur = ed().cur;
        if cur == 0 {
            focus_title_impl(false);
            return;
        }
        let pj = find_editable_before(cur);
        if pj >= 0 {
            sync_buf_to_doc();
            ed().target = TARGET_NONE;
            ed().selected_block = false;
            focus_block_impl(pj as usize, 1000000);
        }
        return;
    }
    if target_line >= al.tl.lines.len() as i32 {
        if shift {
            return;
        }
        let cur = ed().cur;
        let nj = find_editable_after(cur);
        if nj >= 0 {
            sync_buf_to_doc();
            ed().target = TARGET_NONE;
            ed().selected_block = false;
            focus_block_impl(nj as usize, 0);
        }
        return;
    }
    let tl = al.tl.lines[target_line as usize].clone();
    let mut lo = tl.start;
    let mut hi = tl.end;
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let w = measure_range(sg, &al.st, tl.start, mid, al.base);
        if w <= cx {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut pos = lo;
    if pos < tl.end {
        let w0 = measure_range(sg, &al.st, tl.start, pos, al.base);
        let w1 = measure_range(sg, &al.st, tl.start, pos + 1, al.base);
        if cx - w0 > (w1 - w0) * 0.5 {
            pos += 1;
        }
    }
    if shift {
        ed().caret = pos;
    } else {
        ed().anchor = pos;
        ed().caret = pos;
    }
    ensure_caret_visible();
    invalidate_editor();
}

fn select_word_at_caret() {
    if ed().target == TARGET_NONE {
        return;
    }
    let n = ed().buf.text.len() as i32;
    if n <= 0 {
        return;
    }
    let c = ed().caret.max(0).min(n - 1);
    let ch = ed().buf.text[c as usize];
    let mut a = c;
    let mut b = c + 1;
    if is_word_u16(ch) {
        while a > 0 && is_word_u16(ed().buf.text[(a - 1) as usize]) {
            a -= 1;
        }
        while b < n && is_word_u16(ed().buf.text[b as usize]) {
            b += 1;
        }
    } else if is_wspace_u16(ch) {
        while a > 0 && is_wspace_u16(ed().buf.text[(a - 1) as usize]) {
            a -= 1;
        }
        while b < n && is_wspace_u16(ed().buf.text[b as usize]) {
            b += 1;
        }
    }
    ed().anchor = a;
    ed().caret = b;
    invalidate_editor();
}

fn scroll_page(dir: i32) {
    let win_h = ed().win_h;
    if win_h <= 0 {
        return;
    }
    let view_h = SF(80.0).max(win_h as f32 - content_top());
    let step = (view_h * 0.85) as i32;
    let ms = max_scroll();
    let ns = (ed().scroll_y + dir * step).max(0).min(ms);
    editor_scroll_to_target(ns as f32);
}

fn handle_enter() {
    if ed().target == TARGET_NONE {
        let cur = ed().cur;
        if ed().selected_block
            && cur < ed().doc.blocks.len()
            && is_nontext_block(ed().doc.blocks[cur].block_type)
        {
            sync_buf_to_doc();
            ed().target = TARGET_NONE;
            ed().selected_block = false;
            let ni = ed().doc.insert_block(cur + 1, BlockType::Paragraph, "");
            invalidate_all_layouts();
            make_dirty_after_structural_change();
            focus_block_impl(ni, 0);
        } else {
            focus_end_of_doc();
        }
        return;
    }
    if ed().target == TARGET_TITLE {
        sync_buf_to_doc();
        if ed().doc.blocks.is_empty() {
            ed().doc.insert_block(0, BlockType::Paragraph, "");
            invalidate_all_layouts();
        }
        ed().target = TARGET_NONE;
        ed().selected_block = false;
        focus_block_impl(0, 0);
        return;
    }
    if ed().target == TARGET_CELL {
        table_move_cell(1, 0, true);
        return;
    }
    if ed().target != TARGET_BLOCK {
        return;
    }
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() {
        return;
    }
    let bt = ed().doc.blocks[cur].block_type;
    if bt == BlockType::Code || bt == BlockType::Math {
        let ins = StyledText {
            text: vec![10u16],
            st: vec![CharStyle::default()],
            links: Vec::new(),
        };
        let a = ed().anchor.min(ed().caret);
        let b = ed().anchor.max(ed().caret);
        replace_buf_range(a, b, &ins);
        after_buffer_change(false);
        return;
    }
    if bt == BlockType::Image {
        sync_buf_to_doc();
        ed().target = TARGET_NONE;
        ed().selected_block = false;
        let ni = ed().doc.insert_block(cur + 1, BlockType::Paragraph, "");
        invalidate_all_layouts();
        make_dirty_after_structural_change();
        focus_block_impl(ni, 0);
        return;
    }
    if !is_text_block(bt) {
        return;
    }
    let n = ed().buf.text.len() as i32;
    let a = ed().anchor.min(ed().caret).max(0).min(n);
    let b = ed().anchor.max(ed().caret).max(a).min(n);
    if b > a {
        let empty = StyledText::default();
        replace_buf_range(a, b, &empty);
    }
    if ed().buf.text.is_empty()
        && matches!(
            bt,
            BlockType::Bullet | BlockType::Numbered | BlockType::Todo | BlockType::Quote
        )
    {
        ed().doc.set_type(cur, BlockType::Paragraph);
        invalidate_block_layout(cur);
        crate::ui_mark_dirty();
        ed().anchor = 0;
        ed().caret = 0;
        ensure_caret_visible();
        invalidate_editor();
        return;
    }
    let cp = ed().caret.max(0).min(ed().buf.text.len() as i32);
    let n2 = ed().buf.text.len() as i32;
    let before = styled_slice(&ed().buf, 0, cp);
    let after = styled_slice(&ed().buf, cp, n2);
    let before_md = styled_to_markdown(&before);
    let after_md = styled_to_markdown(&after);
    let new_idx = ed().doc.split_block(cur, &before_md, &after_md);
    invalidate_all_layouts();
    make_dirty_after_structural_change();
    ed().target = TARGET_NONE;
    ed().selected_block = false;
    focus_block_impl(new_idx, 0);
}

fn handle_backspace() {
    if ed().target == TARGET_NONE {
        let cur = ed().cur;
        if ed().selected_block
            && cur < ed().doc.blocks.len()
            && !is_text_block(ed().doc.blocks[cur].block_type)
            && ed().doc.blocks[cur].block_type != BlockType::Image
        {
            remove_block_and_focus_neighbor(cur);
        }
        return;
    }
    let n = ed().buf.text.len() as i32;
    let a = ed().anchor.min(ed().caret).max(0).min(n);
    let b = ed().anchor.max(ed().caret).max(a).min(n);
    if b > a {
        let empty = StyledText::default();
        replace_buf_range(a, b, &empty);
        let check = ed().target == TARGET_BLOCK
            && ed().cur < ed().doc.blocks.len()
            && is_text_block(ed().doc.blocks[ed().cur].block_type);
        after_buffer_change(check);
        return;
    }
    if ed().target == TARGET_TITLE || ed().target == TARGET_CELL {
        let cp = ed().caret.max(0).min(n);
        if cp <= 0 {
            return;
        }
        let mut d = 1;
        if cp >= 2
            && is_low_surrogate(ed().buf.text[(cp - 1) as usize])
            && is_high_surrogate(ed().buf.text[(cp - 2) as usize])
        {
            d = 2;
        }
        let empty = StyledText::default();
        replace_buf_range(cp - d, cp, &empty);
        after_buffer_change(false);
        return;
    }
    if ed().target != TARGET_BLOCK {
        return;
    }
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() {
        return;
    }
    let bt = ed().doc.blocks[cur].block_type;
    if is_raw_block(bt) {
        if ed().caret == 0 && ed().buf.text.is_empty() {
            if ed().doc.blocks.len() == 1 {
                sync_buf_to_doc();
                ed().target = TARGET_NONE;
                ed().doc.set_type(0, BlockType::Paragraph);
                invalidate_all_layouts();
                make_dirty_after_structural_change();
                focus_block_impl(0, 0);
            } else {
                remove_block_and_focus_neighbor(cur);
            }
        }
        return;
    }
    if !is_text_block(bt) {
        return;
    }
    if ed().caret == 0 {
        if ed().buf.text.is_empty() {
            if bt != BlockType::Paragraph {
                sync_buf_to_doc();
                ed().doc.set_type(cur, BlockType::Paragraph);
                ed().doc.set_text(cur, "");
                invalidate_block_layout(cur);
                crate::ui_mark_dirty();
                ed().anchor = 0;
                ed().caret = 0;
                ensure_caret_visible();
                invalidate_editor();
                return;
            }
            if cur > 0 {
                let prev = cur - 1;
                if is_text_block(ed().doc.blocks[prev].block_type) {
                    sync_buf_to_doc();
                    let merged = ed().doc.blocks[prev].text.clone();
                    ed().target = TARGET_NONE;
                    ed().selected_block = false;
                    ed().doc.merge_blocks(prev, cur, &merged);
                    invalidate_all_layouts();
                    make_dirty_after_structural_change();
                    focus_block_impl(prev, 1000000);
                } else {
                    remove_block_and_focus_neighbor(cur);
                }
            }
            return;
        }
        if cur > 0 {
            let prev = cur - 1;
            if is_text_block(ed().doc.blocks[prev].block_type) {
                sync_buf_to_doc();
                let prev_md = ed().doc.blocks[prev].text.clone();
                let prev_len = styled_from_markdown(&prev_md).text.len() as i32;
                let merged = format!("{}{}", prev_md, styled_to_markdown(&ed().buf));
                ed().target = TARGET_NONE;
                ed().selected_block = false;
                ed().doc.merge_blocks(prev, cur, &merged);
                invalidate_all_layouts();
                make_dirty_after_structural_change();
                focus_block_impl(prev, prev_len);
            }
        }
        return;
    }
    let cp = ed().caret.max(0).min(n);
    if cp <= 0 {
        return;
    }
    let mut d = 1;
    if cp >= 2
        && is_low_surrogate(ed().buf.text[(cp - 1) as usize])
        && is_high_surrogate(ed().buf.text[(cp - 2) as usize])
    {
        d = 2;
    }
    let empty = StyledText::default();
    replace_buf_range(cp - d, cp, &empty);
    after_buffer_change(true);
}

fn handle_delete() {
    if ed().target == TARGET_NONE {
        let cur = ed().cur;
        if ed().selected_block
            && cur < ed().doc.blocks.len()
            && ed().doc.blocks[cur].block_type != BlockType::Image
        {
            remove_block_and_focus_neighbor(cur);
        }
        return;
    }
    let n = ed().buf.text.len() as i32;
    let a = ed().anchor.min(ed().caret).max(0).min(n);
    let b = ed().anchor.max(ed().caret).max(a).min(n);
    if b > a {
        let empty = StyledText::default();
        replace_buf_range(a, b, &empty);
        let check = ed().target == TARGET_BLOCK
            && ed().cur < ed().doc.blocks.len()
            && is_text_block(ed().doc.blocks[ed().cur].block_type);
        after_buffer_change(check);
        return;
    }
    if ed().target == TARGET_TITLE || ed().target == TARGET_CELL {
        let cp = ed().caret.max(0).min(n);
        if cp >= n {
            return;
        }
        let mut d = 1;
        if cp + 1 < n
            && is_high_surrogate(ed().buf.text[cp as usize])
            && is_low_surrogate(ed().buf.text[(cp + 1) as usize])
        {
            d = 2;
        }
        let empty = StyledText::default();
        replace_buf_range(cp, cp + d, &empty);
        after_buffer_change(false);
        return;
    }
    if ed().target != TARGET_BLOCK {
        return;
    }
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() {
        return;
    }
    let bt = ed().doc.blocks[cur].block_type;
    if is_raw_block(bt) {
        let cp = ed().caret.max(0).min(n);
        if cp >= n {
            return;
        }
        let mut d = 1;
        if cp + 1 < n
            && is_high_surrogate(ed().buf.text[cp as usize])
            && is_low_surrogate(ed().buf.text[(cp + 1) as usize])
        {
            d = 2;
        }
        let empty = StyledText::default();
        replace_buf_range(cp, cp + d, &empty);
        after_buffer_change(false);
        return;
    }
    if !is_text_block(bt) {
        return;
    }
    let cp = ed().caret.max(0).min(n);
    if cp >= n {
        if cur + 1 < ed().doc.blocks.len()
            && is_text_block(ed().doc.blocks[cur + 1].block_type)
        {
            sync_buf_to_doc();
            let keep = n;
            let merged = format!(
                "{}{}",
                styled_to_markdown(&ed().buf),
                ed().doc.blocks[cur + 1].text
            );
            ed().target = TARGET_NONE;
            ed().selected_block = false;
            ed().doc.merge_blocks(cur, cur + 1, &merged);
            invalidate_all_layouts();
            make_dirty_after_structural_change();
            focus_block_impl(cur, keep);
        }
        return;
    }
    let empty = StyledText::default();
    replace_buf_range(cp, cp + 1, &empty);
    after_buffer_change(true);
}

fn table_move_cell(d_row: i32, d_col: i32, allow_add: bool) {
    if ed().target != TARGET_CELL {
        return;
    }
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() {
        return;
    }
    if ed().doc.blocks[cur].block_type != BlockType::Table {
        return;
    }
    let cols = (ed().doc.blocks[cur].headers.len() as i32).max(1);
    let rows = 1 + ed().doc.blocks[cur].rows.len() as i32;
    let mut r = if ed().cell_row < 0 { 0 } else { ed().cell_row + 1 };
    let mut c = ed().cell_col;
    if d_col != 0 {
        c += d_col;
        if c >= cols {
            c = 0;
            r += 1;
        } else if c < 0 {
            c = cols - 1;
            r -= 1;
        }
    }
    if d_row != 0 {
        r += d_row;
    }
    if r >= rows {
        if allow_add {
            sync_buf_to_doc();
            ed().target = TARGET_NONE;
            ed().selected_block = false;
            ed().doc.add_table_row(cur);
            invalidate_block_layout(cur);
            crate::ui_mark_dirty();
            let new_linear_row = rows;
            let nc = c.max(0).min(cols - 1);
            focus_cell_impl(cur, new_linear_row - 1, nc, 0);
            return;
        }
        r = rows - 1;
    }
    if r < 0 {
        r = 0;
    }
    let nr = if r == 0 { -1 } else { r - 1 };
    let nc = c.max(0).min(cols - 1);
    focus_cell_impl(cur, nr, nc, 0);
}

fn handle_tab(shift: bool) {
    if ed().target == TARGET_NONE {
        return;
    }
    if ed().target == TARGET_TITLE {
        if !shift && !ed().doc.blocks.is_empty() {
            sync_buf_to_doc();
            ed().target = TARGET_NONE;
            ed().selected_block = false;
            focus_block_impl(0, 0);
        }
        return;
    }
    if ed().target == TARGET_CELL {
        if shift {
            table_move_cell(0, -1, false);
        } else {
            table_move_cell(0, 1, true);
        }
        return;
    }
    if ed().target != TARGET_BLOCK {
        return;
    }
    let cur = ed().cur;
    if cur >= ed().doc.blocks.len() {
        return;
    }
    let bt = ed().doc.blocks[cur].block_type;
    if matches!(bt, BlockType::Bullet | BlockType::Numbered | BlockType::Todo) {
        let ind = ed().doc.blocks[cur].indent + if shift { -1 } else { 1 };
        ed().doc.set_indent(cur, ind);
        invalidate_block_layout(cur);
        crate::ui_mark_dirty();
        ensure_caret_visible();
        invalidate_editor();
        return;
    }
    if bt == BlockType::Code {
        if !shift {
            insert_plain_into_buffer(&[32u16, 32, 32, 32]);
            after_buffer_change(false);
        }
    }
}

// ---------------------------------------------------------------------------
// Clipboard
// ---------------------------------------------------------------------------

fn set_clipboard_text(s: &[u16]) {
    let hwnd = g().hwnd_editor;
    if hwnd.is_null() {
        return;
    }
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return;
        }
        EmptyClipboard();
        let bytes = (s.len() + 1) * std::mem::size_of::<u16>();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if !hmem.is_null() {
            let p = GlobalLock(hmem);
            if !p.is_null() {
                let dst = p as *mut u16;
                for (i, &c) in s.iter().enumerate() {
                    *dst.add(i) = c;
                }
                *dst.add(s.len()) = 0;
                GlobalUnlock(hmem);
                if SetClipboardData(CF_UNICODETEXT as u32, hmem).is_null() {
                    GlobalFree(hmem);
                }
            } else {
                GlobalFree(hmem);
            }
        }
        CloseClipboard();
    }
}

fn get_clipboard_text() -> Option<Vec<u16>> {
    let hwnd = g().hwnd_editor;
    if hwnd.is_null() {
        return None;
    }
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT as u32) == 0 {
            return None;
        }
        if OpenClipboard(hwnd) == 0 {
            return None;
        }
        let mut out: Vec<u16> = Vec::new();
        let h = GetClipboardData(CF_UNICODETEXT as u32);
        if !h.is_null() {
            let p = GlobalLock(h);
            if !p.is_null() {
                let wp = p as *const u16;
                let mut i = 0usize;
                loop {
                    let c = *wp.add(i);
                    if c == 0 {
                        break;
                    }
                    out.push(c);
                    i += 1;
                }
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
}

fn selected_plain_text() -> Vec<u16> {
    if ed().whole_selected {
        return to_utf16(&note_plain_text());
    }
    if ed().doc_sel.is_some() {
        sync_buf_to_doc();
        return doc_selected_text();
    }
    if ed().target == TARGET_NONE {
        return Vec::new();
    }
    let n = ed().buf.text.len() as i32;
    let a = ed().anchor.min(ed().caret).max(0).min(n);
    let b = ed().anchor.max(ed().caret).max(a).min(n);
    if b <= a {
        return Vec::new();
    }
    ed().buf.text[a as usize..b as usize].to_vec()
}

fn do_copy() {
    let s = selected_plain_text();
    if !s.is_empty() {
        set_clipboard_text(&s);
    }
}

/// Slice a block's markdown to the plain-text UTF-16 range [from, to).
fn block_slice_md(idx: usize, from: usize, to: usize) -> String {
    let b = &ed().doc.blocks[idx];
    let len = block_plain_u16(idx as i32).len();
    let a = from.min(len);
    let z = to.min(len).max(a);
    match b.block_type {
        BlockType::Code | BlockType::Math | BlockType::Image => {
            let w = to_utf16(&b.text);
            wide_to_utf8(&w[a.min(w.len())..z.min(w.len())])
        }
        BlockType::Table | BlockType::Divider => String::new(),
        _ => {
            let st = styled_from_markdown(&b.text);
            if st.text.len() != len {
                return String::new();
            }
            styled_to_markdown(&styled_slice(&st, a as i32, z as i32))
        }
    }
}

fn is_atomic_block(t: BlockType) -> bool {
    !is_text_block(t)
}

/// Delete a cross-block document selection (title + body / multiple blocks),
/// returning the caret point where the deleted content used to start.
fn delete_doc_selection() -> Option<DocPoint> {
    let (a, b) = doc_sel_range()?;
    sync_buf_to_doc();
    let count = ed().doc.blocks.len() as i32;
    if a.block < 0 && b.block < 0 {
        let st = styled_from_markdown(&ed().doc.title);
        let len = st.text.len() as i32;
        let from = a.pos.max(0).min(len) as usize;
        let to = b.pos.max(a.pos).min(len) as usize;
        let left = styled_slice(&st, 0, from as i32);
        let right = styled_slice(&st, to as i32, len);
        let md = format!("{}{}", styled_to_markdown(&left), styled_to_markdown(&right));
        ed().doc.set_title(&md);
        let point = DocPoint { block: -1, pos: from as i32 };
        ed().doc_sel = None;
        ed().target = TARGET_NONE;
        ed().buf = StyledText::default();
        invalidate_title();
        crate::ui_mark_dirty();
        invalidate_editor();
        return Some(point);
    }
    if a.block < 0 {
        let st = styled_from_markdown(&ed().doc.title);
        let from = a.pos.max(0).min(st.text.len() as i32);
        let left = styled_slice(&st, 0, from);
        ed().doc.set_title(&styled_to_markdown(&left));
        invalidate_title();
    }
    let start_b = a.block.max(0);
    let end_b = b.block.min(count - 1);
    let point = if start_b > end_b || count <= 0 {
        DocPoint { block: -1, pos: layout_block_text(&ed().doc.title).len() as i32 }
    } else if start_b == end_b {
        let idx = start_b as usize;
        if is_atomic_block(ed().doc.blocks[idx].block_type) {
            ed().doc.remove_block(idx);
            DocPoint { block: start_b, pos: 0 }
        } else {
            let len = block_plain_u16(start_b).len();
            let from = a.pos.max(0).min(len as i32) as usize;
            let to = b.pos.max(a.pos).min(len as i32) as usize;
            let md = block_slice_md(idx, 0, from) + &block_slice_md(idx, to, len);
            ed().doc.set_text(idx, &md);
            DocPoint { block: start_b, pos: from as i32 }
        }
    } else {
        let sb = start_b as usize;
        let eb = end_b as usize;
        let start_atomic = is_atomic_block(ed().doc.blocks[sb].block_type);
        let end_atomic = is_atomic_block(ed().doc.blocks[eb].block_type);
        let prefix = if start_atomic {
            String::new()
        } else {
            block_slice_md(sb, 0, a.pos.max(0) as usize)
        };
        let suffix = if end_atomic {
            String::new()
        } else {
            let len = block_plain_u16(end_b).len();
            block_slice_md(eb, b.pos.max(0) as usize, len)
        };
        let prefix_len = to_utf16(&prefix).len() as i32;
        if !start_atomic && !end_atomic {
            ed().doc.set_text(sb, &(prefix + &suffix));
            for i in (sb + 1..=eb).rev() {
                ed().doc.remove_block(i);
            }
            DocPoint { block: start_b, pos: prefix_len }
        } else if !start_atomic {
            ed().doc.set_text(sb, &prefix);
            for i in (sb + 1..=eb).rev() {
                ed().doc.remove_block(i);
            }
            DocPoint { block: start_b, pos: prefix_len }
        } else if !end_atomic {
            ed().doc.set_text(eb, &suffix);
            for i in (sb..eb).rev() {
                ed().doc.remove_block(i);
            }
            DocPoint { block: start_b, pos: 0 }
        } else {
            for i in (sb..=eb).rev() {
                ed().doc.remove_block(i);
            }
            DocPoint { block: start_b, pos: 0 }
        }
    };
    if ed().doc.blocks.is_empty() {
        ed().doc.insert_block(0, BlockType::Paragraph, "");
    }
    ed().doc_sel = None;
    ed().target = TARGET_NONE;
    ed().selected_block = false;
    ed().buf = StyledText::default();
    invalidate_all_layouts();
    make_dirty_after_structural_change();
    invalidate_editor();
    Some(point)
}

fn focus_doc_point(pt: DocPoint) {
    let len = block_plain_u16(pt.block).len() as i32;
    let pos = pt.pos.max(0).min(len);
    if pt.block < 0 {
        focus_title_impl(false);
        ed().anchor = pos;
        ed().caret = pos;
        invalidate_editor();
        return;
    }
    let idx = pt.block as usize;
    if idx >= ed().doc.blocks.len() {
        focus_end_of_doc();
        return;
    }
    let bt = ed().doc.blocks[idx].block_type;
    if is_text_block(bt) {
        focus_block_impl(idx, pos);
    } else {
        let next = find_editable_after(idx);
        let prev = find_editable_before(idx);
        if next >= 0 {
            focus_block_impl(next as usize, 0);
        } else if prev >= 0 {
            focus_block_impl(prev as usize, block_plain_u16(prev).len() as i32);
        }
    }
}

fn do_cut() {
    if ed().doc_sel.is_some() {
        let s = selected_plain_text();
        if s.is_empty() {
            return;
        }
        set_clipboard_text(&s);
        if let Some(pt) = delete_doc_selection() {
            focus_doc_point(pt);
        }
        return;
    }
    if ed().whole_selected {
        return;
    }
    let s = selected_plain_text();
    if s.is_empty() {
        return;
    }
    set_clipboard_text(&s);
    let a = ed().anchor.min(ed().caret);
    let b = ed().anchor.max(ed().caret);
    let empty = StyledText::default();
    replace_buf_range(a, b, &empty);
    let check = ed().target == TARGET_BLOCK
        && ed().cur < ed().doc.blocks.len()
        && is_text_block(ed().doc.blocks[ed().cur].block_type);
    after_buffer_change(check);
}

fn do_paste() {
    let text = match get_clipboard_text() {
        Some(t) => t,
        None => return,
    };
    if ed().doc_sel.is_some() {
        if let Some(pt) = delete_doc_selection() {
            focus_doc_point(pt);
        }
    }
    if ed().target == TARGET_NONE {
        focus_end_of_doc();
        if ed().target == TARGET_NONE {
            return;
        }
    }
    insert_text_input(&text);
}
// ---------------------------------------------------------------------------
// Mouse / keyboard / IME / window procedure
// ---------------------------------------------------------------------------

fn get_x_lparam(lp: LPARAM) -> i32 {
    ((lp as usize & 0xffff) as u16 as i16) as i32
}

fn get_y_lparam(lp: LPARAM) -> i32 {
    (((lp as usize >> 16) & 0xffff) as u16 as i16) as i32
}

fn get_wheel_delta_wparam(wp: WPARAM) -> i32 {
    (((wp >> 16) & 0xffff) as u16 as i16) as i32
}

fn key_down(vk: u16) -> bool {
    unsafe { ((GetKeyState(vk as i32) as u16) & 0x8000) != 0 }
}

fn block_top_window_y(idx: usize) -> f32 {
    if ed().win_w <= 0 {
        return 0.0;
    }
    update_content_metrics(ed().win_w);
    let sg = scratch_g();
    ensure_layouts_size();
    ensure_title_layout(sg);
    let mut y = content_top() - ed().scroll_y as f32 + ed().title_height;
    let n = ed().doc.blocks.len();
    for i in 0..idx.min(n) {
        ensure_layout(i, sg);
        y += peek_height(i);
    }
    y
}

fn focus_hit_text(h: &EditorHit, _sg: &Graphics) {
    let pos = h.pos;
    if h.kind == 1 {
        focus_title_impl(false);
        let n = ed().buf.text.len() as i32;
        let p = pos.max(0).min(n);
        ed().anchor = p;
        ed().caret = p;
    } else if h.kind == 2 {
        if h.block >= ed().doc.blocks.len() {
            return;
        }
        if !(ed().target == TARGET_BLOCK && ed().cur == h.block && !ed().selected_block) {
            focus_block_impl(h.block, pos);
        } else {
            sync_buf_to_doc();
            invalidate_block_layout(ed().cur);
            let n = ed().buf.text.len() as i32;
            let p = pos.max(0).min(n);
            ed().anchor = p;
            ed().caret = p;
            blur_comp();
        }
    } else if h.kind == 3 {
        if !(ed().target == TARGET_CELL
            && ed().cur == h.block
            && ed().cell_row == h.row
            && ed().cell_col == h.col)
        {
            focus_cell_impl(h.block, h.row, h.col, pos);
        } else {
            sync_buf_to_doc();
            invalidate_block_layout(ed().cur);
            let n = ed().buf.text.len() as i32;
            let p = pos.max(0).min(n);
            ed().anchor = p;
            ed().caret = p;
            blur_comp();
        }
    }
}

fn editor_on_lbutton_down(hwnd: HWND, px: i32, py: i32) {
    let mt = ed().mini_toolbar;
    if mt.visible
        && px as f32 >= mt.x
        && px as f32 <= mt.x + mt.w
        && py as f32 >= mt.y
        && py as f32 <= mt.y + mt.h
    {
        unsafe {
            SetFocus(hwnd);
        }
        if let Some(i) = mini_toolbar_hit(&mt, px, py) {
            mini_toolbar_click(hwnd, i);
        }
        return;
    }
    let shift = key_down(VK_SHIFT);
    let shift_anchor = if shift {
        current_selection_anchor_doc()
    } else {
        None
    };
    ed().whole_selected = false;
    ed().doc_sel = None;
    unsafe {
        SetFocus(hwnd);
    }
    ed().focused = true;
    ed().caret_visible = true;
    if ed().win_w <= 0 || ed().win_h <= 0 {
        return;
    }
    let win_w = ed().win_w;
    let win_h = ed().win_h;
    update_content_metrics(win_w);
    let sg = scratch_g();
    ensure_layouts_size();
    ensure_title_layout(sg);
    let top_clip = content_top();
    if py as f32 >= top_clip {
        let total_h = content_height(sg);
        let scroll = scroll_geom(total_h);
        if scroll.visible && px as f32 >= scroll.track_x - SF(5.0) {
            let view_h = win_h as f32 - top_clip;
            if py as f32 >= scroll.thumb_y && py as f32 <= scroll.thumb_y + scroll.thumb_h {
                ed().dragging_scroll = true;
                ed().drag_scroll_off = py - scroll.thumb_y as i32;
                editor_scroll_snap(ed().scroll_y);
                unsafe {
                    SetCapture(hwnd);
                }
                return;
            }
            let mut sy = ed().scroll_y;
            if (py as f32) < scroll.thumb_y {
                sy -= (view_h * 0.9) as i32;
            } else {
                sy += (view_h * 0.9) as i32;
            }
            let ms = max_scroll();
            editor_scroll_snap(sy.max(0).min(ms));
            invalidate_editor();
            return;
        }
    }
    let h = hit_test(px, py);
    if h.kind == 10 {
        crate::ui_exit_editing();
        return;
    }
    if h.kind == 11 {
        focus_end_of_doc();
        return;
    }
    if h.kind == 1 || h.kind == 2 || h.kind == 3 {
        if h.kind == 2
            && h.block < ed().doc.blocks.len()
            && ed().doc.blocks[h.block].block_type == BlockType::Todo
        {
            ensure_layout(h.block, sg);
            let indent_px =
                ed().doc.blocks[h.block].indent.max(0).min(6) as f32 * SF(22.0);
            let ccx = ed().content_x + indent_px + SF(10.0);
            let top_y = block_top_window_y(h.block);
            let (line_h, top_pad) = {
                let e = ed();
                (e.layouts[h.block].line_h, e.layouts[h.block].top_pad)
            };
            let local_y = py as f32 - (top_y + top_pad);
            if px as f32 >= ccx - SF(13.0)
                && px as f32 <= ccx + SF(13.0)
                && local_y >= -SF(3.0)
                && local_y <= line_h + SF(3.0)
            {
                let now_checked = !ed().doc.blocks[h.block].checked;
                sync_buf_to_doc();
                ed().doc.set_checked(h.block, now_checked);
                invalidate_block_layout(h.block);
                crate::ui_mark_dirty();
                invalidate_editor();
                return;
            }
        }
        if let Some(anchor_pt) = shift_anchor {
            let same_title =
                anchor_pt.block == -1 && h.kind == 1 && ed().target == TARGET_TITLE;
            let same_block = anchor_pt.block >= 0
                && h.kind == 2
                && ed().target == TARGET_BLOCK
                && ed().cur == anchor_pt.block as usize;
            let same_cell = anchor_pt.block >= 0
                && h.kind == 3
                && ed().target == TARGET_CELL
                && ed().cur == anchor_pt.block as usize
                && ed().cell_row == h.row
                && ed().cell_col == h.col;
            if same_title || same_block || same_cell {
                let n = ed().buf.text.len() as i32;
                ed().caret = h.pos.max(0).min(n);
                ed().drag_origin = anchor_pt;
                ed().drag_selecting = true;
                unsafe {
                    SetCapture(hwnd);
                }
                position_ime();
                invalidate_editor();
                return;
            }
            if let Some(click_pt) = doc_point_for_hit(&h, Some(anchor_pt)) {
                let mut origin_pt = anchor_pt;
                if ed().target == TARGET_CELL && anchor_pt.block >= 0 {
                    let blen = block_plain_u16(anchor_pt.block).len() as i32;
                    if click_pt.block < anchor_pt.block {
                        origin_pt.pos = blen;
                    }
                }
                ed().doc_sel = Some(DocRange {
                    anchor: origin_pt,
                    focus: click_pt,
                });
                ed().drag_origin = origin_pt;
                ed().drag_selecting = true;
                ed().comp_text.clear();
                unsafe {
                    SetCapture(hwnd);
                }
                invalidate_editor();
                return;
            }
        }
        focus_hit_text(&h, sg);
        ed().drag_selecting = true;
        ed().drag_origin = match ed().target {
            TARGET_TITLE => DocPoint {
                block: -1,
                pos: ed().anchor,
            },
            TARGET_BLOCK => DocPoint {
                block: ed().cur as i32,
                pos: ed().anchor,
            },
            TARGET_CELL => DocPoint {
                block: ed().cur as i32,
                pos: 0,
            },
            _ => DocPoint::default(),
        };
        unsafe {
            SetCapture(hwnd);
        }
        ensure_caret_visible();
        position_ime();
        invalidate_editor();
        return;
    }
    if h.kind == 4 || h.kind == 5 {
        sync_buf_to_doc();
        let e = ed();
        e.target = TARGET_NONE;
        e.selected_block = true;
        e.cur = h.block;
        e.cell_row = -1;
        e.cell_col = 0;
        e.anchor = 0;
        e.caret = 0;
        blur_comp();
        invalidate_editor();
        return;
    }
    if h.kind == 6 {
        edit_code_language(h.block);
        return;
    }
    if h.kind == 7 {
        ed().cur = h.block;
        table_add_row_op();
        return;
    }
    if h.kind == 8 {
        ed().cur = h.block;
        table_add_col_op();
        return;
    }
    if h.kind == 9 {
        ed().cur = h.block;
        let cur = ed().cur;
        remove_block_and_focus_neighbor(cur);
        return;
    }
}

fn editor_on_lbutton_dblclk(hwnd: HWND, px: i32, py: i32) {
    let mt = ed().mini_toolbar;
    if mt.visible
        && px as f32 >= mt.x
        && px as f32 <= mt.x + mt.w
        && py as f32 >= mt.y
        && py as f32 <= mt.y + mt.h
    {
        return;
    }
    ed().whole_selected = false;
    ed().doc_sel = None;
    unsafe {
        SetFocus(hwnd);
    }
    ed().focused = true;
    ed().caret_visible = true;
    let h = hit_test(px, py);
    if h.kind == 1 {
        if ed().target != TARGET_TITLE {
            focus_title_impl(false);
        }
        let n = ed().buf.text.len() as i32;
        let p = h.pos.max(0).min(n);
        ed().anchor = p;
        ed().caret = p;
        select_word_at_caret();
    } else if h.kind == 2 {
        if !(ed().target == TARGET_BLOCK && ed().cur == h.block && !ed().selected_block) {
            focus_block_impl(h.block, h.pos);
        } else {
            let n = ed().buf.text.len() as i32;
            let p = h.pos.max(0).min(n);
            ed().anchor = p;
            ed().caret = p;
        }
        select_word_at_caret();
    } else if h.kind == 3 {
        if !(ed().target == TARGET_CELL
            && ed().cur == h.block
            && ed().cell_row == h.row
            && ed().cell_col == h.col)
        {
            focus_cell_impl(h.block, h.row, h.col, h.pos);
        } else {
            let n = ed().buf.text.len() as i32;
            let p = h.pos.max(0).min(n);
            ed().anchor = p;
            ed().caret = p;
        }
        select_word_at_caret();
    }
    position_ime();
    invalidate_editor();
}

fn editor_on_mouse_move(_hwnd: HWND, px: i32, py: i32) {
    if !ed().tracking_mouse {
        ed().tracking_mouse = true;
        let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: _hwnd,
            dwHoverTime: 0,
        };
        unsafe {
            TrackMouseEvent(&mut tme);
        }
    }
    if ed().dragging_scroll {
        let win_w = ed().win_w;
        let win_h = ed().win_h;
        update_content_metrics(win_w);
        let sg = scratch_g();
        ensure_layouts_size();
        ensure_title_layout(sg);
        let total_h = content_height(sg);
        let scroll = scroll_geom(total_h);
        if scroll.visible {
            let range = (scroll.track_h - scroll.thumb_h).max(1.0);
            let ty = (py - ed().drag_scroll_off) as f32 - scroll.track_y;
            let ratio = (ty / range).max(0.0).min(1.0);
            let view_h = win_h as f32 - content_top();
            editor_scroll_snap((ratio * (total_h - view_h).max(0.0)) as i32);
            invalidate_editor();
        }
        return;
    }
    if ed().drag_selecting {
        let win_h_now = ed().win_h;
        let top_clip_now = content_top();
        let ms = max_scroll();
        let mut scrolled = false;
        if (py as f32) < top_clip_now + SF(24.0) && ed().scroll_y > 0 {
            ed().scroll_y = (ed().scroll_y - 36).max(0);
            ed().scroll_anim.snap(ed().scroll_y as f32);
            scrolled = true;
        } else if py > win_h_now - 24 && ed().scroll_y < ms {
            ed().scroll_y = (ed().scroll_y + 36).min(ms);
            ed().scroll_anim.snap(ed().scroll_y as f32);
            scrolled = true;
        }
        if scrolled {
            invalidate_editor();
        }
        let h = hit_test(px, py);
        let target = ed().target;
        if target == TARGET_TITLE && h.kind == 1 {
            ed().doc_sel = None;
            let n = ed().buf.text.len() as i32;
            ed().caret = h.pos.max(0).min(n);
            position_ime();
            invalidate_editor();
        } else if target == TARGET_BLOCK && h.kind == 2 && h.block == ed().cur {
            ed().doc_sel = None;
            let n = ed().buf.text.len() as i32;
            ed().caret = h.pos.max(0).min(n);
            position_ime();
            invalidate_editor();
        } else if target == TARGET_CELL
            && h.kind == 3
            && h.block == ed().cur
            && h.row == ed().cell_row
            && h.col == ed().cell_col
        {
            ed().doc_sel = None;
            let n = ed().buf.text.len() as i32;
            ed().caret = h.pos.max(0).min(n);
            position_ime();
            invalidate_editor();
        } else {
            let origin = ed().drag_origin;
            let fp_opt = if (py as f32) < top_clip_now && h.kind == 0 {
                Some(DocPoint {
                    block: -1,
                    pos: 0,
                })
            } else {
                doc_point_for_hit(&h, Some(origin))
            };
            if let Some(fp) = fp_opt {
                let mut origin_pt = origin;
                if target == TARGET_CELL && origin.block >= 0 {
                    let blen = block_plain_u16(origin.block).len() as i32;
                    origin_pt.pos = if fp.block < origin.block { blen } else { 0 };
                }
                if fp.block == origin_pt.block && fp.pos == origin_pt.pos {
                    ed().doc_sel = None;
                } else {
                    ed().doc_sel = Some(DocRange {
                        anchor: origin_pt,
                        focus: fp,
                    });
                }
                ed().comp_text.clear();
                invalidate_editor();
            }
        }
        return;
    }
    let geom = ed().mini_toolbar;
    let hov = if geom.visible {
        mini_toolbar_hit(&geom, px, py)
            .map(|i| MT_ITEMS[i])
            .unwrap_or(0)
    } else {
        0
    };
    if hov != ed().mini_toolbar_hover {
        ed().mini_toolbar_hover = hov;
        invalidate_editor();
    }
    let dr = done_rect();
    let hd = px as f32 >= dr.X
        && px as f32 <= dr.right()
        && py as f32 >= dr.Y
        && py as f32 <= dr.bottom();
    editor_set_hover_done(hd);
}

fn editor_on_lbutton_up(hwnd: HWND) {
    let was = ed().drag_selecting || ed().dragging_scroll;
    if was {
        ed().drag_selecting = false;
        ed().dragging_scroll = false;
        unsafe {
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
        }
    }
    if was {
        invalidate_editor();
    }
}

fn editor_on_mousewheel(delta: i32) {
    if delta == 0 {
        return;
    }
    let dy = -(delta as f32) * SF(72.0) / WHEEL_DELTA as f32;
    editor_scroll_by(dy);
}

fn is_modifier_key(vk: usize) -> bool {
    vk == VK_SHIFT as usize
        || vk == VK_CONTROL as usize
        || vk == VK_MENU as usize
        || matches!(vk, 0x5B | 0x5C | 0xA0..=0xA5)
}

fn handle_keydown(vk: usize) {
    let ctrl = key_down(VK_CONTROL);
    let shift = key_down(VK_SHIFT);
    let alt = key_down(VK_MENU);
    // Keep an active selection alive while the user is only pressing a
    // modifier (Ctrl/Shift/Alt) or the copy/select-all shortcut. Otherwise
    // the Ctrl keydown itself would collapse a multi-block selection before
    // the following C/A key arrives.
    let keeps_whole = is_modifier_key(vk)
        || (ctrl && !alt && (vk == b'C' as usize || vk == b'A' as usize));
    if ed().whole_selected && !keeps_whole {
        ed().whole_selected = false;
    }
    if ed().doc_sel.is_some() && !keeps_whole {
        collapse_doc_sel_to_focus();
    }
    ed().caret_visible = true;
    if ctrl && !alt {
        if vk == b'Z' as usize {
            if shift {
                do_redo();
            } else {
                do_undo();
            }
            return;
        }
        if vk == b'Y' as usize {
            do_redo();
            return;
        }
        if vk == b'A' as usize {
            select_all_current_or_note();
            ed().comp_text.clear();
            invalidate_editor();
            return;
        }
        if vk == b'C' as usize {
            do_copy();
            return;
        }
        if vk == b'X' as usize {
            do_cut();
            return;
        }
        if vk == b'V' as usize {
            do_paste();
            return;
        }
        if vk == b'B' as usize {
            toggle_char_style("bold");
            return;
        }
        if vk == b'I' as usize {
            toggle_char_style("italic");
            return;
        }
        if vk == b'K' as usize {
            prompt_link_op();
            return;
        }
        if vk == b'E' as usize {
            toggle_char_style("code");
            return;
        }
        if vk == VK_RETURN as usize {
            crate::ui_exit_editing();
            return;
        }
        if vk == VK_HOME as usize {
            move_caret_home_end(false, true, shift);
            return;
        }
        if vk == VK_END as usize {
            move_caret_home_end(true, true, shift);
            return;
        }
        if vk == VK_LEFT as usize {
            move_caret_horizontal(-1, true, shift);
            return;
        }
        if vk == VK_RIGHT as usize {
            move_caret_horizontal(1, true, shift);
            return;
        }
        return;
    }
    match vk {
        v if v == VK_ESCAPE as usize => crate::ui_exit_editing(),
        v if v == VK_TAB as usize => handle_tab(shift),
        v if v == VK_BACK as usize => handle_backspace(),
        v if v == VK_DELETE as usize => handle_delete(),
        v if v == VK_LEFT as usize => move_caret_horizontal(-1, false, shift),
        v if v == VK_RIGHT as usize => move_caret_horizontal(1, false, shift),
        v if v == VK_UP as usize => move_caret_vertical(-1, shift),
        v if v == VK_DOWN as usize => move_caret_vertical(1, shift),
        v if v == VK_HOME as usize => move_caret_home_end(false, false, shift),
        v if v == VK_END as usize => move_caret_home_end(true, false, shift),
        v if v == VK_PRIOR as usize => scroll_page(-1),
        v if v == VK_NEXT as usize => scroll_page(1),
        _ => {}
    }
}

fn handle_char_input(wp: WPARAM) {
    if wp == 13 {
        // Enter arrives as WM_CHAR 13 via TranslateMessage; with an IME it can
        // also be the only message we receive. Handling it here covers both.
        handle_enter();
        return;
    }
    if wp < 32 || wp == 127 {
        return;
    }
    let ch = wp as u16;
    if is_high_surrogate(ch) {
        ed().pending_high = ch;
        return;
    }
    if is_low_surrogate(ch) && ed().pending_high != 0 {
        let pair = [ed().pending_high, ch];
        ed().pending_high = 0;
        insert_text_input(&pair);
        return;
    }
    ed().pending_high = 0;
    insert_text_input(&[ch]);
}

fn handle_ime_composition(hwnd: HWND, lp: LPARAM) {
    if (lp & (GCS_RESULTSTR as isize)) != 0 {
        ed().whole_selected = false;
    }
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.is_null() {
            return;
        }
        if (lp & (GCS_RESULTSTR as isize)) != 0 {
            let bytes = ImmGetCompositionStringW(himc, GCS_RESULTSTR, std::ptr::null_mut(), 0);
            if bytes > 0 {
                let mut res = vec![0u16; (bytes as usize) / 2];
                ImmGetCompositionStringW(
                    himc,
                    GCS_RESULTSTR,
                    res.as_mut_ptr() as *mut core::ffi::c_void,
                    bytes as u32,
                );
                ed().comp_text.clear();
                ed().pending_high = 0;
                insert_text_input(&res);
            }
        } else if (lp & (GCS_COMPSTR as isize)) != 0 {
            let bytes = ImmGetCompositionStringW(himc, GCS_COMPSTR, std::ptr::null_mut(), 0);
            if bytes > 0 {
                let mut comp = vec![0u16; (bytes as usize) / 2];
                ImmGetCompositionStringW(
                    himc,
                    GCS_COMPSTR,
                    comp.as_mut_ptr() as *mut core::ffi::c_void,
                    bytes as u32,
                );
                ed().comp_text = comp;
            } else {
                ed().comp_text.clear();
            }
            ensure_caret_visible();
            position_ime();
            invalidate_editor();
        }
        ImmReleaseContext(hwnd, himc);
    }
}

fn editor_show_context_menu(hwnd: HWND, screen_pt: POINT) {
    let mut pt = screen_pt;
    unsafe {
        ScreenToClient(hwnd, &mut pt);
    }
    let h = hit_test(pt.x, pt.y);
    if ed().target == TARGET_NONE && (h.kind == 4 || h.kind == 5) {
        ed().selected_block = true;
        ed().cur = h.block;
    } else if ed().target == TARGET_NONE
        && h.kind == 2
        && h.block < ed().doc.blocks.len()
        && ed().doc.blocks[h.block].block_type != BlockType::Image
    {
        focus_block_impl(h.block, h.pos);
    }
    let menu = unsafe { CreatePopupMenu() };
    let has_sel = !selected_plain_text().is_empty();
    let can_cut = has_sel && !ed().whole_selected;
    let inline_ok = inline_target_ok();
    let can_del = ed().cur < ed().doc.blocks.len()
        && (ed().target == TARGET_CELL
            || ed().target == TARGET_NONE
            || editable_type(ed().doc.blocks[ed().cur].block_type));
    unsafe {
        let sel_flags = if has_sel { 0 } else { MF_GRAYED };
        let cut_flags = if can_cut { 0 } else { MF_GRAYED };
        append_menu_str(menu, MF_STRING | cut_flags, 1001, "Cut");
        append_menu_str(menu, MF_STRING | sel_flags, 1002, "Copy");
        append_menu_str(menu, MF_STRING, 1003, "Paste");
        append_menu_str(menu, MF_STRING, 1004, "Select All");
        append_menu_str(menu, MF_STRING, 1013, "Copy Entire Note");
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        let in_flags = if inline_ok || ed().doc_sel.is_some() { 0 } else { MF_GRAYED };
        append_menu_str(menu, MF_STRING | in_flags, 1008, "Bold");
        append_menu_str(menu, MF_STRING | in_flags, 1009, "Italic");
        append_menu_str(menu, MF_STRING | in_flags, 1010, "Strikethrough");
        append_menu_str(menu, MF_STRING | in_flags, 1050, "Text Color…");
        append_menu_str(menu, MF_STRING | in_flags, 1051, "Background Color…");
        let size_menu = CreatePopupMenu();
        append_menu_str(size_menu, MF_STRING, 1020, "Default Size");
        for (i, &size) in crate::FONT_SIZE_OPTIONS.iter().enumerate() {
            append_menu_str(size_menu, MF_STRING, 1021 + i, &format!("{} px", size));
        }
        AppendMenuW(
            menu,
            MF_POPUP | in_flags,
            size_menu as usize,
            utf8_to_wide("Font Size").as_ptr(),
        );
        append_menu_str(menu, MF_STRING | in_flags, 1011, "Inline Code");
        append_menu_str(menu, MF_STRING | in_flags, 1012, "Add Link");
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        append_menu_str(menu, MF_STRING, 1005, "Undo");
        append_menu_str(menu, MF_STRING, 1006, "Redo");
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        let del_flags = if can_del { 0 } else { MF_GRAYED };
        append_menu_str(menu, MF_STRING | del_flags, 1007, "Delete Block");
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
            screen_pt.x,
            screen_pt.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(size_menu);
        DestroyMenu(menu);
        match cmd {
            1001 => do_cut(),
            1002 => do_copy(),
            1003 => do_paste(),
            1004 => {
                select_all_current_or_note();
                invalidate_editor();
            }
            1013 => copy_whole_note(),
            1005 => do_undo(),
            1006 => do_redo(),
            1007 => {
                let cur = ed().cur;
                if cur < ed().doc.blocks.len() {
                    if ed().target == TARGET_NONE && ed().selected_block {
                        remove_block_and_focus_neighbor(cur);
                    } else if ed().target == TARGET_CELL {
                        remove_block_and_focus_neighbor(cur);
                    } else if ed().target == TARGET_BLOCK {
                        if is_nontext_block(ed().doc.blocks[cur].block_type) {
                            remove_block_and_focus_neighbor(cur);
                        } else {
                            ed().doc.set_text(cur, "");
                            crate::ui_mark_dirty();
                        }
                    }
                }
            }
            1008 => toggle_char_style("bold"),
            1009 => toggle_char_style("italic"),
            1010 => toggle_char_style("strike"),
            1011 => toggle_char_style("code"),
            1012 => prompt_link_op(),
            1020 => set_selection_font_size(0),
            n if n >= 1021 && n < 1021 + crate::FONT_SIZE_OPTIONS.len() as i32 => {
                set_selection_font_size(crate::FONT_SIZE_OPTIONS[(n - 1021) as usize]);
            }
            1050 => {
                match crate::ui_color_dialog::pick_color(
                    "Text Color",
                    crate::ui_color_dialog::TEXT_COLOR_PALETTE,
                ) {
                    Some(Some(c)) => set_selection_text_color(c),
                    Some(None) => set_selection_text_color(0),
                    None => {}
                }
            }
            1051 => {
                match crate::ui_color_dialog::pick_color(
                    "Background Color",
                    crate::ui_color_dialog::BG_COLOR_PALETTE,
                ) {
                    Some(Some(c)) => set_selection_bg_color(c),
                    Some(None) => set_selection_bg_color(0),
                    None => {}
                }
            }
            _ => {}
        }
    }
    invalidate_editor();
}

#[no_mangle]
pub unsafe extern "system" fn BlockEditorWndProc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            SetTimer(hwnd, 2, 530, None);
            return 0;
        }
        WM_DESTROY => {
            KillTimer(hwnd, 2);
            KillTimer(hwnd, 3);
            return 0;
        }
        WM_ERASEBKGND => {
            return 1;
        }
        WM_SIZE => {
            let win_w = (lp as usize & 0xffff) as i32;
            let win_h = ((lp as usize >> 16) & 0xffff) as i32;
            ed().win_w = win_w;
            ed().win_h = win_h;
            if win_w > 0 {
                update_content_metrics(win_w);
            }
            let ms = max_scroll();
            let clamped = ed().scroll_y.max(0).min(ms);
            editor_scroll_snap(clamped);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            return 0;
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = crate::ui::zero_rect();
            GetClientRect(hwnd, &mut rc);
            let w = std::cmp::max(1, rc.right);
            let h = std::cmp::max(1, rc.bottom);
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old = SelectObject(mem, bmp);
            paint_editor(hwnd, mem);
            BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_TIMER => {
            if wp == 2 {
                if ed().focused && ed().target != TARGET_NONE {
                    ed().caret_visible = !ed().caret_visible;
                    let cg = caret_screen_rect();
                    if cg.ok {
                        let rc = RECT {
                            left: cg.x as i32 - 4,
                            top: cg.y as i32 - 2,
                            right: cg.x as i32 + 8,
                            bottom: (cg.y + cg.h) as i32 + 2,
                        };
                        InvalidateRect(hwnd, &rc, 1);
                    }
                }
                return 0;
            }
            if wp == 3 {
                let now = editor_now_ms();
                let mut any = false;
                let mut need_paint = false;
                if ed().done_anim.anim.active {
                    ed().done_anim.get(now);
                    need_paint = true;
                    if ed().done_anim.anim.active {
                        any = true;
                    }
                }
                if ed().scroll_anim.active {
                    let v = ed().scroll_anim.get(now);
                    let ms = max_scroll().max(0);
                    let maxf = ms as f32;
                    if ed().scroll_anim.target > maxf {
                        ed().scroll_anim.target = maxf;
                    }
                    let iv = (v.round() as i32).max(0).min(ms);
                    if iv != ed().scroll_y {
                        ed().scroll_y = iv;
                        need_paint = true;
                    }
                    if ed().scroll_anim.active {
                        any = true;
                    }
                }
                if need_paint {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                if !any {
                    KillTimer(hwnd, 3);
                    ed().anim_timer_on = false;
                }
                return 0;
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_SETFOCUS => {
            ed().focused = true;
            ed().caret_visible = true;
            InvalidateRect(hwnd, std::ptr::null(), 0);
            return 0;
        }
        WM_KILLFOCUS => {
            {
                let e = ed();
                e.focused = false;
                e.comp_text.clear();
                e.pending_high = 0;
                e.drag_selecting = false;
                e.dragging_scroll = false;
            }
            InvalidateRect(hwnd, std::ptr::null(), 0);
            return 0;
        }
        WM_GETDLGCODE => {
            return (DLGC_WANTALLKEYS | DLGC_WANTCHARS | DLGC_WANTARROWS | DLGC_WANTTAB) as LRESULT;
        }
        WM_LBUTTONDOWN => {
            editor_on_lbutton_down(hwnd, get_x_lparam(lp), get_y_lparam(lp));
            return 0;
        }
        WM_LBUTTONDBLCLK => {
            editor_on_lbutton_dblclk(hwnd, get_x_lparam(lp), get_y_lparam(lp));
            return 0;
        }
        WM_LBUTTONUP => {
            editor_on_lbutton_up(hwnd);
            return 0;
        }
        WM_MOUSEMOVE => {
            editor_on_mouse_move(hwnd, get_x_lparam(lp), get_y_lparam(lp));
            return 0;
        }
        WM_MOUSELEAVE => {
            ed().tracking_mouse = false;
            if ed().mini_toolbar_hover != 0 {
                ed().mini_toolbar_hover = 0;
                invalidate_editor();
            }
            editor_set_hover_done(false);
            return 0;
        }
        WM_MOUSEWHEEL => {
            editor_on_mousewheel(get_wheel_delta_wparam(wp));
            return 0;
        }
        WM_CAPTURECHANGED => {
            ed().drag_selecting = false;
            ed().dragging_scroll = false;
            return 0;
        }
        WM_KEYDOWN => {
            if wp == VK_PROCESSKEY as usize {
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            handle_keydown(wp);
            return 0;
        }
        WM_KEYUP => {
            return 0;
        }
        WM_CHAR => {
            handle_char_input(wp);
            return 0;
        }
        WM_IME_STARTCOMPOSITION => {
            ed().comp_text.clear();
            position_ime();
            return 0;
        }
        WM_IME_COMPOSITION => {
            handle_ime_composition(hwnd, lp);
            return 0;
        }
        WM_IME_ENDCOMPOSITION => {
            ed().comp_text.clear();
            InvalidateRect(hwnd, std::ptr::null(), 0);
            return 0;
        }
        WM_CONTEXTMENU => {
            let mut pt = POINT { x: 0, y: 0 };
            if lp == -1 {
                let cg = caret_screen_rect();
                pt.x = if cg.ok { cg.x as i32 } else { 0 };
                pt.y = if cg.ok { cg.y as i32 } else { 0 };
                ClientToScreen(hwnd, &mut pt);
            } else {
                pt.x = get_x_lparam(lp);
                pt.y = get_y_lparam(lp);
            }
            editor_show_context_menu(hwnd, pt);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

// ---------------------------------------------------------------------------
// Exported editor API (called from main.cpp)
// ---------------------------------------------------------------------------

pub fn block_editor_open(body: &str, focus_title: bool, select_all_title: bool) {
    {
        let e = ed();
        e.doc = BlockDocument::from_markdown(body);
        if e.doc.blocks.is_empty() {
            e.doc.insert_block(0, BlockType::Paragraph, "");
        }
        e.doc.clear_history();
        e.target = TARGET_NONE;
        e.selected_block = false;
        e.whole_selected = false;
        e.doc_sel = None;
        e.drag_origin = DocPoint::default();
        e.cur = 0;
        e.cell_row = -1;
        e.cell_col = 0;
        e.anchor = 0;
        e.caret = 0;
        e.scroll_y = 0;
        e.scroll_anim.snap(0.0);
        e.done_anim.snap(0.0);
        e.hover_done = false;
        e.comp_text.clear();
        e.pending_high = 0;
        e.drag_selecting = false;
        e.dragging_scroll = false;
        e.title_width_key = -1;
        e.layouts = vec![BlockLayout::new(); e.doc.blocks.len()];
        e.layout_dir_id += 1;
    }
    let w = if ed().win_w > 0 {
        ed().win_w
    } else {
        g().editor_w
    };
    update_content_metrics(w);
    let hwnd = g().hwnd_editor;
    if !hwnd.is_null() {
        unsafe {
            SetFocus(hwnd);
        }
    }
    if focus_title {
        focus_title_impl(select_all_title);
    }
    if !hwnd.is_null() {
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

pub fn block_editor_reload(body: &str) {
    let e = ed();
    e.doc = BlockDocument::from_markdown(body);
    if e.doc.blocks.is_empty() {
        e.doc.insert_block(0, BlockType::Paragraph, "");
    }
    e.doc.clear_history();
    e.target = TARGET_NONE;
    e.selected_block = false;
    e.whole_selected = false;
    e.cur = 0;
    e.cell_row = -1;
    e.cell_col = 0;
    e.anchor = 0;
    e.caret = 0;
    e.comp_text.clear();
    e.pending_high = 0;
    e.drag_selecting = false;
    e.dragging_scroll = false;
    e.title_width_key = -1;
    e.layouts = vec![BlockLayout::new(); e.doc.blocks.len()];
    e.layout_dir_id += 1;
    let hwnd = g().hwnd_editor;
    if !hwnd.is_null() {
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

pub fn block_editor_export() -> String {
    sync_buf_to_doc();
    ed().doc.to_markdown()
}

pub fn block_editor_exec(cmd: &str, arg: &str) {
    let c = lower_ascii(&trim_ascii(cmd));
    if c == "bold" || c == "italic" {
        toggle_char_style(&c);
        return;
    }
    if c == "strike" || c == "strikethrough" {
        toggle_char_style("strike");
        return;
    }
    if matches!(c.as_str(), "code" | "inlinecode" | "inline_code" | "code_inline") {
        toggle_char_style("code");
        return;
    }
    if c == "link" {
        prompt_link_op();
        return;
    }
    if matches!(c.as_str(), "fontsize" | "font_size" | "size") {
        set_selection_font_size(trim_ascii(arg).parse::<i32>().unwrap_or(0));
        return;
    }
    if matches!(c.as_str(), "textcolor" | "text_color" | "color") {
        set_selection_text_color(parse_hex_color(arg));
        return;
    }
    if matches!(c.as_str(), "bgcolor" | "bg_color" | "backgroundcolor" | "background_color") {
        set_selection_bg_color(parse_hex_color(arg));
        return;
    }
    if c == "undo" {
        do_undo();
        return;
    }
    if c == "redo" {
        do_redo();
        return;
    }
    if c == "insert" || c == "insertblock" {
        if let Some(t) = type_from_name(arg) {
            insert_block_op(t);
        }
        return;
    }
    if c == "convert" {
        if let Some(t) = type_from_name(arg) {
            convert_to_op(t);
        }
        return;
    }
    if let Some(t) = type_from_name(&c) {
        convert_to_op(t);
    }
}

pub fn block_editor_insert_image(src: &str, alt: &str) {
    insert_image_op(src, alt);
}

pub fn block_editor_focus_title(select_all: bool) {
    let hwnd = g().hwnd_editor;
    if !hwnd.is_null() {
        unsafe {
            SetFocus(hwnd);
        }
    }
    focus_title_impl(select_all);
}

pub fn block_editor_focus_body_end() {
    let hwnd = g().hwnd_editor;
    if !hwnd.is_null() {
        unsafe {
            SetFocus(hwnd);
        }
    }
    focus_end_of_doc();
}

pub fn block_editor_focus_body_line(nonblank_line: usize) {
    if ed().doc.blocks.is_empty() {
        return;
    }
    let hwnd = g().hwnd_editor;
    if !hwnd.is_null() {
        unsafe {
            SetFocus(hwnd);
        }
    }
    let idx = nonblank_line.min(ed().doc.blocks.len() - 1);
    let t = ed().doc.blocks[idx].block_type;
    if t == BlockType::Table {
        focus_cell_impl(idx, -1, 0, 1000000);
    } else if t == BlockType::Divider {
        sync_buf_to_doc();
        let e = ed();
        e.target = TARGET_NONE;
        e.selected_block = true;
        e.cur = idx;
        invalidate_editor();
    } else {
        focus_block_impl(idx, 1000000);
    }
}

pub fn block_editor_invalidate() {
    invalidate_editor();
}

pub fn block_editor_set_bounds() {
    let hwnd = g().hwnd_editor;
    if hwnd.is_null() {
        return;
    }
    let y = S(52);
    let h = (g().H - y).max(1);
    unsafe {
        MoveWindow(hwnd, g().editor_x, y, g().editor_w.max(1), h, 1);
    }
}
