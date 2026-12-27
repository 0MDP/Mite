//! What can be changed about a picture, and how that is done. Pure arithmetic on
//! pixels: what is shown while editing and what is saved come from the same code.
//!
//! All places are in pixels of the upright picture at its full size. So
//! everything stays where it is however the picture is cropped or turned, and
//! whether it is worked on at its full size or at a smaller one.

use std::sync::Arc;

use windows_numerics::Matrix3x2;

use crate::decode::{Orientation, Pixels};
use crate::drawing::{self, Point, Strokes};
use crate::ui::Rect;

/// What can be more or less, from -1 to 1 with nothing changed at 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dial {
    Exposure,
    Brightness,
    Contrast,
    Shadows,
    Highlights,
    Sharpness,
    Vignette,
    Saturation,
    Warmth,
    Tint,
}

impl Dial {
    pub const COUNT: usize = 10;
    pub const LIGHT: [Self; 7] = [
        Self::Exposure,
        Self::Brightness,
        Self::Contrast,
        Self::Shadows,
        Self::Highlights,
        Self::Sharpness,
        Self::Vignette,
    ];
    pub const COLOR: [Self; 3] = [Self::Saturation, Self::Warmth, Self::Tint];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Look {
    #[default]
    Plain,
    Film,
    Warm,
    Cold,
    Faded,
    Sepia,
    Mono,
    Noir,
}

impl Look {
    pub const ALL: [Self; 8] = [
        Self::Plain,
        Self::Film,
        Self::Warm,
        Self::Cold,
        Self::Faded,
        Self::Sepia,
        Self::Mono,
        Self::Noir,
    ];
}

/// Steps from the darkest to the brightest pixels of a [`Palette`].
const LEVELS: usize = 33;

/// The tint of the shadows, midtones or lights of a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tint {
    /// Average, and how the colours are spread around it: the variance of the
    /// first axis, of both together, and of the second.
    mean: [f32; 2],
    spread: [f32; 3],
}

/// How the colours of a picture are spread, in Oklab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// As many of its pixels are between each two of these.
    levels: [f32; LEVELS],
    tints: [Tint; 3],
}

/// The colours of another picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Borrowed {
    pub palette: Palette,
    /// Name of its file.
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub orientation: Orientation,
    /// Clockwise, in degrees. The picture grows until there are no empty corners.
    pub angle: f32,
    /// The part that is left; both axes run from 0 to 1.
    pub crop: Rect,
}

pub const WHOLE: Rect = Rect::new(0.0, 0.0, 1.0, 1.0);

impl Default for Geometry {
    fn default() -> Self {
        Self { orientation: Orientation::default(), angle: 0.0, crop: WHOLE }
    }
}

impl Geometry {
    /// Of the picture when turned, before it is cropped.
    pub fn frame(&self, size: (u32, u32)) -> (f32, f32) {
        let (w, h) = self.orientation.apply_size(size);
        (w as f32, h as f32)
    }

    /// How much it has to grow because of the angle.
    fn zoom(&self, size: (u32, u32)) -> f32 {
        let ((w, h), a) = (self.frame(size), self.angle.to_radians());
        let ratio = (w / h.max(1.0)).max(h / w.max(1.0));
        a.cos().abs() + a.sin().abs() * ratio
    }

    /// From the upright picture to the frame.
    pub fn matrix(&self, size: (u32, u32)) -> Matrix3x2 {
        let (w, h) = self.frame(size);
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let turn = Matrix3x2 { m11: cos, m12: sin, m21: -sin, m22: cos, m31: 0.0, m32: 0.0 };
        let from = (size.0 as f32, size.1 as f32);
        drawing::placement(from, self.orientation, self.zoom(size), (0.0, 0.0))
            * turn
            * Matrix3x2::translation(w / 2.0, h / 2.0)
    }

    /// Size of what is left of a picture of this size.
    pub fn result(&self, size: (u32, u32)) -> (u32, u32) {
        let ((w, h), zoom) = (self.frame(size), self.zoom(size));
        let one = |v: f32| (v / zoom).round().max(1.0) as u32;
        (one(w * self.crop.w), one(h * self.crop.h))
    }

    /// Turned by a quarter, together with what is left of it.
    pub fn turned(self, clockwise: bool) -> Self {
        let c = self.crop;
        let (turns, crop) = if clockwise {
            (1, Rect::new(1.0 - c.bottom(), c.x, c.h, c.w))
        } else {
            (3, Rect::new(c.y, 1.0 - c.right(), c.h, c.w))
        };
        Self { orientation: self.orientation.rotated(turns), crop, ..self }
    }

    /// As in a mirror, from left to right as one sees it.
    pub fn flipped(self) -> Self {
        let o = self.orientation;
        let orientation = Orientation { mirror: !o.mirror, turns: (4 - o.turns) % 4 };
        let crop = Rect { x: 1.0 - self.crop.right(), ..self.crop };
        Self { orientation, angle: -self.angle, crop }
    }
}

/// How something is hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cover {
    #[default]
    Blocks,
    Blur,
    Black,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hidden {
    pub at: Rect,
    pub cover: Cover,
    /// An oval with soft edges, as faces are.
    pub round: bool,
}

/// New pixels in the place of something that was erased. They are premultiplied:
/// at the edges they become transparent.
pub struct Patch {
    pub at: (i32, i32),
    pub pixels: Pixels,
}

/// What belongs to the foreground, 255 being all of it. Covers the whole
/// picture, whatever its proportions are.
#[derive(Clone)]
pub struct Mask {
    pub side: usize,
    pub data: Vec<u8>,
}

impl Mask {
    fn at(&self, u: f32, v: f32) -> f32 {
        let most = (self.side - 1) as f32;
        let (x, y) = (
            (u * self.side as f32 - 0.5).clamp(0.0, most),
            (v * self.side as f32 - 0.5).clamp(0.0, most),
        );
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.side - 1), (y0 + 1).min(self.side - 1));
        let p = |x: usize, y: usize| f32::from(self.data[y * self.side + x]) / 255.0;
        let (fx, fy) = (x.fract(), y.fract());
        let row = |y: usize| p(x0, y) * (1.0 - fx) + p(x1, y) * fx;
        row(y0) * (1.0 - fy) + row(y1) * fy
    }
}

/// What happens to everything behind the foreground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Behind {
    #[default]
    Kept,
    Blurred,
    Removed,
    Filled([f32; 3]),
}

/// Everything that is to be done to a picture.
#[derive(Clone)]
pub struct Recipe {
    pub dials: [f32; Dial::COUNT],
    pub look: Look,
    /// How much of the look there is, 0 to 1.
    pub look_strength: f32,
    pub borrowed: Option<Arc<Borrowed>>,
    pub borrowed_strength: f32,
    pub geometry: Geometry,
    pub hidden: Vec<Hidden>,
    /// How coarse the covers are, 0 to 1.
    pub coarse: f32,
    pub patches: Vec<Arc<Patch>>,
    pub mask: Option<Arc<Mask>>,
    pub behind: Behind,
    /// How blurred it is behind, 0 to 1.
    pub behind_blur: f32,
    pub strokes: Strokes,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            dials: [0.0; Dial::COUNT],
            look: Look::Plain,
            look_strength: 1.0,
            borrowed: None,
            borrowed_strength: 0.8,
            geometry: Geometry::default(),
            hidden: Vec::new(),
            coarse: 0.4,
            patches: Vec::new(),
            mask: None,
            behind: Behind::Kept,
            behind_blur: 0.5,
            strokes: Vec::new(),
        }
    }
}

