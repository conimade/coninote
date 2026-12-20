#![allow(non_snake_case, dead_code, clippy::all)]
//! Thin Rust wrapper over the flat GDI+ API from windows-sys that mirrors
//! the small subset of the C++ Gdiplus object model used by ConiNote.

use windows_sys::Win32::Graphics::GdiPlus as gp;
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::Foundation::RECT;

pub const SMOOTHING_ANTIALIAS: i32 = gp::SmoothingModeAntiAlias;
pub const PIXEL_OFFSET_HALF: i32 = gp::PixelOffsetModeHalf;
pub const TEXT_RENDERING_CLEARTYPE: i32 = gp::TextRenderingHintClearTypeGridFit;
pub const FONT_STYLE_REGULAR: i32 = gp::FontStyleRegular;
pub const FONT_STYLE_BOLD: i32 = gp::FontStyleBold;
pub const FONT_STYLE_ITALIC: i32 = gp::FontStyleItalic;
pub const FONT_STYLE_BOLD_ITALIC: i32 = gp::FontStyleBoldItalic;
pub const UNIT_PIXEL: i32 = gp::UnitPixel;
pub const LINE_CAP_ROUND: i32 = gp::LineCapRound;
pub const LINE_JOIN_ROUND: i32 = gp::LineJoinRound;
pub const HOTKEY_PREFIX_NONE: i32 = gp::HotkeyPrefixNone;
pub const ALIGN_NEAR: i32 = gp::StringAlignmentNear;
pub const ALIGN_CENTER: i32 = gp::StringAlignmentCenter;
pub const ALIGN_FAR: i32 = gp::StringAlignmentFar;
pub const TRIMMING_NONE: i32 = gp::StringTrimmingNone;
pub const TRIMMING_ELLIPSIS_CHARACTER: i32 = gp::StringTrimmingEllipsisCharacter;
pub const FORMAT_FLAGS_NO_WRAP: i32 = gp::StringFormatFlagsNoWrap;
pub const FORMAT_FLAGS_MEASURE_TRAILING_SPACES: i32 = gp::StringFormatFlagsMeasureTrailingSpaces;
pub const FILL_MODE_ALTERNATE: i32 = gp::FillModeAlternate;
pub const COMBINE_MODE_REPLACE: i32 = gp::CombineModeReplace;
pub const MATRIX_ORDER_APPEND: i32 = gp::MatrixOrderAppend;

/// Packed ARGB colour, matching Gdiplus::Color layout.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Color(pub u32);

pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> Color {
    Color(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
}
pub const fn rgb(r: u8, g: u8, b: u8) -> Color { argb(255, r, g, b) }
pub const fn with_alpha(c: Color, a: u8) -> Color {
    Color(((a as u32) << 24) | (c.0 & 0x00FF_FFFF))
}
impl Color {
    pub fn a(self) -> u8 { (self.0 >> 24) as u8 }
    pub fn r(self) -> u8 { (self.0 >> 16) as u8 }
    pub fn g(self) -> u8 { (self.0 >> 8) as u8 }
    pub fn b(self) -> u8 { self.0 as u8 }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF {
    pub X: f32,
    pub Y: f32,
    pub Width: f32,
    pub Height: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> RectF {
        RectF { X: x, Y: y, Width: width, Height: height }
    }
    pub fn from_xyxy(left: f32, top: f32, right: f32, bottom: f32) -> RectF {
        RectF { X: left, Y: top, Width: right - left, Height: bottom - top }
    }
    pub fn right(&self) -> f32 { self.X + self.Width }
    pub fn bottom(&self) -> f32 { self.Y + self.Height }
    pub fn cx(&self) -> f32 { self.X + self.Width * 0.5 }
    pub fn cy(&self) -> f32 { self.Y + self.Height * 0.5 }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.X && px < self.X + self.Width && py >= self.Y && py < self.Y + self.Height
    }
    pub fn from_rect(r: RECT) -> RectF {
        RectF::new(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
    }
    pub fn to_rect(&self) -> RECT {
        RECT {
            left: self.X.floor() as i32,
            top: self.Y.floor() as i32,
            right: (self.X + self.Width).ceil() as i32,
            bottom: (self.Y + self.Height).ceil() as i32,
        }
    }
    fn raw(&self) -> gp::RectF {
        gp::RectF { X: self.X, Y: self.Y, Width: self.Width, Height: self.Height }
    }
    fn from_raw(r: gp::RectF) -> RectF {
        RectF { X: r.X, Y: r.Y, Width: r.Width, Height: r.Height }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointF {
    pub X: f32,
    pub Y: f32,
}
impl PointF {
    pub const fn new(x: f32, y: f32) -> PointF { PointF { X: x, Y: y } }
}

/// Start GDI+ and return the token used for shutdown.
pub fn startup() -> usize {
    let input = gp::GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    let mut token: usize = 0;
    unsafe {
        gp::GdiplusStartup(&mut token, &input, std::ptr::null_mut());
    }
    token
}
pub fn shutdown(token: usize) {
    unsafe { gp::GdiplusShutdown(token) }
}

pub type FontFamily = *mut gp::GpFontFamily;
pub type Font = *mut gp::GpFont;

pub fn font_family_create(name: &str) -> FontFamily {
    let w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut ptr: FontFamily = std::ptr::null_mut();
    let st = unsafe { gp::GdipCreateFontFamilyFromName(w.as_ptr(), std::ptr::null_mut(), &mut ptr) };
    if st != gp::Ok { std::ptr::null_mut() } else { ptr }
}
pub fn font_family_delete(f: FontFamily) {
    if !f.is_null() { unsafe { gp::GdipDeleteFontFamily(f) }; }
}
pub fn font_create(family: FontFamily, px: f32, style: i32) -> Font {
    if family.is_null() { return std::ptr::null_mut(); }
    let mut ptr: Font = std::ptr::null_mut();
    let st = unsafe { gp::GdipCreateFont(family, px, style, UNIT_PIXEL, &mut ptr) };
    if st != gp::Ok { std::ptr::null_mut() } else { ptr }
}
pub fn font_delete(f: Font) {
    if !f.is_null() { unsafe { gp::GdipDeleteFont(f) }; }
}
pub fn font_height(f: Font, g: &Graphics) -> f32 {
    if f.is_null() { return 0.0; }
    let mut h: f32 = 0.0;
    unsafe { gp::GdipGetFontHeight(f, g.ptr, &mut h) };
    h
}

pub struct Graphics {
    pub ptr: *mut gp::GpGraphics,
}
impl Graphics {
    pub fn from_hdc(hdc: HDC) -> Graphics {
        let mut ptr = std::ptr::null_mut();
        unsafe { gp::GdipCreateFromHDC(hdc, &mut ptr) };
        Graphics { ptr }
    }
    pub fn fill_rectangle(&self, brush: &SolidBrush, x: f32, y: f32, w: f32, h: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipFillRectangle(self.ptr, brush.ptr as *mut gp::GpBrush, x, y, w, h) };
    }
    pub fn draw_rectangle(&self, pen: &Pen, x: f32, y: f32, w: f32, h: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipDrawRectangle(self.ptr, pen.ptr, x, y, w, h) };
    }
    pub fn fill_ellipse(&self, brush: &SolidBrush, x: f32, y: f32, w: f32, h: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipFillEllipse(self.ptr, brush.ptr as *mut gp::GpBrush, x, y, w, h) };
    }
    pub fn draw_ellipse(&self, pen: &Pen, x: f32, y: f32, w: f32, h: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipDrawEllipse(self.ptr, pen.ptr, x, y, w, h) };
    }
    pub fn draw_line(&self, pen: &Pen, x1: f32, y1: f32, x2: f32, y2: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipDrawLine(self.ptr, pen.ptr, x1, y1, x2, y2) };
    }
    pub fn fill_path(&self, brush: &SolidBrush, path: &GraphicsPath) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipFillPath(self.ptr, brush.ptr as *mut gp::GpBrush, path.ptr) };
    }
    pub fn draw_path(&self, pen: &Pen, path: &GraphicsPath) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipDrawPath(self.ptr, pen.ptr, path.ptr) };
    }
    pub fn draw_string(&self, s: &str, font: Font, layout: &RectF, fmt: &StringFormat, brush: &SolidBrush) {
        if self.ptr.is_null() || font.is_null() { return; }
        let w: Vec<u16> = s.encode_utf16().collect();
        let r = layout.raw();
        unsafe {
            gp::GdipDrawString(self.ptr, w.as_ptr(), w.len() as i32, font, &r, fmt.ptr, brush.ptr as *const gp::GpBrush);
        }
    }
    pub fn measure_string(&self, s: &str, font: Font, layout: &RectF, fmt: &StringFormat) -> RectF {
        let mut boxr = gp::RectF { X: 0.0, Y: 0.0, Width: 0.0, Height: 0.0 };
        if self.ptr.is_null() || font.is_null() { return RectF::default(); }
        let w: Vec<u16> = s.encode_utf16().collect();
        let r = layout.raw();
        unsafe {
            gp::GdipMeasureString(self.ptr, w.as_ptr(), w.len() as i32, font, &r, fmt.ptr, &mut boxr, std::ptr::null_mut(), std::ptr::null_mut());
        }
        RectF::from_raw(boxr)
    }
    pub fn draw_image(&self, image: &Image, r: &RectF) {
        if self.ptr.is_null() || image.ptr.is_null() { return; }
        unsafe {
            gp::GdipDrawImageRect(self.ptr, image.ptr, r.X, r.Y, r.Width, r.Height);
        }
    }
    pub fn set_clip(&self, r: &RectF) {
        if self.ptr.is_null() { return; }
        unsafe {
            gp::GdipSetClipRect(self.ptr, r.X, r.Y, r.Width, r.Height, COMBINE_MODE_REPLACE);
        }
    }
    pub fn reset_clip(&self) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipResetClip(self.ptr) };
    }
    pub fn save(&self) -> u32 {
        let mut st: u32 = 0;
        if !self.ptr.is_null() {
            unsafe { gp::GdipSaveGraphics(self.ptr, &mut st) };
        }
        st
    }
    pub fn restore(&self, state: u32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipRestoreGraphics(self.ptr, state) };
    }
    pub fn translate(&self, dx: f32, dy: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipTranslateWorldTransform(self.ptr, dx, dy, MATRIX_ORDER_APPEND) };
    }
    pub fn rotate(&self, angle: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipRotateWorldTransform(self.ptr, angle, MATRIX_ORDER_APPEND) };
    }
    pub fn set_smoothing_mode(&self, mode: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetSmoothingMode(self.ptr, mode) };
    }
    pub fn set_pixel_offset_mode(&self, mode: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetPixelOffsetMode(self.ptr, mode) };
    }
    pub fn set_text_rendering_hint(&self, mode: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetTextRenderingHint(self.ptr, mode) };
    }
    pub fn set_interpolation_mode(&self, mode: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetInterpolationMode(self.ptr, mode) };
    }
    pub fn flush(&self) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipFlush(self.ptr, gp::FlushIntentionFlush) };
    }
}
impl Drop for Graphics {
    fn drop(&mut self) {
        if !self.ptr.is_null() { unsafe { gp::GdipDeleteGraphics(self.ptr) }; }
    }
}

