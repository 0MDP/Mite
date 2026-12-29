//! Zoom and pan arithmetic. Pure code: no Win32, no drawing.
//!
//! `scale` is measured in layout units (DIPs) per image pixel; the caller
//! multiplies by the display's DPI factor to get the percentage people see.

use crate::ui::Rect;

/// Largest zoom, as display pixels per image pixel.
pub const MAX_ZOOM: f32 = 40.0;
/// Small pictures grow to fill the window, but not beyond this.
pub const MAX_FIT_ZOOM: f32 = 4.0;
/// Smallest zoom, unless the picture has to be even smaller to fit.
const MIN_ZOOM: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    scale: f32,
    /// Offset of the image centre from the viewport centre.
    x: f32,
    y: f32,
}

/// Where the picture is, and where it is heading while an animation runs.
#[derive(Clone, Debug)]
pub struct View {
    now: Pose,
    target: Pose,
    /// Follow the window: refit whenever the viewport changes.
    pub fit: bool,
}

/// The geometry a view operates on.
#[derive(Clone, Copy, Debug)]
pub struct Stage {
    pub image: (f32, f32),
    pub viewport: Rect,
    /// Display pixels per layout unit.
    pub dpi: f32,
    /// Largest zoom at which the whole picture is shown.
    pub max_fit: f32,
}

impl Stage {
    pub fn fit_scale(&self) -> f32 {
        let (w, h) = self.image;
        if w <= 0.0 || h <= 0.0 {
            return 1.0;
        }
        (self.viewport.w / w).min(self.viewport.h / h).min(self.max_fit / self.dpi).max(1e-5)
    }

    pub fn scale_range(&self) -> (f32, f32) {
        ((MIN_ZOOM / self.dpi).min(self.fit_scale()), MAX_ZOOM / self.dpi)
    }

    fn clamp(&self, p: Pose) -> Pose {
        let (lo, hi) = self.scale_range();
        let scale = p.scale.clamp(lo, hi);
        let room_x = ((self.image.0 * scale - self.viewport.w) / 2.0).max(0.0);
        let room_y = ((self.image.1 * scale - self.viewport.h) / 2.0).max(0.0);
        Pose { scale, x: p.x.clamp(-room_x, room_x), y: p.y.clamp(-room_y, room_y) }
    }
}

impl Default for View {
    fn default() -> Self {
        let p = Pose { scale: 1.0, x: 0.0, y: 0.0 };
        Self { now: p, target: p, fit: true }
    }
}

impl View {
    /// Shows the whole picture, without animation.
    pub fn reset(&mut self, s: &Stage) {
        self.fit = true;
        self.relayout(s);
    }

    /// The viewport or the picture changed: put the view back within bounds at once.
    pub fn relayout(&mut self, s: &Stage) {
        self.target = if self.fit {
            Pose { scale: s.fit_scale(), x: 0.0, y: 0.0 }
        } else {
            s.clamp(self.target)
        };
        self.now = self.target;
    }

    /// The same, but the picture glides there. The middle of the viewport was at
    /// `center`.
    pub fn glide(&mut self, s: &Stage, center: (f32, f32)) {
        let (now, (x, y)) = (self.now, s.viewport.center());
        self.relayout(s);
        self.now = Pose { x: now.x + center.0 - x, y: now.y + center.1 - y, ..now };
    }

    /// Ends whatever way it is on.
    pub fn arrive(&mut self) {
        self.now = self.target;
    }

    /// Goes on from this much farther right and down.
    pub fn shift(&mut self, dx: f32, dy: f32) {
        self.now.x += dx;
        self.now.y += dy;
    }

    pub fn zoom_to_fit(&mut self, s: &Stage) {
        self.fit = true;
        self.target = Pose { scale: s.fit_scale(), x: 0.0, y: 0.0 };
    }

    /// Zooms to `scale`, keeping the image point under `at` where it is.
    pub fn zoom_at(&mut self, s: &Stage, scale: f32, at: (f32, f32)) {
        let (lo, hi) = s.scale_range();
        let scale = scale.clamp(lo, hi);
        let (cx, cy) = s.viewport.center();
        let (mx, my) = (at.0 - cx, at.1 - cy);
        let k = scale / self.target.scale;
        self.fit = false;
        self.target = s.clamp(Pose {
            scale,
            x: mx - (mx - self.target.x) * k,
            y: my - (my - self.target.y) * k,
        });
    }

    pub fn zoom_by(&mut self, s: &Stage, factor: f32, at: (f32, f32)) {
        self.zoom_at(s, self.target.scale * factor, at);
    }