fn same<T>(a: &[Arc<T>], b: &[Arc<T>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
}

impl Recipe {
    pub fn dial(&self, d: Dial) -> f32 {
        self.dials[d as usize]
    }

    /// Whether both lead to the same picture.
    pub fn same_as(&self, other: &Self) -> bool {
        self.same_pixels(other)
            && self.geometry == other.geometry
            && same(&self.strokes, &other.strokes)
    }

    /// Whether [`Recipe::colored`] makes the same of both.
    pub fn same_pixels(&self, other: &Self) -> bool {
        let look = |r: &Self| (r.look, if r.look == Look::Plain { 0.0 } else { r.look_strength });
        let strength = |r: &Self| if r.borrowed.is_some() { r.borrowed_strength } else { 0.0 };
        let behind = |r: &Self| {
            let blur = if r.behind == Behind::Blurred { r.behind_blur } else { 0.0 };
            (if r.mask.is_some() { r.behind } else { Behind::Kept }, blur)
        };
        let coarse = |r: &Self| if r.hidden.is_empty() { 0.0 } else { r.coarse };
        let vignette = self.dial(Dial::Vignette) != 0.0;
        self.dials == other.dials
            && look(self) == look(other)
            && self.borrowed == other.borrowed
            && strength(self) == strength(other)
            && self.hidden == other.hidden
            && coarse(self) == coarse(other)
            && same(&self.patches, &other.patches)
            && behind(self) == behind(other)
            // It follows what is left of the picture.
            && (!vignette || self.geometry == other.geometry)
    }

    pub fn is_empty(&self) -> bool {
        self.same_as(&Self::default())
    }

    /// Only what makes sense on other pictures, too.
    pub fn transferable(&self) -> Self {
        Self {
            dials: self.dials,
            look: self.look,
            look_strength: self.look_strength,
            borrowed: self.borrowed.clone(),
            borrowed_strength: self.borrowed_strength,
            ..Self::default()
        }
    }

    pub fn is_transparent(&self) -> bool {
        self.mask.is_some() && self.behind == Behind::Removed
    }

    /// The picture with everything but what is drawn on it and its geometry.
    /// `full` is the size of the picture that `from` may be a smaller copy of.
    pub fn colored(&self, from: &Pixels, full: (u32, u32)) -> Pixels {
        let mut p = from.clone();
        if p.data.is_empty() {
            return p;
        }
        let scale = p.w as f32 / full.0.max(1) as f32;
        let palette = self.borrowed.as_ref().map(|_| palette(from));
        for patch in &self.patches {
            put(&mut p, patch, scale);
        }
        if let Some(mask) = &self.mask {
            self.set_behind(&mut p, mask);
        }
        self.tone(&mut p, palette);
        for h in &self.hidden {
            hide(&mut p, h, scale, self.coarse);
        }
        p
    }

    /// All of it, at full size.
    pub fn finished(
        &self,
        f: &windows::Win32::Graphics::Imaging::IWICImagingFactory,
        from: Pixels,
    ) -> windows::core::Result<Pixels> {
        let size = (from.w, from.h);
        let mut p = self.colored(&from, size);
        drop(from);
        drawing::draw_on(f, &mut p, &self.strokes, size, Orientation::default())?;
        Ok(self.cut(p))
    }

    /// Turned and cropped.
    fn cut(&self, p: Pixels) -> Pixels {
        let g = &self.geometry;
        let size = (p.w, p.h);
        let (w, h) = g.result(size);
        if g.angle == 0.0 {
            let p = p.oriented(g.orientation);
            if g.crop == WHOLE {
                return p;
            }
            let x = ((g.crop.x * p.w as f32).round() as u32).min(p.w - w.min(p.w));
            let y = ((g.crop.y * p.h as f32).round() as u32).min(p.h - h.min(p.h));
            return part(&p, (x as i32, y as i32), (w, h));
        }
        let (fw, fh) = g.frame(size);
        let m = g.matrix(size);
        let (left, top) = (g.crop.x * fw, g.crop.y * fh);
        let (kx, ky) = (g.crop.w * fw / w as f32, g.crop.h * fh / h as f32);
        let mut out = Pixels { w, h, data: vec![0; w as usize * h as usize * 4] };
        rows(&mut out, |y, row| {
            for (x, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let at = (left + (x as f32 + 0.5) * kx, top + (y as f32 + 0.5) * ky);
                let (sx, sy) = drawing::back(&m, at);
                *to = between(&p, sx, sy).map(|v| (v + 0.5) as u8);
            }
        });
        out
    }

    fn set_behind(&self, p: &mut Pixels, mask: &Mask) {
        let (w, h) = (p.w as f32, p.h as f32);
        let front = |x: usize, y: usize| {
            // A little steeper, so that no grey seam is left.
            let v = mask.at((x as f32 + 0.5) / w, (y as f32 + 0.5) / h);
            ((v - 0.08) / 0.84).clamp(0.0, 1.0)
        };
        match self.behind {
            Behind::Kept => {}
            Behind::Removed => rows(p, |y, row| {
                for (x, c) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let k = front(x, y);
                    *c = c.map(|v| (f32::from(v) * k + 0.5) as u8);
                }
            }),
            Behind::Filled([r, g, b]) => rows(p, |y, row| {
                for (x, c) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let k = front(x, y);
                    let back = [b, g, r, 1.0].map(|v| v * 255.0);
                    let alpha = f32::from(c[3]) / 255.0 * k;
                    for (v, back) in c.iter_mut().zip(back) {
                        *v = (f32::from(*v) * k + back * (1.0 - alpha) + 0.5).min(255.0) as u8;
                    }
                }
            }),
            Behind::Blurred => {
                // Without the foreground, whose colours would leak out of it.
                let mut back = p.clone();
                rows(&mut back, |y, row| {
                    for (x, c) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let k = 1.0 - front(x, y);
                        *c = c.map(|v| (f32::from(v) * k + 0.5) as u8);
                    }
                });
                let radius = w.max(h) * (0.002 + 0.02 * self.behind_blur);
                let back = blurred(&back, radius.round().max(1.0) as usize);
                rows(p, |y, row| {
                    let from = &back.data[y * back.w as usize * 4..];
                    let all = row.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0);
                    for (x, (c, b)) in all.enumerate() {
                        let k = front(x, y);
                        if b[3] > 6 {
                            let up = f32::from(c[3]) / f32::from(b[3]);
                            for (v, b) in c.iter_mut().zip(b) {
                                let b = (f32::from(*b) * up).min(255.0);
                                *v = (f32::from(*v) * k + b * (1.0 - k) + 0.5) as u8;
                            }
                        }
                    }
                });
            }
        }
    }

    /// Light and colours.
    fn tone(&self, p: &mut Pixels, own: Option<Palette>) {
        let d = |d: Dial| self.dial(d);
        let to = self.borrowed.as_ref().zip(own).map(|(b, own)| Exchange::new(&own, &b.palette));
        let vignette = d(Dial::Vignette);
        let look = if self.look == Look::Plain { 0.0 } else { self.look_strength };
        if self.dials == [0.0; Dial::COUNT] && look == 0.0 && to.is_none() {
            return;
        }
        let sharp = d(Dial::Sharpness);
        let soft = (sharp != 0.0).then(|| {
            let radius = p.w.max(p.h) as f32 / 1800.0;
            blurred(p, radius.round().max(1.0) as usize)
        });
        let sharp = sharp * if sharp > 0.0 { 1.8 } else { 1.0 };
        let gain = (d(Dial::Exposure) * 1.8 / 2.2).exp2();
        let (shadows, highlights) = (d(Dial::Shadows), d(Dial::Highlights));
        let (bright, contrast) = (d(Dial::Brightness), d(Dial::Contrast));
        let contrast = 1.0 + contrast * if contrast > 0.0 { 0.9 } else { 0.6 };
        let (warm, tint) = (d(Dial::Warmth), d(Dial::Tint));
        let cast = [
            (1.0 + warm * 0.16) * (1.0 + tint * 0.05),
            1.0 - tint * 0.09,
            (1.0 - warm * 0.20) * (1.0 + tint * 0.05),
        ];
        let saturation = d(Dial::Saturation);
        let saturation = 1.0 + saturation * if saturation > 0.0 { 0.9 } else { 1.0 };

        // From these pixels to what is left of the picture, from -1 to 1.
        let g = &self.geometry;
        let size = (p.w, p.h);
        let (fw, fh) = g.frame(size);
        let (m, c) = (g.matrix(size), g.crop);
        let (width, chosen) = (p.w as usize, self.look);
        rows(p, |y, row| {
            let soft = soft.as_ref().map(|s| &s.data[y * width * 4..][..width * 4]);
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let alpha = f32::from(px[3]) / 255.0;
                if px[3] == 0 {
                    continue;
                }
                let up = 1.0 / (255.0 * alpha);
                let mut k = [px[2], px[1], px[0]].map(|v| f32::from(v) * up);
                if let Some(soft) = soft {
                    let s = &soft[x * 4..];
                    for (v, s) in k.iter_mut().zip([s[2], s[1], s[0]]) {
                        *v += (*v - f32::from(s) * up) * sharp;
                    }
                }
                let mut l = luma(k.map(|v| v * gain));
                let dark = (1.0 - l).clamp(0.0, 1.0);
                let lift = (1.0 + shadows * 0.9 * dark * dark * dark) * gain;
                let base = shadows * 0.05 * dark * dark * dark * dark;
                k = k.map(|v| v * lift + base);
                l = luma(k);
                let light = smooth(0.45, 1.0, l);
                k = k.map(|v| {
                    let room = if highlights > 0.0 { (1.0 - v) * 0.75 } else { v * 0.45 };
                    v + room * highlights * light
                });
                let middle = 1.0 - (2.0 * luma(k).clamp(0.0, 1.0) - 1.0).abs() * 0.5;
                k = k.map(|v| (v + bright * 0.22 * middle - 0.5) * contrast + 0.5);
                k = [k[0] * cast[0], k[1] * cast[1], k[2] * cast[2]];
                l = luma(k);
                k = k.map(|v| l + (v - l) * saturation);
                if let Some(to) = &to {
                    k = mix(k, to.instead_of(k), self.borrowed_strength);
                }
                if look > 0.0 {
                    k = mix(k, through(chosen, k), look);
                }
                if vignette != 0.0 {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let u = (px * m.m11 + py * m.m21 + m.m31) / fw;
                    let v = (px * m.m12 + py * m.m22 + m.m32) / fh;
                    let (u, v) = ((u - c.x) / c.w * 2.0 - 1.0, (v - c.y) / c.h * 2.0 - 1.0);
                    let edge = smooth(0.15, 1.05, (u * u + v * v) / 2.0) * vignette.abs();
                    k = if vignette < 0.0 {
                        k.map(|v| v * (1.0 - 0.95 * edge))
                    } else {
                        k.map(|v| 1.0 - (1.0 - v) * (1.0 - 0.8 * edge))
                    };
                }
                let down = 255.0 * alpha;
                let [r, g, b] = k.map(|v| (v.clamp(0.0, 1.0) * down + 0.5) as u8);
                (px[0], px[1], px[2]) = (b, g, r);
            }
        });
    }
}

