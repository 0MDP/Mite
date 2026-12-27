//! What is drawn on a picture: lines in its own pixels, as they are in the
//! file. That way they stay in place however it is turned or enlarged.

use std::sync::Arc;

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::core::Result;
use windows_numerics::{Matrix3x2, Vector2};

use crate::decode::{Orientation, Pixels};
use crate::edit::Recipe;

pub type Point = (f32, f32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Brush,
    Marker,
    /// Only points something out: its trail fades and is never saved.
    Laser,
    /// Removes what was drawn, not the picture.
    Eraser,
}

impl Tool {
    pub const ALL: [Self; 4] = [Self::Brush, Self::Marker, Self::Laser, Self::Eraser];

    /// What is below a marker can still be read.
    pub fn opacity(self) -> f32 {
        if self == Self::Marker { 0.42 } else { 1.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub points: Vec<Point>,
    pub width: f32,
    /// Red, green, blue and opacity.
    pub color: [f32; 4],
}

impl Stroke {
    /// Goes on to `p`, unless that is closer than `least`.
    pub fn extend(&mut self, p: Point, least: f32) {
        if self.points.last().is_none_or(|l| distance(*l, p) >= least) {
            self.points.push(p);
        }
    }

    /// The part of the picture it covers: left, top, right and bottom.
    fn bounds(&self) -> [f32; 4] {
        let start = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let b = self
            .points
            .iter()
            .fold(start, |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]);
        let r = self.width / 2.0 + 1.0;
        [b[0] - r, b[1] - r, b[2] + r, b[3] + r]
    }
}

/// Those of a drawing. Most stay the same from one step to the next.
pub type Strokes = Vec<Arc<Stroke>>;

fn distance(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// From a point to the line between two others.
pub fn from_line(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = (p.0 - a.0) * dx + (p.1 - a.1) * dy;
    let t = (along / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    distance(p, (a.0 + t * dx, a.1 + t * dy))
}

/// What is left of the strokes after an eraser of this radius went from `a` to
/// `b`; `None` if it touched nothing.
pub fn erase(strokes: &[Arc<Stroke>], a: Point, b: Point, radius: f32) -> Option<Strokes> {
    let mut touched = false;
    let mut out = Vec::with_capacity(strokes.len());
    for s in strokes {
        let reach = radius + s.width / 2.0;
        let hit = |p: Point| from_line(p, a, b) < reach;
        let [left, top, right, bottom] = s.bounds();
        let beside = a.0.max(b.0) + radius < left || a.0.min(b.0) - radius > right;
        if beside || a.1.max(b.1) + radius < top || a.1.min(b.1) - radius > bottom {
            out.push(s.clone());
            continue;
        }
        // Between two points there may be more than the eraser is wide.
        let step = (radius / 3.0).max(0.5);
        let mut dense = vec![s.points[0]];
        for w in s.points.windows(2) {
            let n = (distance(w[0], w[1]) / step).ceil().max(1.0) as usize;
            dense.extend((1..=n).map(|i| {
                let t = i as f32 / n as f32;
                (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t)
            }));
        }
        if !dense.iter().any(|p| hit(*p)) {
            out.push(s.clone());
            continue;
        }
        touched = true;
        let pieces = dense.split(|p| hit(*p)).filter(|piece| !piece.is_empty());
        let part = |p: &[Point]| Stroke { points: p.to_vec(), width: s.width, color: s.color };
        out.extend(pieces.map(|piece| Arc::new(part(piece))));
    }
    touched.then_some(out)
}

/// What was rescued from a file that cannot be read as usual.
pub struct Base {
    pub pixels: Pixels,
    pub orientation: Orientation,
    pub profile: Option<Vec<u8>>,
}

/// A finished drawing, and the pixels it is on if they are not in the file.
pub struct Content {
    pub strokes: Strokes,
    pub base: Option<Arc<Base>>,
    /// What the editor makes of the picture, with strokes of its own.
    pub recipe: Option<Recipe>,
}

/// Two of them are only equal if they are the same one.
#[derive(Clone)]
pub struct Layer(pub Arc<Content>);

impl PartialEq for Layer {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Layer {}
impl std::hash::Hash for Layer {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}
impl std::fmt::Debug for Layer {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Layer({:p})", Arc::as_ptr(&self.0))
    }
}

/// Puts the pixels of a file of this size where they are to be seen: turned, as
/// large as `scale` says, and around `center`.
pub fn placement((w, h): Point, o: Orientation, scale: f32, center: Point) -> Matrix3x2 {
    let mirror = if o.mirror { -1.0 } else { 1.0 };
    Matrix3x2::translation(-w / 2.0, -h / 2.0)
        * Matrix3x2::scale(mirror * scale, scale)
        * quarter_turns(o.turns)
        * Matrix3x2::translation(center.0, center.1)
}

/// Exact clockwise rotation; sines of floating-point angles would blur edges.
fn quarter_turns(n: u8) -> Matrix3x2 {
    let (m11, m12, m21, m22) = match n % 4 {
        0 => (1.0, 0.0, 0.0, 1.0),
        1 => (0.0, 1.0, -1.0, 0.0),
        2 => (-1.0, 0.0, 0.0, -1.0),
        _ => (0.0, -1.0, 1.0, 0.0),
    };
    Matrix3x2 { m11, m12, m21, m22, m31: 0.0, m32: 0.0 }
}

/// From the screen back to the pixels.
pub fn back(m: &Matrix3x2, (x, y): Point) -> Point {
    let det = m.m11 * m.m22 - m.m12 * m.m21;
    let (x, y) = (x - m.m31, y - m.m32);
    ((x * m.m22 - y * m.m21) / det, (y * m.m11 - x * m.m12) / det)
}

/// A smooth line through the points.
pub fn trace(factory: &ID2D1Factory, points: &[Point]) -> Result<ID2D1PathGeometry> {
    let at = |(x, y): Point| Vector2 { x, y };
    let middle = |a: Point, b: Point| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    // SAFETY: plain COM calls on live objects.
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let first = points.first().copied().unwrap_or_default();
        sink.BeginFigure(at(first), D2D1_FIGURE_BEGIN_HOLLOW);
        match points {
            // The round ends make a dot of it.
            [] | [_] => sink.AddLine(at((first.0 + 0.01, first.1))),
            [_, second] => sink.AddLine(at(*second)),
            _ => {
                // The corners pull the line, which passes between them.
                for w in points[1..].windows(2) {
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: at(w[0]),
                        point2: at(middle(w[0], w[1])),
                    });
                }
                sink.AddLine(at(points[points.len() - 1]));
            }
        }
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        Ok(path)
    }
}

