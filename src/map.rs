//! A map of the world: what of it is on screen, and which pictures stand together.
//! Pure code: no Win32, no drawing.
//!
//! Places on the map are given by two numbers from 0 to 1, from the west to the
//! east and from the north to the south, in the projection all such maps use.

use std::collections::HashMap;
use std::f64::consts::PI;

use crate::ui::Rect;

pub mod source;
pub mod tile;

/// Side of a tile on screen, as long as it is shown at its own scale.
const SIDE: f64 = 512.0;
/// Closest to the ground.
pub const CLOSEST: f64 = 18.0;
/// Farther north and south, the projection has no end.
const LAST_LATITUDE: f64 = 85.051_128;

/// Where a picture was taken, in ten millionths of a degree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub lat: i32,
    pub lon: i32,
}

impl Spot {
    /// Nothing if there can be no such place. Cameras that do not know write zeros.
    pub fn new(lat: f64, lon: f64) -> Option<Self> {
        let there = lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0);
        let whole = |v: f64| (v * 1e7).round() as i32;
        there.then(|| Self { lat: whole(lat), lon: whole(lon) })
    }

    pub fn on_map(self) -> (f64, f64) {
        let lat = (f64::from(self.lat) / 1e7).clamp(-LAST_LATITUDE, LAST_LATITUDE).to_radians();
        let y = 0.5 - (PI / 4.0 + lat / 2.0).tan().ln() / (2.0 * PI);
        (f64::from(self.lon) / 1e7 / 360.0 + 0.5, y.clamp(0.0, 1.0))
    }
}

/// One of the squares the map is divided into: twice as many in both directions
/// with every level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tile {
    pub level: u8,
    pub x: u32,
    pub y: u32,
}

impl Tile {
    /// The one this is a part of.
    pub fn above(self) -> Option<Self> {
        let level = self.level.checked_sub(1)?;
        Some(Self { level, x: self.x / 2, y: self.y / 2 })
    }

    /// The four parts of this one.
    pub fn below(self) -> [Self; 4] {
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| Self {
            level: self.level + 1,
            x: self.x * 2 + dx,
            y: self.y * 2 + dy,
        })
    }

    /// Where the whole of `other`, which this is a part of, would be if this is here.
    pub fn whole(self, other: Self, r: Rect) -> Rect {
        let parts = 1u32 << (self.level - other.level);
        let (dx, dy) = (self.x % parts, self.y % parts);
        let k = parts as f32;
        Rect::new(r.x - dx as f32 * r.w, r.y - dy as f32 * r.h, r.w * k, r.h * k)
    }

    /// Where a part of this one is, if this is here.
    pub fn part(self, other: Self, r: Rect) -> Rect {
        let k = (1u32 << (other.level - self.level)) as f32;
        let (dx, dy) = (other.x as f32 - self.x as f32 * k, other.y as f32 - self.y as f32 * k);
        Rect::new(r.x + dx * r.w / k, r.y + dy * r.h / k, r.w / k, r.h / k)
    }
}

/// What the middle of the window shows, and how close it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self { x: 0.5, y: 0.4, zoom: 1.0 }
    }
}

/// How many pixels the whole world is wide.
fn world(zoom: f64) -> f64 {
    SIDE * zoom.exp2()
}

/// The shorter way around the world.
fn shorter(dx: f64) -> f64 {
    dx - dx.round()
}

impl Camera {
    pub fn to_screen(self, area: Rect, (x, y): (f64, f64)) -> (f32, f32) {
        let (size, (cx, cy)) = (world(self.zoom), area.center());
        (cx + (shorter(x - self.x) * size) as f32, cy + ((y - self.y) * size) as f32)
    }

    pub fn to_world(self, area: Rect, (x, y): (f32, f32)) -> (f64, f64) {
        let (size, (cx, cy)) = (world(self.zoom), area.center());
        (self.x + f64::from(x - cx) / size, self.y + f64::from(y - cy) / size)
    }

    /// Nothing but the world is to be seen.
    pub fn within(self, area: Rect) -> Self {
        let farthest = (f64::from(area.w.max(area.h).max(1.0)) / SIDE).log2();
        let zoom = self.zoom.clamp(farthest, CLOSEST.max(farthest));
        let half = f64::from(area.h) / 2.0 / world(zoom);
        Self { x: self.x.rem_euclid(1.0), y: self.y.clamp(half, (1.0 - half).max(half)), zoom }
    }

    /// Closer or farther, with this place of the world at this point of the window.
    pub fn zoomed(self, area: Rect, held: (f64, f64), at: (f32, f32), zoom: f64) -> Self {
        let zoom = Self { zoom, ..self }.within(area).zoom;
        let (size, (cx, cy)) = (world(zoom), area.center());
        let (x, y) = (held.0 - f64::from(at.0 - cx) / size, held.1 - f64::from(at.1 - cy) / size);
        Self { x, y, zoom }.within(area)
    }