fn luma([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn through(look: Look, k: [f32; 3]) -> [f32; 3] {
    let l = luma(k.map(|v| v.clamp(0.0, 1.0)));
    let grey = |v: f32, t: f32| l + (v - l) * t;
    match look {
        Look::Plain => k,
        Look::Film => {
            let k = k.map(|v| (v - 0.5) * 1.12 + 0.5);
            let g = luma(k);
            let shade = mix([0.02, 0.05, 0.06], [0.06, 0.03, -0.04], l);
            [0, 1, 2].map(|i| g + (k[i] - g) * 0.88 + shade[i])
        }
        Look::Warm => [k[0] * 1.16 + 0.03, k[1], k[2] * 0.8 + 0.01],
        Look::Cold => {
            let k = k.map(|v| grey(v, 0.85));
            [k[0] * 0.88 + 0.015, k[1] + 0.015, k[2] * 1.13 + 0.015]
        }
        Look::Faded => k.map(|v| grey(v, 0.72) * 0.8 + 0.13),
        Look::Sepia => {
            let v = (l - 0.5) * 0.95 + 0.52;
            [v * 1.10 + 0.02, v * 0.96, v * 0.74]
        }
        Look::Mono => [(l - 0.5) * 1.15 + 0.5; 3],
        Look::Noir => [(l - 0.46) * 1.75 + 0.42; 3],
    }
}

fn to_linear(v: f32) -> f32 {
    if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(v: f32) -> f32 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// Brightness and two axes of colour, all of them as people see them.
fn to_lab(k: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = k.map(|v| to_linear(v.clamp(0.0, 1.0)));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// May be beyond what a screen can show.
fn from_lab([l, a, b]: [f32; 3]) -> [f32; 3] {
    let cube = |v: f32| v * v * v;
    let (l, m, s) = (
        cube(l + 0.396_337_78 * a + 0.215_803_76 * b),
        cube(l - 0.105_561_346 * a - 0.063_854_17 * b),
        cube(l - 0.089_484_18 * a - 1.291_485_5 * b),
    );
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// How much a place between the darkest (0) and brightest (1) pixels belongs to
/// the shadows, midtones and lights.
fn parts(rank: f32) -> [f32; 3] {
    let (dark, light) = ((1.0 - 2.0 * rank).max(0.0), (2.0 * rank - 1.0).max(0.0));
    [dark, 1.0 - dark - light, light]
}

/// A symmetric matrix: its first row, and the last number of the second.
type Square = [f32; 3];

/// Applies `f` to the two directions of a matrix in which it only stretches.
fn reshaped([a, b, d]: Square, f: impl Fn(f32) -> f32) -> Square {
    let (middle, half) = ((a + d) / 2.0, (((a - d) / 2.0).powi(2) + b * b).sqrt());
    let angle = 0.5 * (2.0 * b).atan2(a - d);
    let (sin, cos) = angle.sin_cos();
    let (one, two) = (f(middle + half), f(middle - half));
    [one * cos * cos + two * sin * sin, (one - two) * sin * cos, one * sin * sin + two * cos * cos]
}

/// `outer` × `inner` × `outer`.
fn wrapped([a, b, d]: Square, [p, q, r]: Square) -> Square {
    let (x, y) = ([a * p + b * q, a * q + b * r], [b * p + d * q, b * q + d * r]);
    [x[0] * a + x[1] * b, x[0] * b + x[1] * d, y[0] * b + y[1] * d]
}

impl Palette {
    /// Where a brightness is among all of them, 0 to 1.
    fn rank(&self, l: f32) -> f32 {
        let above = self.levels.partition_point(|v| *v <= l);
        if above == 0 {
            return 0.0;
        }
        if above == LEVELS {
            return 1.0;
        }
        let (from, to) = (self.levels[above - 1], self.levels[above]);
        ((above - 1) as f32 + (l - from) / (to - from).max(1e-6)) / (LEVELS - 1) as f32
    }

    fn level(&self, rank: f32) -> f32 {
        let at = rank.clamp(0.0, 1.0) * (LEVELS - 1) as f32;
        let i = (at as usize).min(LEVELS - 2);
        self.levels[i] + (self.levels[i + 1] - self.levels[i]) * (at - i as f32)
    }
}

/// Brings the colours of one picture to those of another one. What that makes of
/// every colour is worked out once for some of them; the others are in between.
struct Exchange {
    table: Vec<[f32; 3]>,
}

impl Exchange {
    const SIDE: usize = 33;

    fn new(own: &Palette, to: &Palette) -> Self {
        // A curve for the brightness. It only goes half of the way, and nowhere
        // is it so steep or flat that smooth areas would break up or drown.
        const STEPS: usize = 64;
        let part = 1.0 / STEPS as f32;
        let (least, most) = (own.levels[0], own.levels[LEVELS - 1]);
        let wish = |i: usize| {
            let l = i as f32 * part;
            let inside = l.clamp(least, most);
            // Beyond what there is in the picture, back to black and white.
            let fade = match l {
                l if l < least => l / least,
                l if l > most => (1.0 - l).max(0.0) / (1.0 - most).max(1e-3),
                _ => 1.0,
            };
            l + (to.level(own.rank(inside)) - inside) * fade * 0.5
        };
        let mut curve = [0.0f32; STEPS + 1];
        for i in 1..=STEPS {
            curve[i] = curve[i - 1] + (wish(i) - wish(i - 1)).clamp(0.55 * part, 1.7 * part);
        }
        // Where most of the picture is, it has to be right; black stays black and
        // white stays white.
        let middle = own.level(0.5);
        let on = |curve: &[f32; STEPS + 1], l: f32| {
            let at = l.clamp(0.0, 1.0) * STEPS as f32;
            let i = (at as usize).min(STEPS - 1);
            curve[i] + (curve[i + 1] - curve[i]) * (at - i as f32)
        };
        // Paper stays white even if most of the picture is paper.
        let free = smooth(0.0, 0.25, middle) * smooth(0.0, 0.15, 1.0 - middle);
        let want = middle + (to.level(0.5) - middle).clamp(-0.3, 0.3) * 0.5 * free;
        let there = on(&curve, middle);
        let bent = |l: f32| {
            let v = on(&curve, l);
            if v <= there {
                v * want / there.max(1e-3)
            } else {
                let end = curve[STEPS];
                want + (v - there) * (1.0 - want) / (end - there).max(1e-3)
            }
        };

        // The colours are turned and stretched so that they spread as over there.
        // What is nearly grey must not become garish.
        let least = 0.012f32 * 0.012;
        let tints = [0, 1, 2].map(|i| {
            let with = |t: &Tint| [t.spread[0] + least, t.spread[1], t.spread[2] + least];
            let (a, b) = (&own.tints[i], &to.tints[i]);
            let root = reshaped(with(a), |v| v.max(least).sqrt());
            let back = reshaped(root, |v| 1.0 / v);
            let inner = reshaped(wrapped(root, with(b)), |v| v.max(0.0).sqrt());
            let turn = reshaped(wrapped(back, inner), |v| v.clamp(0.45, 1.9));
            (a.mean, b.mean, turn)
        });
        let exchanged = |k: [f32; 3]| {
            let [l, a, b] = to_lab(k);
            let new_l = bent(l);
            let mut new = [0.0f32; 2];
            for ((from, to, [p, q, r]), w) in tints.iter().zip(parts(own.rank(l))) {
                let (x, y) = (a - from[0], b - from[1]);
                new[0] += w * (p * x + q * y + to[0]);
                new[1] += w * (q * x + r * y + to[1]);
            }
            // Black and white have no colour, and a tint must not flood the rest.
            let some = smooth(0.0, 0.16, l) * smooth(0.0, 0.07, 1.0 - l);
            let (x, y) = (a + (new[0] - a) * some, b + (new[1] - b) * some);
            let (was, is) = (a.hypot(b), x.hypot(y));
            let most = was * 1.9 + 0.075;
            let mut keep = if is > most { most / is } else { 1.0 };
            // Paler, until a screen can show it: cut off, it would change its hue.
            for _ in 0..12 {
                let k = from_lab([new_l, x * keep, y * keep]);
                if k.iter().all(|v| (-0.002..=1.002).contains(v)) {
                    break;
                }
                keep *= 0.88;
            }
            from_lab([new_l, x * keep, y * keep]).map(|v| from_linear(v.clamp(0.0, 1.0)))
        };
        let n = Self::SIDE;
        let one = |i: usize| i as f32 / (n - 1) as f32;
        let all = (0..n * n * n).map(|i| exchanged([one(i / n / n), one(i / n % n), one(i % n)]));
        Self { table: all.collect() }
    }

    fn instead_of(&self, k: [f32; 3]) -> [f32; 3] {
        let n = Self::SIDE;
        let at = k.map(|v| v.clamp(0.0, 1.0) * (n - 1) as f32);
        let low = at.map(|v| (v as usize).min(n - 2));
        let f = [0, 1, 2].map(|i| at[i] - low[i] as f32);
        let first = (low[0] * n + low[1]) * n + low[2];
        let line = |i: usize| mix(self.table[i], self.table[i + 1], f[2]);
        let side = |i: usize| mix(line(i), line(i + n), f[1]);
        mix(side(first), side(first + n * n), f[0])
    }
}

/// Of some of the pixels: enough to know, and nearly the same at any size.
pub fn palette(p: &Pixels) -> Palette {
    let all = p.data.as_chunks::<4>().0;
    let step = (all.len() / 40_000) | 1;
    let some = all.iter().step_by(step).filter(|c| c[3] > 200);
    let mut labs: Vec<[f32; 3]> =
        some.map(|c| to_lab([c[2], c[1], c[0]].map(|v| f32::from(v) / 255.0))).collect();
    if labs.is_empty() {
        labs.push([0.5, 0.0, 0.0]);
    }
    labs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let last = labs.len() - 1;
    let levels = std::array::from_fn(|i| labs[i * last / (LEVELS - 1)][0]);
    let mut sums = [[0.0f64; 6]; 3];
    for (n, [_, a, b]) in labs.iter().enumerate() {
        let (a, b) = (f64::from(*a), f64::from(*b));
        for (sum, w) in sums.iter_mut().zip(parts(n as f32 / last.max(1) as f32)) {
            for (s, v) in sum.iter_mut().zip([1.0, a, b, a * a, a * b, b * b]) {
                *s += f64::from(w) * v;
            }
        }
    }
    let tints = sums.map(|[w, a, b, aa, ab, bb]| {
        let one = |v: f64| v / w.max(1e-9);
        let (a, b) = (one(a), one(b));
        let spread = [one(aa) - a * a, one(ab) - a * b, one(bb) - b * b];
        Tint { mean: [a as f32, b as f32], spread: spread.map(|v| v as f32) }
    });
    Palette { levels, tints }
}

/// What would do a picture good, going by how bright its pixels are.
pub fn suggested(p: &Pixels) -> [f32; Dial::COUNT] {
    let mut counts = [0usize; 256];
    let all = p.data.as_chunks::<4>().0;
    let step = (all.len() / 60_000) | 1;
    for c in all.iter().step_by(step).filter(|c| c[3] > 200) {
        let l = luma([c[2], c[1], c[0]].map(f32::from));
        counts[(l as usize).min(255)] += 1;
    }
    let total: usize = counts.iter().sum();
    let at = |part: f32| {
        let mut left = (total as f32 * part) as usize;
        let i = counts.iter().position(|n| {
            let found = *n > left;
            left = left.saturating_sub(*n);
            found
        });
        i.unwrap_or(255) as f32 / 255.0
    };
    let mut dials = [0.0; Dial::COUNT];
    if total == 0 {
        return dials;
    }
    let (low, middle, high) = (at(0.03), at(0.5), at(0.98));
    let mut set = |d: Dial, v: f32, from: f32, to: f32| {
        dials[d as usize] = (v.clamp(from, to) * 100.0).round() / 100.0;
    };
    let gain = (0.96 / high.max(0.2)).log2() * 2.2 / 1.8;
    set(Dial::Exposure, gain, -0.1, 0.45);
    let middle = middle * (gain.clamp(-0.1, 0.45) * 1.8 / 2.2).exp2();
    set(Dial::Shadows, (0.42 - middle) * 1.6, -0.1, 0.5);
    set(Dial::Highlights, (0.55 - middle) * 0.9, -0.45, 0.0);
    set(Dial::Contrast, (0.80 - (high - low)) * 0.6, 0.0, 0.35);
    set(Dial::Saturation, 0.08, 0.0, 1.0);
    dials
}

// ---- Pixels ----

/// Runs `f` on every row, on several threads.
fn rows(p: &mut Pixels, f: impl Fn(usize, &mut [u8]) + Sync) {
    let wide = p.w as usize * 4;
    if wide == 0 || p.h == 0 {
        return;
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let each = (p.h as usize).div_ceil(threads);
    std::thread::scope(|s| {
        for (n, part) in p.data.chunks_mut(each * wide).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (i, row) in part.chunks_exact_mut(wide).enumerate() {
                    f(n * each + i, row);
                }
            });
        }
    });
}

/// Three times the average of the neighbours is close to a real blur.
fn blurred(p: &Pixels, radius: usize) -> Pixels {
    let mut p = p.clone();
    for _ in 0..2 {
        let w = p.w as usize;
        rows(&mut p, |_, row| {
            let mut line = vec![[0u8; 4]; w];
            for _ in 0..3 {
                line.copy_from_slice(row.as_chunks::<4>().0);
                let mut sum = [0u32; 4];
                let get = |i: isize| line[i.clamp(0, w as isize - 1) as usize];
                let r = radius as isize;
                for i in -r..=r {
                    let c = get(i);
                    (0..4).for_each(|n| sum[n] += u32::from(c[n]));
                }
                let count = 2 * radius as u32 + 1;
                for (i, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    *to = sum.map(|s| ((s + count / 2) / count) as u8);
                    let (next, last) = (get(i as isize + r + 1), get(i as isize - r));
                    (0..4).for_each(|n| sum[n] = sum[n] + u32::from(next[n]) - u32::from(last[n]));
                }
            }
        });
        // The columns are the rows of the next round.
        let from = p.data.as_chunks::<4>().0;
        let mut turned = Pixels { w: p.h, h: p.w, data: vec![0; p.data.len()] };
        rows(&mut turned, |y, row| {
            for (x, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *to = from[x * w + y];
            }
        });
        p = turned;
    }
    p
}

/// The colour at a point between the pixels; beyond the edges, that of the edge.
fn between(p: &Pixels, x: f32, y: f32) -> [f32; 4] {
    let (right, bottom) = ((p.w - 1) as f32, (p.h - 1) as f32);
    let (x, y) = ((x - 0.5).clamp(0.0, right), (y - 0.5).clamp(0.0, bottom));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(p.w as usize - 1), (y0 + 1).min(p.h as usize - 1));
    let (fx, fy) = (x.fract(), y.fract());
    let at = |x: usize, y: usize| {
        let i = (y * p.w as usize + x) * 4;
        &p.data[i..i + 4]
    };
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    [0, 1, 2, 3].map(|i| {
        let top = f32::from(a[i]) * (1.0 - fx) + f32::from(b[i]) * fx;
        let low = f32::from(c[i]) * (1.0 - fx) + f32::from(d[i]) * fx;
        top * (1.0 - fy) + low * fy
    })
}

/// A part of a picture. Beyond the edges, it goes on as it is there.
pub fn part(p: &Pixels, (x0, y0): (i32, i32), (w, h): (u32, u32)) -> Pixels {
    let mut out = Pixels { w, h, data: vec![0; w as usize * h as usize * 4] };
    let from = p.data.as_chunks::<4>().0;
    rows(&mut out, |y, row| {
        let sy = (y0 + y as i32).clamp(0, p.h as i32 - 1) as usize;
        for (x, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let sx = (x0 + x as i32).clamp(0, p.w as i32 - 1) as usize;
            *to = from[sy * p.w as usize + sx];
        }
    });
    out
}

/// Lays a patch on a copy of the picture that is `scale` as large.
pub fn put(p: &mut Pixels, patch: &Patch, scale: f32) {
    let q = &patch.pixels;
    let (left, top) = (patch.at.0 as f32, patch.at.1 as f32);
    let first = (top * scale).floor();
    let last = ((top + q.h as f32) * scale).ceil();
    let from = (left * scale).floor().max(0.0) as usize;
    let to = ((left + q.w as f32) * scale).ceil().clamp(0.0, p.w as f32) as usize;
    // As many of its pixels as there are in one of the copy.
    let n = (1.0 / scale).round().clamp(1.0, 4.0) as usize;
    let one = 1.0 / scale / n as f32;
    rows(p, |y, row| {
        if (y as f32) < first || y as f32 >= last || from >= to {
            return;
        }
        let part = &mut row[from * 4..to * 4];
        for (x, c) in part.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let mut sum = [0.0f32; 4];
            for j in 0..n {
                for i in 0..n {
                    let px = (x + from) as f32 / scale + (i as f32 + 0.5) * one - left;
                    let py = y as f32 / scale + (j as f32 + 0.5) * one - top;
                    if px >= 0.0 && py >= 0.0 && px < q.w as f32 && py < q.h as f32 {
                        let v = between(q, px, py);
                        (0..4).for_each(|k| sum[k] += v[k]);
                    }
                }
            }
            let new = sum.map(|s| s / (n * n) as f32);
            let rest = 1.0 - new[3] / 255.0;
            for (v, new) in c.iter_mut().zip(new) {
                *v = (f32::from(*v) * rest + new + 0.5).min(255.0) as u8;
            }
        }
    });
}

fn hide(p: &mut Pixels, h: &Hidden, scale: f32, coarse: f32) {
    let r = Rect::new(h.at.x * scale, h.at.y * scale, h.at.w * scale, h.at.h * scale)
        .meet(Rect::new(0.0, 0.0, p.w as f32, p.h as f32));
    let (x0, y0) = (r.x.floor() as usize, r.y.floor() as usize);
    let (x1, y1) = ((r.right().ceil() as u32).min(p.w), (r.bottom().ceil() as u32).min(p.h));
    let (w, h_) = ((x1 as usize).saturating_sub(x0), (y1 as usize).saturating_sub(y0));
    if w == 0 || h_ == 0 {
        return;
    }
    let least = w.min(h_) as f32;
    let area = part(p, (x0 as i32, y0 as i32), (w as u32, h_ as u32));
    let new = match h.cover {
        Cover::Black => {
            let alpha = area.data.as_chunks::<4>().0.iter().flat_map(|c| [0, 0, 0, c[3]]);
            Pixels { data: alpha.collect(), ..area }
        }
        Cover::Blur => blurred(&area, (least * (0.10 + 0.25 * coarse)).ceil() as usize),
        Cover::Blocks => {
            // Large enough that nothing can be made out, whatever is chosen.
            let side = (least * (0.12 + 0.28 * coarse)).max(5.0 * scale).ceil().max(2.0) as usize;
            let across = w.div_ceil(side);
            let mut sums = vec![[0u32; 5]; across * h_.div_ceil(side)];
            for (i, c) in area.data.as_chunks::<4>().0.iter().enumerate() {
                let s = &mut sums[i / w / side * across + i % w / side];
                (0..4).for_each(|n| s[n] += u32::from(c[n]));
                s[4] += 1;
            }
            let block = |i: usize| {
                let s = &sums[i / w / side * across + i % w / side];
                [0, 1, 2, 3].map(|n| (s[n] / s[4].max(1)) as u8)
            };
            Pixels { data: (0..w * h_).flat_map(block).collect(), ..area }
        }
    };
    for y in 0..h_ {
        let to = ((y0 + y) * p.w as usize + x0) * 4;
        let (to, from) = (&mut p.data[to..to + w * 4], &new.data[y * w * 4..(y + 1) * w * 4]);
        if !h.round {
            to.copy_from_slice(from);
            continue;
        }
        let v = (y0 as f32 + y as f32 + 0.5 - r.center().1) / (r.h / 2.0);
        let all = to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0);
        for (x, (to, from)) in all.enumerate() {
            let u = (x0 as f32 + x as f32 + 0.5 - r.center().0) / (r.w / 2.0);
            let k = 1.0 - smooth(0.90, 1.0, u.hypot(v));
            for (to, from) in to.iter_mut().zip(from) {
                *to = (f32::from(*to) * (1.0 - k) + f32::from(*from) * k + 0.5) as u8;
            }
        }
    }
}

