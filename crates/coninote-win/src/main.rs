#![windows_subsystem = "windows"]
#![allow(non_snake_case, dead_code, clippy::all, static_mut_refs)]
//! ConiNote Windows desktop entry point (ported from windows/src/main.cpp).

mod anim;
mod gdi;
mod ui;
mod ui_common;
mod ui_preview;
mod ui_block_editor;
mod ui_color_dialog;

use std::cmp::{max, min};
use std::ffi::c_void;
use std::sync::Arc;

use coninote_core::app_engine::{default_lan_port, UiNotifyCallback};
use coninote_core::{
    classify_time_bucket, extract_snippet, format_relative_date, now_epoch_ms, time_bucket_label,
    AppEngine, BlockDocument, Note, PeerInfo, SyncStatus, TimeBucket,
};

use windows_sys::Win32::Foundation::{
    GlobalFree, FALSE, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, TRUE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, GetDC, GetDeviceCaps, GetStockObject, InvalidateRect,
    PtInRect, ReleaseDC, ScreenToClient, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    UpdateWindow, DT_LEFT, DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC, LOGPIXELSX, PAINTSTRUCT,
    SRCCOPY, TRANSPARENT, WHITE_BRUSH,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, EM_SETCUEBANNER, EM_SETLIMITTEXT, EM_SETSEL, ICC_STANDARD_CLASSES,
    ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetActiveWindow, GetFocus, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_RETURN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::anim::{mix_color, transition_progress, Easing};
use crate::gdi::{with_alpha, Graphics, Pen, RectF, SolidBrush};
use crate::ui::{
    br_search, br_white, col, fonts, g, rect, zero_rect, BtnRect, Hit, Row, SideItem, HK_NEWFOLDER,
    HK_NONE, HK_NOTE,
    HK_SECTION, HK_SIDE, HK_SORT, HK_TOOL, ICON_CHECKLIST, ICON_CLOUD, ICON_COMPOSE, ICON_FOLDER,
    ICON_FOLDER_PLUS, ICON_LINK, ICON_LOCK, ICON_MORE, ICON_NOTE, ICON_PHOTO, ICON_SEARCH,
    ICON_SHARE, ICON_SIDEBAR, ICON_SIGMA, ICON_TABLE, ICON_TAG, ICON_TRASH, T_BACK, T_BOLD,
    T_CHECKLIST, T_COMPOSE, T_DONE, T_FORWARD, T_ITALIC, T_LINK, T_MATH, T_MORE, T_PHOTO,
    T_SHARE, T_SIDEBAR, T_STRIKE, T_STYLE, T_SYNC, T_TABLE,
};
use crate::ui_block_editor::{
    block_editor_exec, block_editor_export, block_editor_focus_body_line, block_editor_focus_title,
    block_editor_insert_image, block_editor_open, block_editor_reload, draw_note_list_title,
    BlockEditorWndProc,
};
use crate::ui_common::{
    destroy_gdi_resources, destroy_gfx, draw_chevron, draw_icon, draw_text, fill_round, from_rect,
    init_gdi_resources, init_gfx, normalize_lf, split_lines, split_note, text_w, to_rect,
    trim_ascii, utf8_to_wide, wide_to_utf8, S, SF,
};
use crate::ui_preview::PreviewWndProc;

// ---------- menu command IDs ----------
const CMD_NEW_NOTE: i32 = 4001;
const CMD_FOCUS_SEARCH: i32 = 4002;
const CMD_BOLD: i32 = 4003;
const CMD_ITALIC: i32 = 4004;
const CMD_STRIKE: i32 = 4005;
const CMD_INLINE_CODE: i32 = 4006;
const CMD_LINK: i32 = 4007;
const CMD_FMT_CHECKLIST: i32 = 4008;
const CMD_INSERT_TABLE: i32 = 4009;
const CMD_INSERT_MATH: i32 = 4010;
const CMD_INSERT_CODE: i32 = 4011;
const CMD_INSERT_DIVIDER: i32 = 4012;
const CMD_INSERT_IMAGE: i32 = 4013;
const CMD_UNDO: i32 = 4014;
const CMD_REDO: i32 = 4015;
const CMD_SAVE: i32 = 4016;
const CMD_NEW_FOLDER: i32 = 4017;
const CMD_SORT_UPDATED: i32 = 4018;
const CMD_SORT_CREATED: i32 = 4019;
const CMD_SORT_TITLE: i32 = 4020;
const CMD_EXPORT: i32 = 4021;
const CMD_COPY_TEXT: i32 = 4022;
const CMD_PIN: i32 = 4023;
const CMD_LOCK: i32 = 4024;
const CMD_DELETE: i32 = 4025;
const CMD_RESTORE: i32 = 4026;
const CMD_PURGE: i32 = 4027;
const CMD_AUTOSYNC: i32 = 4028;
const CMD_SYNCNOW: i32 = 4029;
const CMD_LAN: i32 = 4030;
const CMD_SSH: i32 = 4031;
const CMD_STYLE_TITLE: i32 = 4032;
const CMD_STYLE_H2: i32 = 4033;
const CMD_STYLE_H3: i32 = 4034;
const CMD_STYLE_BODY: i32 = 4035;
const CMD_STYLE_BULLET: i32 = 4036;
const CMD_STYLE_NUM: i32 = 4037;
const CMD_STYLE_CHECK: i32 = 4038;
const CMD_STYLE_QUOTE: i32 = 4039;
const CMD_STYLE_CODE: i32 = 4040;
const CMD_STYLE_MATH: i32 = 4041;
const CMD_FONT_SIZE_DEFAULT: i32 = 4050;
const CMD_FONT_SIZE_FIRST: i32 = 4051;
const CMD_TEXT_COLOR: i32 = 4070;
const CMD_BG_COLOR: i32 = 4071;

/// Font sizes offered in the Format menu (same values as Android's font-size sheet).
pub(crate) const FONT_SIZE_OPTIONS: &[i32] = &[12, 14, 16, 18, 20, 24, 28, 32, 40, 48];

const IDC_SEARCH: i32 = 2001;
const IDC_PREVIEW: i32 = 2002;
const IDC_EDITOR: i32 = 2003;

const WM_APP_NOTIFY: u32 = WM_APP + 1;
const CF_UNICODETEXT: u32 = 13;
const MAX_PATH_LEN: usize = 260;

type ProcFn = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;
type WndProcLocal = Option<ProcFn>;

static mut OLD_SEARCH_PROC: WndProcLocal = None;

fn engine() -> Option<&'static AppEngine> {
    let st: &'static crate::ui::State = g();
    st.engine.as_ref()
}

fn proc_addr(p: ProcFn) -> isize {
    p as usize as isize
}

fn addr_to_proc(a: isize) -> WndProcLocal {
    if a == 0 {
        None
    } else {
        Some(unsafe { std::mem::transmute::<isize, ProcFn>(a) })
    }
}

fn get_x_lparam(lp: LPARAM) -> i32 {
    (lp as i16) as i32
}
fn get_y_lparam(lp: LPARAM) -> i32 {
    ((lp >> 16) as i16) as i32
}
fn get_wheel_delta_wparam(wp: WPARAM) -> i32 {
    ((wp >> 16) as i16) as i32
}
fn loword(wp: WPARAM) -> u32 {
    (wp & 0xFFFF) as u32
}
fn hiword(wp: WPARAM) -> u32 {
    ((wp >> 16) & 0xFFFF) as u32
}
fn make_wparam(low: u32, high: u32) -> WPARAM {
    ((low & 0xFFFF) | ((high & 0xFFFF) << 16)) as usize
}
const fn gdi_rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

/// Wide string with interior NUL separators plus double-NUL terminator (for Win32 filter strings).
fn wide_double_null(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = Vec::new();
    for part in s.split('\0') {
        v.extend(part.encode_utf16());
        v.push(0);
    }
    v
}

unsafe fn get_text(h: HWND) -> String {
    if h.is_null() {
        return String::new();
    }
    let n = GetWindowTextLengthW(h);
    let mut buf = vec![0u16; (n + 1) as usize];
    let got = GetWindowTextW(h, buf.as_mut_ptr(), n + 1);
    if got <= 0 {
        return String::new();
    }
    wide_to_utf8(&buf[..got as usize])
}

unsafe fn note_editable(n: &Note) -> bool {
    if n.deleted {
        return false;
    }
    if n.locked && !g().unlocked.contains(n.id.as_str()) {
        return false;
    }
    true
}

unsafe fn can_edit_active() -> bool {
    if engine().is_none() || g().note_id.is_empty() {
        return false;
    }
    let id = g().note_id.clone();
    match engine().unwrap().store().get_note(&id) {
        Some(n) => note_editable(&n),
        None => false,
    }
}

unsafe fn has_active_note() -> bool {
    if engine().is_none() || g().note_id.is_empty() {
        return false;
    }
    let id = g().note_id.clone();
    engine().unwrap().store().get_note(&id).is_some()
}

fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

unsafe fn invalidate_main() {
    if !g().hwnd.is_null() {
        InvalidateRect(g().hwnd, std::ptr::null(), FALSE);
    }
}

unsafe fn ensure_anim_timer() {
    if g().anim_timer_on || g().hwnd.is_null() {
        return;
    }
    SetTimer(g().hwnd, 3, 16, None);
    g().anim_timer_on = true;
}

unsafe fn set_hover_target(kind: i32, id: i32, index: i32) {
    if g().hover_cur_kind == kind && g().hover_cur_id == id && g().hover_cur_index == index {
        return;
    }
    let now = now_ms();
    let cur_val = g().hover_cur_anim.get(now);
    let prev_key_matches = g().hover_prev_kind == kind
        && g().hover_prev_id == id
        && g().hover_prev_index == index;
    let new_start = if prev_key_matches {
        g().hover_prev_anim.get(now)
    } else {
        0.0
    };
    let old_kind = g().hover_cur_kind;
    let old_id = g().hover_cur_id;
    let old_index = g().hover_cur_index;
    {
        let s = g();
        s.hover_prev_kind = old_kind;
        s.hover_prev_id = old_id;
        s.hover_prev_index = old_index;
        s.hover_prev_anim.snap(cur_val);
        s.hover_prev_anim.set_target(now, 0.0, 160.0, Easing::EaseOutCubic);
        s.hover_cur_kind = kind;
        s.hover_cur_id = id;
        s.hover_cur_index = index;
        s.hover_cur_anim.snap(new_start);
        s.hover_cur_anim.set_target(now, 1.0, 140.0, Easing::EaseOutCubic);
        s.hover_kind = kind;
        s.hover_id = id;
        s.hover_index = index;
    }
    ensure_anim_timer();
    invalidate_main();
}

unsafe fn hover_t(kind: i32, id: i32, index: i32) -> f32 {
    let now = now_ms();
    let s = g();
    if s.hover_cur_kind == kind && s.hover_cur_id == id && s.hover_cur_index == index {
        s.hover_cur_anim.get(now)
    } else if s.hover_prev_kind == kind
        && s.hover_prev_id == id
        && s.hover_prev_index == index
    {
        s.hover_prev_anim.get(now)
    } else {
        0.0
    }
}

unsafe fn start_note_transition() {
    let now = now_ms();
    g().note_trans_start = now;
    g().note_trans_dur = 230.0;
    ensure_anim_timer();
    invalidate_preview();
}

unsafe fn start_list_transition() {
    let now = now_ms();
    g().list_trans_start = now;
    g().list_trans_dur = 240.0;
    ensure_anim_timer();
    invalidate_main();
}

/// Snapshot the outgoing pane (preview when entering edit mode, editor when
/// leaving it) so the incoming pane can crossfade over it.
unsafe fn capture_edit_snapshot(from_editor: bool) {
    g().trans_bmp = None;
    let w = g().editor_w;
    let h = max(1, g().H - S(52));
    if w <= 1 || h <= 1 {
        return;
    }
    let cb = match crate::anim::CanvasBitmap::new(w, h) {
        Some(cb) => cb,
        None => return,
    };
    if from_editor {
        if !g().hwnd_editor.is_null() {
            crate::ui_block_editor::paint_editor(g().hwnd_editor, cb.hdc);
            g().trans_bmp = Some(cb);
        }
    } else if !g().hwnd_preview.is_null() {
        crate::ui_preview::paint_preview(g().hwnd_preview, cb.hdc);
        g().trans_bmp = Some(cb);
    }
}

/// Called at the end of preview/editor painting while an edit-mode transition
/// is in flight; blends the captured outgoing pane over the incoming one.
pub(crate) unsafe fn blend_transition_snapshot(hdc: HDC, dest_is_preview: bool, w: i32, h: i32) {
    if !g().edit_t.anim.active || dest_is_preview != g().trans_from_editor {
        return;
    }
    let now = now_ms();
    let t = g().edit_t.get(now).clamp(0.0, 1.0);
    // edit_t is the edit-mode amount (0 = preview, 1 = editor). The outgoing
    // pane snapshot is fully opaque at the start of either direction and fades
    // out over the incoming pane.
    let fade = if dest_is_preview { t } else { 1.0 - t };
    let alpha = (fade.clamp(0.0, 1.0) * 255.0).round() as u8;
    if alpha == 0 {
        return;
    }
    if let Some(cb) = g().trans_bmp.as_ref() {
        if cb.w == w && cb.h == h {
            crate::anim::alpha_blend(hdc, cb, 0, 0, w, h, alpha);
        }
    }
}

unsafe fn animate_edit_to(on: bool) {
    let now = now_ms();
    let target = if on { 1.0 } else { 0.0 };
    g().trans_from_editor = !on;
    capture_edit_snapshot(!on);
    // Crossfade keyframes: quick lift-off and a soft settle.
    let from = g().edit_t.get(now).clamp(0.0, 1.0);
    if (from - target).abs() < 0.001 && !g().edit_t.anim.active {
        g().edit_t.snap(target);
        return;
    }
    g().edit_t.start_keyframes(
        now,
        target,
        220.0,
        &[
            (0.0, from, Easing::Linear),
            (0.62, from + (target - from) * 0.86, Easing::EaseOutCubic),
            (1.0, target, Easing::EaseOutCubic),
        ],
    );
    ensure_anim_timer();
}

unsafe fn end_edit_mode_animated() {
    if g().edit_mode {
        g().edit_mode = false;
        animate_edit_to(false);
    }
}

unsafe fn button_rect(id: i32, out: Option<&mut RECT>) -> bool {
    let buttons = g().buttons.clone();
    for b in &buttons {
        if b.id == id {
            if let Some(o) = out {
                *o = b.rc;
            }
            return true;
        }
    }
    false
}

unsafe fn note_count_in_rows() -> i32 {
    let mut c = 0;
    for i in 0..g().rows.len() {
        if !g().rows[i].header {
            c += 1;
        }
    }
    c
}

unsafe fn list_header_title() -> String {
    if !g().query.is_empty() {
        return "Search".to_string();
    }
    if !g().tag.is_empty() {
        return format!("#{}", g().tag);
    }
    if g().folder == "All Notes" {
        return "All Notes".to_string();
    }
    g().folder.clone()
}

fn push_btn(buttons: &mut Vec<BtnRect>, id: i32, x: i32, y: i32, w: i32, hh: i32) {
    buttons.push(BtnRect {
        id,
        rc: rect(x, y, x + w, y + hh),
    });
}

unsafe fn build_buttons() {
    g().buttons.clear();
    let y = S(11);
    let h = S(30);
    let mut buttons: Vec<BtnRect> = Vec::new();

    push_btn(&mut buttons, T_SIDEBAR, S(14), y, S(28), h);
    push_btn(&mut buttons, T_BACK, S(50), y, S(26), h);
    push_btn(&mut buttons, T_FORWARD, S(78), y, S(26), h);

    let mut right = g().W - S(14);
    let more_x = right - S(28);
    push_btn(&mut buttons, T_MORE, more_x, y, S(28), h);
    right = more_x - S(6);
    let share_x = right - S(28);
    push_btn(&mut buttons, T_SHARE, share_x, y, S(28), h);
    right = share_x - S(6);
    let compose_x = right - S(36);
    push_btn(&mut buttons, T_COMPOSE, compose_x, y, S(36), S(32));
    right = compose_x - S(12);

    let mut sw = S(200);
    if g().W < S(1140) {
        sw = S(164);
    }
    if g().W < S(1040) {
        sw = S(132);
    }
    let search_x = right - sw;
    g().search_x = search_x;
    g().search_y = y;
    g().search_w = sw;
    g().search_h = h;
    right = search_x - S(8);

    let sync_x = right - S(28);
    push_btn(&mut buttons, T_SYNC, sync_x, y, S(28), h);

    let fw = S(28);
    let gap = S(2);
    let style_w = S(38);
    let need = style_w + 8 * fw + 8 * gap;
    let region_start = S(116);
    let region_end = sync_x - S(10);
    let mut fx = region_start + max(0, (region_end - region_start - need) / 2);
    let mut add_fmt = |id: i32, w: i32| {
        push_btn(&mut buttons, id, fx, y, w, h);
        fx += w + gap;
    };
    add_fmt(T_STYLE, style_w);
    add_fmt(T_BOLD, fw);
    add_fmt(T_ITALIC, fw);
    add_fmt(T_STRIKE, fw);
    add_fmt(T_CHECKLIST, fw);
    add_fmt(T_TABLE, fw);
    add_fmt(T_PHOTO, fw);
    add_fmt(T_LINK, fw);
    add_fmt(T_MATH, fw);

    g().buttons = buttons;
}

