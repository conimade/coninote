#![allow(non_snake_case, dead_code, clippy::all, unused_imports)]
//! Preview pane painting and interaction (ported from windows/src/ui_preview.cpp).

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EndPaint,
    InvalidateRect, ScreenToClient, SelectObject, HDC, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, GetCursorPos, LoadCursorW, SetCursor, IDC_HAND, IDC_IBEAM, HTCLIENT,
    WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SIZE,
};

use crate::gdi::{
    font_height, Color, Font, Graphics, Image, Pen, RectF, SolidBrush, StringFormat, ALIGN_CENTER,
    FORMAT_FLAGS_MEASURE_TRAILING_SPACES, FORMAT_FLAGS_NO_WRAP, HOTKEY_PREFIX_NONE, LINE_CAP_ROUND,
    PIXEL_OFFSET_HALF, SMOOTHING_ANTIALIAS, TEXT_RENDERING_CLEARTYPE,
};
use crate::anim::transition_progress;
use crate::ui::{col, fonts, g, zero_rect, PreviewHit, TitleBody, ICON_LOCK, ICON_NOTE};
use crate::ui_common::{
    draw_icon, draw_text, fill_round, macos_timestamp, split_lines, split_note, stroke_round, text_w,
    to_rect, trim_ascii, S, SF,
};

const WHEEL_DELTA: i32 = 120;

const RF_BOLD: i32 = 1;
const RF_ITALIC: i32 = 2;
const RF_UNDERLINE: i32 = 4;
const RF_STRIKE: i32 = 8;
const RF_CODE: i32 = 16;
const RF_MATH: i32 = 32;
const RF_LINK: i32 = 64;

struct Run {
    text: String,
    flags: i32,
    color: u32,
    bg: u32,
    font_size: i32,
}

fn flush_run(runs: &mut Vec<Run>, cur: &mut String, flags: i32) {
    if !cur.is_empty() {
        runs.push(Run {
            text: std::mem::take(cur),
            flags,
            color: 0,
            bg: 0,
            font_size: 0,
        });
    }
}

fn push_link_run(runs: &mut Vec<Run>, text: String, flags: i32) {
    runs.push(Run { text, flags, color: 0, bg: 0, font_size: 0 });
}

fn valid_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(|c| c.is_ascii_hexdigit())
}

/// Parse an inline style tag at `i`: `[color=#RRGGBB]`, `[bg=#RRGGBB]`, `[size=N]`.
fn parse_style_tag(s: &[char], i: usize) -> Option<(&'static str, u32, i32, usize)> {
    let rest: String = s[i..].iter().take(32).collect();
    let (tag, prefix_len) = if rest.starts_with("[color=") {
        ("color", "[color=".len())
    } else if rest.starts_with("[bg=") {
        ("bg", "[bg=".len())
    } else if rest.starts_with("[size=") {
        ("size", "[size=".len())
    } else {
        return None;
    };
    let raw = rest.get(prefix_len..)?;
    let close = raw.find(']')?;
    let value = &raw[..close];
    let (color, size) = if tag == "size" {
        let n: i32 = value.parse().ok()?;
        if !(8..=96).contains(&n) {
            return None;
        }
        (0, n)
    } else {
        if !valid_hex_color(value) {
            return None;
        }
        let v = u32::from_str_radix(&value[1..], 16).ok()?;
        (0xFF00_0000 | v, 0)
    };
    Some((tag, color, size, i + prefix_len + close + 1))
}

fn is_tag_start(s: &[char], i: usize) -> bool {
    coninote_core::is_tag_boundary(if i == 0 { None } else { Some(s[i - 1]) })
}

