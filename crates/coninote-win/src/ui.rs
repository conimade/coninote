#![allow(non_snake_case, dead_code, clippy::all)]
//! Shared UI state, palette and constants (ported from windows/src/ui.hpp).

use std::collections::BTreeSet;

use coninote_core::{AppEngine, FolderInfo, Note};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{HBRUSH, HFONT};

use crate::anim::{Animated, SmoothScroll};
use crate::gdi::{argb, rgb, Color, Font};

// ---------- palette (Apple Notes / macOS light) ----------
pub mod col {
    use super::*;
    pub const WINDOW: Color = rgb(255, 255, 255);
    pub const TOOLBAR: Color = rgb(250, 250, 252);
    pub const SIDEBAR: Color = rgb(245, 245, 247);
    pub const SIDEBAR_SEL: Color = rgb(226, 226, 231);
    pub const SIDEBAR_HOVER: Color = rgb(236, 236, 240);
    pub const HAIR: Color = rgb(226, 226, 231);
    pub const HAIR_SOFT: Color = rgb(238, 238, 241);
    pub const TEXT: Color = rgb(29, 29, 31);
    pub const TEXT2: Color = rgb(110, 110, 115);
    pub const TEXT3: Color = rgb(142, 142, 147);
    pub const TEXT_DISABLED: Color = rgb(199, 199, 204);
    pub const SELECTION: Color = rgb(255, 241, 182);
    pub const HOVER: Color = rgb(246, 246, 248);
    pub const SEARCH_BG: Color = rgb(233, 233, 237);
    pub const SEARCH_HOVER: Color = rgb(226, 226, 231);
    pub const GOLD: Color = rgb(212, 150, 0);
    pub const FOLDER_GOLD: Color = rgb(232, 168, 58);
    pub const COMPOSE: Color = rgb(247, 199, 64);
    pub const COMPOSE_HOVER: Color = rgb(250, 211, 96);
    pub const GREEN: Color = rgb(52, 199, 89);
    pub const GREEN_SOFT: Color = rgb(224, 248, 232);
    pub const GREEN_TEXT: Color = rgb(36, 138, 61);
    pub const ORANGE: Color = rgb(255, 149, 0);
    pub const ORANGE_SOFT: Color = rgb(255, 241, 224);
    pub const ORANGE_TEXT: Color = rgb(178, 80, 0);
    pub const RED: Color = rgb(255, 59, 48);
    pub const CODE_BG: Color = rgb(246, 246, 248);
    pub const IMAGE_BG: Color = rgb(242, 242, 245);
    pub const WHITE: Color = rgb(255, 255, 255);
    pub const fn rgba(a: u8, r: u8, g: u8, b: u8) -> Color { argb(a, r, g, b) }
}

pub const fn zero_rect() -> RECT { RECT { left: 0, top: 0, right: 0, bottom: 0 } }
pub const fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }

pub struct TitleBody {
    pub title: String,
    pub rest: String,
}

// ---------- fonts / GDI resources ----------
pub struct Fonts {
    pub ui13: Font,
    pub ui11: Font,
    pub semi13: Font,
    pub semi11: Font,
    pub semi14: Font,
    pub title20: Font,
    pub title24: Font,
    pub h3: Font,
    pub body: Font,
    pub body_b: Font,
    pub body_i: Font,
    pub body_bi: Font,
    pub mono: Font,
    pub math: Font,
    pub date: Font,
    /// Cached GDI+ fonts created for explicit `[size=N]` inline runs.
    /// Tuple: (family kind, size, style, font).
    pub sized: Vec<(u8, i32, i32, Font)>,
}
impl Fonts {
    pub const fn new() -> Fonts {
        Fonts {
            ui13: std::ptr::null_mut(), ui11: std::ptr::null_mut(),
            semi13: std::ptr::null_mut(), semi11: std::ptr::null_mut(),
            semi14: std::ptr::null_mut(), title20: std::ptr::null_mut(),
            title24: std::ptr::null_mut(), h3: std::ptr::null_mut(),
            body: std::ptr::null_mut(), body_b: std::ptr::null_mut(),
            body_i: std::ptr::null_mut(), body_bi: std::ptr::null_mut(),
            mono: std::ptr::null_mut(), math: std::ptr::null_mut(),
            date: std::ptr::null_mut(),
            sized: Vec::new(),
        }
    }
}