unsafe fn compute_layout() {
    if g().hwnd.is_null() {
        return;
    }
    let mut rc = zero_rect();
    GetClientRect(g().hwnd, &mut rc);
    g().W = max(1, rc.right);
    g().H = max(1, rc.bottom);
    let sb_t = g().sidebar_anim.get(now_ms()).clamp(0.0, 1.0);
    g().sidebar_w = (S(236) as f32 * sb_t).round() as i32;
    g().list_w = S(336);
    let min_editor = S(320);
    if g().W - g().sidebar_w - g().list_w < min_editor {
        g().list_w = max(S(220), g().W - g().sidebar_w - min_editor);
    }
    g().editor_x = g().sidebar_w + g().list_w;
    g().editor_w = max(S(200), g().W - g().editor_x);
    g().rc_toolbar = rect(0, 0, g().W, S(52));
    g().rc_sidebar = rect(0, S(52), g().sidebar_w, g().H);
    g().rc_list = rect(g().sidebar_w, S(52), g().editor_x, g().H);
    g().rc_editor = rect(g().editor_x, S(52), g().W, g().H);
    g().content_w = min(S(720), g().editor_w - S(64));
    if g().content_w < S(160) {
        g().content_w = max(S(120), g().editor_w - S(32));
    }
    g().content_x = g().editor_x + (g().editor_w - g().content_w) / 2;
    build_buttons();
    layout_children();
}

unsafe fn layout_children() {
    if g().hwnd.is_null() {
        return;
    }
    let edit_ui = g().edit_mode && can_edit_active();

    if !g().hwnd_search.is_null() {
        let x = g().search_x + S(28);
        let y = g().search_y + S(4);
        let w = max(S(40), g().search_w - S(36));
        let h = g().search_h - S(8);
        let rc = rect(x, y, x + w, y + h);
        let old = g().child_search_rc;
        if rc.left != old.left || rc.top != old.top || rc.right != old.right || rc.bottom != old.bottom
        {
            MoveWindow(g().hwnd_search, x, y, w, h, TRUE);
            g().child_search_rc = rc;
        }
    }

    let ey = S(52);
    let ew = g().editor_w.max(1);
    let eh = max(1, g().H - ey);
    let ex = g().editor_x;

    if !g().hwnd_preview.is_null() {
        let h = g().hwnd_preview;
        let rc = rect(ex, ey, ex + ew, ey + eh);
        let old = g().child_preview_rc;
        if rc.left != old.left || rc.top != old.top || rc.right != old.right || rc.bottom != old.bottom
        {
            MoveWindow(h, ex, ey, ew, eh, TRUE);
            g().child_preview_rc = rc;
        }
        let want = !edit_ui;
        if want != g().preview_shown {
            ShowWindow(h, if want { SW_SHOW } else { SW_HIDE });
            g().preview_shown = want;
            if want {
                InvalidateRect(h, std::ptr::null(), FALSE);
                UpdateWindow(h);
            }
        }
    }

    if !g().hwnd_editor.is_null() {
        let h = g().hwnd_editor;
        let rc = rect(ex, ey, ex + ew, ey + eh);
        let old = g().child_editor_rc;
        if rc.left != old.left || rc.top != old.top || rc.right != old.right || rc.bottom != old.bottom
        {
            MoveWindow(h, ex, ey, ew, eh, TRUE);
            g().child_editor_rc = rc;
        }
        let want_show = edit_ui;
        if want_show != g().editor_shown {
            ShowWindow(h, if want_show { SW_SHOW } else { SW_HIDE });
            g().editor_shown = want_show;
            if want_show {
                InvalidateRect(h, std::ptr::null(), 0);
                UpdateWindow(h);
            }
        }
    }
}

unsafe fn invalidate_all() {
    if !g().hwnd.is_null() {
        InvalidateRect(g().hwnd, std::ptr::null(), FALSE);
    }
    if !g().hwnd_preview.is_null() {
        InvalidateRect(g().hwnd_preview, std::ptr::null(), FALSE);
    }
    if !g().hwnd_editor.is_null() {
        InvalidateRect(g().hwnd_editor, std::ptr::null(), FALSE);
    }
}

/// Invalidate the main window and preview pane without touching the block editor.
/// Used while editing so background saves/notifications never repaint (and flicker) the editor.
unsafe fn invalidate_shell() {
    if !g().hwnd.is_null() {
        InvalidateRect(g().hwnd, std::ptr::null(), FALSE);
    }
    if !g().hwnd_preview.is_null() {
        InvalidateRect(g().hwnd_preview, std::ptr::null(), FALSE);
    }
}

pub fn invalidate_preview() {
    unsafe {
        let h = g().hwnd_preview;
        if !h.is_null() {
            InvalidateRect(h, std::ptr::null(), FALSE);
        }
    }
}

unsafe fn refresh_status() {
    if engine().is_none() {
        return;
    }
    let s = engine().unwrap().sync_status();
    let status = format!(
        "{}|{}/{}|{}|{}",
        if s.auto_sync_enabled { "on" } else { "off" },
        s.connected_peers,
        s.discovered_peers,
        if s.ssh_connected { "1" } else { "0" },
        s.last_message
    );
    if status != g().last_status {
        g().last_status = status;
        if !g().hwnd.is_null() {
            let rc = g().rc_toolbar;
            InvalidateRect(g().hwnd, &rc, FALSE);
        }
    }
}

unsafe fn reload_data() {
    if engine().is_none() {
        return;
    }
    g().folders = engine().unwrap().store().list_folders();
    g().tags = engine().unwrap().store().list_tags();

    let count_of = |name: &str| -> i32 {
        for i in 0..g().folders.len() {
            if g().folders[i].name == name {
                return g().folders[i].note_count;
            }
        }
        0
    };
    let mk = |t: i32, key: &str, label: &str, count: i32, icon: i32| SideItem {
        r#type: t,
        key: key.to_string(),
        label: label.to_string(),
        count,
        icon,
    };

    // Sidebar model
    let mut side: Vec<SideItem> = Vec::new();
    side.push(mk(0, "", "coninote", 0, 0));
    side.push(mk(1, "All Notes", "All Notes", count_of("All Notes"), ICON_NOTE));
    side.push(mk(
        2,
        "Recently Deleted",
        "Recently Deleted",
        count_of("Recently Deleted"),
        ICON_TRASH,
    ));
    let mut have_custom = false;
    let folders = g().folders.clone();
    for f in &folders {
        if f.name == "All Notes"
            || f.name == "Pinned"
            || f.name == "Locked"
            || f.name == "Recently Deleted"
        {
            continue;
        }
        if !have_custom {
            side.push(mk(0, "", "Folders", 0, 0));
            have_custom = true;
        }
        side.push(mk(3, &f.name, &f.name, f.note_count, ICON_FOLDER));
    }
    let locked_count = count_of("Locked");
    if locked_count > 0 {
        if !have_custom {
            side.push(mk(0, "", "Folders", 0, 0));
        }
        side.push(mk(4, "Locked", "Locked", locked_count, ICON_LOCK));
    }
    let tags = g().tags.clone();
    if !tags.is_empty() {
        side.push(mk(0, "", "Tags", 0, 0));
        for t in &tags {
            side.push(mk(5, &t.0, &format!("#{}", t.0), t.1, ICON_TAG));
        }
    }
    g().side = side;

    // List model
    let notes: Vec<Note>;
    if !g().query.is_empty() {
        let q = g().query.clone();
        notes = engine().unwrap().store().list_notes("All Notes", "", &q, false);
    } else if !g().tag.is_empty() {
        let t = g().tag.clone();
        notes = engine().unwrap().store().list_notes("All Notes", &t, "", false);
    } else {
        let mut folder = g().folder.clone();
        if folder == "Pinned" {
            folder = "All Notes".to_string();
        }
        notes = engine().unwrap().store().list_notes(&folder, "", "", false);
    }

    let now_ms = now_epoch_ms();
    let mut buckets: [Vec<Note>; 6] = std::array::from_fn(|_| Vec::new());
    for n in notes {
        let b = (classify_time_bucket(&n, now_ms) as i32).clamp(0, 5) as usize;
        buckets[b].push(n);
    }
    let sort_mode = g().sort_mode;
    let order = [
        TimeBucket::Pinned,
        TimeBucket::Today,
        TimeBucket::Yesterday,
        TimeBucket::Previous7Days,
        TimeBucket::Previous30Days,
        TimeBucket::Older,
    ];
    let mut rows: Vec<Row> = Vec::new();
    for bucket in order.iter() {
        let v = &mut buckets[*bucket as usize];
        if v.is_empty() {
            continue;
        }
        v.sort_by(|a, b| {
            if sort_mode == 1 {
                return b.created_at.cmp(&a.created_at);
            }
            if sort_mode == 2 {
                let c = BlockDocument::inline_to_plain(&a.title)
                    .to_ascii_lowercase()
                    .cmp(&BlockDocument::inline_to_plain(&b.title).to_ascii_lowercase());
                if c != std::cmp::Ordering::Equal {
                    return c;
                }
                return b.updated_at.cmp(&a.updated_at);
            }
            b.updated_at.cmp(&a.updated_at)
        });
        rows.push(Row {
            header: true,
            label: time_bucket_label(*bucket).to_string(),
            note: Note::default(),
        });
        if *bucket == TimeBucket::Pinned && g().pinned_collapsed {
            continue;
        }
        for n in v.iter() {
            rows.push(Row {
                header: false,
                label: String::new(),
                note: n.clone(),
            });
        }
    }
    g().rows = rows;

    // Clamp scroll offsets using estimated heights
    let mut list_content = S(6);
    for i in 0..g().rows.len() {
        list_content += if g().rows[i].header { S(28) } else { S(74) };
    }
    list_content += S(8);
    g().list_content_h = list_content;
    let list_view = g().H - S(52) - S(66);
    let max_list = max(0, list_content - list_view);
    if g().list_scroll > max_list {
        g().list_scroll = max_list;
    }
    if g().list_scroll < 0 {
        g().list_scroll = 0;
    }
    if !g().list_scroll_anim.active {
        g().list_scroll_anim.snap(g().list_scroll as f32);
    } else if g().list_scroll_anim.target > max_list as f32 {
        g().list_scroll_anim.target = max_list as f32;
    }

    let mut side_content = S(12);
    for _ in 0..g().side.len() {
        side_content += S(30);
    }
    side_content += S(12);
    g().sidebar_content_h = side_content;
    let side_view = g().H - S(52) - S(46);
    let max_side = max(0, side_content - side_view);
    if g().sidebar_scroll > max_side {
        g().sidebar_scroll = max_side;
    }
    if g().sidebar_scroll < 0 {
        g().sidebar_scroll = 0;
    }
    if !g().sidebar_scroll_anim.active {
        g().sidebar_scroll_anim.snap(g().sidebar_scroll as f32);
    } else if g().sidebar_scroll_anim.target > max_side as f32 {
        g().sidebar_scroll_anim.target = max_side as f32;
    }

    if !g().note_id.is_empty() {
        let id = g().note_id.clone();
        if engine().unwrap().store().get_note(&id).is_none() {
            g().note_id.clear();
        }
    }
}

unsafe fn focus_search() {
    if !g().hwnd_search.is_null() {
        SetFocus(g().hwnd_search);
        SendMessageW(g().hwnd_search, EM_SETSEL, 0, -1);
    }
}

unsafe fn ensure_selection_in_rows() {
    if engine().is_none() {
        return;
    }
    let mut found = false;
    let mut first: Option<String> = None;
    let rows = g().rows.clone();
    for r in &rows {
        if r.header {
            continue;
        }
        if first.is_none() {
            first = Some(r.note.id.clone());
        }
        if r.note.id == g().note_id {
            found = true;
            break;
        }
    }
    if found {
        return;
    }
    if let Some(f) = first {
        open_note(&f, false);
    } else {
        g().note_id.clear();
        g().preview_scroll = 0;
        g().preview_scroll_anim.snap(0.0);
        load_editor_text();
        invalidate_all();
    }
}

unsafe fn save_editor(force: bool) {
    if engine().is_none() || g().note_id.is_empty() || g().loading {
        return;
    }
    if !g().edit_mode && !force {
        return;
    }
    if g().hwnd_editor.is_null() {
        return;
    }
    let id = g().note_id.clone();
    let note = match engine().unwrap().store().get_note(&id) {
        Some(n) => n,
        None => return,
    };
    if !note_editable(&note) {
        return;
    }
    let new_body = normalize_lf(&block_editor_export());
    if new_body == note.body {
        g().dirty = false;
        return;
    }
    if engine().unwrap().update_note_body_realtime(&id, &new_body, -1, -1) {
        g().dirty = false;
        g().last_saved_body = new_body;
        reload_data();
        invalidate_shell();
    }
}

unsafe fn load_editor_text() {
    if g().hwnd_editor.is_null() {
        return;
    }
    if engine().is_none() || g().note_id.is_empty() {
        g().loading = true;
        block_editor_reload("");
        g().loading = false;
        g().dirty = false;
        start_note_transition();
        return;
    }
    let id = g().note_id.clone();
    let note = engine().unwrap().store().get_note(&id);
    if note.is_none() {
        g().loading = true;
        block_editor_reload("");
        g().loading = false;
        g().dirty = false;
        start_note_transition();
        return;
    }
    let body = note.unwrap().body.clone();
    g().loading = true;
    block_editor_reload(&body);
    g().loading = false;
    g().dirty = false;
    g().last_saved_body = body;
    start_note_transition();
}

unsafe fn set_edit_mode(on: bool) {
    if engine().is_none() {
        return;
    }
    if on && !can_edit_active() {
        return;
    }
    if on == g().edit_mode {
        return;
    }
    if g().edit_mode && !on {
        save_editor(true);
    }
    g().edit_mode = on;
    if on {
        let id = g().note_id.clone();
        if let Some(note) = engine().unwrap().store().get_note(&id) {
            g().loading = true;
            block_editor_open(&note.body, false, false);
            g().loading = false;
            g().last_saved_body = note.body.clone();
            g().dirty = false;
        }
    }
    animate_edit_to(on);
    layout_children();
    invalidate_all();
    if on && !g().hwnd_editor.is_null() {
        SetFocus(g().hwnd_editor);
    }
}

unsafe fn ensure_block_editing() {
    if !can_edit_active() {
        return;
    }
    if !g().edit_mode {
        set_edit_mode(true);
    } else if !g().hwnd_editor.is_null() {
        SetFocus(g().hwnd_editor);
    }
}

unsafe fn run_editor_cmd(cmd: &str, arg: &str) {
    if !can_edit_active() {
        return;
    }
    ensure_block_editing();
    block_editor_exec(cmd, arg);
    if !g().hwnd_editor.is_null() {
        SetFocus(g().hwnd_editor);
    }
}

unsafe fn open_note(id: &str, push_history: bool) {
    if engine().is_none() {
        return;
    }
    if id == g().note_id {
        save_editor(true);
        end_edit_mode_animated();
        layout_children();
        invalidate_all();
        return;
    }
    save_editor(true);
    end_edit_mode_animated();
    g().note_id = id.to_string();
    g().preview_scroll = 0;
    g().preview_scroll_anim.snap(0.0);
    g().dirty = false;
    if push_history {
        if g().hist_pos < g().history.len() as i32 - 1 {
            let newlen = (g().hist_pos + 1) as usize;
            g().history.truncate(newlen);
        }
        g().history.push(id.to_string());
        g().hist_pos = g().history.len() as i32 - 1;
    }
    reload_data();
    load_editor_text();
    layout_children();
    invalidate_all();
}

unsafe fn navigate_history(delta: i32) {
    if engine().is_none() {
        return;
    }
    if delta == 0 {
        return;
    }
    save_editor(true);
    let mut p = g().hist_pos + delta;
    while p >= 0 && p < g().history.len() as i32 {
        let hid = g().history[p as usize].clone();
        if engine().unwrap().store().get_note(&hid).is_some() {
            break;
        }
        p += delta;
    }
    if p < 0 || p >= g().history.len() as i32 {
        return;
    }
    g().hist_pos = p;
    let hid = g().history[p as usize].clone();
    open_note(&hid, false);
}

unsafe fn select_folder(folder: &str, tag: &str) {
    if engine().is_none() {
        return;
    }
    save_editor(true);
    end_edit_mode_animated();
    g().folder = if folder.is_empty() {
        "All Notes".to_string()
    } else {
        folder.to_string()
    };
    g().tag = tag.to_string();
    g().query.clear();
    g().list_scroll = 0;
    g().list_scroll_anim.snap(0.0);
    g().loading = true;
    if !g().hwnd_search.is_null() {
        SetWindowTextW(g().hwnd_search, utf8_to_wide("").as_ptr());
    }
    g().loading = false;
    reload_data();
    start_list_transition();
    ensure_selection_in_rows();
    load_editor_text();
    layout_children();
    invalidate_all();
}

unsafe fn create_new_note() {
    if engine().is_none() {
        return;
    }
    save_editor(true);
    end_edit_mode_animated();
    let mut folder = "Notes".to_string();
    if !g().folder.is_empty()
        && g().folder != "All Notes"
        && g().folder != "Pinned"
        && g().folder != "Locked"
        && g().folder != "Recently Deleted"
    {
        folder = g().folder.clone();
    }
    g().tag.clear();
    g().query.clear();
    g().loading = true;
    if !g().hwnd_search.is_null() {
        SetWindowTextW(g().hwnd_search, utf8_to_wide("").as_ptr());
    }
    g().loading = false;
    if g().folder == "Locked" || g().folder == "Recently Deleted" {
        g().folder = "All Notes".to_string();
    }
    let n = engine().unwrap().create_note(&folder, "New Note", "# New Note\n\n");
    reload_data();
    start_list_transition();
    g().note_id = n.id.clone();
    g().preview_scroll = 0;
    g().preview_scroll_anim.snap(0.0);
    if g().hist_pos < g().history.len() as i32 - 1 {
        let newlen = (g().hist_pos + 1) as usize;
        g().history.truncate(newlen);
    }
    g().history.push(n.id.clone());
    g().hist_pos = g().history.len() as i32 - 1;
    reload_data();
    load_editor_text();
    set_edit_mode(true);
    block_editor_focus_title(true);
    invalidate_all();
}