fn parse_inline(text8: &str) -> Vec<Run> {
    let s: Vec<char> = text8.chars().collect();
    let n = s.len();
    let mut runs: Vec<Run> = Vec::new();
    let mut flags: i32 = 0;
    let mut cur = String::new();
    let mut i = 0usize;
    while i < n {
        let c = s[i];
        if c == '\\' && i + 1 < n {
            cur.push(s[i + 1]);
            i += 2;
            continue;
        }
        if c == '*' && i + 1 < n && s[i + 1] == '*' {
            flush_run(&mut runs, &mut cur, flags);
            flags ^= RF_BOLD;
            i += 2;
            continue;
        }
        if c == '*' && (i + 1 >= n || s[i + 1] != '*') {
            flush_run(&mut runs, &mut cur, flags);
            flags ^= RF_ITALIC;
            i += 1;
            continue;
        }
        if c == '~' && i + 1 < n && s[i + 1] == '~' {
            flush_run(&mut runs, &mut cur, flags);
            flags ^= RF_STRIKE;
            i += 2;
            continue;
        }
        if c == '+' && i + 1 < n && s[i + 1] == '+' {
            flush_run(&mut runs, &mut cur, flags);
            flags ^= RF_UNDERLINE;
            i += 2;
            continue;
        }
        if c == '`' {
            flush_run(&mut runs, &mut cur, flags);
            flags ^= RF_CODE;
            i += 1;
            continue;
        }
        if c == '$' {
            let mut e: Option<usize> = None;
            let mut p = i + 1;
            while p < n {
                if s[p] == '$' {
                    e = Some(p);
                    break;
                }
                p += 1;
            }
            if let Some(e) = e {
                if e > i + 1 {
                    flush_run(&mut runs, &mut cur, flags);
                    let inner: String = s[i + 1..e].iter().collect();
                    push_link_run(&mut runs, coninote_core::pretty_latex(&inner), flags | RF_MATH);
                    i = e + 1;
                    continue;
                }
            }
        }
        if c == '[' {
            if let Some((tag, color, size, after)) = parse_style_tag(&s, i) {
                let close_tag = format!("[/{}]", tag);
                let tail: String = s[after..].iter().collect();
                if let Some(rel) = tail.find(&close_tag) {
                    flush_run(&mut runs, &mut cur, flags);
                    let inner: String = s[after..after + rel].iter().collect();
                    let mut inner_runs = parse_inline(&inner);
                    for r in &mut inner_runs {
                        match tag {
                            "color" => r.color = color,
                            "bg" => r.bg = color,
                            "size" => r.font_size = size,
                            _ => {}
                        }
                    }
                    runs.extend(inner_runs);
                    i = after + rel + close_tag.len();
                    continue;
                }
            }
        }
        if c == '[' && i + 1 < n && s[i + 1] == '[' {
            let mut e: Option<usize> = None;
            let mut p = i + 2;
            while p + 1 < n {
                if s[p] == ']' && s[p + 1] == ']' {
                    e = Some(p);
                    break;
                }
                p += 1;
            }
            if let Some(e) = e {
                flush_run(&mut runs, &mut cur, flags);
                let text: String = s[i + 2..e].iter().collect();
                push_link_run(&mut runs, text, RF_LINK);
                i = e + 2;
                continue;
            }
        }
        if c == '[' {
            let mut mid: Option<usize> = None;
            let mut p = i + 1;
            while p + 1 < n {
                if s[p] == ']' && s[p + 1] == '(' {
                    mid = Some(p);
                    break;
                }
                p += 1;
            }
            if let Some(mid) = mid {
                let mut e: Option<usize> = None;
                let mut q = mid + 2;
                while q < n {
                    if s[q] == ')' {
                        e = Some(q);
                        break;
                    }
                    q += 1;
                }
                if let Some(e) = e {
                    flush_run(&mut runs, &mut cur, flags);
                    let text: String = s[i + 1..mid].iter().collect();
                    push_link_run(&mut runs, text, RF_LINK);
                    i = e + 1;
                    continue;
                }
            }
        }
        if c == '#' && is_tag_start(&s, i) {
            let mut e = i + 1;
            while e < n && coninote_core::is_tag_char(s[e]) {
                e += 1;
            }
            if e > i + 1 {
                flush_run(&mut runs, &mut cur, flags);
                let text: String = s[i..e].iter().collect();
                push_link_run(&mut runs, text, RF_LINK);
                i = e;
                continue;
            }
        }
        cur.push(c);
        i += 1;
    }
    flush_run(&mut runs, &mut cur, flags);
    runs
}

fn font_for(flags: i32, base: Font, heading: bool, size: i32) -> Font {
    let f = fonts();
    if size > 0 {
        let kind: u8 = if (flags & RF_MATH) != 0 {
            3
        } else if (flags & RF_CODE) != 0 {
            2
        } else if heading {
            1
        } else {
            0
        };
        let style = if heading {
            if flags & (RF_BOLD | RF_ITALIC) != 0 {
                crate::gdi::FONT_STYLE_BOLD_ITALIC
            } else {
                crate::gdi::FONT_STYLE_REGULAR
            }
        } else {
            let bold = flags & RF_BOLD != 0;
            let italic = flags & RF_ITALIC != 0;
            if bold && italic {
                crate::gdi::FONT_STYLE_BOLD_ITALIC
            } else if bold {
                crate::gdi::FONT_STYLE_BOLD
            } else if italic {
                crate::gdi::FONT_STYLE_ITALIC
            } else {
                crate::gdi::FONT_STYLE_REGULAR
            }
        };
        let sf = crate::ui_common::sized_font(kind, size, style);
        if !sf.is_null() {
            return sf;
        }
    }
    if (flags & RF_MATH) != 0 {
        return f.math;
    }
    if (flags & RF_CODE) != 0 {
        return f.mono;
    }
    if heading {
        return if !base.is_null() { base } else { f.body };
    }
    if (flags & RF_BOLD) != 0 && (flags & RF_ITALIC) != 0 {
        return f.body_bi;
    }
    if (flags & RF_BOLD) != 0 {
        return f.body_b;
    }
    if (flags & RF_ITALIC) != 0 {
        return f.body_i;
    }
    f.body
}

struct Tok {
    s: String,
    flags: i32,
    color: u32,
    bg: u32,
    font_size: i32,
    space: bool,
}

