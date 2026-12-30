//! Draws the editor.

use std::f32::consts::{PI, TAU};

use super::*;
use crate::app::flow::{Card, Key, Marked};
use crate::app::{Control, EditCursor, Editor, Hold, Notice};
use crate::drawing::{self, Stroke};
use crate::edit::{Cover, Look};
use crate::fetch::Brain;
use crate::motion::{SMOOTH, ease};
use crate::studio::Subject;
use crate::ui::{EditLayout, Room};

type Point = (f32, f32);

fn moved(m: &Matrix3x2, (x, y): Point) -> Point {
    (x * m.m11 + y * m.m21 + m.m31, x * m.m12 + y * m.m22 + m.m32)
}

/// Lines of text no wider than this.
pub(super) fn wrapped(g: &Gfx, text: &str, font: Font, width: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        if let Some(line) = lines.last_mut() {
            let longer = format!("{line} {word}");
            if g.text_width(&longer, font) <= width {
                *line = longer;
                continue;
            }
        }
        lines.push(word.to_owned());
    }
    lines
}

impl App {
    pub(super) fn editor(&self, g: &Gfx) {
        let Some(e) = &self.editor else { return };
        // While it flies, its shadow is below it, and it turns without one.
        let flies = self.flow.hidden.as_ref() == Some(&e.path);
        if self.shades
            && !flies
            && !self.is_spinning()
            && let Some(stage) = self.edit_stage()
        {
            let r = e.view.image_rect(&stage).meet(self.layout.canvas);
            if r.w > 0.0 && r.h > 0.0 {
                let spread = SHADOW.min(r.w.min(r.h) * 0.6);
                g.shadow(r, spread, self.theme.shadow(self.edge_brightness()));
            }
        }
        self.islands(g);
        self.caption_buttons(g);
        self.title(g);
        self.keep_button(g);
        self.icon_button(g, Id::EditClose, Symbol::Previous, false);
        self.step_button(g, Id::EditUndo, Symbol::Undo, e.step > 0);
        self.step_button(g, Id::EditRedo, Symbol::Redo, e.step + 1 < e.steps.len());
        self.icon_button(g, Id::EditPanel, Symbol::History, e.panel);

        if !flies {
            self.edited_picture(g, e);
        }
        let Some(l) = &self.layout.edit else { return };
        // If there is more room or less, everything glides to its new middle.
        let middle = l.rooms.center().0;
        let by = self.flow.motion.follow(Key::Middle, middle, SMOOTH) - middle;
        self.rooms(g, e, l.rooms, by);
        let end = self.flow.motion.follow(Key::Width, l.card.right(), SMOOTH);
        let card = Rect { w: end - l.card.x, ..l.card };
        self.card(g, card);
        let part = self.opened(Card::Room(e.room));
        self.arriving(g, card.inset(1.0), (46.0 * e.way, 0.0), part, || {
            g.within(&Matrix3x2::translation(by, 0.0), || self.room(g, e, l));
        });
        if let Some(r) = l.panel {
            let part = self.opened(Card::Steps);
            self.blended(g, r.inset(-1.0), part, || {
                let aside = Matrix3x2::translation(34.0 * (1.0 - part), 0.0);
                g.within(&aside, || {
                    self.card(g, r);
                    let head = Rect::new(r.x + 18.0, r.y + 6.0, r.w - 36.0, 36.0);
                    g.text(self.s.edits, Font::Title, head, Align::Left, self.theme.text());
                    self.histogram(g, e, l.histogram);
                    self.history(g, e, l);
                });
            });
            self.keep_card(g, Card::Steps, r, CARD_RADIUS, None);
        }
    }

    /// What can be changed in the current room.
    fn room(&self, g: &Gfx, e: &Editor, l: &EditLayout) {
        if l.offer.is_some() {
            return self.offer_card(g);
        }
        self.sets(g, l);
        for (n, c) in self.controls().into_iter().enumerate() {
            self.control(g, e, Id::Cell(n as u8), c);
        }
        self.ruler(g, e);
        if let Some(r) = l.note {
            let c = self.theme.ink(if self.theme.dark { 0.45 } else { 0.5 });
            g.text(self.scale_note(), Font::Caption, r, Align::Center, c);
        }
    }

    /// What everything else is on, like the filmstrip and the details of a file.
    fn card(&self, g: &Gfx, r: Rect) {
        g.fill(r, CARD_RADIUS, self.theme.card());
        g.stroke(r, CARD_RADIUS, 1.0, self.theme.faint());
    }

    /// A part of such a card.
    fn block(&self, g: &Gfx, r: Rect) {
        g.fill(r, 7.0, self.theme.ink(0.035));
        g.stroke(r, 7.0, 1.0, self.theme.faint());
    }

    fn sets(&self, g: &Gfx, l: &EditLayout) {
        for r in l.plates.iter().filter(|r| r.w > 0.0) {
            self.block(g, *r);
        }
        for r in &l.lines {
            g.fill(*r, 0.0, self.theme.faint());
        }
        for ((name, _), r) in self.edit_sets().into_iter().zip(&l.labels) {
            if let Some(name) = name.filter(|_| r.w > 0.0) {
                g.text(name, Font::Caption, *r, Align::Left, self.theme.dim());
            }
        }
    }

