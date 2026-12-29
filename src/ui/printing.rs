//! Layout of the window in which one chooses how a photo is printed.

use super::*;
use crate::printing::{MARGINS, Quality, Size};

/// What can be pressed there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Press {
    /// These open a list.
    Printer,
    Paper,
    Media,
    /// The window of the driver.
    Setup,
    /// Add a printer, if there is none.
    Add,
    /// Whether the paper lies on its side.
    Lie(bool),
    Quality(u8),
    /// Whether in colour.
    Ink(bool),
    Size(u8),
    Fill(bool),
    Margin(u8),
    Fewer,
    /// How many there are, between fewer and more.
    Copies,
    More,
    Cancel,
    Go,
}

/// Where the rest of it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct PrintLayout {
    pub card: Rect,
    pub preview: Rect,
    /// Two lines below the preview.
    pub notes: Rect,
    /// Above quality, colour, which way it lies, copies, size, whether it fills, and the
    /// margins.
    pub labels: [Rect; 7],
    /// Everything on the right, for when there is nothing to choose.
    pub column: Rect,
}

/// `media` tells whether there are kinds of paper to choose from; `ready` whether there is
/// a printer at all, and otherwise how wide the button to add one is.
pub fn printing(l: &mut Layout, (w, h): (f32, f32), media: bool, ready: Result<(), f32>) {
    const PAD: f32 = 18.0;
    const COLUMN: f32 = 316.0;
    const APART: f32 = 6.0;
    let size = ((w - 32.0).min(900.0), (h - 32.0).min(560.0));
    let card = Rect::new((w - size.0) / 2.0, (h - size.1) / 2.0, size.0, size.1);
    l.items.push((Id::Dialog, card));
    let (top, low) = (card.y + 58.0, card.bottom() - PAD);
    let left = card.w - COLUMN - 3.0 * PAD;
    let notes = Rect::new(card.x + PAD, low - 36.0, left, 36.0);
    let preview = Rect::new(notes.x, top, left, notes.y - top - 10.0);
    let column = Rect::new(card.right() - PAD - COLUMN, top, COLUMN, low - 34.0 - top);
    let mut out = PrintLayout { card, preview, notes, column, ..Default::default() };
    let mut put = |press, r: Rect| l.items.push((Id::Printing(press), r));

    let half = (COLUMN - 8.0) / 2.0;
    put(Press::Cancel, Rect::new(column.x, column.bottom(), 100.0, 34.0));
    let go = Rect::new(column.x + 108.0, column.bottom(), COLUMN - 108.0, 34.0);
    if let Err(wide) = ready {
        let (x, y) = column.center();
        put(Press::Add, Rect::new(x - wide / 2.0, y + 40.0, wide, 34.0));
        l.printing = Some(out);
        return;
    }
    put(Press::Go, go);

    // Chips take as much room as ever; the rest is shared.
    const CHIPS: f32 = 18.0 + 28.0;
    let spare = column.h - 10.0 - 4.0 * CHIPS - APART;
    let gap = ((spare - 2.0 * 34.0) / 6.0).clamp(4.0, 16.0);
    let field = ((spare - 4.0 * gap) / 2.0).clamp(30.0, 48.0);
    let mut y = column.y;
    put(Press::Printer, Rect::new(column.x, y, COLUMN - field - APART, field));
    put(Press::Setup, Rect::new(column.right() - field, y, field, field));
    y += field + APART;
    let right = column.x + half + 8.0;
    if media {
        put(Press::Paper, Rect::new(column.x, y, half, field));
        put(Press::Media, Rect::new(right, y, half, field));
    } else {
        put(Press::Paper, Rect::new(column.x, y, COLUMN, field));
    }
    y += field + gap;

    // A label, and choices below it.
    let mut row = |n: usize, all: &[Press], x: f32, w: f32, y: f32| {
        out.labels[n] = Rect::new(x, y, w, 15.0);
        let one = (w + 4.0) / all.len() as f32;
        for (i, press) in all.iter().enumerate() {
            put(*press, Rect::new(x + i as f32 * one, y + 18.0, one - 4.0, 28.0));
        }
    };
    let qualities: Vec<Press> = (0..Quality::ALL.len() as u8).map(Press::Quality).collect();
    const INKS: f32 = 104.0;
    row(0, &qualities, column.x, COLUMN - INKS - 8.0, y);
    row(1, &[Press::Ink(true), Press::Ink(false)], column.right() - INKS, INKS, y);
    y += CHIPS + gap;
    row(2, &[Press::Lie(false), Press::Lie(true)], column.x, half, y);
    row(3, &[Press::Fewer, Press::Copies, Press::More], right, half, y);
    y += CHIPS + gap;
    let sizes: Vec<Press> = (0..Size::ALL.len() as u8).map(Press::Size).collect();
    row(4, &sizes, column.x, COLUMN, y);
    y += CHIPS + gap;
    row(5, &[Press::Fill(false), Press::Fill(true)], column.x, half, y);
    let margins: Vec<Press> = (0..MARGINS.len() as u8).map(Press::Margin).collect();
    row(6, &margins, right, half, y);
    l.printing = Some(out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_and_nothing_overlaps() {
        for (w, h) in [(MIN_W, MIN_H), (900.0, 500.0), (1560.0, 830.0)] {
            for media in [true, false] {
                let mut l = Layout::default();
                printing(&mut l, (w, h), media, Ok(()));
                let card = l.printing.unwrap().card;
                let all: Vec<_> = l.items.iter().skip(1).collect();
                for (i, (id, r)) in all.iter().enumerate() {
                    let inside = r.meet(card);
                    let whole = (inside.w - r.w).abs() < 0.01 && (inside.h - r.h).abs() < 0.01;
                    assert!(whole && r.w > 20.0, "{id:?} at {w} × {h}");
                    for (other, o) in &all[i + 1..] {
                        let both = r.meet(*o);
                        let apart = both.w <= 0.01 || both.h <= 0.01;
                        assert!(apart, "{id:?} and {other:?} at {w} × {h}");
                    }
                }
            }
        }
    }
}