/// Side of the pieces that are drawn at once: a picture can be larger than
/// anything that can be drawn on.
const PIECE: u32 = 1024;

/// Draws on the pixels of an upright picture. `size` is that of the file, `o`
/// how it was turned upright.
pub fn draw_on(
    f: &IWICImagingFactory,
    p: &mut Pixels,
    strokes: &[Arc<Stroke>],
    size: (u32, u32),
    o: Orientation,
) -> Result<()> {
    if strokes.is_empty() || p.w == 0 || p.h == 0 {
        return Ok(());
    }
    let upright = o.apply_size(size);
    let scale = p.w as f32 / upright.0.max(1) as f32;
    let (w, h) = (p.w as f32, p.h as f32);
    let place = placement((size.0 as f32, size.1 as f32), o, scale, (w / 2.0, h / 2.0));
    let moved = |(x, y): Point| {
        let m = &place;
        (x * m.m11 + y * m.m21 + m.m31, x * m.m12 + y * m.m22 + m.m32)
    };
    let strokes: Vec<Stroke> = strokes
        .iter()
        .map(|s| Stroke {
            points: s.points.iter().map(|p| moved(*p)).collect(),
            width: s.width * scale,
            color: s.color,
        })
        .collect();
    // SAFETY: plain COM calls on live objects. The lock gives access to the rows
    // of the piece until it is dropped, before the next one is drawn.
    unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let round = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            },
            None,
        )?;
        let paths: Vec<_> =
            strokes.iter().map(|s| trace(&factory, &s.points)).collect::<Result<_>>()?;
        let piece =
            f.CreateBitmap(PIECE, PIECE, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let target = factory.CreateWicBitmapRenderTarget(&piece, &props)?;
        for y in (0..p.h).step_by(PIECE as usize) {
            for x in (0..p.w).step_by(PIECE as usize) {
                let (left, top) = (x as f32, y as f32);
                let near = |s: &Stroke| {
                    let b = s.bounds();
                    let end = PIECE as f32;
                    b[0] < left + end && b[2] > left && b[1] < top + end && b[3] > top
                };
                if !strokes.iter().any(near) {
                    continue;
                }
                target.BeginDraw();
                target.Clear(Some(&D2D1_COLOR_F::default()));
                target.SetTransform(&Matrix3x2::translation(-left, -top));
                for (s, path) in strokes.iter().zip(&paths).filter(|(s, _)| near(s)) {
                    let [r, g, b, a] = s.color;
                    let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a }, None)?;
                    target.DrawGeometry(path, &brush, s.width, &round);
                }
                target.EndDraw(None, None)?;
                let lock = piece.Lock(std::ptr::null(), WICBitmapLockRead.0 as u32)?;
                let (mut len, mut data) = (0, std::ptr::null_mut());
                lock.GetDataPointer(&mut len, &mut data)?;
                let from = std::slice::from_raw_parts(data, len as usize);
                blend(p, from, lock.GetStride()? as usize, (x, y));
            }
        }
    }
    Ok(())
}