    fn step_button(&self, g: &Gfx, id: Id, symbol: Symbol, there: bool) {
        let Some(r) = self.layout.rect(id) else { return };
        if there {
            self.icon_button(g, id, symbol, false);
        } else {
            g.symbol(symbol, SYMBOL, r, self.theme.ink(0.26));
        }
    }

    // ---- The picture ----

    fn edited_picture(&self, g: &Gfx, e: &Editor) {
        let (Some(stage), Some(place)) = (self.edit_stage(), self.edit_placement()) else {
            return;
        };
        let area = self.layout.canvas;
        let shown = e.view.image_rect(&stage).meet(area);
        if shown.w <= 0.0 || shown.h <= 0.0 {
            return;
        }
        let radius = if e.room == Room::Crop { 0.0 } else { self.photo_radius(shown) };
        if e.busy.is_some() {
            self.shimmer(g, shown, radius, e.busy_since.elapsed().as_secs_f32());
        }
        let curtain = self.curtain_shown(e, shown);
        let original = e.held.then_some(e.before.as_ref()).flatten();
        // On its way around, it needs more room.
        let (hole, radius) = if self.is_spinning() { (area, 0.0) } else { (shown, radius) };
        g.clipped(hole, radius, || {
            let clear = e.recipe.is_transparent() && original.is_none();
            if clear && !self.is_spinning() {
                self.squares(g, shown);
            }
            match original.or(e.now.as_ref()).or(e.before.as_ref()) {
                Some(t) => {
                    // What it was like before gives way to it.
                    let fading = e.fading.as_ref().filter(|_| original.is_none());
                    let part = fading.map_or(1.0, |(_, t)| ease(*t));
                    if let Some((old, _)) = fading {
                        let left = if clear { 1.0 - part } else { 1.0 };
                        self.texture(g, &old.bitmap, e.size, &place, left);
                    }
                    self.texture(g, &t.bitmap, e.size, &place, part);
                }
                None => self.not_yet(g, &place),
            }
            if !e.held {
                g.transform(&place);
                g.strokes(&e.recipe.strokes, e.stroke.as_ref());
                if let Some(rub) = &e.rub {
                    let [red, green, blue] = self.theme.accent;
                    let points = rub.points.clone();
                    let color = [red, green, blue, 0.50];
                    g.strokes(&[], Some(&Stroke { points, width: rub.width, color }));
                }
                g.transform(&Matrix3x2::identity());
            }
            if let (Some(x), Some(before)) = (curtain, &e.before) {
                let left = Rect { w: (x - shown.x).max(0.0), ..shown };
                g.clipped(left, 0.0, || self.texture(g, &before.bitmap, e.size, &place, 1.0));
            }
        });
        match e.room {
            _ if e.held => {}
            Room::Crop => self.crop(g, e, shown),
            Room::Hide => self.covers(g, e, &place, shown),
            _ => {}
        }
        if let Some(x) = curtain {
            self.curtain(g, shown, x);
        }
        self.edit_pointer(g);
        self.hint(g, e);
    }

    /// Where before and after meet: comes in from the left, and goes back there.
    fn curtain_shown(&self, e: &Editor, shown: Rect) -> Option<f32> {
        let to = e.curtain.unwrap_or(0.0);
        let at = match self.drag_of_editor() {
            Some(Hold::Curtain) => self.flow.motion.set(Key::Curtain, to),
            _ => self.flow.motion.follow(Key::Curtain, to, SMOOTH),
        };
        (e.curtain.is_some() || at > 0.004).then_some(shown.x + shown.w * at)
    }

    /// Light of changing colours that runs around the picture as long as something
    /// is being worked on.
    fn shimmer(&self, g: &Gfx, r: Rect, radius: f32, time: f32) {
        const COLORS: [[f32; 3]; 4] =
            [[0.36, 0.72, 1.0], [0.60, 0.45, 1.0], [1.0, 0.45, 0.72], [1.0, 0.74, 0.42]];
        // Whole pixels, or one would see where the pieces meet.
        let snap = |v: f32| (v * self.scale).round() / self.scale;
        let r = r.inset(-2.5);
        let (x, y) = (snap(r.x), snap(r.y));
        let r = Rect::new(x, y, snap(r.right()) - x, snap(r.bottom()) - y);
        let radius = snap(radius + 2.5);
        let shown = (time / 0.35).min(1.0);
        let around = 2.0 * (r.w + r.h);
        // Both the colours and a brighter part of it go round.
        let color = |way: f32, a: f32| {
            let turn = way / around;
            let at = (turn * 2.0 - time * 0.22).rem_euclid(1.0) * COLORS.len() as f32;
            let (i, k) = (at as usize % COLORS.len(), at.fract());
            let k = k * k * (3.0 - 2.0 * k);
            let next = COLORS[(i + 1) % COLORS.len()];
            let [red, green, blue] = [0, 1, 2].map(|c| COLORS[i][c] + (next[c] - COLORS[i][c]) * k);
            let wave = 0.5 + 0.5 * (TAU * (turn - time * 0.45)).cos();
            rgba(red, green, blue, a * shown * (0.40 + 0.60 * wave * wave))
        };
        // The glow is made of thin frames, each one a little farther out.
        let frames = [(0.0, 2.4, 0.95), (2.0, 1.8, 0.34), (3.6, 1.8, 0.17), (5.2, 1.8, 0.07)];
        const PIECE: f32 = 9.0;
        for (out, wide, a) in frames {
            let (r, bend) = (r.inset(-out), radius + out);
            let half = wide / 2.0;
            let straight = |length: f32| {
                let length = (length - 2.0 * bend).max(0.0);
                let n = (length / PIECE).ceil().max(1.0) as usize;
                (0..n).map(move |i| {
                    let [from, to] = [i, i + 1].map(|i| snap(bend + length * i as f32 / n as f32));
                    (from, to - from)
                })
            };
            for (d, w) in straight(r.w) {
                let up = Rect::new(r.x + d, r.y - half, w, wide);
                g.fill(up, 0.0, color(d, a));
                let low = Rect { y: r.bottom() - half, ..up };
                g.fill(low, 0.0, color(2.0 * r.w + r.h - d, a));
            }
            for (d, h) in straight(r.h) {
                let right = Rect::new(r.right() - half, r.y + d, wide, h);
                g.fill(right, 0.0, color(r.w + d, a));
                let left = Rect { x: r.x - half, ..right };
                g.fill(left, 0.0, color(around - d, a));
            }
            let corners = [
                (r.right() - bend, r.y + bend, r.w),
                (r.right() - bend, r.bottom() - bend, r.w + r.h),
                (r.x + bend, r.bottom() - bend, 2.0 * r.w + r.h),
                (r.x + bend, r.y + bend, 0.0),
            ];
            for (n, (x, y, way)) in corners.into_iter().enumerate() {
                let points: Vec<Point> = (0..=6)
                    .map(|i| {
                        let a = PI / 2.0 * (n as f32 - 1.0 + i as f32 / 6.0);
                        (x + bend * a.cos(), y + bend * a.sin())
                    })
                    .collect();
                g.arc(&points, wide, color(way, a));
            }
        }
    }