fn draw_rich(gr: &Graphics, runs: &[Run], x0: f32, mut y: f32, maxw: f32, base: Font, color: Color, line_h: f32, heading: bool) -> f32 {
    let mut toks: Vec<Tok> = Vec::new();
    let mut max_size = 0i32;
    for r in runs {
        max_size = max_size.max(r.font_size);
        let mut cur = String::new();
        let push = |toks: &mut Vec<Tok>, s: String, space: bool, r: &Run| {
            if !s.is_empty() {
                toks.push(Tok {
                    s,
                    flags: r.flags,
                    color: r.color,
                    bg: r.bg,
                    font_size: r.font_size,
                    space,
                });
            }
        };
        for c in r.text.chars() {
            if c.is_whitespace() {
                push(&mut toks, std::mem::take(&mut cur), false, r);
                push(&mut toks, " ".to_string(), true, r);
            } else {
                cur.push(c);
            }
        }
        push(&mut toks, cur, false, r);
    }
    if toks.is_empty() {
        return y;
    }
    let lh = if max_size > 0 {
        line_h.max(crate::ui_common::SF(max_size as f32 * 1.45 + 6.0))
    } else {
        line_h
    };
    let mut x = x0;
    let fmt = StringFormat::new();
    fmt.set_flags(FORMAT_FLAGS_NO_WRAP | FORMAT_FLAGS_MEASURE_TRAILING_SPACES);
    fmt.set_hotkey_prefix(HOTKEY_PREFIX_NONE);
    for t in &toks {
        let mut f = if t.space {
            if t.font_size > 0 {
                font_for(t.flags, base, heading, t.font_size)
            } else if heading {
                base
            } else {
                fonts().body
            }
        } else {
            font_for(t.flags, base, heading, t.font_size)
        };
        if f.is_null() {
            f = fonts().body;
        }
        let tw = text_w(gr, &t.s, f);
        if !t.space && x > x0 + 0.5 && x + tw > x0 + maxw + 0.5 {
            x = x0;
            y += lh;
        }
        let tc = if t.color != 0 {
            Color(t.color)
        } else if (t.flags & RF_LINK) != 0 {
            col::GOLD
        } else {
            color
        };
        let br = SolidBrush::new(tc);
        let fh = font_height(f, gr);
        if t.bg != 0 {
            fill_round(
                gr,
                &RectF::new(x - SF(1.0), y + SF(2.0), tw + SF(2.0), fh.max(lh - SF(4.0))),
                SF(3.0),
                Color(t.bg),
            );
        } else if !t.space && (t.flags & RF_CODE) != 0 {
            fill_round(
                gr,
                &RectF::new(x - SF(2.0), y + SF(2.0), tw + SF(4.0), fh - SF(3.0)),
                SF(3.0),
                col::CODE_BG,
            );
        }
        if !t.space {
            gr.draw_string(&t.s, f, &RectF::new(x, y, 0.0, 0.0), &fmt, &br);
            if (t.flags & RF_UNDERLINE) != 0 {
                let pen = Pen::new(tc, SF(1.0));
                gr.draw_line(&pen, x, y + fh * 0.86, x + tw, y + fh * 0.86);
            }
            if (t.flags & RF_STRIKE) != 0 {
                let pen = Pen::new(tc, SF(1.0));
                gr.draw_line(&pen, x, y + fh * 0.56, x + tw, y + fh * 0.56);
            }
        }
        x += tw;
    }
    y + lh
}

fn draw_rich_text(gr: &Graphics, text8: &str, x0: f32, y: f32, maxw: f32, base: Font, color: Color, line_h: f32, heading: bool) -> f32 {
    let runs = parse_inline(text8);
    draw_rich(gr, &runs, x0, y, maxw, base, color, line_h, heading)
}

struct PreviewHelper<'a> {
    gr: &'a Graphics,
    w: i32,
    h: i32,
    cx: i32,
    content_w: i32,
    body_line_h: f32,
    checkbox_idx: i32,
}

