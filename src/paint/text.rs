//! Draws the panel with the text that was found on a picture.

use std::f32::consts::TAU;

use super::editor::wrapped;
use super::*;
use crate::app::flow::Key;
use crate::motion::{SMOOTH, between, ease};

impl App {
    pub(super) fn text_panel(&self, g: &Gfx, r: Rect) {
        let (t, s) = (&self.theme, self.s);
        match &self.text {
            TextScan::Done(found) if !found.blocks.is_empty() => {
                let title = s.count(found.blocks.len(), s.paragraphs);
                let note = if found.unfinished { s.reading_formulas } else { s.text_hint };
                self.text_head(g, &title, note, 0.0);
                self.passages(g);
            }
            TextScan::Done(_) => self.no_text(g, r, Symbol::ScanText, s.no_text, s.no_text_note),
            TextScan::Failed => self.no_text(g, r, Symbol::ScanText, s.failed, ""),
            TextScan::Running => {
                self.text_head(g, s.reading_text, "", self.flow.waited);
                let area = self.text_area();
                // Stands for the paragraphs that are looked for.
                let (mut y, line) = (area.y + 4.0, 20.0);
                for (n, widths) in
                    [&[0.52][..], &[0.94, 1.0, 0.63], &[0.88, 0.71], &[1.0, 0.92, 0.97, 0.34]]
                        .into_iter()
                        .enumerate()
                {
                    let plate = Rect::new(
                        area.x + 14.0,
                        y,
                        area.w - 28.0,
                        widths.len() as f32 * line + 20.0,
                    );
                    if plate.bottom() > r.bottom() - 14.0 {
                        break;
                    }
                    g.fill(plate, 7.0, t.ink(0.025));
                    g.stroke(plate, 7.0, 1.0, t.ink(0.055));
                    for (i, w) in widths.iter().enumerate() {
                        // Light runs down over them again and again.
                        let at = self.flow.waited * 0.75 - n as f32 * 0.13 - i as f32 * 0.045;
                        let light = 0.5 + 0.5 * (TAU * at).cos();
                        let bar = Rect::new(
                            plate.x + 13.0,
                            plate.y + 10.0 + i as f32 * line + 6.0,
                            (plate.w - 26.0) * w,
                            8.0,
                        );
                        g.fill(bar, 4.0, t.ink(0.045 + 0.075 * light * light));
                    }
                    y = plate.bottom() + 8.0;
                }
            }
            TextScan::None => {}
        }
    }

    /// How much there is, and what can be done with it.
    fn text_head(&self, g: &Gfx, title: &str, note: &str, waited: f32) {
        let (t, r) = (&self.theme, self.text_summary());
        g.fill(r, 7.0, t.ink(0.035));
        g.stroke(r, 7.0, 1.0, t.faint());
        let tile = Rect::new(r.x + 11.0, r.center().1 - 20.0, 40.0, 40.0);
        g.fill(tile, 8.0, t.accent(0.15));
        g.symbol(Symbol::ScanText, 22.0, tile, t.accent(1.0));
        if waited > 0.0 && !self.is_still() {
            // The line of a scanner goes up and down.
            let y = tile.center().1 - 11.0 * (TAU * waited * 0.55).cos();
            let line = Rect::new(tile.x + 7.0, y - 1.0, tile.w - 14.0, 2.0);
            g.fill(line, 1.0, t.accent(1.0));
        }
        let (x, w) = (tile.right() + 12.0, r.right() - tile.right() - 24.0);
        let k = f32::from(self.text_scale) / 100.0;
        let notes = match note {
            "" => Vec::new(),
            note => wrapped(g, note, Font::Caption, w),
        };
        let (first, other) = (21.0 * k, 16.0 * k);
        let mut y = r.center().1 - (first + other * notes.len() as f32) / 2.0;
        g.text(title, Font::Strong, Rect::new(x, y, w, first), Align::Left, t.text());
        y += first;
        for line in &notes {
            g.text(line, Font::Caption, Rect::new(x, y, w, other), Align::Left, t.dim());
            y += other;
        }
    }