    fn texture(
        &self,
        g: &Gfx,
        bitmap: &ID2D1Bitmap1,
        size: (u32, u32),
        m: &Matrix3x2,
        opacity: f32,
    ) {
        let (w, h) = (size.0 as f32, size.1 as f32);
        let scale = (m.m11 * m.m22 - m.m12 * m.m21).abs().sqrt() * self.scale;
        // SAFETY: plain COM call on a live object.
        let detail = unsafe { bitmap.GetSize() }.width / w.max(1.0);
        let straight = m.m11 == 0.0 || m.m12 == 0.0;
        let mode = if scale >= PIXEL_ZOOM && straight {
            D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
        } else if (scale / detail - 1.0).abs() < 1e-4 && straight {
            D2D1_INTERPOLATION_MODE_LINEAR
        } else {
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
        };
        g.transform(m);
        if let Ok(bitmap) = bitmap.cast::<ID2D1Bitmap>() {
            let to = rect_f(Rect::new(0.0, 0.0, w, h));
            // SAFETY: plain COM call on live objects, inside a frame.
            unsafe { g.ctx.DrawBitmap(&bitmap, Some(&to), opacity, mode, None, None) };
        }
        g.transform(&Matrix3x2::identity());
    }

    /// What was on screen before, until the editor has the picture itself.
    fn not_yet(&self, g: &Gfx, place: &Matrix3x2) {
        let (Some(p), Some(e)) = (self.picture(), &self.editor) else { return };
        let size = (p.size.0 as f32, p.size.1 as f32);
        let middle = (e.size.0 as f32 / 2.0, e.size.1 as f32 / 2.0);
        let upright = drawing::placement(size, p.orientation, 1.0, middle);
        self.texture(g, &p.texture.bitmap, p.size, &(upright * *place), 1.0);
    }

    /// Stands for nothing being there.
    fn squares(&self, g: &Gfx, r: Rect) {
        const SIDE: f32 = 10.0;
        let (light, dark) = if self.theme.dark { (0.32, 0.25) } else { (0.97, 0.88) };
        g.fill(r, 0.0, rgba(light, light, light, 1.0));
        let (columns, lines) = ((r.w / SIDE).ceil() as i32, (r.h / SIDE).ceil() as i32);
        for y in 0..lines {
            for x in (y % 2..columns).step_by(2) {
                let at = Rect::new(r.x + x as f32 * SIDE, r.y + y as f32 * SIDE, SIDE, SIDE);
                g.fill(at, 0.0, rgba(dark, dark, dark, 1.0));
            }
        }
    }