// ---- Erasing ----

/// Side of the square in which something is erased.
pub const SQUARE: usize = 512;

/// The surroundings of what is to be erased, made to fit such a square.
pub struct Hole {
    /// Left, top and side of the square in the picture.
    at: (i32, i32),
    side: u32,
    /// Red, green and blue of its pixels, from 0 to 1.
    pub image: Vec<[f32; 3]>,
    /// 1 where something is to be erased.
    pub mask: Vec<f32>,
}

/// The line one has painted over what is to go.
#[derive(Clone, Debug, PartialEq)]
pub struct Rub {
    pub points: Vec<Point>,
    pub width: f32,
}

impl Rub {
    /// How far a point is outside the line; negative inside.
    fn beyond(&self, p: Point) -> f32 {
        let one = [self.points[0]; 2];
        let pairs = self.points.windows(2).map(|w| [w[0], w[1]]);
        let nearest = std::iter::once(one)
            .chain(pairs)
            .map(|[a, b]| drawing::from_line(p, a, b))
            .fold(f32::MAX, f32::min);
        nearest - self.width / 2.0
    }

    /// Left, top, right and bottom.
    fn bounds(&self) -> [f32; 4] {
        let r = self.width / 2.0;
        let start = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        self.points.iter().fold(start, |b, p| {
            [b[0].min(p.0 - r), b[1].min(p.1 - r), b[2].max(p.0 + r), b[3].max(p.1 + r)]
        })
    }
}