    pub fn moved(self, area: Rect, dx: f32, dy: f32) -> Self {
        let size = world(self.zoom);
        let (x, y) = (self.x - f64::from(dx) / size, self.y - f64::from(dy) / size);
        Self { x, y, ..self }.within(area)
    }

    /// Shows all of these with some room around them, but not closer than `closest`.
    pub fn around(
        area: Rect,
        spots: impl Iterator<Item = (f64, f64)>,
        closest: f64,
    ) -> Option<Self> {
        let all = spots.fold(None, |all: Option<[f64; 4]>, (x, y)| {
            let [a, b, c, d] = all.unwrap_or([x, y, x, y]);
            Some([a.min(x), b.min(y), c.max(x), d.max(y)])
        });
        let [left, top, right, bottom] = all?;
        let room = |all: f32| f64::from((all - 170.0).max(all * 0.4).max(1.0));
        let fits = |wide: f64, room: f64| (room / SIDE / wide.max(1e-9)).log2();
        let zoom = fits(right - left, room(area.w)).min(fits(bottom - top, room(area.h)));
        let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
        Some(Self { x, y, zoom: zoom.min(closest) }.within(area))
    }

    /// A part of the way to another one. What is in the same place in both of them
    /// stays there all the time, as if one flew straight towards it.
    pub fn toward(self, to: Self, k: f64) -> Self {
        let zoom = self.zoom + (to.zoom - self.zoom) * k;
        let (dx, dy) = (shorter(to.x - self.x), to.y - self.y);
        let part = if (to.zoom - self.zoom).abs() < 1e-3 {
            k
        } else {
            let far = |zoom: f64| 1.0 / world(zoom);
            (far(self.zoom) - far(zoom)) / (far(self.zoom) - far(to.zoom))
        };
        Self { x: (self.x + dx * part).rem_euclid(1.0), y: self.y + dy * part, zoom }
    }

    /// Nobody could tell them apart.
    pub fn is_at(&self, to: &Self) -> bool {
        let size = world(to.zoom);
        let near = |d: f64| (d * size).abs() < 0.3;
        near(shorter(to.x - self.x)) && near(to.y - self.y) && (to.zoom - self.zoom).abs() < 2e-3
    }

    /// The tiles that can be seen, those in the middle first.
    pub fn tiles(&self, area: Rect) -> Vec<(Tile, Rect)> {
        let level = self.zoom.round().clamp(0.0, CLOSEST) as u8;
        let count = 1i64 << level;
        let side = world(self.zoom) / count as f64;
        let (left, top) = self.to_world(area, (area.x, area.y));
        let (right, bottom) = self.to_world(area, (area.right(), area.bottom()));
        let index = |v: f64| (v * count as f64).floor() as i64;
        let (cx, cy) = area.center();
        let edge = |n: i64, from: f64, middle: f32| {
            middle + ((n as f64 / count as f64 - from) * side * count as f64) as f32
        };
        let mut out = Vec::new();
        for y in index(top).max(0)..=index(bottom).min(count - 1) {
            for x in index(left)..=index(right) {
                let (l, t) = (edge(x, self.x, cx), edge(y, self.y, cy));
                let (r, b) = (edge(x + 1, self.x, cx), edge(y + 1, self.y, cy));
                let tile = Tile { level, x: x.rem_euclid(count) as u32, y: y as u32 };
                out.push((tile, Rect::new(l, t, r - l, b - t)));
            }
        }
        let far = |r: &Rect| (r.center().0 - cx).hypot(r.center().1 - cy);
        out.sort_by(|a, b| far(&a.1).total_cmp(&far(&b.1)));
        out
    }
}

/// Pictures that would lie on top of each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Cluster {
    pub at: (f64, f64),
    /// Which ones, in their order.
    pub files: Vec<usize>,
}

/// Pictures stay together while one zooms a little.
pub fn step_of(zoom: f64) -> f64 {
    (zoom * 2.0).round() / 2.0
}

