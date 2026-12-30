//! Draws what is on its way: views and cards that come and go, and buttons that answer.

use super::*;
use crate::app::flow::{Card, Flight, Ghost, Kept, Key, Marked, Origin, Past, Way, between_rects};
use crate::motion::{LIVELY, QUICK, SMOOTH, between, bounce, ease, ease_in, mix};

impl App {
    fn whole(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width(), self.height())
    }

    /// Draws something that is only partly there. May contain frosted glass, but must
    /// not be used inside layers.
    pub(super) fn blended(&self, g: &Gfx, area: Rect, part: f32, draw: impl FnOnce()) {
        if part >= 0.995 {
            return draw();
        }
        let before = g.snapshot(area);
        draw();
        if let (Ok(before), Ok(after)) = (before, g.snapshot(area)) {
            g.mix(&before, &after, part.max(0.0));
        }
    }

    /// The same for something that has yet to move by this much to its place.
    pub(super) fn arriving(
        &self,
        g: &Gfx,
        area: Rect,
        by: (f32, f32),
        part: f32,
        draw: impl FnOnce(),
    ) {
        if part >= 0.995 {
            return draw();
        }
        let before = g.snapshot(area);
        draw();
        if let (Ok(before), Ok(after)) = (before, g.snapshot(area)) {
            let left = 1.0 - part;
            g.mix_moved(&before, &after, (by.0 * left, by.1 * left), part.max(0.0));
        }
    }

    /// The same for a card of frosted glass on a picture. What is around it stays as it
    /// is, except for the shadow.
    pub(super) fn floating(
        &self,
        g: &Gfx,
        card: Rect,
        radius: f32,
        down: f32,
        part: f32,
        draw: impl FnOnce(),
    ) {
        if part >= 0.995 {
            return draw();
        }
        let (part, around) = (part.max(0.0), card.inset(-16.0));
        let Ok(before) = g.snapshot(around) else { return };
        draw();
        let after = g.snapshot(card);
        g.put_back(&before);
        if let Ok((r, bitmap)) = after {
            let r = Rect { y: r.y + down * (1.0 - part), ..r };
            g.faint(r.inset(-16.0), part, || g.lift(r, radius));
            g.faint_tile(&bitmap, r, radius, part);
        }
    }

    /// How much of what lies on the picture is there while that flies to its place.
    pub(super) fn flying_in(&self) -> Option<f32> {
        let past = self.flow.past.as_ref().filter(|p| p.flight.is_some())?;
        let away = self.browsing
            || self.prefs.is_some()
            || self.welcome.is_some()
            || self.editor.is_some();
        (!away).then(|| ease(past.t * 1.5))
    }

    /// How much of a card is there, from the moment it is drawn for the first time.
    pub(super) fn opened(&self, card: Card) -> f32 {
        self.flow.motion.from(Key::Card(card), 0.0, 1.0, SMOOTH)
    }

    /// Remembers what a card looks like, for when it is gone. `into` is what it goes
    /// back into then.
    pub(super) fn keep_card(&self, g: &Gfx, card: Card, r: Rect, radius: f32, into: Option<Rect>) {
        if self.is_still() {
            return;
        }
        let Ok(shot) = g.snapshot(r) else { return };
        let mut cards = self.flow.cards.borrow_mut();
        cards.retain(|k| k.card != card);
        cards.push(Kept { card, shot, radius, into, seen: true });
    }

    // ---- Views ----

    /// What was there before gives way to what has just been drawn.
    pub(super) fn past_view(&self, g: &Gfx, past: &Past) {
        let whole = self.whole();
        let Ok((_, now)) = g.snapshot(whole) else { return };
        let (_, before) = &past.view;
        let flying = past.flight.as_ref().map(|f| f.way);
        // While a picture flies out of the gallery or into it, the rest is there sooner.
        let part = match flying {
            Some(Way::Out | Way::Back) => ease(past.t * 1.5),
            _ => ease(past.t),
        };
        let size = |(x, y): (f32, f32), shot: &ID2D1Bitmap1| {
            // SAFETY: plain COM call on a live object.
            let s = unsafe { shot.GetSize() };
            Rect::new(x, y, s.width, s.height)
        };
        let still = size((0.0, 0.0), &now);
        match past.origin {
            Origin::Window(x, y) => {
                g.cross(whole, (before, size((x, y), before)), (&now, still), part);
            }
            Origin::Gallery(x, end) if self.browsing && self.prefs.is_none() => {
                // What is beside the timeline goes along with the heading. The search
                // field and what is next to it stay.
                let head = self.layout.header;
                let moved = Rect { x: head.x + self.aside() - x, ..still };
                let y = head.y.max(ui::TITLE_H);
                let tabs = self.layout.rect(Id::Tab(Tab::Photos)).map_or(y, |r| r.y - 6.0);
                let split = end.min(head.right()) + 4.0;
                for (area, from) in [
                    (Rect { h: y, ..whole }, still),
                    (Rect { x: split, y, w: whole.w - split, h: tabs - y }, still),
                    (Rect { y, w: split, h: tabs - y, ..whole }, moved),
                    (Rect { y: tabs, h: whole.h - tabs, ..whole }, moved),
                ] {
                    g.cross(area, (before, from), (&now, still), part);
                }
            }
            _ => {
                // One comes closer to the picture that is opened, and moves away again.
                let near = |r: Rect, k: f32, at: Rect| {
                    let (x, y) = at.center();
                    Rect::new(x - (x - r.x) * k, y - (y - r.y) * k, r.w * k, r.h * k)
                };
                let mut from = size((0.0, 0.0), before);
                let mut to = still;
                match past.flight.as_ref().map(|f| (f.way, self.landing(f))) {
                    Some((Way::Out, _)) => {
                        let at = past.flight.as_ref().map_or(whole, |f| f.from);
                        from = near(from, 1.0 + 0.10 * ease(past.t), at);
                    }
                    Some((Way::Back, Some(at))) => {
                        to = near(to, 1.0 + 0.06 * (1.0 - ease(past.t)), at);
                    }
                    _ => {}
                }
                // The buttons of the window stay.
                let title = Rect { h: ui::TITLE_H, ..whole };
                let rest = Rect { y: title.h, h: whole.h - title.h, ..whole };
                g.cross(title, (before, still), (&now, still), part);
                g.cross(rest, (before, from), (&now, to), part);
            }
        }
        if let Some(flight) = &past.flight {
            self.flying(g, flight, past.t);
        }
    }

    /// Where a picture that flies belongs.
    fn landing(&self, flight: &Flight) -> Option<Rect> {
        match flight.way {
            Way::Back => self.gallery.cell_of(self.gallery.index_of(&flight.path)?),
            _ => match &self.editor {
                Some(e) => Some(e.view.image_rect(&self.edit_stage()?)),
                None => self.photo_place(),
            },
        }
    }

    fn flying(&self, g: &Gfx, flight: &Flight, t: f32) {
        let Some(to) = self.landing(flight) else { return };
        let small = TILE_RADIUS * self.look.spread();
        let radii = match flight.way {
            Way::Out => [small, self.photo_radius(to)],
            Way::Back => [self.photo_radius(flight.from), small],
            Way::Leap => [self.photo_radius(to); 2],
            Way::Edit if self.editor.is_some() => [self.photo_radius(flight.from), 0.0],
            Way::Edit => [0.0, self.photo_radius(to)],
        };
        let k = if flight.way == Way::Leap { ease(t) } else { bounce(t) };
        let r = between_rects(flight.from, to, k);
        let radius = mix(radii[0], radii[1], ease(t)).max(0.1);
        // In the gallery it was partly below the heading, or is going to be.
        let whole = self.whole();
        let seen = match flight.way {
            Way::Out => between_rects(flight.seen, whole, ease(between(t, 0.0, 0.7))),
            Way::Back => between_rects(whole, self.gallery_window(), ease(between(t, 0.3, 1.0))),
            Way::Leap | Way::Edit => whole,
        };
        // Its shadow goes along, and is as deep as where it is.
        let deep = match flight.way {
            Way::Back => 1.0 - between(t, 0.0, 0.7),
            _ if self.fullscreen => 1.0 - ease(t),
            Way::Edit => 1.0,
            _ => between(t, 0.0, 0.7),
        };
        let tile = self.tile(&flight.path).filter(|_| matches!(flight.way, Way::Out | Way::Back));
        // It is sharper as soon as it is there.
        let part = match flight.way {
            Way::Out => between(t, 0.0, 0.3),
            Way::Back => 1.0 - between(t, 0.5, 0.9),
            Way::Leap | Way::Edit => 1.0,
        };
        g.clipped(seen, 0.0, || {
            if self.shades && deep > 0.0 {
                let c = self.theme.shadow(self.edge_brightness());
                g.shadow(r, SHADOW.min(r.w.min(r.h) * 0.6), Color { a: c.a * deep, ..c });
            }
            if let Some(thumb) = tile {
                g.lift(r, radius);
                g.faint_tile(thumb, r, radius, 1.0);
            }
            self.picture_in(g, r, radius, part);
        });
    }

    /// Cards that are gone, on their way out.
    pub(super) fn ghosts(&self, g: &Gfx) {
        let mut ghosts = self.flow.ghosts.borrow_mut();
        let all = std::mem::take(&mut *self.flow.cards.borrow_mut());
        for mut kept in all {
            if std::mem::take(&mut kept.seen) {
                self.flow.cards.borrow_mut().push(kept);
            } else if self.flow.past.is_none() || !kept.card.is_part() {
                ghosts.push(Ghost { kept, t: 0.0 });
            }
        }
        for ghost in ghosts.iter() {
            self.ghost(g, ghost);
        }
    }

    fn ghost(&self, g: &Gfx, Ghost { kept, t }: &Ghost) {
        let (r, bitmap) = &kept.shot;
        let (r, t) = (*r, *t);
        let faint = 1.0 - ease(t);
        let mut at = r;
        match kept.card {
            // Swept away to the right.
            Card::Toast(_) | Card::Notice => {
                at.x += (self.width() - r.x) * ease_in(t);
                return g.faint_tile(bitmap, at, kept.radius, 1.0 - between(t, 0.55, 1.0));
            }
            Card::Panel | Card::Steps => at.x += 30.0 * ease_in(t),
            Card::Film => at.y += 26.0 * ease_in(t),
            Card::Board | Card::Menu(..) => {
                let short = Rect { h: r.h * 0.8, ..r };
                let part = between_rects(r, kept.into.unwrap_or(short), ease(t));
                let faint = if kept.into.is_some() { 1.0 - between(t, 0.6, 1.0) } else { faint };
                return g.clipped(part, kept.radius, || g.faint_tile(bitmap, r, 0.1, faint));
            }
            _ => {}
        }
        g.faint_tile(bitmap, at, kept.radius.max(0.1), faint);
    }

    // ---- Buttons ----

    /// How much of something is there that only shows itself when it is needed.
    pub(super) fn near(&self, id: Id, wanted: bool) -> f32 {
        self.note_state(id, wanted);
        let to = if wanted { 1.0 } else { 0.0 };
        self.flow.motion.from(Key::Near(id), 0.0, to, SMOOTH).clamp(0.0, 1.0)
    }

    /// How far something is switched on.
    pub(super) fn on_part(&self, id: Id, on: bool) -> f32 {
        self.note_state(id, on);
        self.flow.motion.follow(Key::On(id), if on { 1.0 } else { 0.0 }, QUICK).clamp(0.0, 1.0)
    }

    /// Draws the icon of a button, which gives way when it is pressed, springs back, and
    /// does something of its own when it was clicked.
    pub(super) fn live(&self, g: &Gfx, id: Id, r: Rect, draw: impl FnOnce()) {
        let held = self.pressed == Some(id) && self.hover == Some(id);
        let press = self.flow.motion.follow(Key::Press(id), if held { 0.8 } else { 1.0 }, LIVELY);
        let (mut angle, mut moved, mut size) = (0.0, (0.0, 0.0), (press, press));
        if let Some(t) = self.pulse_of(id) {
            use std::f32::consts::{PI, TAU};
            // There and back, and swinging to and fro less and less.
            let hop = (PI * t).sin();
            let swing = (3.0 * PI * t).sin() * (1.0 - t);
            match id {
                Id::Rotate => angle = TAU * ease(t),
                Id::Edit | Id::Draw | Id::Bug => angle = -0.32 * swing,
                Id::Delete => angle = 0.22 * swing,
                Id::Share | Id::Cast => moved = (3.0 * hop, -2.0 * hop),
                Id::Home | Id::Gallery => {
                    moved.1 = -3.5 * hop;
                    size = (size.0 * (1.0 - 0.10 * swing), size.1 * (1.0 + 0.10 * swing));
                }
                Id::Filmstrip | Id::PanelCopy | Id::PanelMarkdown => {
                    size = (size.0 * (1.0 + 0.24 * swing), size.1 * (1.0 - 0.24 * swing));
                }
                Id::Prev | Id::FilmPrev | Id::Backward => moved.0 = -3.0 * hop,
                Id::Next | Id::FilmNext => moved.0 = 3.0 * hop,
                Id::Up => moved.1 = -3.0 * hop,
                Id::Clever => {
                    angle = 0.4 * swing;
                    size = (size.0 * (1.0 + 0.2 * hop), size.1 * (1.0 + 0.2 * hop));
                }
                Id::Fullscreen | Id::Fit | Id::Slideshow | Id::Info | Id::Ocr | Id::Print => {
                    size = (size.0 * (1.0 + 0.2 * hop), size.1 * (1.0 + 0.2 * hop));
                }
                _ => {}
            }
        }
        if angle == 0.0 && moved == (0.0, 0.0) && size == (1.0, 1.0) {
            return draw();
        }
        let (x, y) = r.center();
        let (s, c) = angle.sin_cos();
        let (m11, m12) = (c * size.0, s * size.0);
        let (m21, m22) = (-s * size.1, c * size.1);
        let m = Matrix3x2 {
            m11,
            m12,
            m21,
            m22,
            m31: x + moved.0 - x * m11 - y * m21,
            m32: y + moved.1 - x * m12 - y * m22,
        };
        g.within(&m, draw);
    }

    /// Marks one of several things in a row or a column; glides to another one.
    /// All of them may move themselves, together with what is at `base`.
    pub(super) fn mark(&self, g: &Gfx, what: Marked, r: Rect, upright: bool, base: f32) {
        let (at, size) = if upright { (r.y, r.h) } else { (r.x, r.w) };
        let at = base + self.flow.motion.follow(Key::Mark(what), at - base, SMOOTH);
        let size = self.flow.motion.follow(Key::MarkSize(what), size, SMOOTH);
        let r = if upright { Rect { y: at, h: size, ..r } } else { Rect { x: at, w: size, ..r } };
        g.fill(r, STATE_RADIUS, self.theme.accent(0.20));
    }

    /// The highlight of something the pointer is at, by its place in a list.
    pub(super) fn row_glow(&self, list: Rect, row: usize, over: bool) -> f32 {
        let key = Key::Row(list.x as i32, list.y as i32, row);
        let to = if over { 1.0 } else { 0.0 };
        self.flow.motion.from(key, 0.0, to, QUICK).clamp(0.0, 1.0)
    }
}