impl<'a> PreviewHelper<'a> {
    fn new(gr: &'a Graphics, w: i32, h: i32) -> PreviewHelper<'a> {
        PreviewHelper {
            gr,
            w,
            h,
            cx: 0,
            content_w: 0,
            body_line_h: 0.0,
            checkbox_idx: 0,
        }
    }

    fn add_hit(&mut self, kind: i32, value: i32, offset: usize, rc: &RectF) {
        let h = PreviewHit { kind, value, offset, rc: to_rect(rc) };
        g().preview_hits.push(h);
    }
}

fn point_in_rect(pt: &POINT, rc: &RECT) -> bool {
    pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
}

fn draw_transition_overlay(gr: &Graphics, w: i32, h: i32, nt: f32) {
    if nt < 0.999 {
        let alpha = ((1.0 - nt) * 255.0).round().clamp(0.0, 255.0) as u8;
        let ov = SolidBrush::new(col::rgba(alpha, 255, 255, 255));
        gr.fill_rectangle(&ov, 0.0, 0.0, w as f32, h as f32);
    }
}

pub fn paint_preview(hwnd: HWND, hdc: HDC) {
    let mut client = zero_rect();
    unsafe {
        GetClientRect(hwnd, &mut client);
    }
    let w = std::cmp::max(1, client.right);
    let h = std::cmp::max(1, client.bottom);
    let gr = Graphics::from_hdc(hdc);
    gr.set_smoothing_mode(SMOOTHING_ANTIALIAS);
    gr.set_text_rendering_hint(TEXT_RENDERING_CLEARTYPE);
    gr.set_pixel_offset_mode(PIXEL_OFFSET_HALF);
    let white = SolidBrush::new(col::WHITE);
    gr.fill_rectangle(&white, 0.0, 0.0, w as f32, h as f32);
    g().preview_hits.clear();
    let now = unsafe { GetTickCount64() };
    let nt = transition_progress(g().note_trans_start, g().note_trans_dur, now);
    let slide_y = SF(12.0) * (1.0 - nt);

    let note = {
        let st = g();
        st.engine.as_ref().and_then(|e| e.store().get_note(&st.note_id))
    };
    let note = match note {
        Some(n) => n,
        None => {
            let icon_r = RectF::new(w as f32 / 2.0 - SF(26.0), h as f32 * 0.34, SF(52.0), SF(52.0));
            draw_icon(&gr, ICON_NOTE, &icon_r, col::TEXT_DISABLED, 1.6);
            draw_text(
                &gr,
                "No Note Selected",
                fonts().title20,
                &RectF::new(0.0, h as f32 * 0.34 + SF(66.0), w as f32, SF(28.0)),
                col::TEXT,
                1,
                false,
                true,
            );
            draw_text(
                &gr,
                "Select a note or create a new one with the compose button.",
                fonts().ui13,
                &RectF::new(SF(20.0), h as f32 * 0.34 + SF(98.0), w as f32 - SF(40.0), SF(24.0)),
                col::TEXT2,
                1,
                true,
                true,
            );
            draw_transition_overlay(&gr, w, h, nt);
            drop(gr);
            unsafe { crate::blend_transition_snapshot(hdc, true, w, h); }
            return;
        }
    };

    let locked = note.locked && !g().unlocked.contains(&note.id);
    if locked {
        let icon_r = RectF::new(w as f32 / 2.0 - SF(24.0), h as f32 * 0.30, SF(48.0), SF(48.0));
        draw_icon(&gr, ICON_LOCK, &icon_r, col::TEXT2, 1.8);
        draw_text(
            &gr,
            "This note is locked",
            fonts().title20,
            &RectF::new(0.0, h as f32 * 0.30 + SF(62.0), w as f32, SF(28.0)),
            col::TEXT,
            1,
            false,
            true,
        );
        draw_text(
            &gr,
            "Enter the passcode to view or edit this note.",
            fonts().ui13,
            &RectF::new(SF(20.0), h as f32 * 0.30 + SF(94.0), w as f32 - SF(40.0), SF(22.0)),
            col::TEXT2,
            1,
            true,
            true,
        );
        let bw = SF(112.0);
        let bh = SF(34.0);
        let btn = RectF::new(w as f32 / 2.0 - bw / 2.0, h as f32 * 0.30 + SF(132.0), bw, bh);
        fill_round(&gr, &btn, bh / 2.0, col::GOLD);
        draw_text(&gr, "Unlock", fonts().semi13, &btn, col::WHITE, 1, false, true);
        let mut ph = PreviewHelper::new(&gr, w, h);
        ph.add_hit(4, 0, 0, &btn);
        draw_transition_overlay(&gr, w, h, nt);
        drop(ph);
        drop(gr);
        unsafe { crate::blend_transition_snapshot(hdc, true, w, h); }
        return;
    }

    let mut ph = PreviewHelper::new(&gr, w, h);
    ph.w = w;
    ph.h = h;
    ph.content_w = std::cmp::min(S(720), w - S(56));
    if ph.content_w < 120 {
        ph.content_w = std::cmp::max(120, w - S(24));
    }
    ph.cx = (w - ph.content_w) / 2;
    ph.body_line_h = {
        let measured = font_height(fonts().body, &gr) * 1.30;
        let min_h = SF(24.0);
        if min_h > measured { min_h } else { measured }
    };

    let mut top = S(14) as f32;
    let deleted = note.deleted;
    if deleted {
        let bh = S(46) as f32;
        let ban = SolidBrush::new(col::rgba(255, 255, 247, 224));
        gr.fill_rectangle(&ban, 0.0, 0.0, w as f32, bh);
        let hair = Pen::new(col::HAIR, SF(1.0));
        gr.draw_line(&hair, 0.0, bh - 0.5, w as f32, bh - 0.5);
        draw_text(
            &gr,
            "This note is in Recently Deleted.",
            fonts().semi13,
            &RectF::new(S(18) as f32, 0.0, w as f32 * 0.5, bh),
            col::TEXT,
            0,
            true,
            true,
        );
        let purge = "Delete Permanently";
        let restore = "Restore";
        let pw = text_w(&gr, purge, fonts().semi13);
        let rw = text_w(&gr, restore, fonts().semi13);
        let right = (w - S(18)) as f32;
        let purge_rc = RectF::new(right - pw - SF(12.0), 0.0, pw + SF(12.0), bh);
        let restore_rc = RectF::new(purge_rc.X - rw - SF(24.0), 0.0, rw + SF(12.0), bh);
        draw_text(&gr, restore, fonts().semi13, &restore_rc, col::GOLD, 0, false, true);
        draw_text(&gr, purge, fonts().semi13, &purge_rc, col::RED, 0, false, true);
        ph.add_hit(5, 0, 0, &restore_rc);
        ph.add_hit(6, 0, 0, &purge_rc);
        top = bh + S(12) as f32;
    }

    let clip_state = gr.save();
    gr.set_clip(&RectF::new(0.0, top, w as f32, h as f32 - top));

    let base_y = top - g().preview_scroll as f32;
    let mut y = base_y + slide_y;

    // centered macOS date header
    draw_text(
        &gr,
        &macos_timestamp(note.updated_at),
        fonts().date,
        &RectF::new(ph.cx as f32, y, ph.content_w as f32, SF(18.0)),
        col::TEXT3,
        1,
        false,
        false,
    );
    y += SF(25.0);

    let tb: TitleBody = split_note(&note);

    // large semibold title
    {
        let tw = tb.title.clone();
        let tsf = StringFormat::new();
        tsf.set_hotkey_prefix(HOTKEY_PREFIX_NONE);
        let layout = RectF::new(ph.cx as f32, y, ph.content_w as f32, 1000.0);
        let boxr = gr.measure_string(&tw, fonts().title24, &layout, &tsf);
        let th = if SF(32.0) > boxr.Height { SF(32.0) } else { boxr.Height };
        let ink = SolidBrush::new(col::TEXT);
        gr.draw_string(
            &tw,
            fonts().title24,
            &RectF::new(ph.cx as f32, y, ph.content_w as f32, th + SF(4.0)),
            &tsf,
            &ink,
        );
        ph.add_hit(2, 0, 0, &RectF::new(ph.cx as f32, y, ph.content_w as f32, th));
        y += th + SF(8.0);
    }

    let lines = split_lines(&tb.rest);
    let mut line_off: Vec<usize> = vec![0; lines.len()];
    {
        let mut off = 0usize;
        for k in 0..lines.len() {
            line_off[k] = off;
            off += lines[k].len() + 1;
        }
    }

    let mut i = 0usize;
    while i < lines.len() {
        let raw: &str = &lines[i];
        let t: String = trim_ascii(raw);

        if t.is_empty() {
            y += SF(9.0);
            i += 1;
            continue;
        }

        // Code fence
        if t.starts_with("```") {
            let mut code: Vec<String> = Vec::new();
            let mut j = i + 1;
            while j < lines.len() && !trim_ascii(&lines[j]).starts_with("```") {
                code.push(lines[j].clone());
                j += 1;
            }
            let lh = SF(19.0);
            let box_h = SF(20.0) + lh * std::cmp::max(1usize, code.len()) as f32;
            fill_round(
                &gr,
                &RectF::new(ph.cx as f32 - SF(12.0), y, (ph.content_w + S(24)) as f32, box_h),
                SF(10.0),
                col::CODE_BG,
            );
            for k in 0..code.len() {
                draw_text(
                    &gr,
                    &code[k],
                    fonts().mono,
                    &RectF::new(
                        ph.cx as f32,
                        y + SF(10.0) + lh * k as f32,
                        ph.content_w as f32,
                        lh,
                    ),
                    col::TEXT,
                    0,
                    false,
                    false,
                );
            }
            ph.add_hit(3, 0, line_off[i], &RectF::new(ph.cx as f32, y, ph.content_w as f32, box_h));
            y += box_h + SF(10.0);
            i = j + 1;
            continue;
        }

        // Display math block
        if t == "$$" {
            let mut ml: Vec<String> = Vec::new();
            let mut j = i + 1;
            while j < lines.len() && trim_ascii(&lines[j]) != "$$" {
                ml.push(lines[j].clone());
                j += 1;
            }
            if ml.is_empty() {
                ml.push("E = mc^2".to_string());
            }
            let lh = SF(30.0);
            let box_h = {
                let v = SF(24.0) + lh * ml.len() as f32;
                if v > SF(60.0) { v } else { SF(60.0) }
            };
            let card = RectF::new(ph.cx as f32 - SF(6.0), y, (ph.content_w + S(12)) as f32, box_h);
            fill_round(&gr, &card, SF(10.0), col::CODE_BG);
            for k in 0..ml.len() {
                let mw = coninote_core::pretty_latex(&ml[k]);
                let tr = RectF::new(card.X, y + SF(12.0) + lh * k as f32, card.Width, lh);
                let mb = SolidBrush::new(col::TEXT);
                let msf = StringFormat::new();
                msf.set_alignment(ALIGN_CENTER);
                msf.set_line_alignment(ALIGN_CENTER);
                msf.set_flags(FORMAT_FLAGS_NO_WRAP);
                msf.set_hotkey_prefix(HOTKEY_PREFIX_NONE);
                gr.draw_string(&mw, fonts().math, &tr, &msf, &mb);
            }
            ph.add_hit(3, 0, line_off[i], &RectF::new(ph.cx as f32, y, ph.content_w as f32, box_h));
            y += box_h + SF(12.0);
            let ni = if j < lines.len() {
                j
            } else if j > 0 {
                j - 1
            } else {
                0
            };
            i = ni + 1;
            continue;
        }

        // Horizontal rule
        if t == "---" || t == "***" || t == "___" {
            let hr = Pen::new(col::HAIR, SF(1.0));
            gr.draw_line(
                &hr,
                ph.cx as f32,
                y + SF(12.0),
                (ph.cx + ph.content_w) as f32,
                y + SF(12.0),
            );
            y += SF(26.0);
            i += 1;
            continue;
        }

        // Headings
        if t.as_bytes()[0] == b'#' {
            let tb_bytes = t.as_bytes();
            let mut level = 0usize;
            while level < tb_bytes.len() && tb_bytes[level] == b'#' {
                level += 1;
            }
            if level >= 1 && level <= 3 && level < tb_bytes.len() && tb_bytes[level] == b' ' {
                let hf = if level == 1 {
                    fonts().title24
                } else if level == 2 {
                    fonts().title20
                } else {
                    fonts().semi14
                };
                let lh = if level == 1 {
                    SF(34.0)
                } else if level == 2 {
                    SF(28.0)
                } else {
                    SF(23.0)
                };
                let ny = draw_rich_text(
                    &gr,
                    &t[level + 1..],
                    ph.cx as f32,
                    y,
                    ph.content_w as f32,
                    hf,
                    col::TEXT,
                    lh,
                    true,
                );
                ph.add_hit(3, 0, line_off[i], &RectF::new(ph.cx as f32, y, ph.content_w as f32, ny - y));
                y = ny + if level == 1 { SF(4.0) } else { SF(2.0) };
                i += 1;
                continue;
            }
        }

        // Checklists
        if t.starts_with("- [ ] ") || t.starts_with("- [x] ") || t.starts_with("- [X] ") {
            let checked = matches!(t.as_bytes()[3], b'x' | b'X');
            let cy = y + ph.body_line_h * 0.5;
            let rad = SF(8.5);
            let ccx = ph.cx as f32 + SF(11.0);
            let circ = RectF::new(ccx - rad, cy - rad, rad * 2.0, rad * 2.0);
            if checked {
                let gold = SolidBrush::new(col::GOLD);
                gr.fill_ellipse(&gold, circ.X, circ.Y, circ.Width, circ.Height);
                let wp = Pen::new(col::WHITE, SF(1.8));
                wp.set_start_cap(LINE_CAP_ROUND);
                wp.set_end_cap(LINE_CAP_ROUND);
                gr.draw_line(&wp, ccx - rad * 0.45, cy + rad * 0.02, ccx - rad * 0.1, cy + rad * 0.36);
                gr.draw_line(&wp, ccx - rad * 0.1, cy + rad * 0.36, ccx + rad * 0.5, cy - rad * 0.34);
            } else {
                let ring = Pen::new(col::rgba(255, 199, 199, 204), SF(1.5));
                gr.draw_ellipse(&ring, circ.X, circ.Y, circ.Width, circ.Height);
            }
            ph.add_hit(
                1,
                ph.checkbox_idx,
                line_off[i],
                &RectF::new(ph.cx as f32 - SF(2.0), y, SF(28.0), ph.body_line_h),
            );
            ph.checkbox_idx += 1;
            let text_color = if checked { col::TEXT2 } else { col::TEXT };
            let ny = draw_rich_text(
                &gr,
                &t[6..],
                ph.cx as f32 + SF(30.0),
                y,
                ph.content_w as f32 - SF(30.0),
                fonts().body,
                text_color,
                ph.body_line_h,
                false,
            );
            y = ny;
            i += 1;
            continue;
        }

        // Bulleted list
        if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
            draw_text(
                &gr,
                "\u{2022}",
                fonts().body,
                &RectF::new(ph.cx as f32 + SF(6.0), y, SF(18.0), ph.body_line_h),
                col::TEXT,
                1,
                false,
                false,
            );
            let ny = draw_rich_text(
                &gr,
                &t[2..],
                ph.cx as f32 + SF(24.0),
                y,
                ph.content_w as f32 - SF(24.0),
                fonts().body,
                col::TEXT,
                ph.body_line_h,
                false,
            );
            ph.add_hit(3, 0, line_off[i], &RectF::new(ph.cx as f32, y, ph.content_w as f32, ny - y));
            y = ny;
            i += 1;
            continue;
        }

        // Numbered list
        {
            let bs = t.as_bytes();
            let mut q = 0usize;
            while q < bs.len() && bs[q].is_ascii_digit() {
                q += 1;
            }
            if q > 0 && q + 1 < bs.len() && bs[q] == b'.' && bs[q + 1] == b' ' {
                draw_text(
                    &gr,
                    &t[..q + 1],
                    fonts().body,
                    &RectF::new(ph.cx as f32 + SF(6.0), y, SF(22.0), ph.body_line_h),
                    col::TEXT,
                    0,
                    false,
                    false,
                );
                let ny = draw_rich_text(
                    &gr,
                    &t[q + 2..],
                    ph.cx as f32 + SF(30.0),
                    y,
                    ph.content_w as f32 - SF(30.0),
                    fonts().body,
                    col::TEXT,
                    ph.body_line_h,
                    false,
                );
                ph.add_hit(3, 0, line_off[i], &RectF::new(ph.cx as f32, y, ph.content_w as f32, ny - y));
                y = ny;
                i += 1;
                continue;
            }
        }

        // Blockquote
        if t.starts_with("> ") {
            let ny = draw_rich_text(
                &gr,
                &t[2..],
                ph.cx as f32 + SF(16.0),
                y,
                ph.content_w as f32 - SF(16.0),
                fonts().body,
                col::TEXT2,
                ph.body_line_h,
                false,
            );
            let bar = SolidBrush::new(col::GOLD);
            let bar_h = {
                let v = ny - y - SF(9.0);
                if v > SF(10.0) { v } else { SF(10.0) }
            };
            gr.fill_rectangle(&bar, ph.cx as f32 + SF(2.0), y + SF(3.0), SF(3.0), bar_h);
            ph.add_hit(3, 0, line_off[i], &RectF::new(ph.cx as f32, y, ph.content_w as f32, ny - y));
            y = ny;
            i += 1;
            continue;
        }

        // Image
        if t.starts_with("![") {
            let rb = t[2..].find("](").map(|p| p + 2);
            let rp = rb.and_then(|rb| t[rb + 2..].find(')').map(|p| rb + 2 + p));
            if let (Some(rb), Some(rp)) = (rb, rp) {
                let path = t[rb + 2..rp].to_string();
                let mut filename = path.clone();
                if let Some(slash) = filename.rfind(|c| c == '/' || c == '\\') {
                    filename = filename[slash + 1..].to_string();
                }
                let att_dir = match g().engine.as_ref() {
                    Some(e) => e.store().attachments_dir(),
                    None => String::new(),
                };
                let wpath = format!("{}\\{}", att_dir, filename);
                let mut drawn = false;
                if let Some(img) = Image::load(&wpath) {
                    let iw = img.width();
                    let ih = img.height();
                    if iw > 0.0 && ih > 0.0 {
                        let mut sc = (ph.content_w as f32 / iw).min(SF(420.0) / ih);
                        if sc > 1.0 {
                            sc = 1.0;
                        }
                        let dw = iw * sc;
                        let dh = ih * sc;
                        let dr = RectF::new(
                            ph.cx as f32 + (ph.content_w as f32 - dw) * 0.5,
                            y,
                            dw,
                            dh,
                        );
                        gr.draw_image(&img, &dr);
                        y += dh + SF(12.0);
                        ph.add_hit(
                            3,
                            0,
                            line_off[i],
                            &RectF::new(ph.cx as f32, y - dh, ph.content_w as f32, dh),
                        );
                        drawn = true;
                    }
                }
                if !drawn {
                    let boxr = RectF::new(ph.cx as f32, y, ph.content_w as f32, SF(54.0));
                    fill_round(&gr, &boxr, SF(10.0), col::IMAGE_BG);
                    let label = format!("[image] {}", path);
                    draw_text(&gr, &label, fonts().ui13, &boxr, col::TEXT2, 1, true, true);
                    ph.add_hit(3, 0, line_off[i], &boxr);
                    y += SF(64.0);
                }
                i += 1;
                continue;
            }
        }

        // Table
        if t.as_bytes()[0] == b'|' {
            let mut table: Vec<Vec<String>> = Vec::new();
            let mut j = i;
            while j < lines.len() {
                let tt = trim_ascii(&lines[j]);
                if tt.is_empty() || tt.as_bytes()[0] != b'|' {
                    break;
                }
                let mut cells: Vec<String> = Vec::new();
                let mut cell = String::new();
                let mut p = 1usize;
                while p < tt.len() {
                    let b = tt.as_bytes()[p];
                    if b == b'|' {
                        cells.push(trim_ascii(&cell));
                        cell.clear();
                        p += 1;
                    } else {
                        let ch = tt[p..].chars().next().unwrap();
                        cell.push(ch);
                        p += ch.len_utf8();
                    }
                }
                if !cell.is_empty() {
                    cells.push(trim_ascii(&cell));
                }
                let mut sep = !cells.is_empty();
                for c in &cells {
                    let mut dash = !c.is_empty();
                    for ch in c.chars() {
                        if ch != '-' && ch != ':' && ch != ' ' {
                            dash = false;
                        }
                    }
                    if !dash {
                        sep = false;
                        break;
                    }
                }
                if !sep {
                    table.push(cells);
                }
                j += 1;
            }
            if !table.is_empty() {
                let mut ncols = 0usize;
                for r in &table {
                    ncols = std::cmp::max(ncols, r.len());
                }
                if ncols > 0 {
                    let mut cw: Vec<f32> = vec![SF(64.0); ncols];
                    for r in 0..table.len() {
                        let font = if r == 0 { fonts().semi13 } else { fonts().ui13 };
                        for c in 0..ncols.min(table[r].len()) {
                            let tw = text_w(&gr, &table[r][c], font);
                            let v = tw + SF(22.0);
                            if v > cw[c] {
                                cw[c] = v;
                            }
                        }
                    }
                    let mut total = 0.0f32;
                    for &v in &cw {
                        total += v;
                    }
                    let avail = ph.content_w as f32;
                    if total > avail {
                        let k = avail / total;
                        for v in cw.iter_mut() {
                            *v *= k;
                        }
                    }
                    let row_h = SF(31.0);
                    let mut tbl_w = 0.0f32;
                    for &v in &cw {
                        tbl_w += v;
                    }
                    let tbox = RectF::new(ph.cx as f32, y, tbl_w, row_h * table.len() as f32);
                    fill_round(&gr, &tbox, SF(9.0), col::WHITE);
                    let hdr = RectF::new(ph.cx as f32, y, tbl_w, row_h);
                    fill_round(&gr, &hdr, SF(9.0), col::CODE_BG);
                    let grid = Pen::new(col::HAIR, SF(1.0));
                    for r in 0..table.len() {
                        let ry = y + row_h * r as f32;
                        if r > 0 {
                            gr.draw_line(&grid, tbox.X, ry, tbox.X + tbl_w, ry);
                        }
                        let mut colx = ph.cx as f32;
                        let font = if r == 0 { fonts().semi13 } else { fonts().ui13 };
                        for c in 0..ncols {
                            let cell = if c < table[r].len() {
                                table[r][c].as_str()
                            } else {
                                ""
                            };
                            draw_text(
                                &gr,
                                cell,
                                font,
                                &RectF::new(colx + SF(10.0), ry, cw[c] - SF(16.0), row_h),
                                col::TEXT,
                                0,
                                true,
                                true,
                            );
                            colx += cw[c];
                        }
                    }
                    stroke_round(&gr, &tbox, SF(9.0), col::HAIR, SF(1.0));
                    ph.add_hit(3, 0, line_off[i], &tbox);
                    y += row_h * table.len() as f32 + SF(12.0);
                    i = if j > 0 { j - 1 } else { 0 };
                    i += 1;
                    continue;
                }
            }
        }

        // Paragraph
        {
            let ny = draw_rich_text(
                &gr,
                raw,
                ph.cx as f32,
                y,
                ph.content_w as f32,
                fonts().body,
                col::TEXT,
                ph.body_line_h,
                false,
            );
            ph.add_hit(3, 0, line_off[i], &RectF::new(ph.cx as f32, y, ph.content_w as f32, ny - y));
            y = ny + SF(2.0);
            i += 1;
        }
    }