    fn crop(&self, g: &Gfx, e: &Editor, all: Rect) {
        let Some(stage) = self.edit_stage() else { return };
        // The frame is there once the picture has been turned, and glides to where it
        // belongs unless one holds it.
        let there = self.near(Id::Ruler, !self.is_spinning());
        let k = if self.is_spinning() { 0.0 } else { there.min(self.opened(Card::Room(e.room))) };
        let c = e.recipe.geometry.crop;
        let still = self.is_spinning() || self.drag_of_editor().is_some();
        let side = |n: u8, to: f32| match still {
            true => self.flow.motion.set(Key::Frame(n), to),
            false => self.flow.motion.follow(Key::Frame(n), to, SMOOTH),
        };
        let (x, y) = (side(0, c.x), side(1, c.y));
        let (right, bottom) = (side(2, c.right()), side(3, c.bottom()));
        let r = e.view.image_rect(&stage);
        let c = Rect::new(r.x + x * r.w, r.y + y * r.h, (right - x) * r.w, (bottom - y) * r.h);
        if k <= 0.0 {
            return;
        }
        let shade = rgba(0.0, 0.0, 0.0, 0.58 * k);
        let inside = c.meet(all);
        g.clipped(all, 0.0, || {
            g.fill(Rect::new(all.x, all.y, all.w, inside.y - all.y), 0.0, shade);
            let below = Rect::new(all.x, inside.bottom(), all.w, all.bottom() - inside.bottom());
            g.fill(below, 0.0, shade);
            g.fill(Rect::new(all.x, inside.y, inside.x - all.x, inside.h), 0.0, shade);
            let right = all.right() - inside.right();
            g.fill(Rect::new(inside.right(), inside.y, right, inside.h), 0.0, shade);
        });
        let white = |a| rgba(1.0, 1.0, 1.0, a * k);
        let line = |r: Rect, a| g.fill(r, 0.0, white(a));
        let held = match self.drag_of_editor() {
            Some(Hold::Ruler { .. }) => 9,
            Some(Hold::Crop { .. }) => 3,
            _ => 0,
        };
        // Lines to go by, only while they are of use.
        for i in 1..held {
            let t = i as f32 / held as f32;
            let a = if held == 3 { 0.55 } else { 0.30 };
            line(Rect::new(c.x + c.w * t - 0.5, c.y, 1.0, c.h), a);
            line(Rect::new(c.x, c.y + c.h * t - 0.5, c.w, 1.0), a);
        }
        g.stroke(c.inset(-1.0), 0.0, 1.0, white(0.85));
        let long = 20.0f32.min(c.w / 3.0).min(c.h / 3.0);
        for (x, sx) in [(c.x, 1.0), (c.right(), -1.0)] {
            for (y, sy) in [(c.y, 1.0), (c.bottom(), -1.0)] {
                let (x, y) = (x - 1.5 * sx, y - 1.5 * sy);
                let corner = [(x + long * sx, y), (x, y), (x, y + long * sy)];
                g.lines(&corner, 5.0, rgba(0.0, 0.0, 0.0, 0.35 * k));
                g.lines(&corner, 3.4, white(1.0));
            }
        }
        let (cx, cy) = c.center();
        let short = long * 0.5;
        for ends in [
            [(cx - short, c.y - 1.5), (cx + short, c.y - 1.5)],
            [(cx - short, c.bottom() + 1.5), (cx + short, c.bottom() + 1.5)],
            [(c.x - 1.5, cy - short), (c.x - 1.5, cy + short)],
            [(c.right() + 1.5, cy - short), (c.right() + 1.5, cy + short)],
        ] {
            g.lines(&ends, 3.4, white(1.0));
        }
        if let Some(Hold::Crop { .. }) = self.drag_of_editor() {
            let (w, h) = e.recipe.geometry.result(e.size);
            self.pill(g, &format!("{w} × {h}"), (cx, cy));
        }
    }

    fn covers(&self, g: &Gfx, e: &Editor, place: &Matrix3x2, shown: Rect) {
        let border = |points: &[Point]| {
            g.lines(points, 3.0, rgba(0.0, 0.0, 0.0, 0.30));
            g.lines(points, 1.4, self.theme.accent(1.0));
        };
        g.clipped(shown, 0.0, || {
            for h in &e.recipe.hidden {
                let r = h.at;
                if h.round {
                    // Fine, because a crowd has many faces.
                    let ((x, y), n) = (r.center(), 28);
                    let points: Vec<Point> = (0..=n)
                        .map(|i| {
                            let (sin, cos) = (TAU * i as f32 / n as f32).sin_cos();
                            moved(place, (x + r.w / 2.0 * cos, y + r.h / 2.0 * sin))
                        })
                        .collect();
                    g.lines(&points, 1.0, self.theme.accent(0.75));
                    continue;
                }
                let (right, bottom) = (r.right(), r.bottom());
                let corners =
                    [(r.x, r.y), (right, r.y), (right, bottom), (r.x, bottom), (r.x, r.y)];
                border(&corners.map(|p| moved(place, p)));
            }
            if let Some(Hold::Hide { from: a, to: b }) = self.drag_of_editor() {
                let r = Rect::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
                g.fill(r, 0.0, self.theme.accent(0.18));
                border(&[a, (b.0, a.1), b, (a.0, b.1), a]);
            }
        });
    }

    fn curtain(&self, g: &Gfx, shown: Rect, x: f32) {
        let white = rgba(1.0, 1.0, 1.0, 0.95);
        g.fill(Rect::new(x - 2.0, shown.y, 4.0, shown.h), 0.0, rgba(0.0, 0.0, 0.0, 0.22));
        g.fill(Rect::new(x - 1.0, shown.y, 2.0, shown.h), 0.0, white);
        let middle = (x, shown.center().1);
        g.circle(middle, 14.5, rgba(0.0, 0.0, 0.0, 0.25));
        g.circle(middle, 13.0, white);
        for side in [-1.0, 1.0] {
            let tip = (x + 7.0 * side, middle.1);
            let back = x + 3.5 * side;
            let arrow = [(back, middle.1 - 3.5), tip, (back, middle.1 + 3.5)];
            g.lines(&arrow, 1.6, rgba(0.0, 0.0, 0.0, 0.75));
        }
        for (name, before) in [(self.s.was_before, true), (self.s.is_after, false)] {
            let w = g.text_width(name, Font::Caption) + 20.0;
            let room = if before { x - shown.x } else { shown.right() - x };
            if room > w + 24.0 {
                let left = if before { shown.x + 10.0 } else { shown.right() - w - 10.0 };
                let r = Rect::new(left, shown.y + 10.0, w, 24.0);
                self.flyout(g, r, 6.0);
                g.text(name, Font::Caption, r, Align::Center, self.theme.text());
            }
        }
    }