static mut FONTS_STORAGE: Fonts = Fonts::new();
static mut FF_UI: crate::gdi::FontFamily = std::ptr::null_mut();
static mut FF_SEMIBOLD: crate::gdi::FontFamily = std::ptr::null_mut();
static mut FF_MONO: crate::gdi::FontFamily = std::ptr::null_mut();
static mut FF_MATH: crate::gdi::FontFamily = std::ptr::null_mut();

/// Global font table (replaces C++ `fn`).
pub fn fonts() -> &'static mut Fonts {
    unsafe { &mut *std::ptr::addr_of_mut!(FONTS_STORAGE) }
}
pub fn ff_ui() -> crate::gdi::FontFamily { unsafe { FF_UI } }
pub fn ff_semibold() -> crate::gdi::FontFamily { unsafe { FF_SEMIBOLD } }
pub fn ff_mono() -> crate::gdi::FontFamily { unsafe { FF_MONO } }
pub fn ff_math() -> crate::gdi::FontFamily { unsafe { FF_MATH } }
pub fn set_ff_ui(v: crate::gdi::FontFamily) { unsafe { FF_UI = v; } }
pub fn set_ff_semibold(v: crate::gdi::FontFamily) { unsafe { FF_SEMIBOLD = v; } }
pub fn set_ff_mono(v: crate::gdi::FontFamily) { unsafe { FF_MONO = v; } }
pub fn set_ff_math(v: crate::gdi::FontFamily) { unsafe { FF_MATH = v; } }

pub static mut HF_UI: HFONT = std::ptr::null_mut();
pub static mut HF_SMALL: HFONT = std::ptr::null_mut();
pub static mut HF_SEARCH: HFONT = std::ptr::null_mut();
pub static mut HF_TITLE: HFONT = std::ptr::null_mut();
pub static mut HF_BODY: HFONT = std::ptr::null_mut();
pub static mut HF_DIALOG_TITLE: HFONT = std::ptr::null_mut();
pub static mut BR_WHITE: HBRUSH = std::ptr::null_mut();
pub static mut BR_SEARCH: HBRUSH = std::ptr::null_mut();
pub static mut BR_SIDEBAR: HBRUSH = std::ptr::null_mut();
pub static mut BR_TOOLBAR: HBRUSH = std::ptr::null_mut();

pub fn hf_ui() -> HFONT { unsafe { HF_UI } }
pub fn hf_small() -> HFONT { unsafe { HF_SMALL } }
pub fn hf_search() -> HFONT { unsafe { HF_SEARCH } }
pub fn hf_title() -> HFONT { unsafe { HF_TITLE } }
pub fn hf_body() -> HFONT { unsafe { HF_BODY } }
pub fn hf_dialog_title() -> HFONT { unsafe { HF_DIALOG_TITLE } }
pub fn br_white() -> HBRUSH { unsafe { BR_WHITE } }
pub fn br_search() -> HBRUSH { unsafe { BR_SEARCH } }
pub fn br_sidebar() -> HBRUSH { unsafe { BR_SIDEBAR } }
pub fn br_toolbar() -> HBRUSH { unsafe { BR_TOOLBAR } }

// ---------- icons ----------
pub const ICON_NOTE: i32 = 1;
pub const ICON_FOLDER: i32 = 2;
pub const ICON_TRASH: i32 = 3;
pub const ICON_LOCK: i32 = 4;
pub const ICON_UNLOCK: i32 = 5;
pub const ICON_TAG: i32 = 6;
pub const ICON_PIN: i32 = 7;
pub const ICON_SEARCH: i32 = 8;
pub const ICON_COMPOSE: i32 = 9;
pub const ICON_SHARE: i32 = 10;
pub const ICON_MORE: i32 = 11;
pub const ICON_SIDEBAR: i32 = 12;
pub const ICON_CLOUD: i32 = 13;
pub const ICON_PLUS: i32 = 14;
pub const ICON_CHECKLIST: i32 = 15;
pub const ICON_TABLE: i32 = 16;
pub const ICON_PHOTO: i32 = 17;
pub const ICON_LINK: i32 = 18;
pub const ICON_SIGMA: i32 = 19;
pub const ICON_EYE: i32 = 20;
pub const ICON_PENCIL: i32 = 21;
pub const ICON_FOLDER_PLUS: i32 = 22;
pub const ICON_RESTORE: i32 = 23;

// ---------- shared UI state ----------
pub const HK_NONE: i32 = 0;
pub const HK_TOOL: i32 = 1;
pub const HK_SIDE: i32 = 2;
pub const HK_TAG: i32 = 3;
pub const HK_NEWFOLDER: i32 = 4;
pub const HK_NOTE: i32 = 5;
pub const HK_SECTION: i32 = 6;
pub const HK_SORT: i32 = 7;