    let content_h = y - slide_y - base_y + SF(34.0);
    g().preview_content_h = content_h as i32;
    let view_h = h - top as i32;
    g().preview_max_scroll = std::cmp::max(0, g().preview_content_h - view_h);
    let maxs = g().preview_max_scroll;
    g().preview_scroll = std::cmp::max(0, std::cmp::min(g().preview_scroll, maxs));
    if g().preview_scroll_anim.target > maxs as f32 {
        g().preview_scroll_anim.target = maxs as f32;
        if g().preview_scroll_anim.value > maxs as f32 {
            g().preview_scroll_anim.value = maxs as f32;
        }
    }

    gr.restore(clip_state);

    // Remote collaboration presence pill (fixed top-right)
    {
        let cursors = match g().engine.as_ref() {
            Some(e) => e.remote_cursors_for_note(&note.id),
            None => Vec::new(),
        };
        if !cursors.is_empty() {
            let txt = format!("\u{25CF} Editing live with {}", cursors[0].device_name);
            let tw = text_w(&gr, &txt, fonts().semi11);
            let pw = tw + SF(22.0);
            let pill_h = SF(24.0);
            let pill = RectF::new(w as f32 - pw - SF(16.0), SF(10.0), pw, pill_h);
            fill_round(&gr, &pill, pill_h / 2.0, col::GREEN_SOFT);
            draw_text(&gr, &txt, fonts().semi11, &pill, col::GREEN_TEXT, 1, false, true);
        }
    }