impl Hole {
    pub fn new(p: &Pixels, patches: &[Arc<Patch>], rub: &Rub) -> Option<Self> {
        let [left, top, right, bottom] = rub.bounds();
        if rub.points.is_empty() || right < 0.0 || bottom < 0.0 {
            return None;
        }
        if left > p.w as f32 || top > p.h as f32 {
            return None;
        }
        // Enough around it to know how it goes on.
        let side = ((right - left).max(bottom - top) * 2.6).max(192.0);
        let side = side.min(p.w.max(p.h) as f32).ceil() as u32;
        let near = |a: f32, b: f32, all: u32| {
            let start = (a + b - side as f32) / 2.0;
            let room = all as f32 - side as f32;
            start.clamp(room.min(0.0), room.max(0.0)).round() as i32
        };
        let at = (near(left, right, p.w), near(top, bottom, p.h));
        let mut area = part(p, at, (side, side));
        for patch in patches {
            let q = &patch.pixels;
            let at = (patch.at.0 - at.0, patch.at.1 - at.1);
            let beside = at.0 >= side as i32 || at.1 >= side as i32;
            if !beside && at.0 + q.w as i32 > 0 && at.1 + q.h as i32 > 0 {
                let moved = Patch { at, pixels: q.clone() };
                put(&mut area, &moved, 1.0);
            }
        }
        let scale = side as f32 / SQUARE as f32;
        let n = scale.round().clamp(1.0, 6.0) as usize;
        let pixel = |i: usize| {
            let (x, y) = ((i % SQUARE) as f32, (i / SQUARE) as f32);
            let mut sum = [0.0f32; 4];
            for j in 0..n * n {
                let (dx, dy) = ((j % n) as f32 + 0.5, (j / n) as f32 + 0.5);
                let v = between(&area, (x + dx / n as f32) * scale, (y + dy / n as f32) * scale);
                (0..4).for_each(|k| sum[k] += v[k]);
            }
            let alpha = sum[3].max(1.0);
            [2, 1, 0].map(|k| (sum[k] / alpha).min(1.0))
        };
        let image = (0..SQUARE * SQUARE).map(pixel).collect();
        // A little more than was painted: hardly anyone hits the edge exactly.
        let more = 1.5 * scale;
        let mask = (0..SQUARE * SQUARE).map(|i| {
            let x = (i % SQUARE) as f32 * scale + at.0 as f32;
            let y = (i / SQUARE) as f32 * scale + at.1 as f32;
            f32::from(rub.beyond((x, y)) < more)
        });
        Some(Self { at, side, image, mask: mask.collect() })
    }