pub const T_SIDEBAR: i32 = 1;
pub const T_BACK: i32 = 2;
pub const T_FORWARD: i32 = 3;
pub const T_STYLE: i32 = 4;
pub const T_BOLD: i32 = 5;
pub const T_ITALIC: i32 = 6;
pub const T_STRIKE: i32 = 7;
pub const T_CHECKLIST: i32 = 8;
pub const T_TABLE: i32 = 9;
pub const T_PHOTO: i32 = 10;
pub const T_LINK: i32 = 11;
pub const T_MATH: i32 = 12;
pub const T_SYNC: i32 = 13;
pub const T_COMPOSE: i32 = 14;
pub const T_SHARE: i32 = 15;
pub const T_MORE: i32 = 16;
pub const T_DONE: i32 = 17;

#[derive(Clone, Copy)]
pub struct Hit {
    pub kind: i32,
    pub id: i32,
    pub index: i32,
    pub rc: RECT,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub header: bool,
    pub label: String,
    pub note: Note,
}

#[derive(Clone, Debug, Default)]
pub struct SideItem {
    pub r#type: i32, // 0 header, 1 all notes, 2 recently deleted, 3 folder, 4 locked, 5 tag
    pub key: String,
    pub label: String,
    pub count: i32,
    pub icon: i32,
}

#[derive(Clone, Copy)]
pub struct BtnRect {
    pub id: i32,
    pub rc: RECT,
}
impl Default for BtnRect { fn default() -> Self { BtnRect { id: 0, rc: zero_rect() } } }

#[derive(Clone, Copy)]
pub struct PreviewHit {
    pub kind: i32, // 1 checkbox, 2 title, 3 body line, 4 unlock, 5 restore, 6 purge
    pub value: i32,
    pub offset: usize,
    pub rc: RECT,
}
impl Default for PreviewHit { fn default() -> Self { PreviewHit { kind: 0, value: 0, offset: 0, rc: zero_rect() } } }

pub struct State {
    pub engine: Option<AppEngine>,
    pub hwnd: HWND,
    pub hwnd_search: HWND,
    pub hwnd_editor: HWND,
    pub hwnd_preview: HWND,

    pub folders: Vec<FolderInfo>,
    pub tags: Vec<(String, i32)>,
    pub side: Vec<SideItem>,
    pub rows: Vec<Row>,

    pub folder: String,
    pub tag: String,
    pub note_id: String,
    pub query: String,
    pub unlocked: BTreeSet<String>,

    pub sidebar_visible: bool,
    pub pinned_collapsed: bool,
    pub sort_mode: i32, // 0 date edited, 1 date created, 2 title
    pub sidebar_scroll: i32,
    pub list_scroll: i32,
    pub preview_scroll: i32,
    pub sidebar_content_h: i32,
    pub list_content_h: i32,
    pub preview_content_h: i32,
    pub preview_max_scroll: i32,

    pub hover_kind: i32,
    pub hover_id: i32,
    pub hover_index: i32,
    pub pressed_id: i32,

    // ---- keyframe animation state ----
    pub anim_timer_on: bool,
    pub hover_cur_kind: i32,
    pub hover_cur_id: i32,
    pub hover_cur_index: i32,
    pub hover_prev_kind: i32,
    pub hover_prev_id: i32,
    pub hover_prev_index: i32,
    pub hover_cur_anim: Animated,
    pub hover_prev_anim: Animated,
    pub pressed_anim: Animated,
    pub pressed_anim_id: i32,
    pub sidebar_anim: Animated,
    pub edit_t: Animated,
    pub trans_bmp: Option<crate::anim::CanvasBitmap>,
    pub trans_from_editor: bool,
    pub note_trans_start: u64,
    pub note_trans_dur: f32,
    pub list_trans_start: u64,
    pub list_trans_dur: f32,
    pub sidebar_scroll_anim: SmoothScroll,
    pub list_scroll_anim: SmoothScroll,
    pub preview_scroll_anim: SmoothScroll,
    pub side_sel_last: String,
    pub side_sel_last_rc: RECT,
    pub side_sel_old: RECT,
    pub side_sel_has_old: bool,
    pub side_sel_anim: Animated,
    pub list_sel_last: String,
    pub list_sel_last_rc: RECT,
    pub list_sel_old: RECT,
    pub list_sel_has_old: bool,
    pub list_sel_anim: Animated,
    pub child_search_rc: RECT,
    pub child_preview_rc: RECT,
    pub child_editor_rc: RECT,
    pub preview_shown: bool,
    pub editor_shown: bool,