    fn passages(&self, g: &Gfx) {
        let (t, area, over) = (&self.theme, self.text_area(), self.block_over());
        let shown = self.flow.motion.from(Key::Read, 0.0, 1.0, SMOOTH);
        g.clipped(area, 0.0, || {
            for (i, passage) in self.passages.iter().enumerate() {
                let (mut at, high) = self.passage_rect(i);
                if at.bottom() < area.y || at.y > area.bottom() {
                    continue;
                }
                // One after the other, from the top.
                let begin = 0.45 * between(at.y, area.y, area.bottom());
                let part = ease(between(shown, begin, begin + 0.55));
                let down = 16.0 * (1.0 - part);
                at.y += down;
                let fade = |c: Color| Color { a: c.a * part, ..c };
                let picked = self.is_block_picked(i);
                g.fill(at, 7.0, fade(t.ink(0.035)));
                g.stroke(at, 7.0, 1.0, fade(if picked { t.accent(0.8) } else { t.faint() }));
                let glow = self.row_glow(area, i, over == Some(i));
                if glow > 0.0 {
                    g.fill(at.inset(3.0), 5.0, t.ink(0.055 * glow));
                }
                let text = self.passage_text(i);
                let text = Rect { y: text.y + down, ..text };
                if passage.formula {
                    let kind = Rect { y: text.y - 19.0, h: 18.0, ..text };
                    g.text(self.s.formula, Font::Caption, kind, Align::Left, fade(t.accent(1.0)));
                }
                let font = if passage.heading { Font::Strong } else { Font::Body };
                for (n, line) in passage.lines.iter().enumerate() {
                    let r = Rect { y: text.y + n as f32 * high, h: high, ..text };
                    g.text(line, font, r, Align::Left, fade(t.text()));
                }
                // What a click does, or has done.
                let there = if picked { part } else { glow };
                if there > 0.0 {
                    let side = 26.0;
                    let tile = Rect::new(at.right() - side - 6.0, at.y + 6.0, side, side);
                    let size = 0.8 + 0.2 * there;
                    g.scaled(size, tile.center(), || {
                        g.fill(tile, 6.0, Color { a: 0.92 * there, ..t.background() });
                        g.fill(tile, 6.0, t.ink(0.07 * there));
                        let (symbol, c) = match picked {
                            true => (Symbol::Done, t.accent(there)),
                            false => (Symbol::Copy, t.ink(0.85 * there)),
                        };
                        g.symbol(symbol, 14.0, tile, c);
                    });
                }
            }
        });
        let room = self.text_room();
        if room > 0.0 {
            // How far down one is.
            let h = area.h * area.h / (area.h + room);
            let y = area.y + (area.h - h) * (self.text_scroll / room).clamp(0.0, 1.0);
            let bar = Rect::new(area.right() - 8.0, y + 4.0, 3.0, h - 12.0);
            g.fill(bar, 1.5, t.ink(0.3));
        }
    }

    /// Tells in the middle of the panel why there is nothing in it.
    fn no_text(&self, g: &Gfx, r: Rect, symbol: Symbol, title: &str, note: &str) {
        let t = &self.theme;
        let (x, y) = r.center();
        let tile = Rect::new(x - 32.0, y - 78.0, 64.0, 64.0);
        g.fill(tile, 14.0, t.ink(0.05));
        g.stroke(tile, 14.0, 1.0, t.faint());
        g.symbol(symbol, 30.0, tile, t.ink(0.55));
        let line = |y: f32, h: f32| Rect::new(r.x + 24.0, y, r.w - 48.0, h);
        let mut low = tile.bottom() + 14.0;
        for title in wrapped(g, title, Font::Section, r.w - 48.0) {
            g.text(&title, Font::Section, line(low, 26.0), Align::Center, t.text());
            low += 26.0;
        }
        for note in wrapped(g, note, Font::Caption, r.w - 48.0) {
            g.text(&note, Font::Caption, line(low + 2.0, 18.0), Align::Center, t.dim());
            low += 18.0;
        }
    }
}