pub struct GraphicsPath {
    pub ptr: *mut gp::GpPath,
}
impl GraphicsPath {
    pub fn new() -> GraphicsPath {
        let mut ptr = std::ptr::null_mut();
        unsafe { gp::GdipCreatePath(FILL_MODE_ALTERNATE, &mut ptr) };
        GraphicsPath { ptr }
    }
    pub fn add_rectangle(&self, r: &RectF) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipAddPathRectangle(self.ptr, r.X, r.Y, r.Width, r.Height) };
    }
    pub fn add_arc(&self, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipAddPathArc(self.ptr, x, y, w, h, start, sweep) };
    }
    pub fn add_line(&self, x1: f32, y1: f32, x2: f32, y2: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipAddPathLine(self.ptr, x1, y1, x2, y2) };
    }
    pub fn add_bezier(&self, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32, x4: f32, y4: f32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipAddPathBezier(self.ptr, x1, y1, x2, y2, x3, y3, x4, y4) };
    }
    pub fn add_polygon(&self, pts: &[PointF]) {
        if self.ptr.is_null() || pts.is_empty() { return; }
        let raw: Vec<gp::PointF> = pts.iter().map(|p| gp::PointF { X: p.X, Y: p.Y }).collect();
        unsafe { gp::GdipAddPathPolygon(self.ptr, raw.as_ptr(), raw.len() as i32) };
    }
    pub fn close_figure(&self) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipClosePathFigure(self.ptr) };
    }
    pub fn set_fill_mode(&self, mode: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetPathFillMode(self.ptr, mode) };
    }
}
impl Drop for GraphicsPath {
    fn drop(&mut self) {
        if !self.ptr.is_null() { unsafe { gp::GdipDeletePath(self.ptr) }; }
    }
}