    /// How thick a line would be, or how much would be erased.
    fn edit_pointer(&self, g: &Gfx) {
        let over = self.hover == Some(Id::Canvas) && self.menu.is_none() && !self.layout.blocked();
        let Some(at) = self.mouse.filter(|_| over) else { return };
        if let EditCursor::Hidden = self.edit_cursor()
            && let Some(width) = self.edit_pen()
        {
            self.pen_at(g, at, width);
        }
    }

    fn pill(&self, g: &Gfx, text: &str, middle: Point) {
        let w = g.text_width(text, Font::Body) + 28.0;
        let r = Rect::new(middle.0 - w / 2.0, middle.1 - 17.0, w, 34.0);
        self.flyout(g, r, 9.0);
        g.text(text, Font::Body, r, Align::Center, self.theme.text());
    }

    /// Until one has done it once.
    fn hint(&self, g: &Gfx, e: &Editor) {
        let c = self.layout.canvas;
        let hint = self.s.hint_hide;
        let new = e.room == Room::Hide && e.recipe.hidden.is_empty();
        let idle = self.drag_of_editor().is_none() && e.curtain.is_none() && e.busy.is_none();
        if new && idle && g.text_width(hint, Font::Body) + 40.0 < c.w {
            self.pill(g, hint, (c.center().0, c.y + 34.0));
        }
    }

    // ---- What one can do ----

    /// The buttons make room for the name of the one that is on, whose mark glides from
    /// one to the next. All of it moves by this much to its place.
    fn rooms(&self, g: &Gfx, e: &Editor, plate: Rect, by: f32) {
        let (t, motion) = (&self.theme, &self.flow.motion);
        let (middle, y) = (plate.center().0, plate.center().1);
        let w = motion.follow(Key::Wide(Id::Canvas), plate.w, SMOOTH);
        let place = |id: Id, r: Rect| {
            let x = motion.follow(Key::Place(id), r.x - middle, SMOOTH) + middle + by;
            Rect { x, w: motion.follow(Key::Wide(id), r.w, SMOOTH), ..r }
        };
        self.plate(g, Rect { x: middle + by - w / 2.0, w, ..plate }, 0.0);
        if let Some(r) = self.layout.rect(Id::Room(e.room)) {
            let r = Rect { x: r.x + by, ..r }.inset(2.0);
            self.mark(g, Marked::Room, r, false, middle + by);
        }
        for room in Room::ALL {
            let id = Id::Room(room);
            let Some(r) = self.layout.rect(id).map(|r| place(id, r)) else { continue };
            let part = self.near(id, e.room == room);
            g.fill(r.inset(2.0), STATE_RADIUS, t.ink(0.08 * self.glow_of(id) * (1.0 - part)));
            let c = blend(t.text(), t.accent(1.0), part);
            let icon = Rect::new(r.x + 8.0, r.y, 24.0, r.h);
            self.live(g, id, icon, || g.symbol(Self::room_symbol(room), SYMBOL, icon, c));
            if part > 0.02 && r.w > 46.0 {
                let label = Rect::new(r.x + 38.0, r.y, r.w - 38.0, r.h);
                let name = Rect { w: label.w + 200.0, ..label };
                let c = Color { a: c.a * part * part, ..c };
                g.clipped(label, 0.0, || {
                    g.text(self.room_name(room), Font::Body, name, Align::Left, c);
                });
            }
        }
        let line = self.layout.lines.iter().find(|r| plate.contains(r.center().0, y));
        if let Some(line) = line {
            self.dividers(g, &[place(Id::Ruler, *line)]);
        }
        if let Some(r) = self.layout.rect(Id::Compare).map(|r| place(Id::Compare, r)) {
            let c = self.button(g, Id::Compare, r, e.curtain.is_some());
            self.live(g, Id::Compare, r, || g.symbol(Symbol::Compare, SYMBOL, r, c));
        }
    }

    fn room_symbol(room: Room) -> Symbol {
        match room {
            Room::Crop => Symbol::Crop,
            Room::Light => Symbol::Light,
            Room::Color => Symbol::Color,
            Room::Look => Symbol::Looks,
            Room::Draw => Symbol::Draw,
            Room::Erase => Symbol::Eraser,
            Room::Behind => Symbol::Behind,
            Room::Hide => Symbol::Hide,
        }
    }