fn block_index_for_rest_offset(rest: &str, offset: usize) -> usize {
    let splits = split_lines(rest);
    let mut off = 0usize;
    let mut target_line = if splits.is_empty() { 0 } else { splits.len() - 1 };
    for i in 0..splits.len() {
        let next = off + splits[i].len();
        if offset <= next || i + 1 == splits.len() {
            target_line = i;
            break;
        }
        off = next + 1;
    }
    let mut idx = 0usize;
    let mut target_idx = 0usize;
    let mut in_code = false;
    let mut in_math = false;
    let mut in_table = false;
    for i in 0..splits.len() {
        let t = trim_ascii(&splits[i]);
        let mut line_block = idx;
        if in_code {
            line_block = if idx > 0 { idx - 1 } else { 0 };
            if t.starts_with("```") {
                in_code = false;
            }
        } else if in_math {
            line_block = if idx > 0 { idx - 1 } else { 0 };
            if t == "$$" {
                in_math = false;
            }
        } else if in_table {
            if t.is_empty() || !t.contains('|') {
                in_table = false;
            } else {
                line_block = if idx > 0 { idx - 1 } else { 0 };
            }
        }
        if !in_code && !in_math && !in_table {
            if t.is_empty() {
                line_block = idx;
            } else if t.starts_with("```") {
                line_block = idx;
                idx += 1;
                in_code = true;
            } else if t == "$$" {
                line_block = idx;
                idx += 1;
                in_math = true;
            } else if t.contains('|') && i + 1 < splits.len() {
                let nt = trim_ascii(&splits[i + 1]);
                let sep = nt.contains('-') && nt.contains('|');
                if sep {
                    in_table = true;
                }
                line_block = idx;
                idx += 1;
            } else {
                line_block = idx;
                idx += 1;
            }
        }
        if i == target_line {
            target_idx = line_block;
            break;
        }
    }
    target_idx
}

pub fn begin_edit_at(offset: usize, title: bool) {
    unsafe {
        if !can_edit_active() {
            return;
        }
        if !g().edit_mode {
            set_edit_mode(true);
        }
        if !g().edit_mode {
            return;
        }
        if title {
            block_editor_focus_title(true);
            return;
        }
        let id = g().note_id.clone();
        let note = match engine().unwrap().store().get_note(&id) {
            Some(n) => n,
            None => return,
        };
        let tb = split_note(&note);
        let idx = block_index_for_rest_offset(&normalize_lf(&tb.rest), offset);
        block_editor_focus_body_line(idx);
    }
}

pub fn ui_exit_editing() {
    unsafe {
        set_edit_mode(false);
    }
}

pub fn ui_mark_dirty() {
    unsafe {
        if g().loading {
            return;
        }
        g().dirty = true;
        g().last_edit_tick = GetTickCount64();
        if !g().hwnd.is_null() {
            SetTimer(g().hwnd, 1, 350, None);
        }
    }
}

pub fn ui_import_photo() {
    unsafe {
        if engine().is_none() || !can_edit_active() {
            return;
        }
        let mut file = vec![0u16; MAX_PATH_LEN];
        let filter = wide_double_null(
            "Images (*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.webp)\0*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.webp\0All Files (*.*)\0*.*\0",
        );
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = g().hwnd;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = file.len() as u32;
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST;
        if GetOpenFileNameW(&mut ofn) == 0 {
            return;
        }
        let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
        let selected = wide_to_utf8(&file[..len]);
        let stored = engine().unwrap().store().import_attachment(&selected);
        if stored.is_empty() {
            return;
        }
        let filename = stored
            .rsplit(|c| c == '/' || c == '\\')
            .next()
            .unwrap_or(&stored)
            .to_string();
        if !g().edit_mode {
            ensure_block_editing();
        }
        block_editor_insert_image(&format!("attachments/{}", filename), "");
    }
}

pub fn toggle_checklist_at(index: i32) {
    unsafe {
        if engine().is_none() || !can_edit_active() {
            return;
        }
        save_editor(true);
        let id = g().note_id.clone();
        if engine().unwrap().toggle_checklist_and_sync(&id, index) {
            reload_data();
            if g().edit_mode {
                load_editor_text();
            }
            invalidate_all();
        }
    }
}

pub fn request_unlock() {
    unsafe {
        if engine().is_none() || g().note_id.is_empty() {
            return;
        }
        let pass = match prompt_text(
            "Unlock Note",
            "Enter the passcode for this note:",
            true,
            "",
        ) {
            Some(p) => p,
            None => return,
        };
        let id = g().note_id.clone();
        if engine().unwrap().store().verify_lock(&id, &pass) {
            g().unlocked.insert(id);
            reload_data();
            if g().edit_mode {
                load_editor_text();
            }
            invalidate_all();
        } else {
            let text = utf8_to_wide("Incorrect passcode. Please try again.");
            let cap = utf8_to_wide("Unable to Unlock");
            MessageBoxW(
                g().hwnd,
                text.as_ptr(),
                cap.as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
        }
    }
}

pub fn restore_active_note() {
    unsafe {
        if engine().is_none() || g().note_id.is_empty() {
            return;
        }
        let id = g().note_id.clone();
        if engine().unwrap().restore_note_and_sync(&id) {
            reload_data();
            start_list_transition();
            ensure_selection_in_rows();
            load_editor_text();
            layout_children();
            invalidate_all();
        }
    }
}

pub fn purge_active_note() {
    unsafe {
        if engine().is_none() || g().note_id.is_empty() {
            return;
        }
        let id = g().note_id.clone();
        let n = match engine().unwrap().store().get_note(&id) {
            Some(n) => n,
            None => return,
        };
        if !n.deleted {
            return;
        }
        let text =
            utf8_to_wide("Delete this note permanently? This action cannot be undone.");
        let cap = utf8_to_wide("Delete Permanently");
        if MessageBoxW(
            g().hwnd,
            text.as_ptr(),
            cap.as_ptr(),
            MB_OKCANCEL | MB_ICONWARNING,
        ) != IDOK
        {
            return;
        }
        engine().unwrap().delete_note_and_sync(&id, true);
        g().note_id.clear();
        reload_data();
        start_list_transition();
        ensure_selection_in_rows();
        load_editor_text();
        layout_children();
        invalidate_all();
    }
}

unsafe fn add_hit(kind: i32, id: i32, index: i32, rc: &RectF) {
    let h = Hit {
        kind,
        id,
        index,
        rc: to_rect(rc),
    };
    g().hits.push(h);
}

unsafe fn hit_at(pt: POINT) -> i32 {
    for i in 0..g().hits.len() {
        let rc = g().hits[i].rc;
        if PtInRect(&rc, pt) != 0 {
            return i as i32;
        }
    }
    -1
}

unsafe fn scroll_list_by(delta: i32) {
    if delta == 0 {
        return;
    }
    if !g().list_scroll_anim.active
        && (g().list_scroll_anim.value - g().list_scroll as f32).abs() > 0.01
    {
        g().list_scroll_anim.snap(g().list_scroll as f32);
    }
    let view = g().H - S(52) - S(66);
    let maxs = max(0, g().list_content_h - view) as f32;
    let now = now_ms();
    if g().list_scroll_anim.nudge(
        now,
        delta as f32,
        0.0,
        maxs,
        190.0,
        Easing::EaseOutCubic,
    ) {
        ensure_anim_timer();
        invalidate_main();
    }
}

unsafe fn scroll_sidebar_by(delta: i32) {
    if delta == 0 {
        return;
    }
    if !g().sidebar_scroll_anim.active
        && (g().sidebar_scroll_anim.value - g().sidebar_scroll as f32).abs() > 0.01
    {
        g().sidebar_scroll_anim.snap(g().sidebar_scroll as f32);
    }
    let view = g().H - S(52) - S(46);
    let maxs = max(0, g().sidebar_content_h - view) as f32;
    let now = now_ms();
    if g().sidebar_scroll_anim.nudge(
        now,
        delta as f32,
        0.0,
        maxs,
        190.0,
        Easing::EaseOutCubic,
    ) {
        ensure_anim_timer();
        invalidate_main();
    }
}

pub(crate) unsafe fn scroll_preview_by(delta: i32) {
    if delta == 0 {
        return;
    }
    if !g().preview_scroll_anim.active
        && (g().preview_scroll_anim.value - g().preview_scroll as f32).abs() > 0.01
    {
        g().preview_scroll_anim.snap(g().preview_scroll as f32);
    }
    let maxs = g().preview_max_scroll.max(0) as f32;
    let now = now_ms();
    if g().preview_scroll_anim.nudge(
        now,
        delta as f32,
        0.0,
        maxs,
        190.0,
        Easing::EaseOutCubic,
    ) {
        ensure_anim_timer();
        invalidate_preview();
    }
}

unsafe fn draw_toolbar(gr: &Graphics) {
    let w = g().W;
    let bg = SolidBrush::new(col::TOOLBAR);
    gr.fill_rectangle(&bg, 0.0, 0.0, w as f32, S(52) as f32);
    let hair = Pen::new(col::HAIR, SF(1.0));
    gr.draw_line(
        &hair,
        0.0,
        S(52) as f32 - 0.5,
        w as f32,
        S(52) as f32 - 0.5,
    );

    let editable = can_edit_active();
    let has_note = has_active_note();
    let st = match engine() {
        Some(e) => e.sync_status(),
        None => SyncStatus::default(),
    };

    let now = now_ms();
    let buttons = g().buttons.clone();
    for b in &buttons {
        let rf = from_rect(b.rc);
        add_hit(HK_TOOL, b.id, 0, &rf);
        let hov = hover_t(HK_TOOL, b.id, 0);
        let pv = if g().pressed_anim_id == b.id {
            g().pressed_anim.get(now)
        } else {
            0.0
        };

        if b.id == T_COMPOSE {
            let mut fill = mix_color(col::COMPOSE, col::COMPOSE_HOVER, hov);
            fill = mix_color(fill, gdi::argb(255, 236, 186, 44), pv);
            fill_round(gr, &rf, SF(9.0), fill);
            let ic = RectF::new(
                rf.X + (rf.Width - SF(19.0)) * 0.5,
                rf.Y + (rf.Height - SF(19.0)) * 0.5,
                SF(19.0),
                SF(19.0),
            );
            draw_icon(gr, ICON_COMPOSE, &ic, gdi::argb(255, 68, 50, 10), 1.8);
            continue;
        }

        let bg_t = hov.max(pv);
        if bg_t > 0.004 {
            let c = mix_color(col::HOVER, col::SIDEBAR_SEL, pv);
            fill_round(
                gr,
                &rf,
                SF(7.0),
                with_alpha(c, (bg_t * 255.0).round().clamp(0.0, 255.0) as u8),
            );
        }

        let mut ic = col::TEXT;
        let mut disabled = false;
        if b.id == T_BACK {
            disabled = g().hist_pos <= 0;
            ic = col::TEXT2;
        } else if b.id == T_FORWARD {
            disabled = g().hist_pos < 0 || g().hist_pos >= g().history.len() as i32 - 1;
            ic = col::TEXT2;
        } else if b.id == T_SIDEBAR {
            ic = col::TEXT2;
        } else if b.id >= T_STYLE && b.id <= T_MATH {
            disabled = !editable;
        } else if b.id == T_SHARE {
            disabled = !editable;
        } else if b.id == T_MORE {
            disabled = !has_note;
            ic = col::TEXT2;
        } else if b.id == T_SYNC {
            ic = col::TEXT2;
        }
        if disabled {
            ic = col::TEXT_DISABLED;
        }

        let cx = rf.X + rf.Width * 0.5;
        let cy = rf.Y + rf.Height * 0.5;
        let icr = RectF::new(cx - SF(9.0), cy - SF(9.0), SF(18.0), SF(18.0));

        match b.id {
            T_SIDEBAR => draw_icon(gr, ICON_SIDEBAR, &icr, ic, 1.6),
            T_BACK => draw_chevron(
                gr,
                &RectF::new(cx - SF(8.0), cy - SF(8.0), SF(16.0), SF(16.0)),
                ic,
                0,
                1.8,
            ),
            T_FORWARD => draw_chevron(
                gr,
                &RectF::new(cx - SF(8.0), cy - SF(8.0), SF(16.0), SF(16.0)),
                ic,
                1,
                1.8,
            ),
            T_STYLE => draw_text(
                gr,
                "Aa",
                fonts().semi14,
                &RectF::new(rf.X, rf.Y, rf.Width, rf.Height),
                ic,
                1,
                false,
                true,
            ),
            T_BOLD => draw_text(
                gr,
                "B",
                fonts().body_b,
                &RectF::new(rf.X, rf.Y, rf.Width, rf.Height),
                ic,
                1,
                false,
                true,
            ),
            T_ITALIC => draw_text(
                gr,
                "I",
                fonts().body_i,
                &RectF::new(rf.X, rf.Y, rf.Width, rf.Height),
                ic,
                1,
                false,
                true,
            ),
            T_STRIKE => {
                draw_text(
                    gr,
                    "S",
                    fonts().body,
                    &RectF::new(rf.X, rf.Y, rf.Width, rf.Height),
                    ic,
                    1,
                    false,
                    true,
                );
                let sl = Pen::new(ic, SF(1.4));
                gr.draw_line(&sl, cx - SF(5.5), cy + SF(1.0), cx + SF(5.5), cy + SF(1.0));
            }
            T_CHECKLIST => draw_icon(gr, ICON_CHECKLIST, &icr, ic, 1.6),
            T_TABLE => draw_icon(gr, ICON_TABLE, &icr, ic, 1.6),
            T_PHOTO => draw_icon(gr, ICON_PHOTO, &icr, ic, 1.6),
            T_LINK => draw_icon(gr, ICON_LINK, &icr, ic, 1.6),
            T_MATH => draw_icon(gr, ICON_SIGMA, &icr, ic, 1.6),
            T_SYNC => {
                draw_icon(gr, ICON_CLOUD, &icr, ic, 1.5);
                let mut dot = col::TEXT3;
                if !st.auto_sync_enabled {
                    dot = col::ORANGE;
                } else if st.connected_peers > 0 || st.ssh_connected {
                    dot = col::GREEN;
                }
                let db = SolidBrush::new(dot);
                gr.fill_ellipse(&db, cx + SF(4.0), cy + SF(4.0), SF(6.0), SF(6.0));
                let dw = Pen::new(col::rgba(255, 250, 250, 252), SF(1.0));
                gr.draw_ellipse(&dw, cx + SF(4.0), cy + SF(4.0), SF(6.0), SF(6.0));
            }
            T_SHARE => draw_icon(gr, ICON_SHARE, &icr, ic, 1.6),
            T_MORE => draw_icon(gr, ICON_MORE, &icr, ic, 1.6),
            _ => {}
        }
    }

    // Search pill
    let sr = RectF::new(
        g().search_x as f32,
        g().search_y as f32,
        g().search_w as f32,
        g().search_h as f32,
    );
    fill_round(gr, &sr, sr.Height * 0.5, col::SEARCH_BG);
    draw_icon(
        gr,
        ICON_SEARCH,
        &RectF::new(
            sr.X + SF(9.0),
            sr.Y + (sr.Height - SF(15.0)) * 0.5,
            SF(15.0),
            SF(15.0),
        ),
        col::TEXT3,
        1.6,
    );
}

unsafe fn is_side_item_selected(it: &SideItem) -> bool {
    if it.r#type == 0 {
        return false;
    }
    if it.r#type == 5 {
        return g().query.is_empty() && g().tag == it.key;
    }
    if !g().query.is_empty() {
        return false;
    }
    if it.r#type == 1 {
        return g().folder == "All Notes" && g().tag.is_empty();
    }
    if it.r#type == 2 {
        return g().folder == "Recently Deleted";
    }
    if it.r#type == 3 {
        return g().folder == it.key && g().tag.is_empty();
    }
    if it.r#type == 4 {
        return g().folder == "Locked";
    }
    false
}

