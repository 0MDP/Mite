//! The map with the pictures on it.

use super::*;
use crate::map::Tile;
use crate::map::tile::{self, Kind as Named, Label};

/// Of the map, and of the pictures on it.
const ROUND: f32 = 12.0;
const PIN_ROUND: f32 = 13.0;
/// The white edge of a picture.
const PIN_EDGE: f32 = 2.5;

fn solid(hex: u32) -> Color {
    let part = |shift: u32| ((hex >> shift) & 0xff) as f32 / 255.0;
    rgba(part(16), part(8), part(0), 1.0)
}

fn meets(a: Rect, b: Rect) -> bool {
    let both = a.meet(b);
    both.w > 0.0 && both.h > 0.0
}

impl App {
    pub(super) fn atlas_view(&self, g: &Gfx) {
        if self.gallery.is_empty() {
            return self.welcome(g);
        }
        let (t, area) = (&self.theme, self.layout.canvas);
        g.clipped(area, ROUND, || {
            g.fill(area, 0.0, solid(tile::land(t.dark)));
            let tiles = self.atlas.view.tiles(area);
            for (tile, r) in &tiles {
                self.map_piece(g, *tile, self.on_pixels(*r));
            }
            let pins: Vec<Rect> = (0..self.atlas.clusters.len()).map(|n| self.pin(n)).collect();
            self.map_names(g, &tiles, &pins);
            for (n, r) in pins.iter().enumerate() {
                if meets(r.inset(-20.0), area) {
                    self.map_pin(g, n, *r);
                }
            }
        });
        g.stroke(area.inset(0.5), ROUND, 1.0, t.ink(0.10));
        self.map_controls(g);
    }

    /// Without gaps between those next to each other.
    fn on_pixels(&self, r: Rect) -> Rect {
        let whole = |v: f32| (v * self.scale).round() / self.scale;
        let (x, y) = (whole(r.x), whole(r.y));
        Rect::new(x, y, whole(r.right()) - x, whole(r.bottom()) - y)
    }

    /// A tile, or whatever is there in its place until it is.
    fn map_piece(&self, g: &Gfx, tile: Tile, r: Rect) {
        let pieces = &self.atlas.pieces;
        let own = pieces.get(&tile);
        if own.is_none_or(|p| p.shown < 1.0) {
            let mut above = tile.above();
            while let Some(up) = above {
                if let Some(p) = pieces.get(&up) {
                    g.clipped(r, 0.0, || g.stretched(&p.bitmap, tile.whole(up, r), 1.0));
                    break;
                }
                above = up.above();
            }
            for part in tile.below() {
                if let Some(p) = pieces.get(&part) {
                    g.stretched(&p.bitmap, self.on_pixels(tile.part(part, r)), 1.0);
                }
            }
        }
        if let Some(p) = own {
            g.stretched(&p.bitmap, r, p.shown);
        }
    }

    /// The names there is room for, the most important ones first.
    fn map_names(&self, g: &Gfx, tiles: &[(Tile, Rect)], pins: &[Rect]) {
        let (atlas, area) = (&self.atlas, self.layout.canvas);
        let mut from: Vec<Tile> = Vec::new();
        for (tile, _) in tiles {
            let mut at = Some(*tile);
            while let Some(one) = at.filter(|one| !atlas.pieces.contains_key(one)) {
                at = one.above();
            }
            from.extend(at.filter(|one| !from.contains(one)));
        }
        let mut labels: Vec<&Label> =
            from.iter().filter_map(|tile| atlas.pieces.get(tile)).flat_map(|p| &p.labels).collect();
        labels.sort_by_key(|l| (l.kind, l.rank));
        let wide = 512.0 * atlas.view.zoom.exp2();
        let mut taken: Vec<Rect> = pins.iter().map(|r| r.inset(-3.0)).collect();
        // Neither below the buttons.
        taken.extend(self.layout.map_plate);
        taken.extend(self.layout.rect(Id::MapCredit));
        let mut written: Vec<(&str, (f32, f32))> = Vec::new();
        for l in labels {
            let (x, y) = atlas.view.to_screen(area, l.at);
            if !area.inset(10.0).contains(x, y) {
                continue;
            }
            let street = l.kind == Named::Street;
            let again = |(text, at): &(&str, (f32, f32))| {
                *text == l.text && (!street || (at.0 - x).hypot(at.1 - y) < 280.0)
            };
            if written.iter().any(again) {
                continue;
            }
            // Measuring takes longer than guessing.
            let room = (l.room * wide) as f32;
            if street && room < l.text.chars().count() as f32 * 5.0 {
                continue;
            }
            let (font, h) = match l.kind {
                Named::Country => (Font::Strong, 20.0),
                Named::City if l.rank <= 7 => (Font::Section, 24.0),
                Named::City => (Font::Strong, 20.0),
                Named::Town => (Font::Body, 20.0),
                Named::Water | Named::Village | Named::Part => (Font::Note, 18.0),
                Named::Street => (Font::Caption, 16.0),
            };
            let w = g.text_width(&l.text, font) + 6.0;
            if street && room < w + 8.0 {
                continue;
            }
            // How much room it takes when it is turned.
            let (sin, cos) = l.turn.sin_cos();
            let (bw, bh) = (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs());
            let place = |dy: f32| {
                let r = Rect::new(x - bw / 2.0, y + dy - bh / 2.0, bw, bh);
                let inside = r.x > area.x && r.right() < area.right();
                (inside && !taken.iter().any(|o| meets(r, *o))).then_some((dy, r))
            };
            // Below or above the picture that is in its place. Others would seem to be
            // where they are not.
            let town = matches!(l.kind, Named::City | Named::Town | Named::Village);
            let pin = pins.iter().find(|p| town && p.contains(x, y));
            let beside = pin.and_then(|p| {
                let away = 3.5 + bh / 2.0;
                place(p.bottom() + away - y).or_else(|| place(p.y - away - y))
            });
            let Some((dy, r)) = place(0.0).or(beside) else { continue };
            taken.push(r);
            written.push((&l.text, (x, y)));
            let line = Rect::new(x - w / 2.0, y + dy - h / 2.0, w, h);
            g.turned(l.turn, (x, y + dy), || self.map_name(g, l, font, line));
        }
    }