    fn control(&self, g: &Gfx, e: &Editor, id: Id, c: Control) {
        let (Some(r), t) = (self.layout.rect(id), &self.theme) else { return };
        let chosen = self.is_picked(c);
        let glow = self.glow_of(id);
        if let Control::Ink(n) | Control::Fill(n) = c {
            let [red, green, blue] = INKS[usize::from(n)];
            let (at, radius) = (r.center(), 9.5 + 1.2 * glow);
            g.circle(at, radius, t.ink(0.28));
            g.circle(at, radius - 1.0, rgba(red, green, blue, 1.0));
            let on = self.on_part(id, chosen);
            if on > 0.0 {
                g.ring(at, 10.0 + 2.8 * on, 1.8, t.accent(on));
            }
            return;
        }
        let name = self.control_name(c);
        if let Control::Look(look) = c {
            return self.look_tile(g, e, id, r, look, &name, chosen);
        }
        let ink = self.button_in(g, id, r.inset(3.0), chosen, inner(CARD_RADIUS, 3.0));
        let value = match c {
            Control::Dial(d) => Some(e.recipe.dial(d)),
            Control::Angle => Some(e.recipe.geometry.angle / 45.0),
            Control::Borrow if e.recipe.borrowed.is_some() => Some(e.recipe.borrowed_strength),
            _ => None,
        };
        // A number or an icon, and its name below, like the settings of a camera.
        let above = Rect::new(r.x, r.y + 9.0, r.w, 22.0);
        match value {
            Some(v) => {
                let number = match c {
                    Control::Angle => format!("{}°", self.s.number(f64::from(v.abs() * 45.0), 1)),
                    _ => format!("{}", (v.abs() * 100.0).round()),
                };
                let sign = match v {
                    v if v < -0.004 => "−",
                    v if v > 0.004 && c != Control::Borrow => "+",
                    _ => "",
                };
                let shade = if chosen || v != 0.0 { ink } else { t.dim() };
                let number = format!("{sign}{number}");
                g.text(&number, Font::Strong, above, Align::Center, shade);
                let track = Rect::new(r.center().0 - 15.0, r.bottom() - 10.0, 30.0, 2.0);
                g.fill(track, 1.0, t.ink(0.12));
                let from: f32 = if c == Control::Borrow { 0.0 } else { 0.5 };
                let v = self.level(id, v);
                let to = if from > 0.0 { 0.5 + v / 2.0 } else { v };
                let (x, w) = (track.x + from.min(to) * track.w, (to - from).abs() * track.w);
                g.fill(Rect { x, w, ..track }, 1.0, t.accent(1.0));
            }
            None => {
                let symbol = match c {
                    Control::Turn => Symbol::Rotate,
                    Control::Flip => Symbol::Flip,
                    Control::Aspect => Symbol::Aspect,
                    Control::Reset => Symbol::Reset,
                    Control::Auto => Symbol::Auto,
                    Control::Borrow => Symbol::FolderPictures,
                    Control::Pen(Tool::Marker) => Symbol::Marker,
                    Control::Pen(Tool::Eraser) | Control::Rub => Symbol::Eraser,
                    Control::Pen(_) => Symbol::Brush,
                    Control::Network => Symbol::FolderDownloads,
                    Control::Keep => Symbol::Behind,
                    Control::Blur | Control::Cover(Cover::Blur) => Symbol::Blur,
                    Control::Remove => Symbol::Delete,
                    Control::Cover(Cover::Black) => Symbol::Black,
                    Control::Cover(_) => Symbol::Blocks,
                    Control::Find(Subject::Faces) => Symbol::Face,
                    _ => Symbol::ScanText,
                };
                self.live(g, id, above, || g.symbol(symbol, 20.0, above, ink));
            }
        }
        let label = Rect::new(r.x + 2.0, r.y + 32.0, r.w - 4.0, 18.0);
        g.text(&name, Font::Caption, label, Align::Center, if chosen { ink } else { t.dim() });
    }

    /// Glides there, unless one holds the scale.
    fn level(&self, id: Id, to: f32) -> f32 {
        match self.drag_of_editor() {
            Some(Hold::Ruler { .. }) => self.flow.motion.set(Key::Level(id), to),
            _ => self.flow.motion.follow(Key::Level(id), to, SMOOTH),
        }
    }

    /// Like the pictures of the filmstrip.
    #[allow(clippy::too_many_arguments)]
    fn look_tile(
        &self,
        g: &Gfx,
        e: &Editor,
        id: Id,
        r: Rect,
        look: Look,
        name: &str,
        chosen: bool,
    ) {
        let t = &self.theme;
        let picture = Rect::new(r.x + 5.0, r.y + 2.0, r.w - 10.0, r.h - 22.0);
        let n = Look::ALL.iter().position(|l| *l == look).unwrap_or(0);
        let on = self.on_part(id, chosen);
        g.fill(picture, 5.0, t.ink(0.07));
        if let Some(texture) = e.looks.get(n) {
            g.picture_tile(&texture.bitmap, picture, 5.0);
        }
        let glow = self.glow_of(id);
        let ring = picture.inset(-2.5 * on.max(glow));
        g.stroke(ring, 7.0, 2.0, t.ink(0.75 * glow * (1.0 - on)));
        g.stroke(ring, 7.0, 2.0, t.accent(on));
        let label = Rect::new(r.x, r.bottom() - 17.0, r.w, 17.0);
        let c = if chosen { t.accent(1.0) } else { t.dim() };
        g.text(name, Font::Caption, label, Align::Center, c);
    }