    /// Makes a patch of what is there instead now.
    pub fn filled(&self, new: &[[f32; 3]], rub: &Rub, size: (u32, u32)) -> Patch {
        let scale = self.side as f32 / SQUARE as f32;
        let feather = (2.5 * scale).max(2.0);
        let [left, top, right, bottom] = rub.bounds();
        let x0 = ((left - feather).floor() as i32).max(0);
        let y0 = ((top - feather).floor() as i32).max(0);
        let x1 = ((right + feather).ceil() as i32).min(size.0 as i32).max(x0 + 1);
        let y1 = ((bottom + feather).ceil() as i32).min(size.1 as i32).max(y0 + 1);
        let bytes = new.iter().flat_map(|c| {
            let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            [b, g, r, 255]
        });
        let small = Pixels { w: SQUARE as u32, h: SQUARE as u32, data: bytes.collect() };
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let mut pixels = Pixels { w, h, data: vec![0; w as usize * h as usize * 4] };
        rows(&mut pixels, |y, row| {
            for (x, c) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (px, py) = ((x0 + x as i32) as f32 + 0.5, (y0 + y as i32) as f32 + 0.5);
                let k = 1.0 - smooth(0.0, feather, rub.beyond((px, py)));
                if k > 0.0 {
                    let (sx, sy) = (px - self.at.0 as f32, py - self.at.1 as f32);
                    *c = between(&small, sx / scale, sy / scale).map(|v| (v * k + 0.5) as u8);
                }
            }
        });
        Patch { at: (x0, y0), pixels }
    }

    /// Fills it with the part of its surroundings that fits best, made to match
    /// at the edges. That is enough for spots on something even.
    pub fn healed(&self) -> Vec<[f32; 3]> {
        let n = SQUARE as i32;
        let inside = |x: i32, y: i32| self.mask[(y * n + x) as usize] > 0.5;
        let near = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        let (mut edge, mut hole) = (Vec::new(), Vec::new());
        for y in 1..n - 1 {
            for x in 1..n - 1 {
                if inside(x, y) {
                    hole.push((x, y));
                } else if near.iter().any(|(dx, dy)| inside(x + dx, y + dy)) {
                    edge.push((x, y));
                }
            }
        }
        let mut out = self.image.clone();
        if edge.is_empty() || hole.is_empty() {
            return out;
        }
        let step = edge.len().div_ceil(160);
        let edge: Vec<_> = edge.into_iter().step_by(step).collect();
        let get = |x: i32, y: i32| self.image[(y * n + x) as usize];
        let (l, r) = (hole.iter().map(|p| p.0).min(), hole.iter().map(|p| p.0).max());
        let (t, b) = (hole.iter().map(|p| p.1).min(), hole.iter().map(|p| p.1).max());
        let across = (r.zip(l).map_or(0, |(r, l)| r - l)).max(b.zip(t).map_or(0, |(b, t)| b - t));
        let mut best = (f32::MAX, (0, 0));
        for ring in 0..6 {
            let far = across as f32 * (1.05 + 0.22 * ring as f32) + 3.0;
            for i in 0..32 {
                let a = i as f32 * std::f32::consts::TAU / 32.0;
                let (dx, dy) = ((a.cos() * far) as i32, (a.sin() * far) as i32);
                let free = |&(x, y): &(i32, i32)| {
                    let (x, y) = (x + dx, y + dy);
                    x > 0 && y > 0 && x < n && y < n && !inside(x, y)
                };
                if !edge.iter().all(free) || !hole.iter().step_by(37).all(free) {
                    continue;
                }
                let gap = |&(x, y): &(i32, i32)| {
                    let (a, b) = (get(x, y), get(x + dx, y + dy));
                    [0, 1, 2].map(|i| a[i] - b[i])
                };
                let mut mean = [0.0f32; 3];
                for e in &edge {
                    let g = gap(e);
                    (0..3).for_each(|i| mean[i] += g[i] / edge.len() as f32);
                }
                let off = |e| {
                    let g = gap(e);
                    (0..3).map(|i| (g[i] - mean[i]).powi(2) + 0.15 * mean[i] * mean[i]).sum::<f32>()
                };
                let cost: f32 = edge.iter().map(off).sum();
                if cost < best.0 {
                    best = (cost, (dx, dy));
                }
            }
        }
        let (dx, dy) = best.1;
        let found = best.0 < f32::MAX;
        let shifted = |x: i32, y: i32| {
            if found && x + dx >= 0 && y + dy >= 0 && x + dx < n && y + dy < n {
                get(x + dx, y + dy)
            } else {
                [0.0; 3]
            }
        };
        let gaps: Vec<_> = edge
            .iter()
            .map(|&(x, y)| {
                let (a, b) = (get(x, y), shifted(x, y));
                (x as f32, y as f32, [0, 1, 2].map(|i| a[i] - b[i]))
            })
            .collect();
        for &(x, y) in &hole {
            let (mut sum, mut all) = ([0.0f32; 3], 0.0);
            for (ex, ey, g) in &gaps {
                let d = (ex - x as f32).powi(2) + (ey - y as f32).powi(2);
                let k = 1.0 / (d * d).max(1.0);
                (0..3).for_each(|i| sum[i] += g[i] * k);
                all += k;
            }
            let from = shifted(x, y);
            out[(y * n + x) as usize] = [0, 1, 2].map(|i| from[i] + sum[i] / all);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: u32, h: u32, c: [u8; 4]) -> Pixels {
        Pixels { w, h, data: c.repeat((w * h) as usize) }
    }

    fn at(p: &Pixels, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * p.w + x) * 4) as usize;
        p.data[i..i + 4].try_into().unwrap()
    }

    /// Red grows to the right and green downwards.
    fn slope(w: u32, h: u32) -> Pixels {
        let one = |i: u32| [60, (i / w * 200 / h) as u8, (i % w * 200 / w) as u8, 255];
        Pixels { w, h, data: (0..w * h).flat_map(one).collect() }
    }

    #[test]
    fn nothing_to_do_changes_nothing() {
        let (p, r) = (slope(90, 40), Recipe::default());
        assert!(r.is_empty());
        assert!(r.colored(&p, (90, 40)).data == p.data);
        assert!(r.cut(p.clone()).data == p.data);
    }

    #[test]
    fn dials_do_what_they_say() {
        let p = plain(40, 40, [90, 110, 130, 255]);
        let with = |d: Dial, v: f32| {
            let mut r = Recipe::default();
            r.dials[d as usize] = v;
            at(&r.colored(&p, (40, 40)), 20, 20)
        };
        for d in [Dial::Exposure, Dial::Brightness, Dial::Shadows] {
            assert!(with(d, 0.5)[1] > 115 && with(d, -0.5)[1] < 105, "{d:?}");
        }
        let grey = with(Dial::Saturation, -1.0);
        assert!(grey[0].abs_diff(grey[2]) < 2, "{grey:?}");
        assert!(with(Dial::Warmth, 0.6)[2] > 135 && with(Dial::Warmth, 0.6)[0] < 85);
        let mut dark = Recipe::default();
        dark.dials[Dial::Vignette as usize] = -1.0;
        let shot = dark.colored(&p, (40, 40));
        assert!(at(&shot, 0, 0)[1] < 40 && at(&shot, 20, 20)[1] == 110);
    }

    #[test]
    fn small_and_large_look_the_same() {
        let (large, small) = (slope(800, 400), slope(200, 100));
        let mut r = Recipe { look: Look::Film, ..Recipe::default() };
        r.dials = [0.2; Dial::COUNT];
        r.hidden = vec![Hidden {
            at: Rect::new(100.0, 80.0, 160.0, 160.0),
            cover: Cover::Black,
            round: false,
        }];
        r.borrowed = Some(Arc::new(Borrowed {
            palette: palette(&plain(9, 9, [200, 90, 30, 255])),
            name: String::new(),
        }));
        let (a, b) = (r.colored(&large, (800, 400)), r.colored(&small, (800, 400)));
        for (x, y) in [(10, 10), (40, 30), (100, 50), (190, 90)] {
            let (a, b) = (at(&a, x * 4 + 2, y * 4 + 2), at(&b, x, y));
            assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 8), "{x} {y}: {a:?} {b:?}");
        }
    }

    #[test]
    fn the_colours_of_another_picture() {
        // Greyish blue, from dark to light, and the same in warm colours.
        let ramp = |c: [f32; 3]| {
            let one = |i: u32| {
                let v = 40.0 + (i % 180) as f32;
                let [r, g, b] = c.map(|k| (v * k).min(255.0) as u8);
                [b, g, r, 255]
            };
            Pixels { w: 180, h: 60, data: (0..180 * 60).flat_map(one).collect() }
        };
        let (cold, warm) = (ramp([0.8, 0.95, 1.1]), ramp([1.15, 0.95, 0.7]));
        let with = |other: &Pixels| {
            let b = Borrowed { palette: palette(other), name: String::new() };
            let borrowed = Some(Arc::new(b));
            Recipe { borrowed, borrowed_strength: 1.0, ..Recipe::default() }
        };
        let new = with(&warm).colored(&cold, (180, 60));
        for x in [40, 90, 150] {
            let (a, b) = (at(&new, x, 5), at(&warm, x, 5));
            // As warm as over there, whatever the brightness is.
            let warmth = |c: [u8; 4]| f32::from(c[2]) / f32::from(c[0]);
            assert!((warmth(a) / warmth(b) - 1.0).abs() < 0.3, "{x}: {a:?} {b:?}");
            assert!(a[1].abs_diff(b[1]) < 14, "{x}: {a:?} {b:?}");
        }
        // It gets brighter all the way, as before.
        assert!((1..180).all(|x| at(&new, x, 5)[1] >= at(&new, x - 1, 5)[1]));
        // Its own colours change nothing worth mentioning.
        let same = with(&cold).colored(&cold, (180, 60));
        for x in [40, 90, 150] {
            let (a, b) = (at(&same, x, 5), at(&cold, x, 5));
            assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 6), "{x}: {a:?} {b:?}");
        }
        for v in [0, 255] {
            let plain = with(&warm).colored(&plain(9, 9, [v, v, v, 255]), (9, 9));
            assert!(at(&plain, 4, 4).iter().take(3).all(|c| c.abs_diff(v) < 8));
        }
    }

    #[test]
    fn cropping_and_turning() {
        let p = slope(100, 60);
        let crop = Rect::new(0.5, 0.0, 0.5, 0.5);
        let r = |geometry| Recipe { geometry, ..Recipe::default() };
        let g = Geometry { crop, ..Geometry::default() };
        let right = r(g).cut(p.clone());
        assert_eq!((right.w, right.h), (50, 30));
        assert_eq!(at(&right, 0, 0), at(&p, 50, 0));
        // The same part, wherever it is afterwards.
        let turned = r(g.turned(true)).cut(p.clone());
        assert_eq!((turned.w, turned.h), (30, 50));
        assert_eq!(at(&turned, 29, 0), at(&p, 50, 0));
        let mirrored = r(g.turned(true).turned(false).flipped()).cut(p.clone());
        assert_eq!(at(&mirrored, 49, 0), at(&p, 50, 0));
        let mirrored = r(g.turned(true).flipped()).cut(p.clone());
        assert_eq!(at(&mirrored, 0, 0), at(&p, 50, 0));
        // At an angle no corner is empty, and the middle stays.
        let g = Geometry { angle: 12.0, ..Geometry::default() };
        let tilted = r(g).cut(plain(100, 60, [9, 9, 9, 255]));
        assert!(tilted.data.as_chunks::<4>().0.iter().all(|c| *c == [9, 9, 9, 255]));
        assert!(tilted.w < 100);
        let m = g.matrix((100, 60));
        let middle = (50.0 * m.m11 + 30.0 * m.m21 + m.m31, 50.0 * m.m12 + 30.0 * m.m22 + m.m32);
        assert!((middle.0 - 50.0).abs() < 0.01 && (middle.1 - 30.0).abs() < 0.01);
    }

    #[test]
    fn hidden_things_cannot_be_made_out() {
        let mut p = plain(200, 200, [255; 4]);
        for y in (40..80).step_by(2) {
            p.data[(y * 200 + 40) * 4..(y * 200 + 120) * 4].fill(0);
        }
        for cover in [Cover::Blocks, Cover::Blur, Cover::Black] {
            let at_ = Rect::new(30.0, 30.0, 100.0, 60.0);
            let r = Recipe {
                hidden: vec![Hidden { at: at_, cover, round: false }],
                coarse: 0.0,
                ..Recipe::default()
            };
            let shot = r.colored(&p, (200, 200));
            let (a, b) = (at(&shot, 80, 60), at(&shot, 80, 61));
            assert!(a[0].abs_diff(b[0]) < 12, "{cover:?}: {a:?} {b:?}");
            assert_eq!(at(&shot, 150, 150), [255; 4]);
        }
    }

    #[test]
    fn the_background_can_go() {
        let mask = Mask { side: 2, data: vec![255, 0, 255, 0] };
        let p = plain(100, 50, [20, 40, 60, 255]);
        let with =
            |behind| Recipe { mask: Some(Arc::new(mask.clone())), behind, ..Recipe::default() };
        let gone = with(Behind::Removed).colored(&p, (100, 50));
        assert_eq!(at(&gone, 2, 20), [20, 40, 60, 255]);
        assert_eq!(at(&gone, 97, 20), [0; 4]);
        let red = with(Behind::Filled([1.0, 0.0, 0.0])).colored(&p, (100, 50));
        assert_eq!(at(&red, 97, 20), [0, 0, 255, 255]);
        let same = with(Behind::Blurred).colored(&p, (100, 50));
        assert!(at(&same, 97, 20)[1].abs_diff(40) < 3);
    }

    #[test]
    fn spots_disappear() {
        let clean = slope(600, 400);
        let mut p = clean.clone();
        for y in 190..210 {
            p.data[(y * 600 + 290) * 4..(y * 600 + 310) * 4].fill(255);
        }
        let rub = Rub { points: vec![(292.0, 200.0), (308.0, 200.0)], width: 30.0 };
        let hole = Hole::new(&p, &[], &rub).unwrap();
        let patch = hole.filled(&hole.healed(), &rub, (600, 400));
        let mut small = plain(300, 200, [0; 4]);
        put(&mut p, &patch, 1.0);
        for (x, y) in [(300, 200), (291, 191), (309, 209)] {
            let (a, b) = (at(&p, x, y), at(&clean, x, y));
            assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 12), "{a:?} {b:?}");
        }
        // In a smaller copy it is at the same place.
        put(&mut small, &patch, 0.5);
        assert!(at(&small, 150, 100)[3] > 250 && at(&small, 150, 130)[3] == 0);
        // Beside the picture there is nothing to erase.
        let beside = Rub { points: vec![(900.0, 200.0)], width: 30.0 };
        assert!(Hole::new(&p, &[], &beside).is_none());
    }

    #[test]
    fn dark_pictures_get_brighter() {
        let d = suggested(&plain(50, 50, [40, 40, 40, 255]));
        assert!(d[Dial::Exposure as usize] > 0.2 && d[Dial::Shadows as usize] > 0.1);
        assert!(suggested(&plain(5, 5, [0; 4])) == [0.0; Dial::COUNT]);
    }
}
