#![allow(dead_code)]
//! Keyframe animation primitives shared by the Win32 UI.
//!
//! Every transition in the Windows client is expressed as a small keyframe
//! track (time -> value + easing) and sampled against the wall clock, so
//! animations stay frame-rate independent and can be retargeted mid-flight.

use std::ffi::c_void;

use windows_sys::Win32::Graphics::Gdi::{
    AlphaBlend, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ,
};

use crate::gdi::{argb, Color, RectF};

/// Off-screen 32-bit top-down bitmap used to snapshot one pane so it can be
/// alpha-blended over the other pane during edit/preview transitions.
pub struct CanvasBitmap {
    pub hdc: HDC,
    pub hbmp: HBITMAP,
    old: HGDIOBJ,
    pub w: i32,
    pub h: i32,
}

impl CanvasBitmap {
    pub fn new(w: i32, h: i32) -> Option<CanvasBitmap> {
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let hdc = CreateCompatibleDC(std::ptr::null_mut());
            if hdc.is_null() {
                return None;
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let hbmp = CreateDIBSection(
                hdc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if hbmp.is_null() {
                DeleteDC(hdc);
                return None;
            }
            let old = SelectObject(hdc, hbmp as HGDIOBJ);
            Some(CanvasBitmap {
                hdc,
                hbmp,
                old,
                w,
                h,
            })
        }
    }
}

impl Drop for CanvasBitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.hdc, self.old);
            DeleteObject(self.hbmp as HGDIOBJ);
            DeleteDC(self.hdc);
        }
    }
}