pub struct SolidBrush {
    pub ptr: *mut gp::GpSolidFill,
}
impl SolidBrush {
    pub fn new(c: Color) -> SolidBrush {
        let mut ptr = std::ptr::null_mut();
        unsafe { gp::GdipCreateSolidFill(c.0, &mut ptr) };
        SolidBrush { ptr }
    }
}
impl Drop for SolidBrush {
    fn drop(&mut self) {
        if !self.ptr.is_null() { unsafe { gp::GdipDeleteBrush(self.ptr as *mut gp::GpBrush) }; }
    }
}

pub struct Pen {
    pub ptr: *mut gp::GpPen,
}
impl Pen {
    pub fn new(c: Color, width: f32) -> Pen {
        let mut ptr = std::ptr::null_mut();
        unsafe { gp::GdipCreatePen1(c.0, width, UNIT_PIXEL, &mut ptr) };
        Pen { ptr }
    }
    pub fn set_start_cap(&self, cap: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetPenStartCap(self.ptr, cap) };
    }
    pub fn set_end_cap(&self, cap: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetPenEndCap(self.ptr, cap) };
    }
    pub fn set_line_join(&self, join: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetPenLineJoin(self.ptr, join) };
    }
    pub fn set_dash_style(&self, style: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetPenDashStyle(self.ptr, style) };
    }
}
impl Drop for Pen {
    fn drop(&mut self) {
        if !self.ptr.is_null() { unsafe { gp::GdipDeletePen(self.ptr) }; }
    }
}

pub struct StringFormat {
    pub ptr: *mut gp::GpStringFormat,
}
impl StringFormat {
    pub fn new() -> StringFormat {
        let mut ptr = std::ptr::null_mut();
        unsafe { gp::GdipCreateStringFormat(0, 0, &mut ptr) };
        StringFormat { ptr }
    }
    pub fn typographic() -> StringFormat {
        // Clone the shared generic-typographic format: the clone is owned by this
        // wrapper (and deleted on Drop), so we never delete GDI+'s shared object.
        let mut base: *mut gp::GpStringFormat = std::ptr::null_mut();
        let mut ptr: *mut gp::GpStringFormat = std::ptr::null_mut();
        unsafe {
            gp::GdipStringFormatGetGenericTypographic(&mut base);
            if !base.is_null() && gp::GdipCloneStringFormat(base, &mut ptr) != gp::Ok {
                ptr = std::ptr::null_mut();
            }
        }
        StringFormat { ptr }
    }
    pub fn get_flags(&self) -> i32 {
        let mut f: i32 = 0;
        if !self.ptr.is_null() { unsafe { gp::GdipGetStringFormatFlags(self.ptr, &mut f) }; }
        f
    }
    pub fn set_flags(&self, flags: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetStringFormatFlags(self.ptr, flags) };
    }
    pub fn set_hotkey_prefix(&self, v: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetStringFormatHotkeyPrefix(self.ptr, v) };
    }
    pub fn set_trimming(&self, v: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetStringFormatTrimming(self.ptr, v) };
    }
    pub fn set_alignment(&self, v: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetStringFormatAlign(self.ptr, v) };
    }
    pub fn set_line_alignment(&self, v: i32) {
        if self.ptr.is_null() { return; }
        unsafe { gp::GdipSetStringFormatLineAlign(self.ptr, v) };
    }
}
impl Drop for StringFormat {
    fn drop(&mut self) {
        if !self.ptr.is_null() { unsafe { gp::GdipDeleteStringFormat(self.ptr) }; }
    }
}

pub struct Image {
    pub ptr: *mut gp::GpImage,
}
impl Image {
    pub fn load(path: &str) -> Option<Image> {
        let w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut ptr: *mut gp::GpImage = std::ptr::null_mut();
        let st = unsafe { gp::GdipLoadImageFromFile(w.as_ptr(), &mut ptr) };
        if st != gp::Ok || ptr.is_null() { None } else { Some(Image { ptr }) }
    }
    pub fn width(&self) -> f32 {
        let mut w: u32 = 0;
        if !self.ptr.is_null() { unsafe { gp::GdipGetImageWidth(self.ptr, &mut w) }; }
        w as f32
    }
    pub fn height(&self) -> f32 {
        let mut h: u32 = 0;
        if !self.ptr.is_null() { unsafe { gp::GdipGetImageHeight(self.ptr, &mut h) }; }
        h as f32
    }
}
impl Drop for Image {
    fn drop(&mut self) {
        if !self.ptr.is_null() { unsafe { gp::GdipDisposeImage(self.ptr) }; }
    }
}