    // Overlay scrollbar
    let content_h_i = g().preview_content_h;
    if content_h_i > view_h {
        let max_scroll = g().preview_max_scroll;
        let scroll = g().preview_scroll;
        let track_x = (w - S(9)) as f32;
        let track_y = top + SF(3.0);
        let track_h = h as f32 - track_y - SF(6.0);
        let view_hf = std::cmp::max(1, view_h) as f32;
        let thumb_h = {
            let v = track_h * view_hf / content_h_i as f32;
            if v > SF(32.0) { v } else { SF(32.0) }
        };
        let denom = std::cmp::max(1, max_scroll) as f32;
        let thumb_y = track_y + (track_h - thumb_h) * (scroll as f32 / denom);
        fill_round(
            &gr,
            &RectF::new(track_x, thumb_y, SF(6.0), thumb_h),
            SF(3.0),
            col::rgba(80, 120, 120, 128),
        );
    }
    draw_transition_overlay(&gr, w, h, nt);
    drop(gr);
    unsafe { crate::blend_transition_snapshot(hdc, true, w, h); }
}

pub unsafe extern "system" fn PreviewWndProc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            return 0;
        }
        WM_PAINT => {
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = zero_rect();
                GetClientRect(hwnd, &mut rc);
                let w = std::cmp::max(1, rc.right);
                let h = std::cmp::max(1, rc.bottom);
                let mem = CreateCompatibleDC(hdc);
                let bmp = CreateCompatibleBitmap(hdc, w, h);
                let old = SelectObject(mem, bmp);
                paint_preview(hwnd, mem);
                BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
                SelectObject(mem, old);
                DeleteObject(bmp);
                DeleteDC(mem);
                EndPaint(hwnd, &ps);
            }
            return 0;
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let x = (lp as usize & 0xFFFF) as u16 as i16 as i32;
            let y = ((lp as usize >> 16) & 0xFFFF) as u16 as i16 as i32;
            let pt = POINT { x, y };
            let hits = g().preview_hits.clone();
            for hit in &hits {
                if !point_in_rect(&pt, &hit.rc) {
                    continue;
                }
                match hit.kind {
                    1 => crate::toggle_checklist_at(hit.value),
                    2 => crate::begin_edit_at(0, true),
                    3 => crate::begin_edit_at(hit.offset, false),
                    4 => crate::request_unlock(),
                    5 => crate::restore_active_note(),
                    6 => crate::purge_active_note(),
                    _ => {}
                }
                return 0;
            }
            // Clicking anywhere else in the preview enters editing at the nearest body line.
            let mut best_off: usize = 0;
            let mut best_dist: i32 = -1;
            let mut have_body = false;
            for hit in &hits {
                if hit.kind != 3 {
                    continue;
                }
                let cy = (hit.rc.top + hit.rc.bottom) / 2;
                let dist = if cy > pt.y { cy - pt.y } else { pt.y - cy };
                if best_dist < 0 || dist < best_dist {
                    best_dist = dist;
                    best_off = hit.offset;
                    have_body = true;
                }
            }
            crate::begin_edit_at(best_off, !have_body);
            return 0;
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) & 0xFFFF) as u16 as i16 as i32;
            unsafe {
                crate::scroll_preview_by(-(delta / WHEEL_DELTA) * S(72));
            }
            return 0;
        }
        WM_SETCURSOR => {
            if (lp as usize & 0xFFFF) as u32 == HTCLIENT {
                unsafe {
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    ScreenToClient(hwnd, &mut pt);
                    let mut hand = false;
                    for hit in g().preview_hits.iter() {
                        if point_in_rect(&pt, &hit.rc) {
                            hand = true;
                            break;
                        }
                    }
                    let cur = LoadCursorW(std::ptr::null_mut(), if hand { IDC_HAND } else { IDC_IBEAM });
                    SetCursor(cur);
                }
                return 1;
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