unsafe fn draw_sidebar(gr: &Graphics) {
    let w = g().sidebar_w;
    if w <= 0 {
        return;
    }
    let top = S(52);
    let footer_h = S(46);
    let bg = SolidBrush::new(col::SIDEBAR);
    gr.fill_rectangle(&bg, 0.0, top as f32, w as f32, (g().H - top) as f32);
    let hair = Pen::new(col::HAIR, SF(1.0));
    gr.draw_line(
        &hair,
        w as f32 - 0.5,
        top as f32,
        w as f32 - 0.5,
        g().H as f32,
    );

    let st = gr.save();
    gr.set_clip(&RectF::new(
        0.0,
        top as f32,
        w as f32,
        (g().H - top - footer_h) as f32,
    ));
    let now = now_ms();
    let side = g().side.clone();
    let sel_idx = side
        .iter()
        .position(|it| it.r#type != 0 && is_side_item_selected(it));
    let sel_key = sel_idx
        .map(|i| format!("{}:{}", side[i].r#type, side[i].key))
        .unwrap_or_default();
    let y_start = top + S(12) - g().sidebar_scroll;
    let sel_rc = sel_idx.map(|i| {
        let yy = (y_start + i as i32 * S(30)) as f32;
        RectF::new(
            SF(10.0),
            yy + S(1) as f32,
            (w - S(20)).max(0) as f32,
            S(28) as f32,
        )
    });
    if g().side_sel_last != sel_key {
        let had_prev = !g().side_sel_last.is_empty();
        let old = g().side_sel_last_rc;
        if let Some(rc) = sel_rc {
            if had_prev && old.right > old.left && old.bottom > old.top {
                g().side_sel_old = old;
                g().side_sel_has_old = true;
                g().side_sel_anim.start(now, 0.0, 1.0, 240.0, Easing::EaseOutCubic);
                ensure_anim_timer();
            } else {
                g().side_sel_has_old = false;
                g().side_sel_anim.snap(1.0);
            }
            g().side_sel_last_rc = to_rect(&rc);
        } else {
            g().side_sel_has_old = false;
            g().side_sel_anim.snap(0.0);
            g().side_sel_last_rc = zero_rect();
        }
        g().side_sel_last = sel_key;
    } else if let Some(rc) = sel_rc {
        g().side_sel_last_rc = to_rect(&rc);
    }
    if let Some(rc) = sel_rc {
        let t = g().side_sel_anim.get(now).clamp(0.0, 1.0);
        if g().side_sel_has_old {
            let old = from_rect(g().side_sel_old);
            let rr = crate::anim::lerp_rect(old, rc, t);
            fill_round(gr, &rr, SF(7.0), col::SIDEBAR_SEL);
        } else if t > 0.004 {
            fill_round(
                gr,
                &rc,
                SF(7.0),
                with_alpha(col::SIDEBAR_SEL, (t * 255.0).round() as u8),
            );
        }
    }
    let mut y = y_start;
    for (i, it) in side.iter().enumerate() {
        let h = S(30);
        if it.r#type == 0 {
            draw_text(
                gr,
                &it.label,
                fonts().semi11,
                &RectF::new(
                    S(18) as f32,
                    (y + S(2)) as f32,
                    (w - S(28)) as f32,
                    S(26) as f32,
                ),
                col::TEXT3,
                0,
                false,
                true,
            );
            y += h;
            continue;
        }
        let row = RectF::new(
            SF(10.0),
            (y + S(1)) as f32,
            (w - S(20)) as f32,
            S(28) as f32,
        );
        let selected = is_side_item_selected(it);
        let hov = hover_t(HK_SIDE, it.r#type, i as i32);
        if !selected && hov > 0.004 {
            fill_round(
                gr,
                &row,
                SF(7.0),
                with_alpha(col::SIDEBAR_HOVER, (hov * 255.0).round() as u8),
            );
        }

        let mut ic = if it.r#type == 1 || it.r#type == 3 {
            col::FOLDER_GOLD
        } else {
            col::TEXT3
        };
        if it.r#type == 4 {
            ic = col::ORANGE;
        }
        if it.r#type == 5 {
            ic = col::TEXT2;
        }
        let icr = RectF::new(
            row.X + SF(10.0),
            row.Y + (row.Height - SF(16.0)) * 0.5,
            SF(16.0),
            SF(16.0),
        );
        match it.icon {
            ICON_NOTE => draw_icon(gr, ICON_NOTE, &icr, ic, 1.5),
            ICON_TRASH => draw_icon(gr, ICON_TRASH, &icr, ic, 1.5),
            ICON_FOLDER => draw_icon(gr, ICON_FOLDER, &icr, ic, 1.5),
            ICON_LOCK => draw_icon(gr, ICON_LOCK, &icr, ic, 1.5),
            ICON_TAG => draw_icon(gr, ICON_TAG, &icr, ic, 1.5),
            _ => {}
        }
        let lr = RectF::new(
            row.X + SF(33.0),
            row.Y,
            row.Width - SF(33.0) - SF(40.0),
            row.Height,
        );
        let fnt = if selected { fonts().semi13 } else { fonts().ui13 };
        draw_text(gr, &it.label, fnt, &lr, col::TEXT, 0, true, true);
        if it.count > 0 {
            draw_text(
                gr,
                &it.count.to_string(),
                fonts().ui11,
                &RectF::new(
                    row.X + row.Width - SF(42.0),
                    row.Y,
                    SF(32.0),
                    row.Height,
                ),
                col::TEXT3,
                2,
                false,
                true,
            );
        }
        add_hit(HK_SIDE, it.r#type, i as i32, &row);
        y += h;
    }
    gr.restore(st);

    // Footer "New Folder"
    let fy = g().H - footer_h;
    let fb = SolidBrush::new(col::SIDEBAR);
    gr.fill_rectangle(&fb, 0.0, fy as f32, w as f32, footer_h as f32);
    gr.draw_line(&hair, 0.0, fy as f32 + 0.5, w as f32, fy as f32 + 0.5);
    let fhov = hover_t(HK_NEWFOLDER, 0, 0);
    let frow = RectF::new(
        SF(8.0),
        (fy + S(7)) as f32,
        (w - S(16)).max(0) as f32,
        S(32) as f32,
    );
    if fhov > 0.004 {
        fill_round(
            gr,
            &frow,
            SF(7.0),
            with_alpha(col::SIDEBAR_HOVER, (fhov * 255.0).round() as u8),
        );
    }
    draw_icon(
        gr,
        ICON_FOLDER_PLUS,
        &RectF::new(
            frow.X + SF(10.0),
            frow.Y + (frow.Height - SF(16.0)) * 0.5,
            SF(16.0),
            SF(16.0),
        ),
        col::FOLDER_GOLD,
        1.5,
    );
    draw_text(
        gr,
        "New Folder",
        fonts().ui13,
        &RectF::new(
            frow.X + SF(33.0),
            frow.Y,
            frow.Width - SF(40.0),
            frow.Height,
        ),
        col::TEXT,
        0,
        false,
        true,
    );
    add_hit(HK_NEWFOLDER, 0, 0, &frow);
}

unsafe fn draw_note_list(gr: &Graphics) {
    let list_x = g().sidebar_w;
    let list_w = g().list_w;
    let top = S(52);
    let header_h = S(66);
    let bg = SolidBrush::new(col::WINDOW);
    gr.fill_rectangle(
        &bg,
        list_x as f32,
        top as f32,
        list_w as f32,
        (g().H - top) as f32,
    );
    let hair = Pen::new(col::HAIR, SF(1.0));
    gr.draw_line(
        &hair,
        (list_x + list_w) as f32 - 0.5,
        top as f32,
        (list_x + list_w) as f32 - 0.5,
        g().H as f32,
    );

    // Header
    let now = now_ms();
    let lt = transition_progress(g().list_trans_start, g().list_trans_dur, now);
    let slide_y = SF(10.0) * (1.0 - lt);
    let slide_i = slide_y.round() as i32;
    let title = list_header_title();
    draw_text(
        gr,
        &title,
        fonts().title20,
        &RectF::new(
            (list_x + S(18)) as f32,
            top as f32 + slide_y,
            (list_w - S(62)) as f32,
            header_h as f32,
        ),
        col::TEXT,
        0,
        true,
        true,
    );
    let sort_r = RectF::new(
        (list_x + list_w - S(42)) as f32,
        (top + S(20)) as f32 + slide_y,
        SF(24.0),
        SF(24.0),
    );
    let shov = hover_t(HK_SORT, 0, 0);
    if shov > 0.004 {
        fill_round(
            gr,
            &sort_r,
            SF(6.0),
            with_alpha(col::HOVER, (shov * 255.0).round() as u8),
        );
    }
    {
        let sp = Pen::new(mix_color(col::TEXT2, col::TEXT, shov), SF(1.7));
        sp.set_start_cap(gdi::LINE_CAP_ROUND);
        sp.set_end_cap(gdi::LINE_CAP_ROUND);
        let sx = sort_r.X + SF(5.0);
        let sy = sort_r.Y + SF(6.0);
        gr.draw_line(&sp, sx, sy, sx + SF(14.0), sy);
        gr.draw_line(&sp, sx, sy + SF(5.0), sx + SF(10.0), sy + SF(5.0));
        gr.draw_line(&sp, sx, sy + SF(10.0), sx + SF(6.0), sy + SF(10.0));
    }
    add_hit(
        HK_SORT,
        0,
        0,
        &RectF::new(
            sort_r.X - SF(4.0),
            sort_r.Y - SF(4.0),
            sort_r.Width + SF(8.0),
            sort_r.Height + SF(8.0),
        ),
    );

    // Rows
    let st = gr.save();
    gr.set_clip(&RectF::new(
        list_x as f32,
        (top + header_h) as f32,
        list_w as f32,
        max(0, g().H - top - header_h) as f32,
    ));
    let rows = g().rows.clone();
    let mut scan_y = (top + header_h - g().list_scroll + slide_i) as f32;
    let mut sel_rc: Option<RectF> = None;
    for r in rows.iter() {
        if r.header {
            scan_y += S(28) as f32;
            continue;
        }
        if r.note.id == g().note_id {
            sel_rc = Some(RectF::new(
                (list_x + S(8)) as f32,
                scan_y + S(3) as f32,
                (list_w - S(16)).max(0) as f32,
                S(68) as f32,
            ));
            break;
        }
        scan_y += S(74) as f32;
    }
    let sel_key = if sel_rc.is_some() {
        g().note_id.clone()
    } else {
        String::new()
    };
    if g().list_sel_last != sel_key {
        let had_prev = !g().list_sel_last.is_empty();
        let old = g().list_sel_last_rc;
        if let Some(rc) = sel_rc {
            if had_prev && old.right > old.left && old.bottom > old.top {
                g().list_sel_old = old;
                g().list_sel_has_old = true;
                g().list_sel_anim.start(now, 0.0, 1.0, 240.0, Easing::EaseOutCubic);
                ensure_anim_timer();
            } else {
                g().list_sel_has_old = false;
                g().list_sel_anim.snap(1.0);
            }
            g().list_sel_last_rc = to_rect(&rc);
        } else {
            g().list_sel_has_old = false;
            g().list_sel_anim.snap(0.0);
            g().list_sel_last_rc = zero_rect();
        }
        g().list_sel_last = sel_key;
    } else if let Some(rc) = sel_rc {
        g().list_sel_last_rc = to_rect(&rc);
    }
    if let Some(rc) = sel_rc {
        let t = g().list_sel_anim.get(now).clamp(0.0, 1.0);
        if g().list_sel_has_old {
            let old = from_rect(g().list_sel_old);
            let rr = crate::anim::lerp_rect(old, rc, t);
            fill_round(gr, &rr, SF(9.0), col::SELECTION);
        } else if t > 0.004 {
            fill_round(
                gr,
                &rc,
                SF(9.0),
                with_alpha(col::SELECTION, (t * 255.0).round() as u8),
            );
        }
    }
    let mut y = top + header_h - g().list_scroll + slide_i;
    for (ri, row) in rows.iter().enumerate() {
        if row.header {
            let hh = S(28);
            let hr = RectF::new(list_x as f32, y as f32, list_w as f32, hh as f32);
            draw_text(
                gr,
                &row.label,
                fonts().semi11,
                &RectF::new(
                    (list_x + S(18)) as f32,
                    y as f32,
                    (list_w - S(48)) as f32,
                    hh as f32,
                ),
                col::TEXT3,
                0,
                false,
                true,
            );
            if row.label == "Pinned" {
                draw_chevron(
                    gr,
                    &RectF::new(
                        (list_x + list_w - S(34)) as f32,
                        (y + S(8)) as f32,
                        SF(12.0),
                        SF(12.0),
                    ),
                    col::TEXT3,
                    if g().pinned_collapsed { 1 } else { 2 },
                    1.5,
                );
            }
            add_hit(HK_SECTION, 0, ri as i32, &hr);
            y += hh;
            continue;
        }
        let rh = S(74);
        let rr = RectF::new(
            (list_x + S(8)) as f32,
            (y + S(3)) as f32,
            (list_w - S(16)) as f32,
            S(68) as f32,
        );
        let selected = row.note.id == g().note_id;
        let hov = hover_t(HK_NOTE, 0, ri as i32);
        if !selected && hov > 0.004 {
            fill_round(
                gr,
                &rr,
                SF(9.0),
                with_alpha(col::HOVER, (hov * 255.0).round() as u8),
            );
        }

        let tx = rr.X + SF(12.0);
        let mut tw = rr.Width - SF(24.0);
        if row.note.locked {
            tw -= SF(18.0);
        }
        let nt = if row.note.title.is_empty() {
            "New Note".to_string()
        } else {
            row.note.title.clone()
        };
        draw_note_list_title(gr, &nt, tx, rr.Y + SF(7.0), tw, SF(22.0));
        if row.note.locked {
            draw_icon(
                gr,
                ICON_LOCK,
                &RectF::new(
                    rr.X + rr.Width - SF(24.0),
                    rr.Y + SF(11.0),
                    SF(13.0),
                    SF(13.0),
                ),
                col::TEXT3,
                1.3,
            );
        }
        let date = format_relative_date(row.note.updated_at);
        let mut date_w = text_w(gr, &date, fonts().ui11) + SF(10.0);
        date_w = date_w.min(SF(24.0).max(tw * 0.55));
        let date_r = RectF::new(tx, rr.Y + SF(33.0), date_w, SF(18.0));
        draw_text(gr, &date, fonts().ui11, &date_r, col::TEXT2, 0, true, true);
        let sx = tx + date_w + SF(2.0);
        let sw = rr.X + rr.Width - SF(12.0) - sx;
        if sw > SF(18.0) {
            let tb = split_note(&row.note);
            let snip = extract_snippet(&tb.rest, 96);
            draw_text(
                gr,
                &snip,
                fonts().ui11,
                &RectF::new(sx, rr.Y + SF(33.0), sw, SF(18.0)),
                col::TEXT2,
                0,
                true,
                true,
            );
        }
        add_hit(HK_NOTE, 0, ri as i32, &rr);
        y += rh;
    }
    gr.restore(st);

    // Overlay scrollbar
    let view_h = g().H - top - header_h;
    if g().list_content_h > view_h && view_h > 0 {
        let track_x = (list_x + list_w - S(9)) as f32;
        let track_y = (top + header_h) as f32 + SF(3.0);
        let track_h = view_h as f32 - SF(6.0);
        let thumb_h = SF(30.0).max(track_h * view_h as f32 / g().list_content_h as f32);
        let max_scroll = max(1, g().list_content_h - view_h);
        let thumb_y = track_y + (track_h - thumb_h) * (g().list_scroll as f32 / max_scroll as f32);
        fill_round(
            gr,
            &RectF::new(track_x, thumb_y, SF(6.0), thumb_h),
            SF(3.0),
            gdi::argb(80, 120, 120, 128),
        );
    }
    if lt < 0.999 {
        let ov = SolidBrush::new(col::rgba(
            ((1.0 - lt) * 255.0).round().clamp(0.0, 255.0) as u8,
            255,
            255,
            255,
        ));
        gr.fill_rectangle(
            &ov,
            list_x as f32,
            top as f32,
            list_w as f32,
            (g().H - top) as f32,
        );
    }
}

unsafe fn paint_main(hdc: HDC) {
    let gr = Graphics::from_hdc(hdc);
    gr.set_smoothing_mode(gdi::SMOOTHING_ANTIALIAS);
    gr.set_text_rendering_hint(gdi::TEXT_RENDERING_CLEARTYPE);
    gr.set_pixel_offset_mode(gdi::PIXEL_OFFSET_HALF);

    g().hits.clear();
    let white = SolidBrush::new(col::WINDOW);
    gr.fill_rectangle(&white, 0.0, 0.0, g().W as f32, g().H as f32);

    draw_toolbar(&gr);
    draw_sidebar(&gr);
    draw_note_list(&gr);
}

unsafe fn menu_point_from_button(id: i32, pt: &mut POINT) {
    let mut rc = zero_rect();
    if button_rect(id, Some(&mut rc)) {
        pt.x = rc.left;
        pt.y = rc.bottom + S(2);
        ClientToScreen(g().hwnd, pt);
    } else {
        GetCursorPos(pt);
    }
}

unsafe fn activate_tool(id: i32) {
    let mut pt = POINT { x: 0, y: 0 };
    match id {
        T_SIDEBAR => {
            g().sidebar_visible = !g().sidebar_visible;
            let now = now_ms();
            let target = if g().sidebar_visible { 1.0 } else { 0.0 };
            let from = g().sidebar_anim.get(now).clamp(0.0, 1.0);
            if (from - target).abs() > 0.0001 {
                g().sidebar_anim.start_keyframes(
                    now,
                    target,
                    260.0,
                    &[
                        (0.0, from, Easing::Linear),
                        (0.68, from + (target - from) * 0.90, Easing::EaseOutCubic),
                        (1.0, target, Easing::EaseOutCubic),
                    ],
                );
                ensure_anim_timer();
            } else {
                g().sidebar_anim.snap(target);
            }
            compute_layout();
            invalidate_all();
        }
        T_BACK => navigate_history(-1),
        T_FORWARD => navigate_history(1),
        T_STYLE => {
            if !can_edit_active() {
                return;
            }
            ensure_block_editing();
            menu_point_from_button(T_STYLE, &mut pt);
            show_style_menu(pt);
        }
        T_BOLD => run_editor_cmd("bold", ""),
        T_ITALIC => run_editor_cmd("italic", ""),
        T_STRIKE => run_editor_cmd("strike", ""),
        T_CHECKLIST => run_editor_cmd("insert", "todo"),
        T_TABLE => run_editor_cmd("insert", "table"),
        T_PHOTO => {
            if !can_edit_active() {
                return;
            }
            ensure_block_editing();
            ui_import_photo();
            if !g().hwnd_editor.is_null() {
                SetFocus(g().hwnd_editor);
            }
        }
        T_LINK => run_editor_cmd("link", ""),
        T_MATH => run_editor_cmd("insert", "math"),
        T_SYNC => {
            menu_point_from_button(T_SYNC, &mut pt);
            show_sync_menu(pt);
        }
        T_COMPOSE => create_new_note(),
        T_SHARE => {
            if !can_edit_active() {
                return;
            }
            menu_point_from_button(T_SHARE, &mut pt);
            show_share_menu(pt);
        }
        T_MORE => {
            if !has_active_note() {
                return;
            }
            menu_point_from_button(T_MORE, &mut pt);
            show_more_menu(pt);
        }
        T_DONE => set_edit_mode(false),
        _ => {}
    }
}

unsafe fn append_item(menu: HMENU, flags: u32, id: i32, text: &str) {
    let w = utf8_to_wide(text);
    AppendMenuW(menu, flags, id as usize, w.as_ptr());
}

unsafe fn handle_menu_cmd(cmd: i32) {
    if engine().is_none() {
        return;
    }
    match cmd {
        CMD_NEW_NOTE => create_new_note(),
        CMD_FOCUS_SEARCH => focus_search(),
        CMD_BOLD => run_editor_cmd("bold", ""),
        CMD_ITALIC => run_editor_cmd("italic", ""),
        CMD_STRIKE => run_editor_cmd("strike", ""),
        CMD_INLINE_CODE => run_editor_cmd("inlinecode", ""),
        CMD_LINK => run_editor_cmd("link", ""),
        CMD_FONT_SIZE_DEFAULT => run_editor_cmd("fontsize", "0"),
        n if n >= CMD_FONT_SIZE_FIRST && n < CMD_FONT_SIZE_FIRST + FONT_SIZE_OPTIONS.len() as i32 => {
            let size = FONT_SIZE_OPTIONS[(n - CMD_FONT_SIZE_FIRST) as usize];
            run_editor_cmd("fontsize", &size.to_string());
        }
        CMD_TEXT_COLOR => {
            match crate::ui_color_dialog::pick_color("Text Color", crate::ui_color_dialog::TEXT_COLOR_PALETTE) {
                Some(Some(c)) => run_editor_cmd("textcolor", &format!("#{:06X}", c & 0x00FF_FFFF)),
                Some(None) => run_editor_cmd("textcolor", ""),
                None => {}
            }
        }
        CMD_BG_COLOR => {
            match crate::ui_color_dialog::pick_color("Background Color", crate::ui_color_dialog::BG_COLOR_PALETTE) {
                Some(Some(c)) => run_editor_cmd("bgcolor", &format!("#{:06X}", c & 0x00FF_FFFF)),
                Some(None) => run_editor_cmd("bgcolor", ""),
                None => {}
            }
        }
        CMD_FMT_CHECKLIST => run_editor_cmd("insert", "todo"),
        CMD_INSERT_TABLE => run_editor_cmd("insert", "table"),
        CMD_INSERT_MATH => run_editor_cmd("insert", "math"),
        CMD_INSERT_CODE => run_editor_cmd("insert", "code"),
        CMD_INSERT_DIVIDER => run_editor_cmd("insert", "divider"),
        CMD_INSERT_IMAGE => {
            if !can_edit_active() {
                return;
            }
            ensure_block_editing();
            ui_import_photo();
            if !g().hwnd_editor.is_null() {
                SetFocus(g().hwnd_editor);
            }
        }
        CMD_UNDO => run_editor_cmd("undo", ""),
        CMD_REDO => run_editor_cmd("redo", ""),
        CMD_SAVE => save_editor(true),
        CMD_NEW_FOLDER => create_new_folder(),
        CMD_SORT_UPDATED => {
            g().sort_mode = 0;
            reload_data();
            start_list_transition();
            invalidate_all();
        }
        CMD_SORT_CREATED => {
            g().sort_mode = 1;
            reload_data();
            start_list_transition();
            invalidate_all();
        }
        CMD_SORT_TITLE => {
            g().sort_mode = 2;
            reload_data();
            start_list_transition();
            invalidate_all();
        }
        CMD_EXPORT => export_note_markdown(),
        CMD_COPY_TEXT => copy_note_text(),
        CMD_PIN => toggle_pin_active(),
        CMD_LOCK => lock_active_note(),
        CMD_DELETE => delete_active_note(),
        CMD_RESTORE => restore_active_note(),
        CMD_PURGE => purge_active_note(),
        CMD_AUTOSYNC => {
            let e = engine().unwrap();
            e.set_auto_sync(!e.auto_sync_enabled());
            refresh_status();
            invalidate_all();
        }
        CMD_SYNCNOW => {
            engine().unwrap().sync_now();
            refresh_status();
            invalidate_all();
        }
        CMD_LAN => show_lan_dialog(),
        CMD_SSH => show_ssh_dialog(),
        CMD_STYLE_TITLE => run_editor_cmd("convert", "heading1"),
        CMD_STYLE_H2 => run_editor_cmd("convert", "heading2"),
        CMD_STYLE_H3 => run_editor_cmd("convert", "heading3"),
        CMD_STYLE_BODY => run_editor_cmd("convert", "paragraph"),
        CMD_STYLE_BULLET => run_editor_cmd("convert", "bullet"),
        CMD_STYLE_NUM => run_editor_cmd("convert", "numbered"),
        CMD_STYLE_CHECK => run_editor_cmd("convert", "todo"),
        CMD_STYLE_QUOTE => run_editor_cmd("convert", "quote"),
        CMD_STYLE_CODE => run_editor_cmd("convert", "code"),
        CMD_STYLE_MATH => run_editor_cmd("convert", "math"),
        _ => {}
    }
}

unsafe fn delete_active_note() {
    if engine().is_none() || g().note_id.is_empty() {
        return;
    }
    let id = g().note_id.clone();
    let n = match engine().unwrap().store().get_note(&id) {
        Some(n) => n,
        None => return,
    };
    if n.deleted {
        purge_active_note();
        return;
    }
    save_editor(true);
    if engine().unwrap().delete_note_and_sync(&id, false) {
        end_edit_mode_animated();
        g().note_id.clear();
        reload_data();
        start_list_transition();
        ensure_selection_in_rows();
        load_editor_text();
        layout_children();
        invalidate_all();
    }
}

unsafe fn toggle_pin_active() {
    if engine().is_none() || g().note_id.is_empty() {
        return;
    }
    save_editor(true);
    let id = g().note_id.clone();
    if engine().unwrap().toggle_pin_and_sync(&id) {
        reload_data();
        start_list_transition();
        invalidate_all();
    }
}

unsafe fn lock_active_note() {
    if engine().is_none() || g().note_id.is_empty() {
        return;
    }
    let id = g().note_id.clone();
    let n = match engine().unwrap().store().get_note(&id) {
        Some(n) => n,
        None => return,
    };
    if !n.locked {
        let p1 = match prompt_text(
            "Lock Note",
            "Enter a passcode for this note:",
            true,
            "",
        ) {
            Some(p) => p,
            None => return,
        };
        if p1.is_empty() {
            return;
        }
        let p2 = match prompt_text("Lock Note", "Re-enter the passcode:", true, "") {
            Some(p) => p,
            None => return,
        };
        if p1 != p2 {
            let text = utf8_to_wide("The passcodes do not match.");
            let cap = utf8_to_wide("Lock Note");
            MessageBoxW(
                g().hwnd,
                text.as_ptr(),
                cap.as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
            return;
        }
        save_editor(true);
        if engine().unwrap().store().set_lock(&id, &p1) {
            g().unlocked.insert(id);
            reload_data();
            invalidate_all();
        }
    } else if g().unlocked.contains(g().note_id.as_str()) {
        let pass = match prompt_text(
            "Remove Lock",
            "Enter the passcode to remove the lock:",
            true,
            "",
        ) {
            Some(p) => p,
            None => return,
        };
        if engine().unwrap().store().remove_lock(&id, &pass) {
            g().unlocked.remove(&id);
            reload_data();
            invalidate_all();
        } else {
            let text = utf8_to_wide("Incorrect passcode.");
            let cap = utf8_to_wide("Remove Lock");
            MessageBoxW(
                g().hwnd,
                text.as_ptr(),
                cap.as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
        }
    } else {
        request_unlock();
    }
}

unsafe fn create_new_folder() {
    if engine().is_none() {
        return;
    }
    let name = match prompt_text("New Folder", "Folder name:", false, "") {
        Some(v) => v,
        None => return,
    };
    let folder = trim_ascii(&name);
    if folder.is_empty() {
        return;
    }
    if !engine().unwrap().store().create_folder(&folder) {
        let text = utf8_to_wide("A folder with that name already exists.");
        let cap = utf8_to_wide("New Folder");
        MessageBoxW(
            g().hwnd,
            text.as_ptr(),
            cap.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
        return;
    }
    reload_data();
    select_folder(&folder, "");
}

unsafe fn show_note_menu(pt: POINT) {
    if engine().is_none() || g().note_id.is_empty() {
        return;
    }
    let id = g().note_id.clone();
    let n = match engine().unwrap().store().get_note(&id) {
        Some(n) => n,
        None => return,
    };
    let editable = note_editable(&n);
    let unlocked = g().unlocked.contains(g().note_id.as_str());
    let menu = CreatePopupMenu();
    append_item(
        menu,
        MF_STRING,
        CMD_PIN,
        if n.pinned { "Unpin Note" } else { "Pin Note" },
    );
    if !n.deleted {
        let lock_label = if !n.locked {
            "Lock Note"
        } else if unlocked {
            "Remove Lock"
        } else {
            "Unlock Note"
        };
        append_item(menu, MF_STRING, CMD_LOCK, lock_label);
    }
    append_item(menu, MF_SEPARATOR, 0, "");
    append_item(menu, MF_STRING, CMD_EXPORT, "Export as Markdown…");
    append_item(menu, MF_STRING, CMD_COPY_TEXT, "Copy as Text");
    append_item(menu, MF_SEPARATOR, 0, "");
    if n.deleted {
        append_item(menu, MF_STRING, CMD_RESTORE, "Restore Note");
        append_item(menu, MF_STRING, CMD_PURGE, "Delete Permanently…");
    } else {
        append_item(menu, MF_STRING, CMD_DELETE, "Delete Note");
    }
    if !editable && !n.deleted {
        EnableMenuItem(menu, CMD_EXPORT as u32, MF_BYCOMMAND | MF_GRAYED);
        EnableMenuItem(menu, CMD_COPY_TEXT as u32, MF_BYCOMMAND | MF_GRAYED);
    }
    let cmd = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        g().hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    if cmd != 0 {
        handle_menu_cmd(cmd);
    }
}

unsafe fn show_sort_menu(pt: POINT) {
    let menu = CreatePopupMenu();
    append_item(menu, MF_STRING, CMD_SORT_UPDATED, "Date Edited");
    append_item(menu, MF_STRING, CMD_SORT_CREATED, "Date Created");
    append_item(menu, MF_STRING, CMD_SORT_TITLE, "Title");
    let check = if g().sort_mode == 0 {
        CMD_SORT_UPDATED
    } else if g().sort_mode == 1 {
        CMD_SORT_CREATED
    } else {
        CMD_SORT_TITLE
    };
    CheckMenuRadioItem(
        menu,
        CMD_SORT_UPDATED as u32,
        CMD_SORT_TITLE as u32,
        check as u32,
        MF_BYCOMMAND,
    );
    let cmd = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        g().hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    if cmd != 0 {
        handle_menu_cmd(cmd);
    }
}

unsafe fn show_style_menu(pt: POINT) {
    if !can_edit_active() {
        return;
    }
    let menu = CreatePopupMenu();
    append_item(menu, MF_STRING, CMD_BOLD, "Bold");
    append_item(menu, MF_STRING, CMD_ITALIC, "Italic");
    append_item(menu, MF_STRING, CMD_STRIKE, "Strikethrough");
    append_item(menu, MF_STRING, CMD_TEXT_COLOR, "Text Color…");
    append_item(menu, MF_STRING, CMD_BG_COLOR, "Background Color…");
    let size_menu = CreatePopupMenu();
    append_item(size_menu, MF_STRING, CMD_FONT_SIZE_DEFAULT, "Default Size");
    for (i, &size) in FONT_SIZE_OPTIONS.iter().enumerate() {
        append_item(size_menu, MF_STRING, CMD_FONT_SIZE_FIRST + i as i32, &format!("{} px", size));
    }
    AppendMenuW(menu, MF_POPUP, size_menu as usize, utf8_to_wide("Font Size").as_ptr());
    append_item(menu, MF_STRING, CMD_INLINE_CODE, "Inline Code");
    append_item(menu, MF_STRING, CMD_LINK, "Link…");
    append_item(menu, MF_SEPARATOR, 0, "");
    append_item(menu, MF_STRING, CMD_STYLE_TITLE, "Title");
    append_item(menu, MF_STRING, CMD_STYLE_H2, "Heading");
    append_item(menu, MF_STRING, CMD_STYLE_H3, "Subheading");
    append_item(menu, MF_STRING, CMD_STYLE_BODY, "Body Text");
    append_item(menu, MF_SEPARATOR, 0, "");
    append_item(menu, MF_STRING, CMD_STYLE_BULLET, "Bulleted List");
    append_item(menu, MF_STRING, CMD_STYLE_NUM, "Numbered List");
    append_item(menu, MF_STRING, CMD_STYLE_CHECK, "Checklist");
    append_item(menu, MF_STRING, CMD_STYLE_QUOTE, "Block Quote");
    append_item(menu, MF_STRING, CMD_STYLE_CODE, "Code Block");
    append_item(menu, MF_STRING, CMD_STYLE_MATH, "LaTeX Math");
    append_item(menu, MF_STRING, CMD_INSERT_TABLE, "Table");
    append_item(menu, MF_STRING, CMD_INSERT_DIVIDER, "Divider");
    append_item(menu, MF_STRING, CMD_INSERT_IMAGE, "Image…");
    append_item(menu, MF_SEPARATOR, 0, "");
    append_item(menu, MF_STRING, CMD_UNDO, "Undo");
    append_item(menu, MF_STRING, CMD_REDO, "Redo");
    let cmd = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        g().hwnd,
        std::ptr::null(),
    );
    DestroyMenu(size_menu);
    DestroyMenu(menu);
    if cmd != 0 {
        handle_menu_cmd(cmd);
    }
    if g().edit_mode && !g().hwnd_editor.is_null() {
        SetFocus(g().hwnd_editor);
    }
}

unsafe fn show_sync_menu(pt: POINT) {
    if engine().is_none() {
        return;
    }
    let menu = CreatePopupMenu();
    append_item(menu, MF_STRING, CMD_AUTOSYNC, "Automatic Sync");
    CheckMenuItem(
        menu,
        CMD_AUTOSYNC as u32,
        MF_BYCOMMAND
            | if engine().unwrap().auto_sync_enabled() {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            },
    );
    append_item(menu, MF_STRING, CMD_SYNCNOW, "Sync Now");
    append_item(menu, MF_SEPARATOR, 0, "");
    append_item(menu, MF_STRING, CMD_LAN, "Connect LAN Peer…");
    append_item(menu, MF_STRING, CMD_SSH, "SSH Sync Settings…");
    let cmd = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        g().hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    if cmd != 0 {
        handle_menu_cmd(cmd);
    }
}

unsafe fn show_share_menu(pt: POINT) {
    if engine().is_none() || g().note_id.is_empty() {
        return;
    }
    let id = g().note_id.clone();
    let n = match engine().unwrap().store().get_note(&id) {
        Some(n) => n,
        None => return,
    };
    if !note_editable(&n) {
        return;
    }
    let menu = CreatePopupMenu();
    append_item(menu, MF_STRING, CMD_COPY_TEXT, "Copy as Text");
    append_item(menu, MF_STRING, CMD_EXPORT, "Export as Markdown…");
    let cmd = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        g().hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    if cmd != 0 {
        handle_menu_cmd(cmd);
    }
}

unsafe fn show_more_menu(pt: POINT) {
    if engine().is_none() || g().note_id.is_empty() {
        return;
    }
    let id = g().note_id.clone();
    let n = match engine().unwrap().store().get_note(&id) {
        Some(n) => n,
        None => return,
    };
    let editable = note_editable(&n);
    let unlocked = g().unlocked.contains(g().note_id.as_str());
    let menu = CreatePopupMenu();
    append_item(
        menu,
        MF_STRING | if editable { 0 } else { MF_GRAYED },
        CMD_PIN,
        if n.pinned { "Unpin Note" } else { "Pin Note" },
    );
    if !n.deleted {
        let lock_label = if !n.locked {
            "Lock Note"
        } else if unlocked {
            "Remove Lock"
        } else {
            "Unlock Note"
        };
        append_item(menu, MF_STRING, CMD_LOCK, lock_label);
    }
    if n.deleted {
        append_item(menu, MF_STRING, CMD_RESTORE, "Restore Note");
        append_item(menu, MF_STRING, CMD_PURGE, "Delete Permanently…");
    } else {
        append_item(menu, MF_STRING, CMD_DELETE, "Delete Note");
    }
    append_item(menu, MF_SEPARATOR, 0, "");
    append_item(menu, MF_STRING, CMD_EXPORT, "Export as Markdown…");
    append_item(menu, MF_SEPARATOR, 0, "");
    append_item(menu, MF_STRING, CMD_LAN, "Connect LAN Peer…");
    append_item(menu, MF_STRING, CMD_SSH, "SSH Sync Settings…");
    let cmd = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        g().hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    if cmd != 0 {
        handle_menu_cmd(cmd);
    }
}

unsafe fn copy_to_clipboard(text: &str) {
    if OpenClipboard(g().hwnd) == 0 {
        return;
    }
    EmptyClipboard();
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let bytes = wide.len() * std::mem::size_of::<u16>();
    let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if !mem.is_null() {
        let ptr = GlobalLock(mem);
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, bytes);
            GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT, mem as HANDLE);
        } else {
            GlobalFree(mem);
        }
    }
    CloseClipboard();
}