    fn map_name(&self, g: &Gfx, l: &Label, font: Font, r: Rect) {
        let t = &self.theme;
        let (ink, ground) = match l.kind {
            Named::Water => {
                let blue = if t.dark { 0x5f86a3 } else { 0x4f7c9c };
                (solid(blue), tile::water(t.dark))
            }
            Named::Country => (t.ink(0.55), tile::land(t.dark)),
            Named::City => (t.ink(0.90), tile::land(t.dark)),
            Named::Town => (t.ink(0.76), tile::land(t.dark)),
            _ => (t.ink(0.60), tile::land(t.dark)),
        };
        // Roads and coasts must not run through the letters.
        let halo = Color { a: 0.75, ..solid(ground) };
        for (dx, dy) in [(-1.2, 0.0), (1.2, 0.0), (0.0, -1.2), (0.0, 1.2)] {
            let r = Rect { x: r.x + dx, y: r.y + dy, ..r };
            g.text(&l.text, font, r, Align::Center, halo);
        }
        g.text(&l.text, font, r, Align::Center, ink);
    }

    /// A picture where it was taken, or the first one of a pile.
    fn map_pin(&self, g: &Gfx, n: usize, r: Rect) {
        let (t, lit) = (&self.theme, self.lit(n));
        let c = &self.atlas.clusters[n];
        let r = r.inset(-2.0 * lit);
        g.lift(r, PIN_ROUND);
        g.fill(r, PIN_ROUND, rgba(1.0, 1.0, 1.0, 1.0));
        let inner = r.inset(PIN_EDGE);
        let first = self.gallery.files().get(c.files[0]);
        match first.and_then(|e| self.thumb(&e.path)) {
            Some(b) => g.picture_tile(b, inner, PIN_ROUND - PIN_EDGE),
            None => {
                g.fill(
                    inner,
                    PIN_ROUND - PIN_EDGE,
                    solid(if t.dark { 0x3a4149 } else { 0xdfe3e7 }),
                );
            }
        }
        if lit > 0.0 {
            g.stroke(r.inset(-1.0), PIN_ROUND + 1.0, 2.0, t.accent(lit));
        }
        if c.files.len() > 1 {
            let count = c.files.len().to_string();
            let w = (g.text_width(&count, Font::Digits) + 12.0).max(20.0);
            let badge = Rect::new(r.right() - w + 8.0, r.y - 7.0, w, 20.0);
            let ink = if t.dark { rgba(0.0, 0.0, 0.0, 0.9) } else { rgba(1.0, 1.0, 1.0, 1.0) };
            g.fill(badge.inset(-1.5), 11.5, rgba(1.0, 1.0, 1.0, 1.0));
            g.fill(badge, 10.0, t.accent(1.0));
            g.text(&count, Font::Digits, badge, Align::Center, ink);
        }
    }

    fn map_controls(&self, g: &Gfx) {
        let (t, l) = (&self.theme, &self.layout);
        if let Some(plate) = l.map_plate {
            self.flyout(g, plate, PLATE_RADIUS);
            for (id, symbol) in [
                (Id::MapIn, Symbol::ZoomIn),
                (Id::MapOut, Symbol::ZoomOut),
                (Id::MapAll, Symbol::Fit),
            ] {
                self.icon_button(g, id, symbol, false);
            }
        }
        // Who has made it has to be said.
        if let Some(r) = l.rect(Id::MapCredit) {
            self.flyout(g, r, 8.0);
            let c = t.ink(0.62 + 0.3 * self.glow_of(Id::MapCredit));
            g.text(MAP_CREDIT, Font::Caption, r, Align::Center, c);
        }
        if self.atlas.failed {
            let text = self.s.map_failed;
            let w = g.text_width(text, Font::Body) + 32.0;
            let r = Rect::new(l.canvas.center().0 - w / 2.0, l.canvas.y + 14.0, w, 36.0);
            self.flyout(g, r, BAR_RADIUS);
            g.text(text, Font::Body, r, Align::Center, t.text());
        }
    }
}