/// Blend a snapshot bitmap over the destination DC with a constant opacity.
pub fn alpha_blend(dst: HDC, src: &CanvasBitmap, x: i32, y: i32, w: i32, h: i32, alpha: u8) {
    if alpha == 0 || dst.is_null() || w <= 0 || h <= 0 {
        return;
    }
    unsafe {
        let bf = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: 0,
        };
        AlphaBlend(dst, x, y, w, h, src.hdc, 0, 0, src.w, src.h, bf);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Easing {
    Linear,
    EaseOutQuad,
    EaseOutCubic,
    EaseInCubic,
    EaseInOutCubic,
    EaseOutQuint,
    EaseOutBack,
}

impl Easing {
    pub fn apply(self, u: f32) -> f32 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Easing::Linear => u,
            Easing::EaseOutQuad => 1.0 - (1.0 - u) * (1.0 - u),
            Easing::EaseOutCubic => {
                let v = 1.0 - u;
                1.0 - v * v * v
            }
            Easing::EaseInCubic => u * u * u,
            Easing::EaseInOutCubic => {
                if u < 0.5 {
                    4.0 * u * u * u
                } else {
                    let v = -2.0 * u + 2.0;
                    1.0 - v * v * v / 2.0
                }
            }
            Easing::EaseOutQuint => {
                let v = 1.0 - u;
                1.0 - v * v * v * v * v
            }
            Easing::EaseOutBack => {
                const C1: f32 = 1.70158;
                const C3: f32 = C1 + 1.0;
                let v = u - 1.0;
                1.0 + C3 * v * v * v + C1 * v * v
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Keyframe {
    /// Normalized time in [0, 1].
    pub t: f32,
    pub value: f32,
    /// Easing used on the segment arriving at this keyframe.
    pub easing: Easing,
}

impl Keyframe {
    pub const fn new(t: f32, value: f32, easing: Easing) -> Keyframe {
        Keyframe { t, value, easing }
    }
}

#[derive(Clone, Debug)]
pub struct KeyframeAnim {
    pub frames: Vec<Keyframe>,
    pub start_ms: u64,
    pub duration_ms: f32,
    pub active: bool,
}

impl KeyframeAnim {
    pub fn idle(value: f32) -> KeyframeAnim {
        KeyframeAnim {
            frames: vec![Keyframe::new(0.0, value, Easing::Linear)],
            start_ms: 0,
            duration_ms: 0.0,
            active: false,
        }
    }

    /// Classic two-keyframe tween: value at t=0 -> value at t=1.
    pub fn tween(
        start_ms: u64,
        duration_ms: f32,
        from: f32,
        to: f32,
        easing: Easing,
    ) -> KeyframeAnim {
        KeyframeAnim {
            frames: vec![
                Keyframe::new(0.0, from, Easing::Linear),
                Keyframe::new(1.0, to, easing),
            ],
            start_ms,
            duration_ms: duration_ms.max(0.0),
            active: duration_ms > 0.0,
        }
    }

    /// Build a track from explicit (normalized time, value, easing) keyframes.
    pub fn keyframes(
        start_ms: u64,
        duration_ms: f32,
        frames: &[(f32, f32, Easing)],
    ) -> KeyframeAnim {
        let mut ks: Vec<Keyframe> = frames
            .iter()
            .map(|(t, v, e)| Keyframe::new((*t).clamp(0.0, 1.0), *v, *e))
            .collect();
        if ks.is_empty() {
            ks.push(Keyframe::new(0.0, 0.0, Easing::Linear));
        }
        ks.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        KeyframeAnim {
            frames: ks,
            start_ms,
            duration_ms: duration_ms.max(0.0),
            active: duration_ms > 0.0,
        }
    }

    pub fn value_at_t(&self, t: f32) -> f32 {
        if self.frames.is_empty() {
            return 0.0;
        }
        let t = t.clamp(0.0, 1.0);
        if t <= self.frames[0].t {
            return self.frames[0].value;
        }
        for i in 1..self.frames.len() {
            let a = self.frames[i - 1];
            let b = self.frames[i];
            if t <= b.t {
                let span = (b.t - a.t).max(1e-5);
                let u = ((t - a.t) / span).clamp(0.0, 1.0);
                let e = b.easing.apply(u);
                return a.value + (b.value - a.value) * e;
            }
        }
        self.frames[self.frames.len() - 1].value
    }

    pub fn value_at(&self, now_ms: u64) -> f32 {
        if !self.active || self.duration_ms <= 0.0 {
            return self.end_value();
        }
        let elapsed = now_ms.saturating_sub(self.start_ms) as f32;
        self.value_at_t((elapsed / self.duration_ms).clamp(0.0, 1.0))
    }

    pub fn progress_at(&self, now_ms: u64) -> f32 {
        if !self.active || self.duration_ms <= 0.0 {
            return 1.0;
        }
        let elapsed = now_ms.saturating_sub(self.start_ms) as f32;
        (elapsed / self.duration_ms).clamp(0.0, 1.0)
    }

    pub fn done(&self, now_ms: u64) -> bool {
        !self.active
            || self.duration_ms <= 0.0
            || now_ms.saturating_sub(self.start_ms) as f32 >= self.duration_ms
    }

    pub fn end_value(&self) -> f32 {
        self.frames.last().map(|k| k.value).unwrap_or(0.0)
    }
}

/// Scalar value with keyframe interpolation and retargeting.
#[derive(Clone, Debug)]
pub struct Animated {
    pub value: f32,
    pub target: f32,
    pub anim: KeyframeAnim,
}

impl Animated {
    pub fn new(value: f32) -> Animated {
        Animated {
            value,
            target: value,
            anim: KeyframeAnim::idle(value),
        }
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.anim = KeyframeAnim::idle(value);
    }

    pub fn get(&mut self, now_ms: u64) -> f32 {
        if self.anim.active {
            self.value = self.anim.value_at(now_ms);
            if self.anim.done(now_ms) {
                self.value = self.target;
                self.anim.active = false;
            }
        }
        self.value
    }

    pub fn peek(&self, now_ms: u64) -> f32 {
        if !self.anim.active {
            self.value
        } else if self.anim.done(now_ms) {
            self.target
        } else {
            self.anim.value_at(now_ms)
        }
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        self.anim.active && !self.anim.done(now_ms)
    }

    /// Retarget from the current animated value to a new target.
    pub fn set_target(
        &mut self,
        now_ms: u64,
        target: f32,
        duration_ms: f32,
        easing: Easing,
    ) -> bool {
        if (target - self.target).abs() < 0.0001 && self.anim.active {
            return false;
        }
        if (target - self.target).abs() < 0.0001 && (target - self.value).abs() < 0.0001 {
            return false;
        }
        let cur = self.get(now_ms);
        self.start(now_ms, cur, target, duration_ms, easing);
        true
    }

    pub fn start(&mut self, now_ms: u64, from: f32, to: f32, duration_ms: f32, easing: Easing) {
        self.value = from;
        self.target = to;
        self.anim = KeyframeAnim::tween(now_ms, duration_ms, from, to, easing);
    }

    pub fn start_keyframes(
        &mut self,
        now_ms: u64,
        to: f32,
        duration_ms: f32,
        frames: &[(f32, f32, Easing)],
    ) {
        self.value = frames.first().map(|f| f.1).unwrap_or(self.value);
        self.target = to;
        self.anim = KeyframeAnim::keyframes(now_ms, duration_ms, frames);
    }
}

/// Floating scroll position driven by keyframe tweens.
#[derive(Clone, Debug)]
pub struct SmoothScroll {
    pub value: f32,
    pub target: f32,
    pub anim: KeyframeAnim,
    pub active: bool,
}

impl SmoothScroll {
    pub fn new(value: f32) -> SmoothScroll {
        SmoothScroll {
            value,
            target: value,
            anim: KeyframeAnim::idle(value),
            active: false,
        }
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.anim = KeyframeAnim::idle(value);
        self.active = false;
    }

    pub fn get(&mut self, now_ms: u64) -> f32 {
        if self.active {
            self.value = self.anim.value_at(now_ms);
            if self.anim.done(now_ms) {
                self.value = self.target;
                self.active = false;
            }
        }
        self.value
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        self.active && !self.anim.done(now_ms)
    }

    pub fn scroll_to(
        &mut self,
        now_ms: u64,
        target: f32,
        duration_ms: f32,
        easing: Easing,
    ) -> bool {
        if self.active {
            if (self.target - target).abs() < 0.01 {
                return false;
            }
        } else if (self.value - target).abs() < 0.01 {
            self.value = target;
            self.target = target;
            return false;
        }
        let cur = self.get(now_ms);
        if (cur - target).abs() < 0.01 {
            self.value = target;
            self.target = target;
            self.active = false;
            return false;
        }
        self.target = target;
        self.anim = KeyframeAnim::tween(now_ms, duration_ms, cur, target, easing);
        self.active = duration_ms > 0.0;
        self.active
    }

    pub fn nudge(
        &mut self,
        now_ms: u64,
        delta: f32,
        min: f32,
        max: f32,
        duration_ms: f32,
        easing: Easing,
    ) -> bool {
        let base = if self.active {
            self.target
        } else {
            let cur = self.get(now_ms);
            self.value = cur;
            self.target = cur;
            cur
        };
        let next = (base + delta).clamp(min, max);
        self.scroll_to(now_ms, next, duration_ms, easing)
    }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

pub fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    argb(mix(a.a(), b.a()), mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

pub fn lerp_rect(a: RectF, b: RectF, t: f32) -> RectF {
    RectF::new(
        lerp(a.X, b.X, t),
        lerp(a.Y, b.Y, t),
        lerp(a.Width, b.Width, t),
        lerp(a.Height, b.Height, t),
    )
}

/// Shared three-keyframe ease-out curve used by surface transitions:
/// fast departure, softly decelerating settle.
pub fn transition_progress(start_ms: u64, duration_ms: f32, now_ms: u64) -> f32 {
    if start_ms == 0 || duration_ms <= 0.0 {
        return 1.0;
    }
    let t = ((now_ms.saturating_sub(start_ms) as f32) / duration_ms).clamp(0.0, 1.0);
    const TRACK: [Keyframe; 3] = [
        Keyframe::new(0.0, 0.0, Easing::Linear),
        Keyframe::new(0.62, 0.88, Easing::EaseOutCubic),
        Keyframe::new(1.0, 1.0, Easing::EaseOutCubic),
    ];
    let mut i = 1;
    while i < TRACK.len() && t > TRACK[i].t {
        i += 1;
    }
    if i >= TRACK.len() {
        return TRACK[TRACK.len() - 1].value;
    }
    let a = TRACK[i - 1];
    let b = TRACK[i];
    let span = (b.t - a.t).max(1e-5);
    let u = ((t - a.t) / span).clamp(0.0, 1.0);
    let e = b.easing.apply(u);
    a.value + (b.value - a.value) * e
}