    pub edit_mode: bool,
    pub loading: bool,
    pub dirty: bool,
    pub last_edit_tick: u64,
    pub last_saved_body: String,

    pub hits: Vec<Hit>,
    pub preview_hits: Vec<PreviewHit>,
    pub buttons: Vec<BtnRect>,
    pub history: Vec<String>,
    pub hist_pos: i32,

    pub rc_toolbar: RECT,
    pub rc_sidebar: RECT,
    pub rc_list: RECT,
    pub rc_editor: RECT,
    pub W: i32,
    pub H: i32,
    pub sidebar_w: i32,
    pub list_w: i32,
    pub editor_x: i32,
    pub editor_w: i32,
    pub content_x: i32,
    pub content_w: i32,
    pub search_x: i32,
    pub search_y: i32,
    pub search_w: i32,
    pub search_h: i32,
    pub scale: f32,
    pub last_status: String,
}

impl Default for State {
    fn default() -> State {
        State {
            engine: None,
            hwnd: std::ptr::null_mut(),
            hwnd_search: std::ptr::null_mut(),
            hwnd_editor: std::ptr::null_mut(),
            hwnd_preview: std::ptr::null_mut(),
            folders: Vec::new(),
            tags: Vec::new(),
            side: Vec::new(),
            rows: Vec::new(),
            folder: "All Notes".to_string(),
            tag: String::new(),
            note_id: String::new(),
            query: String::new(),
            unlocked: BTreeSet::new(),
            sidebar_visible: true,
            pinned_collapsed: false,
            sort_mode: 0,
            sidebar_scroll: 0,
            list_scroll: 0,
            preview_scroll: 0,
            sidebar_content_h: 0,
            list_content_h: 0,
            preview_content_h: 0,
            preview_max_scroll: 0,
            hover_kind: 0,
            hover_id: 0,
            hover_index: -1,
            pressed_id: 0,
            anim_timer_on: false,
            hover_cur_kind: 0,
            hover_cur_id: 0,
            hover_cur_index: -1,
            hover_prev_kind: 0,
            hover_prev_id: 0,
            hover_prev_index: -1,
            hover_cur_anim: Animated::new(0.0),
            hover_prev_anim: Animated::new(0.0),
            pressed_anim: Animated::new(0.0),
            pressed_anim_id: 0,
            sidebar_anim: Animated::new(1.0),
            edit_t: Animated::new(0.0),
            trans_bmp: None,
            trans_from_editor: false,
            note_trans_start: 0,
            note_trans_dur: 0.0,
            list_trans_start: 0,
            list_trans_dur: 0.0,
            sidebar_scroll_anim: SmoothScroll::new(0.0),
            list_scroll_anim: SmoothScroll::new(0.0),
            preview_scroll_anim: SmoothScroll::new(0.0),
            side_sel_last: String::new(),
            side_sel_last_rc: zero_rect(),
            side_sel_old: zero_rect(),
            side_sel_has_old: false,
            side_sel_anim: Animated::new(1.0),
            list_sel_last: String::new(),
            list_sel_last_rc: zero_rect(),
            list_sel_old: zero_rect(),
            list_sel_has_old: false,
            list_sel_anim: Animated::new(1.0),
            child_search_rc: zero_rect(),
            child_preview_rc: zero_rect(),
            child_editor_rc: zero_rect(),
            preview_shown: false,
            editor_shown: false,
            edit_mode: false,
            loading: false,
            dirty: false,
            last_edit_tick: 0,
            last_saved_body: String::new(),
            hits: Vec::new(),
            preview_hits: Vec::new(),
            buttons: Vec::new(),
            history: Vec::new(),
            hist_pos: -1,
            rc_toolbar: zero_rect(),
            rc_sidebar: zero_rect(),
            rc_list: zero_rect(),
            rc_editor: zero_rect(),
            W: 0,
            H: 0,
            sidebar_w: 0,
            list_w: 0,
            editor_x: 0,
            editor_w: 0,
            content_x: 0,
            content_w: 0,
            search_x: 0,
            search_y: 0,
            search_w: 0,
            search_h: 0,
            scale: 1.0,
            last_status: String::new(),
        }
    }
}

static mut G_STATE: Option<State> = None;

/// Global application state (replaces C++ `g`).
pub fn g() -> &'static mut State {
    unsafe {
        let p = std::ptr::addr_of_mut!(G_STATE);
        if (*p).is_none() {
            *p = Some(State::default());
        }
        (*p).as_mut().unwrap()
    }
}