/// Puts a piece over the picture; both are premultiplied.
fn blend(p: &mut Pixels, from: &[u8], stride: usize, (x, y): (u32, u32)) {
    let (wide, high) = (PIECE.min(p.w - x) as usize * 4, PIECE.min(p.h - y) as usize);
    for row in 0..high {
        let at = ((y as usize + row) * p.w as usize + x as usize) * 4;
        let to = &mut p.data[at..at + wide];
        let from = &from[row * stride..row * stride + wide];
        for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) {
            let rest = 255 - u32::from(from[3]);
            if rest < 255 {
                for (t, f) in to.iter_mut().zip(from) {
                    *t = (u32::from(*f) + (u32::from(*t) * rest + 127) / 255).min(255) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    fn line(points: &[Point]) -> Stroke {
        Stroke { points: points.to_vec(), width: 4.0, color: [1.0, 0.0, 0.0, 1.0] }
    }

    #[test]
    fn the_eraser_cuts_lines() {
        let all = [line(&[(0.0, 0.0), (100.0, 0.0)]), line(&[(0.0, 50.0), (100.0, 50.0)])];
        let all = all.map(Arc::new);
        assert!(erase(&all, (50.0, 20.0), (50.0, 30.0), 5.0).is_none());
        let left = erase(&all, (50.0, -20.0), (50.0, 10.0), 5.0).unwrap();
        assert_eq!(left.len(), 3);
        let (a, b) = (&left[0].points, &left[1].points);
        assert!((41.0..=43.0).contains(&a.last().unwrap().0), "{a:?}");
        assert!((57.0..=59.0).contains(&b[0].0), "{b:?}");
        assert_eq!(left[2], all[1]);
        assert!(erase(&all[..1], (0.0, 0.0), (100.0, 0.0), 5.0).unwrap().is_empty());
    }

    #[test]
    fn drawing_follows_the_picture() {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let f = decode::factory().unwrap();
        // In the file it is 3000 x 200, and lies on its side.
        let o = Orientation { turns: 1, mirror: false };
        let mut p = Pixels { w: 200, h: 3000, data: vec![255; 200 * 3000 * 4] };
        let s = line(&[(2500.0, 20.0), (2600.0, 20.0)]);
        draw_on(&f, &mut p, &[Arc::new(s)], (3000, 200), o).unwrap();
        let at = |x: usize, y: usize| p.data[(y * 200 + x) * 4..][..4].to_vec();
        // A quarter to the right: the top is on the right, the left at the top.
        assert_eq!(at(180, 2550), [0, 0, 255, 255]);
        assert_eq!(at(20, 2550), [255; 4]);
        assert_eq!(at(180, 2400), [255; 4]);

        let place = placement((3000.0, 200.0), o, 0.5, (400.0, 300.0));
        let (x, y) = back(&place, (400.0, 300.0));
        assert!((x - 1500.0).abs() < 0.01 && (y - 100.0).abs() < 0.01);
        // To the right on the screen is up in the file.
        assert!(back(&place, (410.0, 300.0)).1 < y);
    }
}