/// Puts pictures together that are closer than `apart` pixels at this zoom.
pub fn clusters(spots: &[(f64, f64)], zoom: f64, apart: f64) -> Vec<Cluster> {
    let reach = apart / world(zoom);
    let cell = |v: f64| (v / reach).floor() as i64;
    let mut out: Vec<Cluster> = Vec::new();
    // The first picture of each of them, by where it is.
    let mut firsts: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, (x, y)) in spots.iter().enumerate() {
        let (cx, cy) = (cell(*x), cell(*y));
        let around = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)));
        let near = around.filter_map(|at| firsts.get(&at)).flatten().map(|n| {
            let (fx, fy) = spots[out[*n].files[0]];
            (*n, (fx - x).hypot(fy - y))
        });
        match near.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, far)| *far < reach) {
            Some((n, _)) => out[n].files.push(i),
            None => {
                firsts.entry((cx, cy)).or_default().push(out.len());
                out.push(Cluster { at: (*x, *y), files: vec![i] });
            }
        }
    }
    for c in &mut out {
        let n = c.files.len() as f64;
        let sum = c.files.iter().fold((0.0, 0.0), |s, i| (s.0 + spots[*i].0, s.1 + spots[*i].1));
        c.at = (sum.0 / n, sum.1 / n);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(10.0, 100.0, 1200.0, 700.0);

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1
    }

    #[test]
    fn places_are_where_other_maps_have_them() {
        let (x, y) = Spot::new(55.7558, 37.6173).unwrap().on_map();
        // The tile with the middle of Moscow, as everybody numbers it.
        assert_eq!(((x * 1024.0) as u32, (y * 1024.0) as u32), (619, 320));
        assert_eq!(Spot::new(0.0, 0.0), None);
        assert_eq!(Spot::new(91.0, 0.0), None);
        assert_eq!(Spot::new(f64::NAN, 5.0), None);
        assert_eq!(Spot::new(-90.0, 180.0).unwrap().on_map().0, 1.0);
    }

    #[test]
    fn zooming_holds_what_is_under_the_pointer() {
        let from = Camera { x: 0.6, y: 0.3, zoom: 9.0 }.within(AREA);
        let at = (300.0, 200.0);
        let held = from.to_world(AREA, at);
        let to = from.zoomed(AREA, held, at, 12.0);
        for k in [0.0, 0.2, 0.7, 1.0] {
            let c = from.toward(to, k);
            assert!(close(c.to_screen(AREA, held), at), "{:?} at {k}", c.to_screen(AREA, held));
        }
        assert!(from.toward(to, 1.0).is_at(&to));
    }

    #[test]
    fn the_world_fills_the_window() {
        let c = Camera { x: -0.2, y: 2.0, zoom: -5.0 }.within(AREA);
        assert!(c.zoom >= (1200.0f64 / 512.0).log2() - 1e-9 && c.x == 0.8);
        assert!(c.to_world(AREA, (10.0, 800.0)).1 <= 1.0 + 1e-6);
        assert_eq!(Camera { zoom: 40.0, ..c }.within(AREA).zoom, CLOSEST);
    }

    #[test]
    fn tiles_cover_the_window_without_gaps() {
        // Also where the world begins anew.
        for (x, zoom) in [(0.3, 4.4), (0.999, 3.6), (0.5, 17.2), (0.01, 2.0)] {
            let c = Camera { x, y: 0.4, zoom }.within(AREA);
            let tiles = c.tiles(AREA);
            for at in [(10.5, 100.5), (1209.0, 799.0), (610.0, 450.0), (11.0, 799.0)] {
                let here = tiles.iter().filter(|(_, r)| r.contains(at.0, at.1)).count();
                assert_eq!(here, 1, "{at:?} at {x} {zoom}");
            }
            assert!(tiles.len() < 30 && tiles[0].1.inset(-1.0).contains(610.0, 450.0));
        }
    }

    #[test]
    fn parts_of_tiles_lie_in_them() {
        let (tile, r) = (Tile { level: 5, x: 19, y: 10 }, Rect::new(100.0, 50.0, 400.0, 400.0));
        for part in tile.below() {
            assert_eq!(part.above(), Some(tile));
            assert_eq!(part.whole(tile, tile.part(part, r)), r);
        }
        assert_eq!(Tile { level: 0, x: 0, y: 0 }.above(), None);
    }

    #[test]
    fn close_pictures_stand_together() {
        let near = 40.0 / world(10.0);
        let spots = [(0.5, 0.5), (0.7, 0.5), (0.5 + near, 0.5), (0.5, 0.5 + 3.0 * near)];
        let all = clusters(&spots, 10.0, 64.0);
        let files: Vec<_> = all.iter().map(|c| c.files.clone()).collect();
        assert_eq!(files, [vec![0, 2], vec![1], vec![3]]);
        assert!((all[0].at.0 - 0.5 - near / 2.0).abs() < 1e-12);
        // Closer up, they are apart.
        assert_eq!(clusters(&spots, 11.0, 64.0).len(), 4);
        assert_eq!(clusters(&spots, 2.0, 64.0).len(), 2);
    }

    #[test]
    fn everything_can_be_shown_at_once() {
        let spots = [(0.6, 0.3), (0.61, 0.32), (0.58, 0.31)];
        let c = Camera::around(AREA, spots.into_iter(), 15.0).unwrap();
        for s in spots {
            let (x, y) = c.to_screen(AREA, s);
            assert!(AREA.inset(40.0).contains(x, y));
        }
        assert_eq!(Camera::around(AREA, spots.into_iter().take(1), 13.0).unwrap().zoom, 13.0);
        assert_eq!(Camera::around(AREA, [].into_iter(), 13.0), None);
    }
}