    /// The scale that is turned below a mark, like the ring of a lens.
    fn ruler(&self, g: &Gfx, e: &Editor) {
        let (Some(r), Some(mut scale)) = (self.layout.rect(Id::Ruler), self.scale_now()) else {
            return;
        };
        scale.value = match self.drag_of_editor() {
            Some(Hold::Ruler { .. }) => self.flow.motion.set(Key::Scale(e.room), scale.value),
            _ => self.flow.motion.follow(Key::Scale(e.room), scale.value, SMOOTH),
        };
        let t = &self.theme;
        let part = (scale.value - scale.from) / (scale.to - scale.from).max(0.001);
        self.note_track(Id::Ruler, r, part.clamp(0.0, 1.0));
        let half = r.w / 2.0;
        // This far from the mark and as long as `size`.
        let line = |d: f32, size: f32, wide: f32, c: Color| {
            let at = Rect::new(r.x + half + d - wide / 2.0, r.bottom() - size, wide, size);
            g.fill(at, wide / 2.0, c);
        };
        let fine = if scale.unit > 10.0 { 0.5 } else { 2.0 };
        let (first, last) = ((scale.from / fine).round() as i32, (scale.to / fine).round() as i32);
        let (low, high) = (scale.value.min(scale.rest), scale.value.max(scale.rest));
        let changed = high - low > 0.01;
        for i in first..=last {
            let v = i as f32 * fine;
            let d = (v - scale.value) * scale.unit;
            if d.abs() > half {
                continue;
            }
            let fade = (1.0 - (d.abs() / half).powi(3)).clamp(0.0, 1.0);
            let near = (-(d / 26.0) * (d / 26.0)).exp();
            let major = i % 10 == 0;
            let size = if major { 10.0 } else { 6.0 } + 5.0 * near;
            let inside = changed && v >= low && v <= high;
            let c = match (inside, major) {
                (true, _) => t.accent(0.80 * fade),
                (_, true) => t.ink(0.50 * fade),
                _ => t.ink(0.24 * fade),
            };
            line(d, size, 1.5, c);
        }
        let rest = (scale.rest - scale.value) * scale.unit;
        if changed && rest.abs() < half - 4.0 {
            g.circle((r.x + half + rest, r.bottom() - 21.0), 1.8, t.ink(0.5));
        }
        line(0.0, 19.0, 3.0, t.accent(1.0));
        let label = Rect::new(r.x + half - 40.0, r.y, 80.0, 18.0);
        g.text(&scale.text, Font::Digits, label, Align::Center, t.text());
    }

    fn offer_card(&self, g: &Gfx) {
        let words = self.layout.edit.as_ref().and_then(|l| l.offer);
        let (Some(r), Some(brain)) = (words, self.missing()) else { return };
        let (t, s) = (&self.theme, self.s);
        let (title, note) = match brain {
            Brain::Eraser => (s.offer_eraser, s.offer_eraser_note),
            _ => (s.offer_cutter, s.offer_cutter_note),
        };
        // With the buttons beside it, it begins with an icon.
        let beside = self.layout.rect(Id::Get).is_some_and(|b| b.x >= r.right());
        let (align, mut left) = (if beside { Align::Left } else { Align::Center }, r.x);
        if beside {
            let tile = Rect::new(r.x, r.center().1 - 22.0, 44.0, 44.0);
            g.fill(tile, 9.0, t.accent(0.15));
            let symbol = match brain {
                Brain::Eraser => Symbol::Eraser,
                _ => Symbol::Behind,
            };
            g.symbol(symbol, 24.0, tile, t.accent(1.0));
            left = tile.right() + 14.0;
        }
        let width = r.right() - left;
        let lines = wrapped(g, note, Font::Caption, width - 4.0);
        let high = 22.0 + 17.0 * lines.len() as f32;
        let mut y = r.y + ((r.h - high) / 2.0).max(0.0);
        g.text(title, Font::Strong, Rect::new(left, y, width, 20.0), align, t.text());
        y += 22.0;
        for line in lines {
            g.text(&line, Font::Caption, Rect::new(left, y, width, 17.0), align, t.dim());
            y += 17.0;
        }
        if let Some(r) = self.layout.rect(Id::Get) {
            let going = self.is_getting(brain);
            if going {
                self.plate(g, r, 0.0);
                g.text(s.getting, Font::Body, r, Align::Center, t.dim());
            } else {
                self.main_button(g, Id::Get, &self.get_label(brain));
            }
        }
        if let Some(r) = self.layout.rect(Id::Later) {
            self.plate(g, r, self.glow_of(Id::Later));
            g.text(s.without_network, Font::Body, r, Align::Center, t.text());
        }
    }

    // ---- Beside the picture ----

    fn histogram(&self, g: &Gfx, e: &Editor, r: Rect) {
        let (t, s) = (&self.theme, self.s);
        self.block(g, r);
        let line = |y: f32, h: f32| Rect::new(r.x + 13.0, r.y + y, r.w - 26.0, h);
        g.text(s.chart_colors, Font::Strong, line(6.0, 20.0), Align::Left, t.text());
        g.text(s.chart_colors_note, Font::Caption, line(25.0, 18.0), Align::Left, t.dim());
        if let Some(tones) = &e.tones {
            self.tones_of(g, line(50.0, 52.0), tones);
        }
    }