    /// Moves the picture with the pointer; follows it exactly, without easing.
    pub fn drag(&mut self, s: &Stage, dx: f32, dy: f32) {
        self.target = s.clamp(Pose { x: self.target.x + dx, y: self.target.y + dy, ..self.target });
        self.now = self.target;
    }

    pub fn can_drag(&self, s: &Stage) -> bool {
        self.target.scale * s.image.0 > s.viewport.w + 0.5
            || self.target.scale * s.image.1 > s.viewport.h + 0.5
    }

    /// Advances the animation; returns whether another frame is needed.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.now == self.target {
            return false;
        }
        // Scale and offset ease by the same factor, so the point under the
        // cursor stays put during the whole animation and not only at its end.
        let k = 1.0 - (-dt * 22.0).exp();
        let mix = |a: f32, b: f32| a + (b - a) * k;
        self.now = Pose {
            scale: mix(self.now.scale, self.target.scale),
            x: mix(self.now.x, self.target.x),
            y: mix(self.now.y, self.target.y),
        };
        let near = (self.now.scale / self.target.scale - 1.0).abs() < 0.0008
            && (self.now.x - self.target.x).abs() < 0.25
            && (self.now.y - self.target.y).abs() < 0.25;
        if near {
            self.now = self.target;
        }
        !near
    }

    pub fn scale(&self) -> f32 {
        self.now.scale
    }

    pub fn target_scale(&self) -> f32 {
        self.target.scale
    }

    /// The centre of the picture in window coordinates.
    pub fn center(&self, s: &Stage) -> (f32, f32) {
        let (cx, cy) = s.viewport.center();
        (cx + self.now.x, cy + self.now.y)
    }

    /// The rectangle the picture covers in window coordinates.
    pub fn image_rect(&self, s: &Stage) -> Rect {
        let (cx, cy) = self.center(s);
        let (w, h) = (s.image.0 * self.now.scale, s.image.1 * self.now.scale);
        Rect::new(cx - w / 2.0, cy - h / 2.0, w, h)
    }
}

/// Slider position (0..1) for a scale: logarithmic, so every step feels alike.
pub fn slider_from_scale(range: (f32, f32), scale: f32) -> f32 {
    ((scale / range.0).ln() / (range.1 / range.0).ln()).clamp(0.0, 1.0)
}

pub fn scale_from_slider(range: (f32, f32), t: f32) -> f32 {
    range.0 * (range.1 / range.0).powf(t.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(w: f32, h: f32) -> Stage {
        let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
        Stage { image: (w, h), viewport, dpi: 1.0, max_fit: MAX_FIT_ZOOM }
    }

    /// The image point under a window position.
    fn under(v: &View, s: &Stage, at: (f32, f32)) -> (f32, f32) {
        let r = v.image_rect(s);
        ((at.0 - r.x) / v.scale(), (at.1 - r.y) / v.scale())
    }

    #[test]
    fn large_pictures_fit_the_window() {
        let s = stage(4000.0, 1000.0);
        let mut v = View::default();
        v.reset(&s);
        assert!((v.scale() - 0.2).abs() < 1e-6);
    }

    #[test]
    fn small_pictures_grow_but_not_endlessly() {
        assert!((stage(400.0, 300.0).fit_scale() - 2.0).abs() < 1e-6);
        assert_eq!(stage(16.0, 16.0).fit_scale(), MAX_FIT_ZOOM);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let s = stage(4000.0, 3000.0);
        let mut v = View::default();
        v.reset(&s);
        let at = (300.0, 200.0);
        let before = under(&v, &s, at);
        v.zoom_by(&s, 5.0, at);
        while v.step(1.0 / 60.0) {
            let p = under(&v, &s, at);
            assert!((p.0 - before.0).abs() < 1.0 && (p.1 - before.1).abs() < 1.0);
        }
        let after = under(&v, &s, at);
        assert!((after.0 - before.0).abs() < 0.5 && (after.1 - before.1).abs() < 0.5);
    }

    #[test]
    fn picture_cannot_be_dragged_out_of_sight() {
        let s = stage(1600.0, 1200.0);
        let mut v = View::default();
        v.reset(&s);
        v.zoom_at(&s, 1.0, s.viewport.center());
        v.drag(&s, 1e6, -1e6);
        let r = v.image_rect(&s);
        assert!((r.x - 0.0).abs() < 1e-3);
        assert!((r.y + r.h - 600.0).abs() < 1e-3);
    }

    #[test]
    fn slider_round_trips() {
        let range = (0.05, 40.0);
        for scale in [0.05, 0.3, 1.0, 7.5, 40.0] {
            let t = slider_from_scale(range, scale);
            assert!((scale_from_slider(range, t) / scale - 1.0).abs() < 1e-4);
        }
    }
}