unsafe fn copy_note_text() {
    if engine().is_none() || g().note_id.is_empty() {
        return;
    }
    let id = g().note_id.clone();
    let n = match engine().unwrap().store().get_note(&id) {
        Some(n) => n,
        None => return,
    };
    let tb = split_note(&n);
    let mut out = tb.title.clone();
    if !tb.rest.is_empty() {
        out.push_str("

");
        out.push_str(&tb.rest);
    }
    copy_to_clipboard(&out);
}

unsafe fn copy_note_markdown() {
    if engine().is_none() || g().note_id.is_empty() {
        return;
    }
    let id = g().note_id.clone();
    if engine().unwrap().store().get_note(&id).is_none() {
        return;
    }
    save_editor(true);
    let n = match engine().unwrap().store().get_note(&id) {
        Some(n) => n,
        None => return,
    };
    copy_to_clipboard(&n.body);
}

unsafe fn export_note_markdown() {
    if engine().is_none() || g().note_id.is_empty() {
        return;
    }
    save_editor(true);
    let id = g().note_id.clone();
    let n = match engine().unwrap().store().get_note(&id) {
        Some(n) => n,
        None => return,
    };
    let tb = split_note(&n);
    let mut title: Vec<char> = tb.title.chars().collect();
    for ch in title.iter_mut() {
        if *ch == '/' || *ch == '\\' || *ch == ':' || *ch == '*' || *ch == '?'
            || *ch == '"' || *ch == '<' || *ch == '>' || *ch == '|'
        {
            *ch = '_';
        }
    }
    let mut suggested: String = title.into_iter().collect();
    if suggested.is_empty() {
        suggested = "Note".to_string();
    }
    suggested.push_str(".md");
    let mut file = vec![0u16; MAX_PATH_LEN];
    let su = suggested.encode_utf16().collect::<Vec<u16>>();
    let copylen = min(su.len(), MAX_PATH_LEN - 1);
    file[..copylen].copy_from_slice(&su[..copylen]);
    let filter = wide_double_null("Markdown Files (*.md)\0*.md\0All Files (*.*)\0*.*\0");
    let defext = utf8_to_wide("md");
    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = g().hwnd;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = MAX_PATH_LEN as u32;
    ofn.lpstrDefExt = defext.as_ptr();
    ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST;
    if GetSaveFileNameW(&mut ofn) == 0 {
        return;
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    let path = wide_to_utf8(&file[..len]);
    let ok = std::fs::write(&path, n.body.as_bytes()).is_ok();
    if !ok {
        let text = utf8_to_wide("Could not save the file.");
        let cap = utf8_to_wide("Export");
        MessageBoxW(
            g().hwnd,
            text.as_ptr(),
            cap.as_ptr(),
            MB_OK | MB_ICONWARNING,
        );
    }
}

const IDC_LAN_LIST: i32 = 3101;
const IDC_LAN_STATUS: i32 = 3102;
const IDC_LAN_CONNECT: i32 = 3103;
const IDC_LAN_MANUAL: i32 = 3104;
const IDEDIT: i32 = 3001;

fn parse_host_port(input: &str, host: &mut String, port: &mut u16) {
    *host = trim_ascii(input);
    *port = 48321;
    if let Some(colon) = host.rfind(':') {
        let p = host[colon + 1..].to_string();
        let h = host[..colon].to_string();
        *host = h;
        if let Ok(val) = p.trim().parse::<i32>() {
            if val > 0 && val <= 65535 {
                *port = val as u16;
            }
        }
    }
}

struct LanDialogState {
    list: HWND,
    status: HWND,
    connect_btn: HWND,
    peers: Vec<PeerInfo>,
    connecting_id: String,
    message: String,
    has_message: bool,
}

impl LanDialogState {
    fn new() -> LanDialogState {
        LanDialogState {
            list: std::ptr::null_mut(),
            status: std::ptr::null_mut(),
            connect_btn: std::ptr::null_mut(),
            peers: Vec::new(),
            connecting_id: String::new(),
            message: String::new(),
            has_message: false,
        }
    }
}

fn peer_state_label(p: &PeerInfo) -> &'static str {
    let st = if p.connection_state.is_empty() {
        if p.connected { "connected" } else { "disconnected" }
    } else {
        p.connection_state.as_str()
    };
    if st == "binded" {
        return "Binded";
    }
    if st == "connected" {
        return "Connected";
    }
    "Disconnected"
}

fn peer_list_label(p: &PeerInfo) -> String {
    let mut line = p.device_name.clone();
    if !p.platform.is_empty() {
        line.push_str(&format!("  ({})", p.platform));
    }
    line.push_str(&format!("  — {}", peer_state_label(p)));
    line.push_str(&format!("    {}:{}", p.ip, p.port));
    line
}

unsafe fn lan_dialog_refresh(ls: *mut LanDialogState) {
    if ls.is_null() || engine().is_none() {
        return;
    }
    let peers = engine().unwrap().peers();
    let mut changed = peers.len() != (*ls).peers.len();
    if !changed {
        for i in 0..peers.len() {
            let a = &peers[i];
            let b = &(&(*ls).peers)[i];
            if a.device_id != b.device_id
                || a.device_name != b.device_name
                || a.platform != b.platform
                || a.ip != b.ip
                || a.port != b.port
                || a.connected != b.connected
                || a.connection_state != b.connection_state
            {
                changed = true;
                break;
            }
        }
    }
    if changed {
        let prev_sel = SendMessageW((*ls).list, LB_GETCURSEL, 0, 0) as i32;
        let mut prev_id = String::new();
        if prev_sel >= 0 && (prev_sel as usize) < (*ls).peers.len() {
            prev_id = (&(*ls).peers)[prev_sel as usize].device_id.clone();
        }
        SendMessageW((*ls).list, WM_SETREDRAW, FALSE as usize, 0);
        SendMessageW((*ls).list, LB_RESETCONTENT, 0, 0);
        for p in &peers {
            let label = peer_list_label(p);
            let w = utf8_to_wide(&label);
            SendMessageW((*ls).list, LB_ADDSTRING, 0, w.as_ptr() as isize);
        }
        SendMessageW((*ls).list, WM_SETREDRAW, TRUE as usize, 0);
        InvalidateRect((*ls).list, std::ptr::null(), TRUE);
        let mut new_sel: i32 = -1;
        for i in 0..peers.len() {
            if peers[i].device_id == prev_id {
                new_sel = i as i32;
                break;
            }
        }
        if new_sel < 0 && !peers.is_empty() {
            new_sel = 0;
            for i in 0..peers.len() {
                if !peers[i].connected {
                    new_sel = i as i32;
                    break;
                }
            }
        }
        if new_sel >= 0 {
            SendMessageW((*ls).list, LB_SETCURSEL, new_sel as usize, 0);
        }
        (*ls).peers = peers;
    } else {
        (*ls).peers = peers;
    }

    let mut binded_count = 0;
    let mut connected_count = 0;
    for p in &(*ls).peers {
        if p.connection_state == "binded" {
            binded_count += 1;
        } else if p.connection_state == "connected" || p.connected {
            connected_count += 1;
        }
    }
    if !(&(*ls).connecting_id).is_empty() {
        let cid = (*ls).connecting_id.clone();
        for p in &(*ls).peers {
            if p.device_id == cid && p.connected {
                (*ls).connecting_id.clear();
                (*ls).has_message = false;
                break;
            }
        }
    }

    let sel = SendMessageW((*ls).list, LB_GETCURSEL, 0, 0) as i32;
    let has_sel = sel >= 0 && (sel as usize) < (*ls).peers.len();
    let mut sel_state = if has_sel {
        (&(*ls).peers)[sel as usize].connection_state.clone()
    } else {
        "disconnected".to_string()
    };
    if sel_state.is_empty() && has_sel {
        sel_state = if (&(*ls).peers)[sel as usize].connected {
            "connected".to_string()
        } else {
            "disconnected".to_string()
        };
    }
    let sel_binded = has_sel && sel_state == "binded";
    let can_connect = has_sel && !sel_binded;
    if !(*ls).connect_btn.is_null() {
        EnableWindow((*ls).connect_btn, if can_connect { TRUE } else { FALSE });
        let label = if sel_binded {
            "Binded"
        } else if has_sel && sel_state == "connected" {
            "Bind (two-way)"
        } else {
            "Connect"
        };
        let lw = utf8_to_wide(label);
        SetWindowTextW((*ls).connect_btn, lw.as_ptr());
    }

    let status_text: String = if (*ls).has_message {
        (*ls).message.clone()
    } else if (*ls).peers.is_empty() {
        "Scanning your local network for ConiNote devices…".to_string()
    } else if binded_count > 0 {
        "Binded. Two-way sync active — notes sync automatically in real time.".to_string()
    } else if connected_count > 0 {
        "Connected (one-way). Select the device and click Bind to enable two-way sync.".to_string()
    } else {
        "Disconnected. Select a discovered device and click Connect to sync notes.".to_string()
    };
    if !(*ls).status.is_null() {
        let sw = utf8_to_wide(&status_text);
        SetWindowTextW((*ls).status, sw.as_ptr());
    }
}

unsafe fn lan_dialog_connect_selected(hwnd: HWND, ls: *mut LanDialogState) {
    if ls.is_null() || engine().is_none() {
        return;
    }
    let sel = SendMessageW((*ls).list, LB_GETCURSEL, 0, 0) as i32;
    if sel < 0 || (sel as usize) >= (*ls).peers.len() {
        return;
    }
    let p = (&(*ls).peers)[sel as usize].clone();
    if p.connection_state == "binded" {
        return;
    }
    if !engine().unwrap().auto_sync_enabled() {
        engine().unwrap().set_auto_sync(true);
    }
    let target = format!("{} ({}:{})", p.device_name, p.ip, p.port);
    (*ls).connecting_id = p.device_id.clone();
    (*ls).message = format!("Connecting to {}…", target);
    (*ls).has_message = true;
    if !(*ls).status.is_null() {
        let mw = utf8_to_wide(&(*ls).message);
        SetWindowTextW((*ls).status, mw.as_ptr());
    }
    if !(*ls).connect_btn.is_null() {
        EnableWindow((*ls).connect_btn, FALSE);
    }
    UpdateWindow(hwnd);
    let ok = engine().unwrap().connect_peer(&p.ip, p.port);
    if !ok {
        (*ls).connecting_id.clear();
        (*ls).message = format!(
            "Could not connect to {}. Make sure ConiNote is open on both devices and they are on the same network.",
            target
        );
        (*ls).has_message = true;
    } else {
        (*ls).has_message = false;
    }
    refresh_status();
    invalidate_all();
    lan_dialog_refresh(ls);
}

unsafe fn lan_dialog_manual_connect(hwnd: HWND, ls: *mut LanDialogState) {
    if ls.is_null() || engine().is_none() {
        return;
    }
    SetForegroundWindow(hwnd);
    let addr = match prompt_text(
        "LAN Sync",
        "Enter an address to connect (IP or IP:port):",
        false,
        "",
    ) {
        Some(a) => a,
        None => return,
    };
    let input = trim_ascii(&addr);
    if input.is_empty() {
        return;
    }
    let mut host = String::new();
    let mut port: u16 = 48321;
    parse_host_port(&input, &mut host, &mut port);
    if host.is_empty() {
        return;
    }
    if !engine().unwrap().auto_sync_enabled() {
        engine().unwrap().set_auto_sync(true);
    }
    let target = format!("{}:{}", host, port);
    (*ls).connecting_id.clear();
    (*ls).message = format!("Connecting to {}…", target);
    (*ls).has_message = true;
    if !(*ls).status.is_null() {
        let mw = utf8_to_wide(&(*ls).message);
        SetWindowTextW((*ls).status, mw.as_ptr());
    }
    UpdateWindow(hwnd);
    let ok = engine().unwrap().connect_peer(&host, port);
    if !ok {
        (*ls).message = format!(
            "Could not connect to {}. Make sure ConiNote is open on that device and both devices are on the same network.",
            target
        );
        (*ls).has_message = true;
    } else {
        (*ls).has_message = false;
    }
    refresh_status();
    invalidate_all();
    lan_dialog_refresh(ls);
}

unsafe fn lan_dialog_msg(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    ls: *mut LanDialogState,
) -> Option<LRESULT> {
    match msg {
        WM_NCCREATE => {
            let cs = lp as *const CREATESTRUCTW;
            if !cs.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
            }
            None
        }
        WM_CREATE => {
            if ls.is_null() {
                return None;
            }
            let w = S(480);
            let cls_static = utf8_to_wide("STATIC");
            let cls_button = utf8_to_wide("BUTTON");
            let cls_listbox = utf8_to_wide("LISTBOX");
            let title_text = utf8_to_wide("Devices on your local network");
            let scanning = utf8_to_wide("Scanning your local network…");
            let empty = utf8_to_wide("");
            let connect_text = utf8_to_wide("Connect");
            let manual_text = utf8_to_wide("Manual Address…");
            let close_text = utf8_to_wide("Close");
            let hi = GetModuleHandleW(std::ptr::null());

            let title = CreateWindowExW(
                0,
                cls_static.as_ptr(),
                title_text.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                S(20),
                S(16),
                w - S(40),
                S(24),
                hwnd,
                std::ptr::null_mut(),
                hi,
                std::ptr::null(),
            );
            (*ls).status = CreateWindowExW(
                0,
                cls_static.as_ptr(),
                scanning.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                S(20),
                S(42),
                w - S(40),
                S(38),
                hwnd,
                (IDC_LAN_STATUS as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            (*ls).list = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                cls_listbox.as_ptr(),
                empty.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_VSCROLL
                    | WS_TABSTOP
                    | (LBS_NOTIFY as u32)
                    | (LBS_NOINTEGRALHEIGHT as u32),
                S(20),
                S(86),
                w - S(40),
                S(176),
                hwnd,
                (IDC_LAN_LIST as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            (*ls).connect_btn = CreateWindowExW(
                0,
                cls_button.as_ptr(),
                connect_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_DEFPUSHBUTTON as u32),
                S(20),
                S(278),
                S(112),
                S(32),
                hwnd,
                (IDC_LAN_CONNECT as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            let manual = CreateWindowExW(
                0,
                cls_button.as_ptr(),
                manual_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32),
                S(142),
                S(278),
                S(150),
                S(32),
                hwnd,
                (IDC_LAN_MANUAL as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            let close = CreateWindowExW(
                0,
                cls_button.as_ptr(),
                close_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32),
                w - S(20) - S(92),
                S(278),
                S(92),
                S(32),
                hwnd,
                (IDCANCEL as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            SendMessageW(title, WM_SETFONT, crate::ui::hf_dialog_title() as usize, 1);
            SendMessageW((*ls).status, WM_SETFONT, crate::ui::hf_ui() as usize, 1);
            SendMessageW((*ls).list, WM_SETFONT, crate::ui::hf_ui() as usize, 1);
            SendMessageW((*ls).connect_btn, WM_SETFONT, crate::ui::hf_ui() as usize, 1);
            SendMessageW(manual, WM_SETFONT, crate::ui::hf_ui() as usize, 1);
            SendMessageW(close, WM_SETFONT, crate::ui::hf_ui() as usize, 1);
            SetTimer(hwnd, 1, 350, None);
            Some(0)
        }
        WM_TIMER => {
            if wp == 1 {
                lan_dialog_refresh(ls);
                Some(0)
            } else {
                None
            }
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = wp as HDC;
            SetBkColor(hdc, gdi_rgb(255, 255, 255));
            SetTextColor(hdc, gdi_rgb(29, 29, 31));
            Some(br_white() as LRESULT)
        }
        WM_COMMAND => {
            let id = loword(wp) as i32;
            let code = hiword(wp);
            if ls.is_null() {
                return None;
            }
            if id == IDC_LAN_CONNECT && code == BN_CLICKED {
                lan_dialog_connect_selected(hwnd, ls);
                return Some(0);
            }
            if id == IDC_LAN_MANUAL && code == BN_CLICKED {
                lan_dialog_manual_connect(hwnd, ls);
                return Some(0);
            }
            if id == IDCANCEL && code == BN_CLICKED {
                DestroyWindow(hwnd);
                return Some(0);
            }
            if id == IDC_LAN_LIST {
                if code == LBN_DBLCLK {
                    lan_dialog_connect_selected(hwnd, ls);
                    return Some(0);
                }
                if code == LBN_SELCHANGE {
                    lan_dialog_refresh(ls);
                    return Some(0);
                }
            }
            None
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            Some(0)
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            Some(0)
        }
        _ => None,
    }
}

unsafe extern "system" fn LanDialogWndProc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    let ls = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LanDialogState;
    match lan_dialog_msg(hwnd, msg, wp, lp, ls) {
        Some(r) => r,
        None => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn show_lan_dialog() {
    if engine().is_none() {
        return;
    }
    let mut ls_box = Box::new(LanDialogState::new());
    let ls: *mut LanDialogState = &mut *ls_box;
    let prev_focus = GetFocus();
    let mut owner = GetActiveWindow();
    if owner.is_null() {
        owner = g().hwnd;
    }
    let w = S(480);
    let h = S(348);
    let mut orc = zero_rect();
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
    let cls = utf8_to_wide("ConiNoteLanDialog");
    let title = utf8_to_wide("LAN Sync");
    let dlg = CreateWindowExW(
        WS_EX_DLGMODALFRAME,
        cls.as_ptr(),
        title.as_ptr(),
        WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
        x,
        y,
        w,
        h,
        owner,
        std::ptr::null_mut(),
        GetModuleHandleW(std::ptr::null()),
        ls as *const c_void,
    );
    if dlg.is_null() {
        return;
    }
    if !owner.is_null() {
        EnableWindow(owner, FALSE);
    }
    if !(*ls).list.is_null() {
        SetFocus((*ls).list);
    }
    lan_dialog_refresh(ls);
    let mut msg: MSG = std::mem::zeroed();
    while IsWindow(dlg) != 0 && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        if msg.message == WM_KEYDOWN
            && msg.wParam == VK_ESCAPE as usize
            && msg.hwnd == dlg
        {
            SendMessageW(
                dlg,
                WM_COMMAND,
                make_wparam(IDCANCEL as u32, BN_CLICKED),
                0,
            );
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    if !owner.is_null() {
        EnableWindow(owner, TRUE);
        SetForegroundWindow(owner);
        if !prev_focus.is_null() && IsWindow(prev_focus) != 0 {
            SetFocus(prev_focus);
        } else if !g().hwnd.is_null() {
            SetFocus(g().hwnd);
        }
    }
    refresh_status();
    invalidate_all();
    drop(ls_box);
}

unsafe fn show_ssh_dialog() {
    if engine().is_none() {
        return;
    }
    let mut cfg = engine().unwrap().store().load_ssh_config();
    let host = match prompt_text(
        "SSH Sync",
        "SSH host name or IP (leave blank to disable SSH sync):",
        false,
        &cfg.host,
    ) {
        Some(v) => v,
        None => return,
    };
    let h = trim_ascii(&host);
    if h.is_empty() {
        cfg.enabled = false;
        cfg.host.clear();
        let mut msg = String::new();
        engine()
            .unwrap()
            .configure_ssh(&cfg, false, Some(&mut msg));
        refresh_status();
        invalidate_all();
        return;
    }
    let port_default = if cfg.port == 0 { 22 } else { cfg.port };
    let port_str = match prompt_text(
        "SSH Sync",
        "SSH port:",
        false,
        &format!("{}", port_default),
    ) {
        Some(v) => v,
        None => return,
    };
    let mut port: u16 = 22;
    if let Ok(v) = trim_ascii(&port_str).parse::<i32>() {
        if v > 0 && v <= 65535 {
            port = v as u16;
        }
    }
    let user = match prompt_text("SSH Sync", "Username:", false, &cfg.username) {
        Some(v) => v,
        None => return,
    };
    let remote = match prompt_text(
        "SSH Sync",
        "Remote directory:",
        false,
        &cfg.remote_dir,
    ) {
        Some(v) => v,
        None => return,
    };
    let key = match prompt_text(
        "SSH Sync",
        "Private key file (optional):",
        false,
        &cfg.identity_file,
    ) {
        Some(v) => v,
        None => return,
    };

    cfg.enabled = true;
    cfg.host = h;
    cfg.port = port;
    cfg.username = trim_ascii(&user);
    cfg.remote_dir = trim_ascii(&remote);
    if cfg.remote_dir.is_empty() {
        cfg.remote_dir = "~/coninote".to_string();
    }
    cfg.identity_file = trim_ascii(&key);
    let mut msg = String::new();
    engine()
        .unwrap()
        .configure_ssh(&cfg, true, Some(&mut msg));
    let wmsg = if msg.is_empty() {
        "SSH configuration saved.".to_string()
    } else {
        msg
    };
    let wmsg_w = utf8_to_wide(&wmsg);
    let cap_w = utf8_to_wide("SSH Sync");
    MessageBoxW(
        g().hwnd,
        wmsg_w.as_ptr(),
        cap_w.as_ptr(),
        MB_OK | MB_ICONINFORMATION,
    );
    refresh_status();
    invalidate_all();
}

// ---------------- prompt dialog ----------------
static mut PROMPT_TITLE: String = String::new();
static mut PROMPT_LABEL: String = String::new();
static mut PROMPT_VALUE: String = String::new();
static mut PROMPT_PASSWORD: bool = false;

struct PromptState {
    value: String,
    ok: bool,
    old_edit_proc: WndProcLocal,
    edit: HWND,
}

unsafe extern "system" fn PromptEditProc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    let parent = GetParent(hwnd);
    let ps = GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut PromptState;
    if msg == WM_KEYDOWN {
        if wp == VK_RETURN as usize {
            SendMessageW(
                parent,
                WM_COMMAND,
                make_wparam(IDOK as u32, BN_CLICKED),
                hwnd as isize,
            );
            return 0;
        }
        if wp == VK_ESCAPE as usize {
            SendMessageW(
                parent,
                WM_COMMAND,
                make_wparam(IDCANCEL as u32, BN_CLICKED),
                hwnd as isize,
            );
            return 0;
        }
    }
    if !ps.is_null() {
        let old = (*ps).old_edit_proc;
        if old.is_some() {
            return CallWindowProcW(old, hwnd, msg, wp, lp);
        }
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn prompt_msg(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    ps: *mut PromptState,
) -> Option<LRESULT> {
    match msg {
        WM_NCCREATE => {
            let cs = lp as *const CREATESTRUCTW;
            if !cs.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
            }
            None
        }
        WM_CREATE => {
            if ps.is_null() {
                return None;
            }
            let w = S(420);
            let prompt_title = PROMPT_TITLE.clone();
            let prompt_label = PROMPT_LABEL.clone();
            let prompt_value = PROMPT_VALUE.clone();
            let prompt_password = PROMPT_PASSWORD;
            let cls_static = utf8_to_wide("STATIC");
            let cls_edit = utf8_to_wide("EDIT");
            let cls_button = utf8_to_wide("BUTTON");
            let title_w = utf8_to_wide(&prompt_title);
            let label_w = utf8_to_wide(&prompt_label);
            let value_w = utf8_to_wide(&prompt_value);
            let ok_w = utf8_to_wide("OK");
            let cancel_w = utf8_to_wide("Cancel");
            let hi = GetModuleHandleW(std::ptr::null());

            let title = CreateWindowExW(
                0,
                cls_static.as_ptr(),
                title_w.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                S(22),
                S(16),
                w - S(44),
                S(24),
                hwnd,
                std::ptr::null_mut(),
                hi,
                std::ptr::null(),
            );
            let label = CreateWindowExW(
                0,
                cls_static.as_ptr(),
                label_w.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                S(22),
                S(46),
                w - S(44),
                S(36),
                hwnd,
                std::ptr::null_mut(),
                hi,
                std::ptr::null(),
            );
            let mut style: u32 = WS_CHILD | WS_VISIBLE | WS_TABSTOP;
            style |= ES_AUTOHSCROLL as u32;
            if prompt_password {
                style |= ES_PASSWORD as u32;
            }
            (*ps).edit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                cls_edit.as_ptr(),
                value_w.as_ptr(),
                style,
                S(22),
                S(86),
                w - S(44),
                S(28),
                hwnd,
                (IDEDIT as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            let ok = CreateWindowExW(
                0,
                cls_button.as_ptr(),
                ok_w.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_DEFPUSHBUTTON as u32),
                w - S(22) - S(92) - S(10) - S(92),
                S(128),
                S(92),
                S(30),
                hwnd,
                (IDOK as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            let cancel = CreateWindowExW(
                0,
                cls_button.as_ptr(),
                cancel_w.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                w - S(22) - S(92),
                S(128),
                S(92),
                S(30),
                hwnd,
                (IDCANCEL as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            SendMessageW(title, WM_SETFONT, crate::ui::hf_dialog_title() as usize, 1);
            SendMessageW(label, WM_SETFONT, crate::ui::hf_ui() as usize, 1);
            SendMessageW((*ps).edit, WM_SETFONT, crate::ui::hf_ui() as usize, 1);
            SendMessageW(ok, WM_SETFONT, crate::ui::hf_ui() as usize, 1);
            SendMessageW(cancel, WM_SETFONT, crate::ui::hf_ui() as usize, 1);
            SetWindowLongPtrW((*ps).edit, GWLP_USERDATA, ps as isize);
            let old = SetWindowLongPtrW(
                (*ps).edit,
                GWLP_WNDPROC,
                PromptEditProc as *const () as usize as isize,
            );
            (*ps).old_edit_proc = addr_to_proc(old);
            SendMessageW((*ps).edit, EM_SETLIMITTEXT, 0, 0);
            SendMessageW((*ps).edit, EM_SETSEL, 0, -1);
            Some(0)
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wp as HDC;
            SetBkColor(hdc, gdi_rgb(255, 255, 255));
            SetTextColor(hdc, gdi_rgb(29, 29, 31));
            Some(br_white() as LRESULT)
        }
        WM_CTLCOLOREDIT => {
            let hdc = wp as HDC;
            SetBkColor(hdc, gdi_rgb(255, 255, 255));
            SetTextColor(hdc, gdi_rgb(29, 29, 31));
            Some(br_white() as LRESULT)
        }
        WM_COMMAND => {
            let id = loword(wp) as i32;
            if ps.is_null() {
                return None;
            }
            if id == IDOK {
                (*ps).value = get_text((*ps).edit);
                (*ps).ok = true;
                DestroyWindow(hwnd);
                return Some(0);
            }
            if id == IDCANCEL {
                (*ps).ok = false;
                DestroyWindow(hwnd);
                return Some(0);
            }
            None
        }
        WM_CLOSE => {
            if !ps.is_null() {
                (*ps).ok = false;
            }
            DestroyWindow(hwnd);
            Some(0)
        }
        _ => None,
    }
}

unsafe extern "system" fn PromptWndProc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    let ps = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PromptState;
    match prompt_msg(hwnd, msg, wp, lp, ps) {
        Some(r) => r,
        None => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn prompt_text(
    title: &str,
    label: &str,
    password: bool,
    initial: &str,
) -> Option<String> {
    unsafe {
        PROMPT_TITLE = title.to_string();
        PROMPT_LABEL = label.to_string();
        PROMPT_VALUE = initial.to_string();
        PROMPT_PASSWORD = password;
        let mut ps_box = Box::new(PromptState {
            value: String::new(),
            ok: false,
            old_edit_proc: None,
            edit: std::ptr::null_mut(),
        });
        let ps: *mut PromptState = &mut *ps_box;
        let prev_focus = GetFocus();
        let mut owner = GetActiveWindow();
        if owner.is_null() {
            owner = g().hwnd;
        }
        let w = S(420);
        let h = S(200);
        let mut orc = zero_rect();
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
        let cls = utf8_to_wide("ConiNotePrompt");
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
            EnableWindow(owner, FALSE);
        }
        SetWindowLongPtrW(dlg, GWLP_USERDATA, ps as isize);
        if !(*ps).edit.is_null() {
            SetFocus((*ps).edit);
            SendMessageW((*ps).edit, EM_SETSEL, 0, -1);
        }
        let mut msg: MSG = std::mem::zeroed();
        while IsWindow(dlg) != 0 && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN
                && msg.wParam == VK_ESCAPE as usize
                && msg.hwnd == dlg
            {
                SendMessageW(
                    dlg,
                    WM_COMMAND,
                    make_wparam(IDCANCEL as u32, BN_CLICKED),
                    0,
                );
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !owner.is_null() {
            EnableWindow(owner, TRUE);
            SetForegroundWindow(owner);
            if !prev_focus.is_null() && IsWindow(prev_focus) != 0 {
                SetFocus(prev_focus);
            } else if !g().hwnd.is_null() {
                SetFocus(g().hwnd);
            }
        }
        let out = if ps_box.ok {
            Some(ps_box.value.clone())
        } else {
            None
        };
        drop(ps_box);
        out
    }
}

unsafe extern "system" fn SearchProc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    if msg == WM_PAINT {
        let res = CallWindowProcW(OLD_SEARCH_PROC, hwnd, msg, wp, lp);
        if GetWindowTextLengthW(hwnd) == 0 && GetFocus() != hwnd {
            let hdc = GetDC(hwnd);
            let mut rc = zero_rect();
            GetClientRect(hwnd, &mut rc);
            let oldf = SelectObject(hdc, crate::ui::hf_search());
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, gdi_rgb(142, 142, 147));
            let mut tr = rc;
            tr.left += S(2);
            let hint = utf8_to_wide("Search all notes");
            DrawTextW(
                hdc,
                hint.as_ptr(),
                -1,
                &mut tr,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(hdc, oldf);
            ReleaseDC(hwnd, hdc);
        }
        return res;
    }
    if msg == WM_SETFOCUS || msg == WM_KILLFOCUS {
        let res = CallWindowProcW(OLD_SEARCH_PROC, hwnd, msg, wp, lp);
        InvalidateRect(hwnd, std::ptr::null(), FALSE);
        return res;
    }
    if msg == WM_KEYDOWN {
        if wp == VK_ESCAPE as usize {
            if GetWindowTextLengthW(hwnd) > 0 {
                let empty = utf8_to_wide("");
                SetWindowTextW(hwnd, empty.as_ptr());
            } else if !g().hwnd.is_null() {
                SetFocus(g().hwnd);
            }
            return 0;
        }
        if wp == VK_RETURN as usize || wp == VK_DOWN as usize {
            if !g().hwnd.is_null() {
                SetFocus(g().hwnd);
            }
            return 0;
        }
    }
    CallWindowProcW(OLD_SEARCH_PROC, hwnd, msg, wp, lp)
}

unsafe extern "system" fn MainWndProc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            g().hwnd = hwnd;
            let hi = GetModuleHandleW(std::ptr::null());
            let cls_edit = utf8_to_wide("EDIT");
            let empty = utf8_to_wide("");
            g().hwnd_search = CreateWindowExW(
                0,
                cls_edit.as_ptr(),
                empty.as_ptr(),
                (WS_CHILD | WS_VISIBLE | WS_TABSTOP)
                    | (ES_AUTOHSCROLL as u32)
                    | (ES_LEFT as u32),
                0,
                0,
                10,
                10,
                hwnd,
                (IDC_SEARCH as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            SendMessageW(
                g().hwnd_search,
                WM_SETFONT,
                crate::ui::hf_search() as usize,
                TRUE as isize,
            );
            let cue = utf8_to_wide("Search all notes");
            SendMessageW(
                g().hwnd_search,
                EM_SETCUEBANNER,
                TRUE as usize,
                cue.as_ptr() as isize,
            );
            OLD_SEARCH_PROC = addr_to_proc(SetWindowLongPtrW(
                g().hwnd_search,
                GWLP_WNDPROC,
                SearchProc as *const () as usize as isize,
            ));

            let cls_preview = utf8_to_wide("ConiNotePreview");
            g().hwnd_preview = CreateWindowExW(
                0,
                cls_preview.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                10,
                10,
                hwnd,
                (IDC_PREVIEW as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            let cls_editor = utf8_to_wide("ConiNoteBlockEditor");
            g().hwnd_editor = CreateWindowExW(
                0,
                cls_editor.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_TABSTOP,
                0,
                0,
                10,
                10,
                hwnd,
                (IDC_EDITOR as usize) as HMENU,
                hi,
                std::ptr::null(),
            );
            g().loading = true;
            reload_data();
            if g().note_id.is_empty() {
                let rows = g().rows.clone();
                for r in &rows {
                    if !r.header {
                        g().note_id = r.note.id.clone();
                        break;
                    }
                }
            }
            load_editor_text();
            g().loading = false;
            SetTimer(hwnd, 2, 1000, None);
            0
        }
        WM_SIZE => {
            compute_layout();
            invalidate_all();
            0
        }
        WM_GETMINMAXINFO => {
            let mmi = lp as *mut MINMAXINFO;
            if !mmi.is_null() {
                (*mmi).ptMinTrackSize.x = S(860);
                (*mmi).ptMinTrackSize.y = S(540);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = zero_rect();
            GetClientRect(hwnd, &mut rc);
            let w = max(1, rc.right);
            let h = max(1, rc.bottom);
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old = SelectObject(mem, bmp);
            if g().W != w || g().H != h {
                g().W = w;
                g().H = h;
            }
            paint_main(mem);
            BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            EndPaint(hwnd, &ps);
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc = wp as HDC;
            let ctl = lp as HWND;
            if ctl == g().hwnd_search {
                SetBkColor(hdc, gdi_rgb(233, 233, 237));
                SetTextColor(hdc, gdi_rgb(29, 29, 31));
                return br_search() as LRESULT;
            }
            SetBkColor(hdc, gdi_rgb(255, 255, 255));
            SetTextColor(hdc, gdi_rgb(29, 29, 31));
            br_white() as LRESULT
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wp as HDC;
            SetBkColor(hdc, gdi_rgb(255, 255, 255));
            SetTextColor(hdc, gdi_rgb(29, 29, 31));
            br_white() as LRESULT
        }
        WM_MOUSEMOVE => {
            let pt = POINT {
                x: get_x_lparam(lp),
                y: get_y_lparam(lp),
            };
            let mut tme: TRACKMOUSEEVENT = std::mem::zeroed();
            tme.cbSize = std::mem::size_of::<TRACKMOUSEEVENT>() as u32;
            tme.dwFlags = TME_LEAVE;
            tme.hwndTrack = hwnd;
            TrackMouseEvent(&mut tme);
            let hi = hit_at(pt);
            let mut nk = HK_NONE;
            let mut nid = 0;
            let mut nidx = -1;
            if hi >= 0 {
                let hit = g().hits[hi as usize];
                nk = hit.kind;
                nid = hit.id;
                nidx = hit.index;
            }
            if nk != g().hover_kind || nid != g().hover_id || nidx != g().hover_index {
                set_hover_target(nk, nid, nidx);
            }
            SetCursor(LoadCursorW(
                std::ptr::null_mut(),
                if hi >= 0 { IDC_HAND } else { IDC_ARROW },
            ));
            0
        }
        WM_MOUSELEAVE => {
            if g().hover_kind != HK_NONE {
                set_hover_target(HK_NONE, 0, -1);
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let pt = POINT {
                x: get_x_lparam(lp),
                y: get_y_lparam(lp),
            };
            SetFocus(hwnd);
            let hi = hit_at(pt);
            if hi >= 0 {
                let hit = g().hits[hi as usize];
                if hit.kind == HK_NOTE {
                    let idx = hit.index;
                    if idx >= 0 && (idx as usize) < g().rows.len() {
                        let row = g().rows[idx as usize].clone();
                        if !row.header {
                            open_note(&row.note.id, true);
                            ensure_block_editing();
                        }
                    }
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            let pt = POINT {
                x: get_x_lparam(lp),
                y: get_y_lparam(lp),
            };
            SetFocus(hwnd);
            let hi = hit_at(pt);
            if hi < 0 {
                return 0;
            }
            let h = g().hits[hi as usize];
            if h.kind == HK_TOOL {
                g().pressed_id = h.id;
                g().pressed_anim_id = h.id;
                let now = now_ms();
                g().pressed_anim.set_target(now, 1.0, 80.0, Easing::EaseOutCubic);
                ensure_anim_timer();
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
                activate_tool(h.id);
            } else if h.kind == HK_SIDE {
                if h.index >= 0 && (h.index as usize) < g().side.len() {
                    let it = g().side[h.index as usize].clone();
                    match it.r#type {
                        1 => select_folder("All Notes", ""),
                        2 => select_folder("Recently Deleted", ""),
                        3 => select_folder(&it.key, ""),
                        4 => select_folder("Locked", ""),
                        5 => select_folder("All Notes", &it.key),
                        _ => {}
                    }
                }
            } else if h.kind == HK_NEWFOLDER {
                create_new_folder();
            } else if h.kind == HK_NOTE {
                if h.index >= 0 && (h.index as usize) < g().rows.len() {
                    let row = g().rows[h.index as usize].clone();
                    if !row.header {
                        open_note(&row.note.id, true);
                    }
                }
            } else if h.kind == HK_SECTION {
                if h.index >= 0 && (h.index as usize) < g().rows.len() {
                    let row = g().rows[h.index as usize].clone();
                    if row.header && row.label == "Pinned" {
                        g().pinned_collapsed = !g().pinned_collapsed;
                        reload_data();
                        start_list_transition();
                        invalidate_all();
                    }
                }
            } else if h.kind == HK_SORT {
                let mut sp = POINT { x: 0, y: 0 };
                GetCursorPos(&mut sp);
                show_sort_menu(sp);
            }
            0
        }
        WM_LBUTTONUP => {
            if g().pressed_id != 0 {
                g().pressed_id = 0;
                let now = now_ms();
                g().pressed_anim.set_target(now, 0.0, 160.0, Easing::EaseOutCubic);
                ensure_anim_timer();
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
            }
            0
        }
        WM_RBUTTONDOWN => {
            let pt = POINT {
                x: get_x_lparam(lp),
                y: get_y_lparam(lp),
            };
            let hi = hit_at(pt);
            let mut show_menu = false;
            if hi >= 0 {
                let h = g().hits[hi as usize];
                if h.kind == HK_NOTE
                    && h.index >= 0
                    && (h.index as usize) < g().rows.len()
                {
                    let row = g().rows[h.index as usize].clone();
                    if !row.header {
                        if row.note.id != g().note_id {
                            open_note(&row.note.id, true);
                        }
                        show_menu = true;
                    }
                } else if h.kind == HK_SECTION {
                    show_menu = has_active_note();
                }
            } else if pt.x >= g().editor_x && has_active_note() {
                show_menu = true;
            }
            if show_menu {
                let mut sp = POINT { x: pt.x, y: pt.y };
                ClientToScreen(hwnd, &mut sp);
                show_note_menu(sp);
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = get_wheel_delta_wparam(wp);
            let mut pt = POINT {
                x: get_x_lparam(lp),
                y: get_y_lparam(lp),
            };
            ScreenToClient(hwnd, &mut pt);
            if g().sidebar_visible && pt.x < g().sidebar_w {
                scroll_sidebar_by(-(delta / WHEEL_DELTA as i32) * S(48));
            } else if pt.x < g().editor_x {
                scroll_list_by(-(delta / WHEEL_DELTA as i32) * S(72));
            } else if !g().edit_mode {
                scroll_preview_by(-(delta / WHEEL_DELTA as i32) * S(72));
            }
            0
        }
        WM_COMMAND => {
            let id = loword(wp) as i32;
            let code = hiword(wp);
            if id >= CMD_NEW_NOTE && id <= CMD_STYLE_MATH {
                handle_menu_cmd(id);
                return 0;
            }
            if id == IDC_SEARCH && code == EN_CHANGE {
                if !g().hwnd_search.is_null() {
                    InvalidateRect(g().hwnd_search, std::ptr::null(), FALSE);
                }
                if g().loading {
                    return 0;
                }
                let q = trim_ascii(&get_text(g().hwnd_search));
                if q == g().query {
                    return 0;
                }
                save_editor(true);
                end_edit_mode_animated();
                g().query = q;
                g().list_scroll = 0;
                g().list_scroll_anim.snap(0.0);
                reload_data();
                start_list_transition();
                ensure_selection_in_rows();
                load_editor_text();
                layout_children();
                invalidate_all();
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_TIMER => {
            if wp == 1 {
                if g().dirty && GetTickCount64() - g().last_edit_tick >= 300 {
                    save_editor(false);
                }
                if !g().dirty {
                    KillTimer(hwnd, 1);
                }
                return 0;
            }
            if wp == 2 {
                refresh_status();
                return 0;
            }
            if wp == 3 {
                let now = now_ms();
                let mut any = false;
                let mut invalidate_main_flag = false;
                let mut invalidate_preview_flag = false;

                if g().list_scroll_anim.active {
                    let v = g().list_scroll_anim.get(now);
                    let view = g().H - S(52) - S(66);
                    let maxs = max(0, g().list_content_h - view);
                    let iv = (v.round() as i32).max(0).min(maxs);
                    if iv != g().list_scroll {
                        g().list_scroll = iv;
                        invalidate_main_flag = true;
                    }
                    if g().list_scroll_anim.active {
                        any = true;
                    }
                }
                if g().sidebar_scroll_anim.active {
                    let v = g().sidebar_scroll_anim.get(now);
                    let view = g().H - S(52) - S(46);
                    let maxs = max(0, g().sidebar_content_h - view);
                    let iv = (v.round() as i32).max(0).min(maxs);
                    if iv != g().sidebar_scroll {
                        g().sidebar_scroll = iv;
                        invalidate_main_flag = true;
                    }
                    if g().sidebar_scroll_anim.active {
                        any = true;
                    }
                }
                if g().preview_scroll_anim.active {
                    let v = g().preview_scroll_anim.get(now);
                    let maxs = g().preview_max_scroll.max(0);
                    let iv = (v.round() as i32).max(0).min(maxs);
                    if iv != g().preview_scroll {
                        g().preview_scroll = iv;
                        invalidate_preview_flag = true;
                    }
                    if g().preview_scroll_anim.active {
                        any = true;
                    }
                }

                let mut hover_pending = g().hover_cur_anim.anim.active
                    || g().hover_prev_anim.anim.active
                    || g().pressed_anim.anim.active
                    || g().side_sel_anim.anim.active
                    || g().list_sel_anim.anim.active;
                if hover_pending {
                    g().hover_cur_anim.get(now);
                    g().hover_prev_anim.get(now);
                    g().pressed_anim.get(now);
                    g().side_sel_anim.get(now);
                    g().list_sel_anim.get(now);
                    invalidate_main_flag = true;
                    hover_pending = g().hover_cur_anim.anim.active
                        || g().hover_prev_anim.anim.active
                        || g().pressed_anim.anim.active
                        || g().side_sel_anim.anim.active
                        || g().list_sel_anim.anim.active;
                    if hover_pending {
                        any = true;
                    }
                }

                if g().sidebar_anim.anim.active {
                    g().sidebar_anim.get(now);
                    compute_layout();
                    invalidate_all();
                    if g().sidebar_anim.anim.active {
                        any = true;
                    }
                }

                if g().edit_t.anim.active {
                    g().edit_t.get(now);
                    let still_active = g().edit_t.anim.active;
                    layout_children();
                    if still_active {
                        any = true;
                    } else {
                        // Crossfade finished: repaint without the outgoing snapshot
                        // and release the captured bitmap.
                        g().trans_bmp = None;
                        invalidate_preview_flag = true;
                        if !g().hwnd_preview.is_null() {
                            InvalidateRect(g().hwnd_preview, std::ptr::null(), FALSE);
                        }
                        if !g().hwnd_editor.is_null() {
                            InvalidateRect(g().hwnd_editor, std::ptr::null(), FALSE);
                        }
                    }
                }

                if g().note_trans_start != 0 {
                    let elapsed = now.saturating_sub(g().note_trans_start) as f32;
                    if elapsed < g().note_trans_dur + 34.0 {
                        invalidate_preview_flag = true;
                        any = true;
                    } else {
                        g().note_trans_start = 0;
                    }
                }
                if g().list_trans_start != 0 {
                    let elapsed = now.saturating_sub(g().list_trans_start) as f32;
                    if elapsed < g().list_trans_dur + 34.0 {
                        invalidate_main_flag = true;
                        any = true;
                    } else {
                        g().list_trans_start = 0;
                    }
                }

                if invalidate_main_flag {
                    InvalidateRect(hwnd, std::ptr::null(), FALSE);
                }
                if invalidate_preview_flag && !g().hwnd_preview.is_null() {
                    InvalidateRect(g().hwnd_preview, std::ptr::null(), FALSE);
                }
                if !any {
                    KillTimer(hwnd, 3);
                    g().anim_timer_on = false;
                }
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_APP_NOTIFY => {
            if engine().is_none() {
                return 0;
            }
            let editing = g().edit_mode;
            reload_data();
            let editable = can_edit_active();
            if editing && !editable {
                end_edit_mode_animated();
                load_editor_text();
                layout_children();
                invalidate_all();
                refresh_status();
                return 0;
            }
            if editing {
                let id = g().note_id.clone();
                let note = engine().unwrap().store().get_note(&id);
                if let Some(note) = note {
                    let current = block_editor_export();
                    if note.body == current {
                        g().last_saved_body = note.body;
                    } else if !g().dirty && note.body != g().last_saved_body {
                        g().loading = true;
                        block_editor_reload(&note.body);
                        g().loading = false;
                        g().last_saved_body = note.body;
                    }
                }
            } else {
                let id = g().note_id.clone();
                let note = engine().unwrap().store().get_note(&id);
                let reload = match note {
                    Some(n) => n.body != g().last_saved_body,
                    None => true,
                };
                if reload {
                    load_editor_text();
                }
                layout_children();
            }
            if editing {
                invalidate_shell();
            } else {
                invalidate_all();
            }
            refresh_status();
            0
        }
        WM_CLOSE => {
            save_editor(true);
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            KillTimer(hwnd, 2);
            KillTimer(hwnd, 3);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn run_app(h_inst: HINSTANCE, n_cmd_show: i32) -> i32 {
    SetProcessDPIAware();
    let mut icc: INITCOMMONCONTROLSEX = std::mem::zeroed();
    icc.dwSize = std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32;
    icc.dwICC = ICC_STANDARD_CLASSES | ICC_WIN95_CLASSES;
    InitCommonControlsEx(&icc);

    let token = gdi::startup();

    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    let data_dir = format!("{}\\ConiNote", base);
    let _ = std::fs::create_dir_all(&data_dir);

    g().engine = Some(AppEngine::new(&data_dir, default_lan_port()));
    if let Some(e) = g().engine.as_ref() {
        e.start();
    }

    let screen = GetDC(std::ptr::null_mut());
    let dpi = if !screen.is_null() {
        GetDeviceCaps(screen, LOGPIXELSX as i32)
    } else {
        96
    };
    if !screen.is_null() {
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    g().scale = (dpi as f32 / 96.0f32).max(1.0f32);
    let scale = g().scale;
    init_gfx(scale);
    init_gdi_resources(scale);

    let mut wc: WNDCLASSEXW = std::mem::zeroed();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
    wc.lpfnWndProc = Some(MainWndProc);
    wc.hInstance = h_inst;
    wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
    wc.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
    wc.hbrBackground = br_white();
    let cls_main = utf8_to_wide("ConiNoteMain");
    wc.lpszClassName = cls_main.as_ptr();
    if RegisterClassExW(&wc) == 0 {
        return 1;
    }

    let mut pwc: WNDCLASSEXW = std::mem::zeroed();
    pwc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    pwc.style = CS_HREDRAW | CS_VREDRAW;
    pwc.lpfnWndProc = Some(PreviewWndProc);
    pwc.hInstance = h_inst;
    pwc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
    pwc.hbrBackground = GetStockObject(WHITE_BRUSH) as HBRUSH;
    let cls_preview = utf8_to_wide("ConiNotePreview");
    pwc.lpszClassName = cls_preview.as_ptr();
    if RegisterClassExW(&pwc) == 0 {
        return 1;
    }

    let mut ewc: WNDCLASSEXW = std::mem::zeroed();
    ewc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    ewc.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
    ewc.lpfnWndProc = Some(BlockEditorWndProc);
    ewc.hInstance = h_inst;
    ewc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
    ewc.hbrBackground = br_white();
    let cls_editor = utf8_to_wide("ConiNoteBlockEditor");
    ewc.lpszClassName = cls_editor.as_ptr();
    if RegisterClassExW(&ewc) == 0 {
        return 1;
    }

    let mut qwc: WNDCLASSEXW = std::mem::zeroed();
    qwc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    qwc.style = CS_DROPSHADOW;
    qwc.lpfnWndProc = Some(PromptWndProc);
    qwc.hInstance = h_inst;
    qwc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
    qwc.hbrBackground = br_white();
    let cls_prompt = utf8_to_wide("ConiNotePrompt");
    qwc.lpszClassName = cls_prompt.as_ptr();
    RegisterClassExW(&qwc);

    let mut lwc: WNDCLASSEXW = std::mem::zeroed();
    lwc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    lwc.style = CS_DROPSHADOW;
    lwc.lpfnWndProc = Some(LanDialogWndProc);
    lwc.hInstance = h_inst;
    lwc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
    lwc.hbrBackground = br_white();
    let cls_lan = utf8_to_wide("ConiNoteLanDialog");
    lwc.lpszClassName = cls_lan.as_ptr();
    RegisterClassExW(&lwc);

    if let Some(e) = g().engine.as_ref() {
        let cb: UiNotifyCallback = Arc::new(|_path: &str, _kind: &str| unsafe {
            if !g().hwnd.is_null() {
                PostMessageW(g().hwnd, WM_APP_NOTIFY, 0, 0);
            }
        });
        e.set_ui_callback(Some(cb));
    }

    let mut work = zero_rect();
    SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        &mut work as *mut RECT as *mut c_void,
        0,
    );
    let work_w = work.right - work.left;
    let work_h = work.bottom - work.top;
    let mut wr = RECT {
        left: 0,
        top: 0,
        right: min(S(1320), work_w - S(40)),
        bottom: min(S(840), work_h - S(40)),
    };
    AdjustWindowRectEx(&mut wr, WS_OVERLAPPEDWINDOW, FALSE, 0);
    let ww = wr.right - wr.left;
    let wh = wr.bottom - wr.top;
    let wx = work.left + max(0, (work_w - ww) / 2);
    let wy = work.top + max(0, (work_h - wh) / 2);

    let title = utf8_to_wide("Notes");
    let hwnd = CreateWindowExW(
        0,
        cls_main.as_ptr(),
        title.as_ptr(),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        wx,
        wy,
        ww,
        wh,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        h_inst,
        std::ptr::null(),
    );
    if hwnd.is_null() {
        return 1;
    }
    g().hwnd = hwnd;

    compute_layout();
    if engine().is_some() {
        let rows = g().rows.clone();
        for r in &rows {
            if !r.header {
                if g().note_id != r.note.id {
                    g().note_id = r.note.id.clone();
                    load_editor_text();
                }
                break;
            }
        }
    }
    layout_children();

    ShowWindow(hwnd, n_cmd_show);
    UpdateWindow(hwnd);

    let mut acc: [ACCEL; 4] = std::mem::zeroed();
    acc[0].fVirt = FCONTROL | FVIRTKEY;
    acc[0].key = b'N' as u16;
    acc[0].cmd = CMD_NEW_NOTE as u16;
    acc[1].fVirt = FCONTROL | FVIRTKEY;
    acc[1].key = b'F' as u16;
    acc[1].cmd = CMD_FOCUS_SEARCH as u16;
    acc[2].fVirt = FCONTROL | FVIRTKEY;
    acc[2].key = b'S' as u16;
    acc[2].cmd = CMD_SAVE as u16;
    acc[3].fVirt = FCONTROL | FSHIFT | FVIRTKEY;
    acc[3].key = b'N' as u16;
    acc[3].cmd = CMD_NEW_FOLDER as u16;
    let h_accel = CreateAcceleratorTableW(acc.as_ptr(), 4);

    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        if h_accel.is_null() || TranslateAcceleratorW(hwnd, h_accel, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if !h_accel.is_null() {
        DestroyAcceleratorTable(h_accel);
    }

    if let Some(e) = g().engine.take() {
        e.set_ui_callback(None);
        e.stop();
    }
    destroy_gfx();
    destroy_gdi_resources();
    gdi::shutdown(token);
    msg.wParam as i32
}

fn main() {
    let code = unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        run_app(hinst, SW_SHOWDEFAULT)
    };
    std::process::exit(code);
}