    fn history(&self, g: &Gfx, e: &Editor, l: &EditLayout) {
        let t = &self.theme;
        let head = l.past_head.inset_xy(2.0, 0.0);
        g.text(self.s.history, Font::Caption, head, Align::Left, t.dim());
        let h = self.flow.motion.follow(Key::Wide(Id::EditPanel), l.past.h, SMOOTH);
        self.block(g, Rect { h, ..l.past });
        let current = self.layout.rect(Id::Past(e.step as u8));
        if let Some(r) = current {
            self.mark(g, Marked::Step, r.inset(3.0), true, l.past.y);
        }
        for (n, step) in e.steps.iter().enumerate() {
            let id = Id::Past(n as u8);
            let Some(r) = self.layout.rect(id) else { continue };
            if r.y > l.past.y + 1.0 {
                g.fill(Rect::new(r.x + 13.0, r.y, r.w - 26.0, 1.0), 0.0, t.faint());
            }
            let now = n == e.step;
            let shown = self.flow.motion.from(Key::Near(id), 0.0, 1.0, SMOOTH).clamp(0.0, 1.0);
            let on = self.on_part(id, now);
            let glow = self.glow_of(id) * (1.0 - on);
            g.fill(r.inset(3.0), STATE_RADIUS, t.ink(0.08 * glow));
            let c = blend(t.text(), t.accent(1.0), on);
            // A new one comes in from the side.
            let r = Rect { x: r.x + 18.0 * (1.0 - shown), ..r };
            // What was taken back can still be had again.
            let (c, dim) = match n > e.step {
                true => (t.ink(0.36), t.ink(0.30)),
                false => (c, if now { c } else { t.dim() }),
            };
            let [c, dim] = [c, dim].map(|c| Color { a: c.a * shown, ..c });
            let symbol = step.room.map_or(Symbol::Filmstrip, Self::room_symbol);
            g.symbol(symbol, SYMBOL, Rect::new(r.x + 9.0, r.y, 28.0, r.h), c);
            let row = Rect::new(r.x + 46.0, r.y, r.w - 59.0, r.h);
            // The name counts; of what belongs to it, there is as much as fits.
            let room = row.w - g.text_width(&step.name, Font::Strong) - 12.0;
            let value = self.cut_to(g, &step.value, Font::Digits, room);
            g.text(&value, Font::Digits, row, Align::Right, dim);
            let name = self.cut_to(g, &step.name, Font::Strong, row.w);
            g.text(&name, Font::Strong, row, Align::Left, c);
        }
    }

    /// As much of a text as fits.
    pub(super) fn cut_to(&self, g: &Gfx, text: &str, font: Font, width: f32) -> String {
        if g.text_width(text, font) <= width {
            return text.to_owned();
        }
        let mut short = text.to_owned();
        while short.pop().is_some() {
            let all = format!("{}…", short.trim_end());
            if g.text_width(&all, font) <= width {
                return if short.is_empty() { String::new() } else { all };
            }
        }
        String::new()
    }

    // ---- Everywhere ----

    /// Tells how far a download is, or how it ended.
    pub(super) fn notice_card(&self, g: &Gfx) {
        let (Some(r), Some(n)) = (self.layout.rect(Id::Notice), self.notice()) else { return };
        let part = self.flow.motion.from(Key::Card(Card::Notice), 0.0, 1.0, LIVELY);
        // From above, where all messages come from.
        let down = Matrix3x2::translation(0.0, -46.0 * (1.0 - part));
        self.blended(g, r.inset(-52.0), between(part, 0.0, 0.7), || {
            g.within(&down, || self.notice_in(g, r, n));
        });
        self.keep_card(g, Card::Notice, r, BAR_RADIUS, None);
    }

    fn notice_in(&self, g: &Gfx, r: Rect, n: Notice) {
        let Notice { title, detail, part, ended, symbol, button, .. } = n;
        let t = &self.theme;
        g.halo(r, BAR_RADIUS, 22.0, if t.dark { 0.16 } else { 0.05 });
        self.flyout(g, r, BAR_RADIUS);
        let icon = Rect::new(r.x + 10.0, r.y, 26.0, r.h);
        let failed = ended == Some(false);
        let c = if failed { rgba(0.90, 0.36, 0.32, 1.0) } else { t.accent(1.0) };
        g.symbol(symbol, 20.0, icon, c);
        let right = match self.layout.rect(Id::Renew) {
            Some(b) => r.right() - b.x + 10.0,
            None if ended.is_none() => 48.0,
            None => 14.0,
        };
        let line = |y: f32, h: f32| Rect::new(r.x + 46.0, r.y + y, r.w - 46.0 - right, h);
        let up = if part.is_some() { 0.0 } else { 4.0 };
        g.clipped(r.inset(1.0), 0.0, || {
            g.text(&title, Font::Strong, line(7.0 + up, 20.0), Align::Left, t.text());
            g.text(&detail, Font::Caption, line(27.0 + up, 17.0), Align::Left, t.dim());
        });
        if let Some(part) = part {
            let bar = Rect::new(r.x + 46.0, r.bottom() - 13.0, r.w - 62.0, 4.0);
            g.fill(bar, 2.0, t.ink(0.13));
            let w = (bar.w * part.clamp(0.0, 1.0)).max(4.0);
            g.fill(Rect { w, ..bar }, 2.0, t.accent(1.0));
        }
        if ended.is_some() {
            self.countdown(g, r, BAR_RADIUS, self.news_left());
        }
        if let Some(name) = button {
            self.main_button(g, Id::Renew, name);
        }
        self.icon_button(g, Id::NoticeStop, Symbol::Close, false);
    }
}
