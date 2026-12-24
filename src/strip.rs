//! Where the pictures of the filmstrip go. Pure code: no Win32, no drawing.
//!
//! Positions count from the start of the strip's contents; `scroll` is how far
//! these are moved to the left.

use std::ops::Range;

use crate::ui::{FILM_H, GAP, Rect};

/// Width by height of a cell if all are the same.
const EVEN: f32 = 1.2;
const CELL_GAP: f32 = 6.0;
/// Whole pictures are never narrower or wider; what is beyond that is cut off.
const ASPECTS: (f32, f32) = (0.57, 2.0);

/// The cells next to each other.
pub struct Strip {
    /// Left edges, and at last where the next one would be.
    starts: Vec<f32>,
    /// Height of all cells.
    height: f32,
}

impl Default for Strip {
    fn default() -> Self {
        Self::new([], FILM_H)
    }
}

impl Strip {
    /// Given the width of every cell by its height.
    fn new(aspects: impl IntoIterator<Item = f32>, film_h: f32) -> Self {
        let height = film_h - 2.0 * GAP;
        // Precise enough for the end of a very long strip.
        let mut x = 0.0f64;
        let starts = aspects.into_iter().map(|a| {
            x += f64::from(a * height + CELL_GAP);
            x as f32
        });
        Self { starts: std::iter::once(0.0).chain(starts).collect(), height }
    }

    /// Pictures cut to the same size, in a filmstrip of this height.
    pub fn even(count: usize, film_h: f32) -> Self {
        Self::new(std::iter::repeat_n(EVEN, count), film_h)
    }

    /// Whole pictures, given their width by height.
    pub fn river(aspects: impl IntoIterator<Item = f32>, film_h: f32) -> Self {
        Self::new(aspects.into_iter().map(|a| a.clamp(ASPECTS.0, ASPECTS.1)), film_h)
    }

    /// Width of a cell if all are the same.
    pub fn cell_w(&self) -> f32 {
        self.height * EVEN
    }

    pub fn count(&self) -> usize {
        self.starts.len() - 1
    }

    /// Width of all cells together.
    pub fn length(&self) -> f32 {
        (self.starts[self.count()] - CELL_GAP).max(0.0)
    }

    pub fn middle(&self, index: usize) -> f32 {
        let i = index.min(self.count().saturating_sub(1));
        let end = self.starts.get(i + 1).map_or(self.cell_w(), |x| x - CELL_GAP);
        (self.starts[i] + end) / 2.0
    }

    /// Scroll position that centres `index`, within the ends of the strip.
    pub fn center(&self, film: Rect, index: usize) -> f32 {
        self.clamp(film, self.middle(index) - (film.w - 2.0 * GAP) / 2.0)
    }

    pub fn clamp(&self, film: Rect, scroll: f32) -> f32 {
        let room = self.length() - (film.w - 2.0 * GAP);
        if room <= 0.0 {
            // Few pictures: centre the whole strip.
            return room / 2.0;
        }
        scroll.clamp(0.0, room)
    }

    /// How far the strip can still be scrolled to either side.
    pub fn room(&self, film: Rect, scroll: f32) -> (f32, f32) {
        let room = self.length() - (film.w - 2.0 * GAP);
        if room <= 0.0 { (0.0, 0.0) } else { (scroll.max(0.0), (room - scroll).max(0.0)) }
    }

    /// The part of the scroll bar that stands for the visible cells.
    pub fn thumb(&self, bar: Rect, scroll: f32) -> Rect {
        let total = self.length().max(bar.w);
        let w = (bar.w * bar.w / total).max(40.0);
        let room = (total - bar.w).max(1.0);
        Rect::new(bar.x + (bar.w - w) * (scroll / room).clamp(0.0, 1.0), bar.y, w, bar.h)
    }

    /// Scroll position that puts the left end of the thumb at `x`.
    pub fn scroll_at(&self, bar: Rect, x: f32) -> f32 {
        let thumb = self.thumb(bar, 0.0);
        let t = (x - bar.x) / (bar.w - thumb.w).max(1.0);
        t.clamp(0.0, 1.0) * (self.length() - bar.w).max(0.0)
    }

    /// Where a cell is on screen.
    pub fn cell(&self, film: Rect, scroll: f32, index: usize) -> Rect {
        let (x, next) = (self.starts[index], self.starts[index + 1]);
        Rect { x: film.x + GAP + x - scroll, w: next - x - CELL_GAP, ..self.row(film) }
    }

    /// The part of the filmstrip the cells are in.
    pub fn row(&self, film: Rect) -> Rect {
        Rect::new(film.x, film.y + GAP, film.w, self.height)
    }

    /// The cells that are at least partly visible.
    pub fn visible(&self, film: Rect, scroll: f32) -> Range<usize> {
        let (left, right) = (scroll - GAP, scroll - GAP + film.w);
        let first = self.starts[1..].partition_point(|end| end - CELL_GAP <= left);
        let last = self.starts[..self.count()].partition_point(|x| *x < right);
        first..last.max(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILM: Rect = Rect::new(8.0, 0.0, 800.0, FILM_H);

    #[test]
    fn only_visible_cells_are_listed() {
        let s = Strip::even(100_000, FILM_H);
        let seen = s.visible(FILM, s.center(FILM, 50_000));
        assert!(seen.contains(&50_000));
        assert!(seen.len() < 20);
        let none = Strip::default();
        assert_eq!((none.count(), none.length()), (0, 0.0));
        assert_eq!(none.visible(FILM, none.center(FILM, 0)).len(), 0);
    }

    #[test]
    fn whole_pictures_within_limits() {
        let s = Strip::river([1.5, 0.75, 0.1, 9.0].into_iter().cycle().take(80), FILM_H);
        let widths: Vec<f32> = (0..4).map(|i| s.cell(FILM, 0.0, i).w).collect();
        for (w, a) in widths.into_iter().zip([1.5, 0.75, ASPECTS.0, ASPECTS.1]) {
            assert!((w - a * s.height).abs() < 0.01);
        }
        for i in 1..80 {
            let (a, b) = (s.cell(FILM, 0.0, i - 1), s.cell(FILM, 0.0, i));
            assert!((b.x - a.right() - CELL_GAP).abs() < 0.01);
        }
        let scroll = s.center(FILM, 40);
        assert!((s.cell(FILM, scroll, 40).center().0 - FILM.center().0).abs() < 0.01);
        // Exactly those that reach into the strip.
        let seen = s.visible(FILM, scroll);
        for i in 0..80 {
            let r = s.cell(FILM, scroll, i);
            let there = r.right() > FILM.x && r.x < FILM.right();
            assert_eq!(seen.contains(&i), there, "{i}");
        }
        assert_eq!(s.room(FILM, s.clamp(FILM, f32::MAX)).1, 0.0);
    }
}
