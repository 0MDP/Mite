//! Draws the application state. Reads everything, changes nothing.

mod atlas;
mod editor;
mod flow;
mod miniature;
mod prefs;
mod printing;
mod text;
mod welcome;

use windows::Win32::Graphics::Direct2D::{
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, ID2D1Bitmap, ID2D1Bitmap1,
};
use windows::core::Interface;
use windows_numerics::Matrix3x2;

use crate::app::flow::{Card, Key, Marked, between_rects};
use crate::app::parts::What;
use crate::app::{
    About, Action, App, Block, Export, FINDERS, INFO_TOP, INKS, Info, MAP_CREDIT, Menu, MenuItem,
    NETWORKS, PERCENTS, Panel, Question, TRAIL, TextScan, Trail, model_rows, rainbow, shortened,
    small_side_part,
};
use crate::catalog::{Heading, Only, Place};
use crate::decode::Tones;
use crate::drawing::Tool;
use crate::export::Format;
use crate::fetch::Brain;
use crate::field::Field;
use crate::folder::{self, Kind};
use crate::gallery::{PAD, STUCK, TickKind};
use crate::gfx::{Align, Color, Font, Gfx, Icon, SOFT_REACH, Shade, Symbol, rect_f, rgba};
use crate::meaning::Pace;
use crate::motion::{LIVELY, QUICK, SMOOTH, between, mix};
use crate::ocr::Slab;
use crate::people::Person;
use crate::rescue::Harm;
use crate::seeker::Scan;
use crate::settings::{
    Backdrop, Bars, FACES, Language, Motion, Repeat, SCALES, SLIDES, Scheme, TEXT_SCALES, Updates,
};
use crate::sound::{self, BANDS};
use crate::ui::{self, Choice, Dialog, Extra, Id, Rect, Tab};
use crate::{shell, view};

/// How much of the picture of a ticked box the box takes, and how round it is.
const TICK_BOX: f32 = 0.75;
const TICK_ROUND: f32 = 0.17;

/// From this zoom on, single pixels are what one wants to look at.
const PIXEL_ZOOM: f32 = 6.0;
const CARD_RADIUS: f32 = 8.0;
/// Corners of the pictures in the gallery.
const TILE_RADIUS: f32 = 4.0;
/// Of the bars that float on the picture, and of notices.
const BAR_RADIUS: f32 = 11.0;
/// Corners of the picture itself: just enough to be noticed.
const PHOTO_RADIUS: f32 = 6.0;
/// Corners of the plates below groups of buttons.
const PLATE_RADIUS: f32 = 8.0;
/// Of what lights up on a plate, 4 pixels from its edge.
const STATE_RADIUS: f32 = inner(PLATE_RADIUS, 4.0);

/// Corners of what lies in something round, this far from its edge. With the same
/// middle for both, the gap looks tighter in the corners than along the sides,
/// so these are a little rounder.
const fn inner(radius: f32, gap: f32) -> f32 {
    radius - gap / 2.0
}

/// Our own icons, in the title bar and on the round buttons.
const SYMBOL: f32 = 18.0;
/// How far the shadow behind the picture reaches.
const SHADOW: f32 = 72.0;
/// Width of the ends of the filmstrip, where the pictures turn to glass and
/// that to nothing.
const FILM_FADE: f32 = 150.0;
/// How small the marks on small pictures become.
const BADGE_LEAST: f32 = 0.68;
/// Height of the soft edges where the pictures of the gallery are cut off.
const GALLERY_FADE: f32 = 22.0;

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub accent: [f32; 3],
    /// Whether DWM paints Mica behind the window.
    pub mica: bool,
}

impl Theme {
    /// Black on light, white on dark, with the given opacity.
    fn ink(&self, a: f32) -> Color {
        let v = if self.dark { 1.0 } else { 0.0 };
        rgba(v, v, v, a)
    }
    /// The other way round: to set something off from what is below.
    fn contrary(&self, a: f32) -> Color {
        let v = if self.dark { 0.0 } else { 1.0 };
        rgba(v, v, v, a)
    }
    fn text(&self) -> Color {
        self.ink(if self.dark { 0.95 } else { 0.89 })
    }
    fn dim(&self) -> Color {
        self.ink(if self.dark { 0.62 } else { 0.60 })
    }
    fn faint(&self) -> Color {
        self.ink(if self.dark { 0.10 } else { 0.09 })
    }
    fn card(&self) -> Color {
        if self.dark { rgba(0.0, 0.0, 0.0, 0.22) } else { rgba(1.0, 1.0, 1.0, 0.55) }
    }
    fn flyout(&self) -> Color {
        // Lets through enough to be tinted by what is below, but not so much
        // that text on it would become hard to read.
        if self.dark { rgba(0.115, 0.115, 0.12, 0.73) } else { rgba(0.98, 0.98, 0.98, 0.70) }
    }
    fn background(&self) -> Color {
        let v = if self.dark { 0.125 } else { 0.953 };
        rgba(v, v, v, 1.0)
    }
    /// Shadow behind the picture: barely there, but it lifts the picture off
    /// the window without a frame. Next to a bright edge (0 to 1) the eye needs
    /// much more of it to notice any.
    fn shadow(&self, edge: f32) -> Color {
        let k = ((edge - 0.45) / 0.45).clamp(0.0, 1.0);
        let (least, most) = if self.dark { (0.30, 0.60) } else { (0.10, 0.26) };
        rgba(0.0, 0.0, 0.0, least + (most - least) * k)
    }
    /// What sets a picture in the gallery apart from the window, depending on
    /// how bright its edges are: a shadow, or a glow behind what is as dark as
    /// the window itself.
    fn tile_shade(&self, edge: f32) -> Shade {
        if self.dark {
            let k = Self::darkness(edge);
            Shade { black: 0.36 * (1.0 - k), white: 0.13 * k }
        } else {
            let k = ((edge - 0.6) / 0.3).clamp(0.0, 1.0);
            Shade { black: 0.11 + 0.09 * k, white: 0.0 }
        }
    }
    /// A fine line around pictures that would run into the window otherwise.
    fn tile_line(&self, edge: f32) -> Color {
        let k =
            if self.dark { Self::darkness(edge) } else { ((edge - 0.75) / 0.2).clamp(0.0, 1.0) };
        self.ink(0.11 * k)
    }
    /// 1 for edges like those of a dark window, 0 if they stand out from it.
    fn darkness(edge: f32) -> f32 {
        ((0.36 - edge) / 0.2).clamp(0.0, 1.0)
    }
    fn accent(&self, a: f32) -> Color {
        let [r, g, b] = self.accent;
        rgba(r, g, b, a)
    }
}

impl App {
    pub fn paint(&self, g: &Gfx) {
        g.transform(&Matrix3x2::identity());
        self.forget_drawn();
        self.view(g);
        if let Some(past) = &self.flow.past {
            self.past_view(g, past);
        }
        // The picture has not flown over these: they lie on it.
        if let Some(part) = self.flying_in() {
            let whole = Rect::new(0.0, 0.0, self.width(), self.height());
            self.blended(g, whole, part, || self.on_picture(g));
        }
        self.focus_ring(g);
        self.ghosts(g);
    }

    /// Around what the keyboard has got to.
    fn focus_ring(&self, g: &Gfx) {
        let Some(what) = self.focus.filter(|_| self.menu.is_none()) else { return };
        let (r, id) = match what {
            What::Button(id) => (self.layout.rect(id), Some(id)),
            _ => (self.parts().into_iter().find(|p| p.what == what).map(|p| p.rect), None),
        };
        let Some(r) = r else { return };
        let area = self.layout.settings.filter(|_| id.is_some_and(ui::is_setting));
        let area = area.unwrap_or(Rect::new(0.0, 0.0, self.width(), self.height()));
        g.clipped(area, 0.0, || {
            // Dark and light: seen on any picture.
            g.stroke(r.inset(-0.5), STATE_RADIUS + 1.0, 4.0, self.theme.contrary(0.55));
            g.stroke(r.inset(-0.5), STATE_RADIUS + 1.0, 2.0, self.theme.accent(1.0));
        });
    }

    fn view(&self, g: &Gfx) {
        let t = &self.theme;
        if self.fullscreen {
            g.clear(rgba(0.0, 0.0, 0.0, 1.0));
            self.canvas(g);
            if self.flying_in().is_none() {
                self.on_picture(g);
            }
        } else if self.welcome.is_some() {
            g.clear(if t.mica { rgba(0.0, 0.0, 0.0, 0.0) } else { t.background() });
            self.welcome_window(g);
        } else if self.prefs.is_some() {
            g.clear(if t.mica { rgba(0.0, 0.0, 0.0, 0.0) } else { t.background() });
            self.prefs_window(g);
        } else if self.editor.is_some() {
            g.clear(if t.mica { rgba(0.0, 0.0, 0.0, 0.0) } else { t.background() });
            self.editor(g);
        } else {
            g.clear(if t.mica { rgba(0.0, 0.0, 0.0, 0.0) } else { t.background() });
            if self.browsing {
                let aside = self.aside();
                let below = Rect::new(0.0, self.layout.header.y, self.width(), self.height());
                let empty = (aside != 0.0).then(|| g.snapshot(below).ok()).flatten();
                // Not cut off where the pictures are: that would show an edge.
                if self.shades {
                    let all = self.gallery_shades();
                    match self.gallery.band() {
                        Some(b) => {
                            let (w, h) = (self.width(), self.height());
                            let below = Rect::new(0.0, b.bottom(), w, h - b.bottom());
                            g.clipped(below, 0.0, || g.soft_shades(&all));
                        }
                        None => g.soft_shades(&all),
                    }
                }
                if self.is_mapped() {
                    self.atlas_view(g);
                } else {
                    self.gallery_view(g);
                }
                self.timeline(g);
                // Everything is still on its way to where it is beside the timeline.
                if let Some((empty, now)) = empty.zip(g.snapshot(below).ok()) {
                    g.mix_moved(&empty, &now, (aside, 0.0), 1.0);
                }
                self.gallery_bar(g);
                self.gallery_header(g);
                self.time_bubble(g);
                self.panel(g);
                self.notice_card(g);
                self.question_window(g);
                self.toast(g);
                if let Some(m) = &self.menu {
                    self.menu(g, m);
                }
                return self.tooltip(g);
            }
            // May reach below the bars; ending at them would show an edge.
            if self.shades {
                self.picture_shadow(g);
            }
            self.title_bar(g);
            self.canvas(g);
            self.film(g);
            self.panel(g);
            self.status_bar(g);
            if self.flying_in().is_none() {
                self.on_picture(g);
            }
        }
        self.notice_card(g);
        self.export_window(g);
        self.printing_window(g);
        self.question_window(g);
        self.toast(g);
        if let Some(m) = &self.menu {
            self.menu(g, m);
        }
        self.tooltip(g);
    }

    /// What lies on the picture.
    fn on_picture(&self, g: &Gfx) {
        if !self.fullscreen || self.controls {
            self.side_buttons(g);
        }
        if self.fullscreen && self.controls {
            self.fullscreen_bar(g);
        }
        if self.fullscreen || self.layout.tray.is_none() {
            self.video_bar(g);
        }
        if !self.fullscreen {
            self.tray(g);
        }
        self.board(g);
    }

    fn glow_of(&self, id: Id) -> f32 {
        self.glow.get(&id).copied().unwrap_or(0.0)
    }

    /// Background of a button; returns the colour for what goes on it.
    fn button(&self, g: &Gfx, id: Id, r: Rect, on: bool) -> Color {
        self.button_in(g, id, r.inset(2.0), on, STATE_RADIUS)
    }

    /// What tells the state of a button lies in this place, with room around it.
    fn button_in(&self, g: &Gfx, id: Id, r: Rect, on: bool, radius: f32) -> Color {
        let t = &self.theme;
        let part = self.on_part(id, on);
        if part > 0.0 {
            g.fill(r, radius, t.accent(0.20 * part));
        }
        let ink = |a: f32| blend(t.ink(a), t.accent(a), part);
        let open = self.menu.as_ref().is_some_and(|m| m.owner == id);
        let pressed = self.pressed == Some(id) && self.hover == Some(id);
        let glow = self.glow_of(id).max(if open { 1.0 } else { 0.0 });
        let a = 0.08 * glow + if pressed { 0.03 } else { 0.0 };
        if a > 0.0 {
            g.fill(r, radius, ink(a));
        }
        // A press spreads from the pointer.
        if let Some((_, (x, y), spread)) = self.ripple.filter(|(of, ..)| *of == id) {
            let far = (r.w + (x - r.center().0).abs()).hypot(r.h);
            let wide = far * (1.0 - (1.0 - spread).powi(3));
            g.clipped(r, radius, || g.circle((x, y), wide, ink(0.12 * (1.0 - spread))));
        }
        blend(t.text(), t.accent(1.0), part)
    }

    fn icon_button(&self, g: &Gfx, id: Id, icon: impl Into<Icon>, on: bool) {
        if let Some(r) = self.layout.rect(id) {
            let c = self.button(g, id, r, on);
            self.live(g, id, r, || self.any_icon(g, icon.into(), r, c));
        }
    }

    fn any_icon(&self, g: &Gfx, icon: Icon, r: Rect, c: Color) {
        match icon {
            Icon::Font(icon) => g.icon(icon, Font::Icon, r, c),
            Icon::Drawn(symbol) => g.symbol(symbol, SYMBOL, r, c),
            Icon::Letter(s) => g.text(s, Font::Strong, r, Align::Center, c),
        }
    }

    fn play_button(&self, g: &Gfx, id: Id, playing: bool) {
        self.icon_button(g, id, if playing { Symbol::Pause } else { Symbol::Play }, false);
    }

    /// Leads to the gallery, or to every picture.
    fn home_button(&self, g: &Gfx, id: Id) {
        if let Some(r) = self.layout.rect(id) {
            let c = self.button(g, id, r, false);
            self.live(g, id, r, || g.symbol(Symbol::Home, 21.0, r, c));
        }
    }

    // ---- Bars ----

    /// Holds buttons that belong together, or a field.
    fn plate(&self, g: &Gfx, r: Rect, glow: f32) {
        g.fill(r, PLATE_RADIUS, self.theme.ink(0.05 + 0.025 * glow));
        g.stroke(r, PLATE_RADIUS, 1.0, self.theme.ink(0.08));
    }

    fn islands(&self, g: &Gfx) {
        // What is below the edited picture moves on its own.
        let rooms = self.layout.edit.as_ref().map(|e| e.rooms);
        for r in self.layout.islands.iter().filter(|r| Some(**r) != rooms) {
            self.plate(g, *r, 0.0);
        }
        for r in &self.layout.lines {
            let ((x, y), rooms) = (r.center(), rooms.unwrap_or_default());
            if !rooms.contains(x, y) {
                self.dividers(g, &[*r]);
            }
        }
    }

    fn dividers(&self, g: &Gfx, lines: &[Rect]) {
        for r in lines {
            g.fill(*r, 0.0, self.theme.ink(0.13));
        }
    }

    fn title_bar(&self, g: &Gfx) {
        self.islands(g);
        self.home_button(g, Id::Gallery);
        self.caption_buttons(g);
        self.title(g);
        self.facts(g);
        self.icon_button(g, Id::Bug, Symbol::Bug, false);
        self.busy(g);
        self.keep_button(g);
        if self.layout.tray.is_none() {
            self.tools(g);
        }
    }

    /// Something goes on in the background.
    fn busy(&self, g: &Gfx) {
        let (Some(r), t) = (self.layout.rect(Id::Busy), &self.theme) else { return };
        self.button(g, Id::Busy, r, false);
        let (at, radius) = (r.center(), 7.5);
        g.ring(at, radius, 2.0, t.ink(0.13));
        let point = |i: usize| {
            let a = (self.spin + i as f32 / 24.0 * 0.3) * std::f32::consts::TAU;
            (at.0 + radius * a.cos(), at.1 + radius * a.sin())
        };
        let points: Vec<_> = (0..=24).map(point).collect();
        g.arc(&points, 2.0, t.accent(1.0));
    }

    /// Saves what was drawn. Bright, because it is only there when it is needed.
    fn keep_button(&self, g: &Gfx) {
        let Some(plate) = self.layout.bright else { return };
        let ink = rgba(0.0, 0.0, 0.0, 0.90);
        // Takes on some of the colour of the window.
        g.fill(plate, PLATE_RADIUS, rgba(1.0, 1.0, 1.0, if self.theme.dark { 0.60 } else { 0.70 }));
        g.stroke(plate, PLATE_RADIUS, 1.0, self.theme.ink(0.16));
        for id in [Id::Keep, Id::KeepMenu] {
            let Some(r) = self.layout.rect(id) else { continue };
            let open = self.menu.as_ref().is_some_and(|m| m.owner == id);
            let glow = self.glow_of(id).max(if open { 1.0 } else { 0.0 });
            let radius = inner(PLATE_RADIUS, ui::PLATE);
            g.fill(r, radius, rgba(0.0, 0.0, 0.0, 0.09 * glow));
            match id {
                Id::Keep if self.layout.keep_label => {
                    g.symbol(Symbol::Save, SYMBOL, Rect::new(r.x + 8.0, r.y, 24.0, r.h), ink);
                    let label = Rect::new(r.x + 37.0, r.y, r.w - 41.0, r.h);
                    g.text(self.s.save, Font::Body, label, Align::Left, ink);
                }
                Id::Keep => g.symbol(Symbol::Save, SYMBOL, r, ink),
                _ => g.icon('\u{E70D}', Font::IconCaption, r, ink),
            }
        }
    }

    /// The tools for drawing in the corner of the picture, or what opens them.
    fn board(&self, g: &Gfx) {
        self.pen_ring(g);
        let Some(r) = self.layout.rect(Id::Draw) else { return };
        let plate = r.inset(-ui::PLATE);
        let Some(bar) = self.layout.board else {
            let part = self.near(Id::Draw, self.draw_visible());
            if part > 0.01 {
                self.blended(g, plate.inset(-14.0), part, || {
                    // Like the button in the status bar below it.
                    self.flyout(g, plate, PLATE_RADIUS);
                    self.icon_button(g, Id::Draw, Symbol::Draw, false);
                });
            }
            return;
        };
        // Unfolds from the button, sideways or upwards.
        let part = self.opened(Card::Board);
        let shown = between_rects(plate, bar, part);
        self.flyout(g, shown, PLATE_RADIUS);
        if part >= 0.995 {
            self.board_tools(g, r);
        } else {
            g.clipped(shown, PLATE_RADIUS, || {
                g.faint(bar, between(part, 0.15, 0.85), || self.board_tools(g, r));
            });
        }
        self.keep_card(g, Card::Board, bar, PLATE_RADIUS, Some(plate));
        self.board_extra(g);
    }

    fn board_tools(&self, g: &Gfx, r: Rect) {
        let t = &self.theme;
        self.dividers(g, &self.layout.board_lines);
        let c = self.button(g, Id::Draw, r, false);
        g.symbol(Symbol::Close, SYMBOL, r, c);
        for (tool, symbol) in [
            (Tool::Brush, Symbol::Brush),
            (Tool::Marker, Symbol::Marker),
            (Tool::Laser, Symbol::Laser),
            (Tool::Eraser, Symbol::Eraser),
        ] {
            self.icon_button(g, Id::Tool(tool), symbol, self.board.tool == tool);
        }
        let extra = self.board.extra;
        let on = |e| extra == Some(e);
        let id = Id::Extra(Extra::Thickness);
        self.icon_button(g, id, Symbol::Thickness, on(Extra::Thickness));
        let id = Id::Extra(Extra::Colors);
        self.icon_button(g, id, Symbol::Palette, on(Extra::Colors));
        if let Some(r) = self.layout.rect(id).filter(|_| self.board.tool != Tool::Eraser) {
            // The colour in use.
            let at = (r.right() - 9.0, r.bottom() - 8.0);
            let [red, green, blue] = self.board.ink();
            g.circle(at, 6.0, Color { a: 1.0, ..t.flyout() });
            g.circle(at, 4.6, t.ink(0.35));
            g.circle(at, 4.0, rgba(red, green, blue, 1.0));
        }
    }

    /// The thickness or the colours, on a card beside the tools.
    fn board_extra(&self, g: &Gfx) {
        let (Some(card), Some(extra)) = (self.layout.beside, self.board.extra) else { return };
        let part = self.opened(Card::Beside(extra));
        self.blended(g, card.inset(-16.0), part, || {
            g.scaled(0.93 + 0.07 * part, card.center(), || {
                self.flyout(g, card, BAR_RADIUS);
                match extra {
                    Extra::Thickness => self.thickness(g),
                    Extra::Colors => self.inks(g),
                }
            });
        });
        self.keep_card(g, Card::Beside(extra), card, BAR_RADIUS, None);
    }

    fn thickness(&self, g: &Gfx) {
        let Some(r) = self.layout.rect(Id::Thickness) else { return };
        let [red, green, blue] = self.board.ink();
        self.track(g, Id::Thickness, ui::thickness_track(r), self.board.width_at());
        // Not larger than there is room for; on the picture, the ring around the
        // pointer shows how large it really is.
        let (at, width) = ((r.right() - 74.0, r.center().1), self.board.width());
        let radius = 1.5 + 13.0 * self.board.width_at();
        if self.board.tool == Tool::Eraser {
            g.ring(at, radius, 1.4, self.theme.ink(0.7));
        } else {
            g.circle(at, radius, rgba(red, green, blue, self.board.tool.opacity()));
        }
        let number = self.s.number(width.into(), if width < 9.95 { 1 } else { 0 });
        let label = Rect::new(r.right() - 54.0, r.y, 44.0, r.h);
        g.text(&format!("{number} px"), Font::Digits, label, Align::Right, self.theme.dim());
    }

    fn inks(&self, g: &Gfx) {
        let t = &self.theme;
        let used = self.board.ink();
        for (n, [red, green, blue]) in INKS.into_iter().enumerate() {
            let id = Id::Ink(n as u8);
            let Some(r) = self.layout.rect(id) else { continue };
            let radius = 10.0 + 1.5 * self.glow_of(id);
            g.circle(r.center(), radius, t.ink(0.28));
            g.circle(r.center(), radius - 1.0, rgba(red, green, blue, 1.0));
            if used == [red, green, blue] {
                g.ring(r.center(), 13.2, 1.8, t.accent(1.0));
            }
        }
        if let Some(r) = self.layout.rect(Id::Hue) {
            let line = Rect::new(r.x, r.center().1 - 4.0, r.w, 8.0);
            let steps = line.w.ceil() as usize;
            g.clipped(line, 4.0, || {
                for i in 0..steps {
                    let [red, green, blue] = rainbow(i as f32 / steps as f32);
                    let piece = Rect::new(line.x + i as f32, line.y, 1.6, line.h);
                    g.fill(piece, 0.0, rgba(red, green, blue, 1.0));
                }
            });
        }
    }

    /// Shows how thick a line would be.
    fn pen_ring(&self, g: &Gfx) {
        if let Some(at) = self.mouse.filter(|_| self.pen_shown()) {
            self.pen_at(g, at, self.board.width());
        }
    }

    /// Takes the place of the pointer, so it must not get too small to be seen.
    fn pen_at(&self, g: &Gfx, at: (f32, f32), width: f32) {
        let r = (width / 2.0).max(3.0);
        g.ring(at, r + 0.7, 1.4, rgba(0.0, 0.0, 0.0, 0.45));
        g.ring(at, r, 1.2, rgba(1.0, 1.0, 1.0, 0.9));
    }

    /// What was drawn on the picture, and the light of the laser.
    fn drawing(&self, g: &Gfx, area: Rect) {
        let Some(place) = self.placement() else { return };
        let (strokes, board) = (self.strokes(), &self.board);
        if strokes.is_empty() && board.current.is_none() && board.laser.is_empty() {
            return;
        }
        g.clipped(area, 0.0, || {
            g.transform(&place);
            g.strokes(strokes, board.current.as_ref());
            g.transform(&Matrix3x2::identity());
        });
        let on_screen = |(x, y): (f32, f32)| {
            let m = &place;
            (x * m.m11 + y * m.m21 + m.m31, x * m.m12 + y * m.m22 + m.m32)
        };
        let [red, green, blue] = board.ink();
        let width = board.width();
        let left =
            |t: &Trail| 1.0 - (t.time.elapsed().as_secs_f32() / TRAIL.as_secs_f32()).min(1.0);
        for (glow, wide) in [(true, width * 2.6), (false, width)] {
            for pair in board.laser.windows(2).filter(|p| !p[1].first) {
                let k = left(&pair[1]);
                let c = if glow {
                    rgba(red, green, blue, 0.16 * k)
                } else {
                    // Almost white where it is hot.
                    let hot = |v: f32| v + (1.0 - v) * 0.35 * k;
                    rgba(hot(red), hot(green), hot(blue), k.sqrt())
                };
                let ends = [on_screen(pair[0].at), on_screen(pair[1].at)];
                g.lines(&ends, wide * (0.35 + 0.65 * k), c);
            }
        }
        if let Some(t) = board.laser.last() {
            let k = left(t);
            g.circle(on_screen(t.at), width * 0.8, rgba(red, green, blue, k));
        }
    }

    /// All buttons at once, on a bar that floats on the picture.
    fn tray(&self, g: &Gfx) {
        let Some(bar) = self.layout.tray.filter(|_| self.tray_visible()) else { return };
        let Some(toggle) = self.layout.rect(Id::TrayToggle) else { return };
        let t = &self.theme;
        if self.tray_hidden {
            // Only a hint, until one points at it.
            let near = self.glow_of(Id::TrayToggle);
            self.opened(Card::Handle);
            let back = Color { a: 0.36 + 0.30 * near, ..t.flyout() };
            g.fill(bar, 10.0, back);
            g.stroke(bar, 10.0, 1.0, t.ink(0.10));
            return g.icon('\u{E70E}', Font::IconCaption, bar, t.ink(0.75 + 0.2 * near));
        }
        let part = self.opened(Card::Tray);
        self.floating(g, bar, BAR_RADIUS, 26.0, part, || {
            self.flyout(g, bar, BAR_RADIUS);
            self.video_bar(g);
            self.dividers(g, &self.layout.tray_lines);
            self.tools(g);
            let c = self.button_in(g, Id::TrayToggle, toggle, false, 6.0);
            g.icon('\u{E70D}', Font::IconCaption, toggle, c);
        });
        self.keep_card(g, Card::Tray, bar, BAR_RADIUS, None);
    }

    /// What can be done with the picture, wherever the layout has put it.
    fn tools(&self, g: &Gfx) {
        let film = self.filmstrip && self.files.len() > 1;
        if let Some(r) = self.layout.rect(Id::Edit) {
            let c = self.button(g, Id::Edit, r, false);
            let icon = match self.layout.compact {
                true => r,
                false => Rect::new(r.x + 8.0, r.y, 24.0, r.h),
            };
            self.live(g, Id::Edit, icon, || g.symbol(Symbol::Edit, SYMBOL, icon, c));
            if !self.layout.compact {
                let label = Rect::new(r.x + 37.0, r.y, r.w - 41.0, r.h);
                g.text(self.s.edit, Font::Body, label, Align::Left, c);
            }
        }
        for (id, symbol, on) in [
            (Id::Rotate, Symbol::Rotate, false),
            (Id::Delete, Symbol::Delete, false),
            (Id::Print, Symbol::Print, false),
            (Id::Share, Symbol::Share, false),
            (Id::More, Symbol::More, false),
            (Id::OpenWith, Symbol::OpenWith, false),
            (Id::Filmstrip, Symbol::Filmstrip, film),
            (Id::Slideshow, Symbol::Slideshow, false),
            (Id::Cast, Symbol::Cast, self.tv.is_on()),
            (Id::Info, Symbol::Info, self.panel == Some(Panel::Info)),
            (Id::Ocr, Symbol::ScanText, self.panel == Some(Panel::Text)),
            (Id::ZoomOut, Symbol::ZoomOut, false),
            (Id::ZoomIn, Symbol::ZoomIn, false),
            (Id::Fullscreen, Symbol::Fullscreen, false),
        ] {
            self.icon_button(g, id, symbol, on);
        }
        self.zoom_controls(g);
    }

    /// A line as thin as the screen allows, across the whole window.
    fn hairline(&self, g: &Gfx, y: f32) {
        let y = (y * self.scale).round() / self.scale;
        let h = self.scale.floor().max(1.0) / self.scale;
        g.fill(Rect::new(0.0, y, self.width(), h), 0.0, self.theme.ink(0.085));
    }

    /// Title bar of the gallery: home, up, and the way to the folder.
    fn gallery_bar(&self, g: &Gfx) {
        let t = &self.theme;
        for r in self.layout.islands.iter().filter(|r| !self.holds_tabs(r)) {
            self.plate(g, *r, 0.0);
        }
        self.dividers(g, &self.layout.lines);
        self.home_button(g, Id::Home);
        self.icon_button(g, Id::Bug, Symbol::Bug, false);
        self.busy(g);
        self.icon_button(g, Id::More, Symbol::MoreVertical, false);
        if let Some(r) = self.layout.rect(Id::Up) {
            if self.crumbs.len() > 1 {
                self.icon_button(g, Id::Up, Symbol::Up, false);
            } else {
                g.symbol(Symbol::Up, SYMBOL, r, t.ink(0.25));
            }
        }
        let field = self.layout.path;
        self.plate(g, field, self.glow_of(Id::Path));
        if self.path.active {
            g.stroke(field, PLATE_RADIUS, 1.5, t.accent(0.9));
            let (area, moved) = self.path_area();
            self.typed_text(g, &self.path, area, moved, self.s.path_hint);
            return self.caption_buttons(g);
        }
        let arrow = Rect::new(field.right() - ui::PATH_ARROW, field.y + 1.0, 24.0, field.h);
        g.icon('\u{E70D}', Font::IconCaption, arrow, t.dim());
        let hidden = self.layout.hidden_crumbs;
        for (n, crumb) in self.crumbs.iter().enumerate() {
            let id = Id::Crumb(n as u8);
            let Some(r) = self.layout.rect(id) else { continue };
            if n + 1 > hidden.max(1) {
                let gap = Rect::new(r.x - ui::CRUMB_GAP, r.y + 1.0, ui::CRUMB_GAP, r.h);
                g.icon('\u{E76C}', Font::IconCaption, gap, t.ink(0.4));
            }
            let last = n + 1 == self.crumbs.len();
            let c = self.button_in(g, id, r.inset_xy(0.0, 4.0), false, STATE_RADIUS);
            let font = if last { Font::Strong } else { Font::Body };
            let c = if last { c } else { t.dim() };
            // Stands for all parts there is no room for.
            let label = if n + 1 == hidden { "…" } else { &crumb.label };
            g.text(label, font, r.inset_xy(4.0, 0.0), Align::Center, c);
        }
        self.caption_buttons(g);
    }

    /// Name and numbers of what is shown, and the choices about how.
    fn gallery_header(&self, g: &Gfx) {
        let (t, s) = (&self.theme, self.s);
        let head = self.layout.header;
        let person = self.person().map(|p| p.name.as_str());
        let name = match (&self.gallery.place, self.crumbs.last()) {
            _ if person.is_some_and(|name| !name.is_empty()) => person.unwrap_or_default(),
            _ if person.is_some() => s.nameless,
            _ if matches!(self.only, Only::Around(_)) => match &self.only {
                Only::Around(these) if !these.0.0.is_empty() => &these.0.0,
                _ => s.from_here,
            },
            (Place::Folder(_) | Place::Near(_) | Place::Tree(_), Some(c)) => c.label.as_str(),
            _ => s.gallery,
        };
        let aside = self.aside();
        let title = Rect::new(head.x + aside, head.y + 7.0, head.w, 40.0);
        g.text(name, Font::Headline, title, Align::Left, t.text());
        let (photos, videos, hidden) = self.counts;
        if self.gallery.loaded {
            let searching = !self.how.search.is_empty();
            let photos_name = if searching { s.found } else { s.count_photos };
            let photos = if searching { photos + videos } else { photos };
            let people = matches!(self.only, Only::People(_));
            let mut line = match people {
                true => format!("{}: {}", s.count_people, self.gallery.list.people.len()),
                false => format!("{photos_name}: {photos}"),
            };
            if self.only == Only::Map {
                line = format!("{}: {photos}", s.count_on_map);
                if self.gallery.list.placeless > 0 {
                    line += &format!(", {}: {}", s.count_placeless, self.gallery.list.placeless);
                }
            }
            if videos > 0 && !searching {
                line += &format!(", {}: {videos}", s.count_videos);
            }
            let everything = self.only == Only::Everything;
            let left_out = [(hidden, s.files), (self.gallery.list.hidden, s.folders)];
            let left_out = left_out.into_iter().filter(|(n, _)| *n > 0 && !searching && everything);
            let left_out: Vec<_> = left_out.map(|(n, forms)| s.count(n, forms)).collect();
            if !left_out.is_empty() {
                line +=
                    &format!(", {}: {}", s.count_hidden, left_out.join(&format!(" {} ", s.and)));
            }
            let Scan { left, all, .. } = self.unseen;
            let told = self.notice().is_some_and(|n| n.goes_on);
            if left > 0 && !told && (searching || people || self.search.active) {
                line += &format!(", {}: {} {} {all}", s.looked_at, all - left, s.of);
            }
            if self.chosen_count() > 0 {
                line += &format!(", {}: {}", s.chosen, self.chosen_count());
            }
            let r = Rect::new(title.x, head.y + 48.0, head.w, 22.0);
            g.text(&line, Font::Note, r, Align::Left, t.dim());
        }
        self.subfolders_switch(g);
        g.within(&Matrix3x2::translation(aside, 0.0), || {
            for r in self.layout.islands.iter().filter(|r| self.holds_tabs(r)) {
                self.plate(g, *r, 0.0);
            }
            self.tabs(g);
        });
        self.search_field(g);
        for (id, icon) in [
            (Id::Formats, Symbol::Filter),
            (Id::Sort, Symbol::Sort),
            (Id::Group, Symbol::Group),
            (Id::Look, Symbol::Grid),
        ] {
            let Some(r) = self.layout.rect(id) else { continue };
            let c = self.button(g, id, r, false);
            let at = match self.layout.header_compact {
                true => r,
                false => Rect::new(r.x + 7.0, r.y, 24.0, r.h),
            };
            self.live(g, id, at, || g.symbol(icon, SYMBOL, at, c));
            if self.layout.header_compact {
                continue;
            }
            let arrow = Rect::new(r.right() - 22.0, r.y + 1.0, 16.0, r.h);
            g.icon('\u{E70D}', Font::IconCaption, arrow, t.dim());
        }
        if self.gallery.scroll > 0.5 {
            let c = self.layout.canvas;
            g.fill(Rect::new(c.x + PAD, c.y - 1.0, c.w - 2.0 * PAD, 1.0), 0.0, t.ink(0.085));
        }
    }

    fn holds_tabs(&self, plate: &Rect) -> bool {
        let tab = self.layout.rect(Id::Tab(Tab::Photos));
        tab.is_some_and(|r| plate.contains(r.center().0, r.center().1))
    }

    /// All photos, or only those that are like others, and what to do with these.
    fn tabs(&self, g: &Gfx) {
        let t = &self.theme;
        let on = match self.only {
            Only::Everything => Tab::Photos,
            Only::People(_) | Only::Person(_) => Tab::People,
            Only::Map | Only::Around(_) => Tab::Map,
            Only::Alike | Only::Like(_) => Tab::Alike,
        };
        if let Some(r) = self.layout.rect(Id::Tab(on)) {
            self.mark(g, Marked::Tab, r.inset(2.0), false, self.layout.header.x);
        }
        for (tab, symbol, name) in [
            (Tab::Photos, Symbol::Photos, self.s.tab_photos),
            (Tab::People, Symbol::People, self.s.tab_people),
            (Tab::Map, Symbol::Map, self.s.tab_map),
            (Tab::Alike, Symbol::Similar, self.s.tab_alike),
        ] {
            let Some(r) = self.layout.rect(Id::Tab(tab)) else { continue };
            let id = Id::Tab(tab);
            // What marks the tab one is on takes the place of what follows the pointer.
            let part = self.near(id, tab == on);
            let glow = self.glow_of(id) * (1.0 - part);
            g.fill(r.inset(2.0), STATE_RADIUS, t.ink(0.08 * glow));
            let c = blend(t.text(), t.accent(1.0), part);
            let icon = match self.layout.tabs_compact {
                true => r,
                false => Rect::new(r.x + 9.0, r.y, 24.0, r.h),
            };
            self.live(g, Id::Tab(tab), icon, || g.symbol(symbol, SYMBOL, icon, c));
            if self.layout.tabs_compact {
                continue;
            }
            let label = Rect::new(r.x + 39.0, r.y, r.w - 43.0, r.h);
            g.text(name, Font::Body, label, Align::Left, c);
        }
        if let (Some(r), Some(text)) = (self.layout.rect(Id::AllPeople), self.back_label()) {
            self.plate(g, r, self.glow_of(Id::AllPeople));
            if self.layout.tabs_compact {
                g.symbol(Symbol::Previous, 18.0, r, t.text());
            } else {
                g.symbol(Symbol::Previous, 18.0, Rect::new(r.x + 8.0, r.y, 22.0, r.h), t.text());
                let label = Rect::new(r.x + 36.0, r.y, r.w - 40.0, r.h);
                g.text(text, Font::Body, label, Align::Left, t.text());
            }
        }
        if let (Some(r), Some((area, moved))) = (self.layout.rect(Id::PersonName), self.name_area())
        {
            self.plate(g, r, self.glow_of(Id::PersonName));
            if self.who.active {
                g.stroke(r, PLATE_RADIUS, 1.5, t.accent(0.9));
            }
            g.symbol(Symbol::Edit, 17.0, Rect::new(r.x + 7.0, r.y, 22.0, r.h), t.dim());
            self.typed_text(g, &self.who, area, moved, self.s.name_hint);
        }
        if let (Some(r), Some(text)) = (self.layout.rect(Id::Spare), self.spare_label()) {
            self.plate(g, r, self.glow_of(Id::Spare));
            g.text(&text, Font::Body, r, Align::Center, t.text());
        }
    }

    /// How far down the folders inside are included: a box to tick, in three
    /// states, with a label.
    fn subfolders_switch(&self, g: &Gfx) {
        let (Some(r), t) = (self.layout.rect(Id::Subfolders), &self.theme) else { return };
        let (symbol, on) = match self.gallery.place {
            Place::Near(_) => (Symbol::SubfoldersOne, true),
            Place::Tree(_) => (Symbol::SubfoldersAll, true),
            _ => (Symbol::SubfoldersOff, false),
        };
        self.plate(g, r, 0.0);
        let c = self.button_in(g, Id::Subfolders, r.inset(4.0), false, STATE_RADIUS);
        if on {
            g.stroke(r, PLATE_RADIUS, 1.0, t.accent(0.7));
        }
        let ink = if on { t.accent(1.0) } else { c };
        if r.w < 60.0 {
            return g.symbol(symbol, 23.0, r, ink);
        }
        g.symbol(symbol, 23.0, Rect::new(r.x + 7.0, r.y, 25.0, r.h), ink);
        let label = Rect::new(r.x + 37.0, r.y, r.w - 41.0, r.h);
        g.text(self.subfolders_label(), Font::Body, label, Align::Left, c);
    }

    fn search_field(&self, g: &Gfx) {
        let (Some(r), t) = (self.layout.rect(Id::Search), &self.theme) else { return };
        let (plate, active) = (self.layout.search_plate, self.search.active);
        self.plate(g, plate, self.glow_of(Id::Search));
        if active {
            g.stroke(plate, PLATE_RADIUS, 1.5, t.accent(0.9));
        }
        self.icon_button(g, Id::Clever, Symbol::Sparkles, self.is_clever());
        let Some((area, moved)) = self.search_area() else {
            return g.symbol(Symbol::Search, SYMBOL, r, t.text());
        };
        g.symbol(Symbol::Search, 17.0, Rect::new(r.x + 5.0, r.y, 24.0, r.h), t.dim());
        self.typed_text(g, &self.search, area, moved, self.s.search);
        self.icon_small(g, Id::SearchClear, Symbol::Close);
    }

    /// The text of a field, moved to the left by `moved`, with its caret.
    fn typed_text(&self, g: &Gfx, field: &Field, area: Rect, moved: f32, hint: &str) {
        let (t, text) = (&self.theme, field.text());
        if text.is_empty() {
            g.text(hint, Font::Body, area, Align::Left, t.dim());
        }
        g.clipped(Rect { x: area.x - 1.0, w: area.w + 2.0, ..area }, 0.0, || {
            let line = Rect { x: area.x - moved, w: 10_000.0, ..area };
            let (_, y) = area.center();
            let part = field.selected();
            if !part.is_empty() {
                let x = g.text_width(&text[..part.start], Font::Body);
                let w = g.text_width(&text[..part.end], Font::Body) - x;
                g.fill(Rect::new(line.x + x, y - 10.0, w, 20.0), 2.0, t.accent(0.35));
            }
            g.text(text, Font::Body, line, Align::Left, t.text());
            if field.active && self.caret && part.is_empty() {
                let x = line.x + g.text_width(field.before_caret(), Font::Body);
                g.fill(Rect::new(x, y - 9.0, 1.3, 18.0), 0.0, t.text());
            }
        });
    }

    fn icon_small(&self, g: &Gfx, id: Id, icon: Symbol) {
        if let Some(r) = self.layout.rect(id) {
            let c = self.button_in(g, id, r.inset(1.0), false, STATE_RADIUS);
            g.symbol(icon, 14.0, r, c);
        }
    }

    /// Years and months at the left edge, and where one is among them.
    fn timeline(&self, g: &Gfx) {
        let (Some(rail), t) = (self.rail(), &self.theme) else { return };
        // Between the timeline and the pictures, as long as the timeline.
        let edge = ((rail.right() + 10.0) * self.scale).round() / self.scale;
        let thin = self.scale.floor().max(1.0) / self.scale;
        g.fill(Rect::new(edge, rail.y, thin, rail.h), 0.0, t.ink(0.085));

        let near = self.glow_of(Id::Timeline).max(if self.in_time() { 1.0 } else { 0.0 });
        let mouse = self.mouse.filter(|_| near > 0.0).map(|(_, y)| y.clamp(rail.y, rail.bottom()));
        let at = match (self.in_time(), mouse) {
            (true, Some(y)) => y,
            _ => rail.y + self.gallery.now() * rail.h,
        };
        // Relative to its end, so that it does not lag behind when the window is resized.
        let at =
            rail.y + rail.h * self.flow.motion.follow(Key::Marker, (at - rail.y) / rail.h, QUICK);
        // A scale like that of a lens: around the marker, and around the
        // pointer, its lines rise in a wave.
        let wave = |d: f32, reach: f32| (-(d / reach) * (d / reach)).exp();
        let right = rail.right() - 2.0;
        let line = |y: f32, w: f32, h: f32, c: Color| {
            g.fill(Rect::new(right - w, y - h / 2.0, w, h), h / 2.0, c);
        };
        for tick in self.gallery.ticks(rail.h) {
            let y = rail.y + tick.y;
            let marker = wave(y - at, 13.0);
            let pointer = mouse.map_or(0.0, |my| wave(y - my, 20.0)) * near;
            let (w, a) = match tick.kind {
                TickKind::Plain => (6.0, 0.20),
                TickKind::Month => (9.0, 0.34),
                TickKind::Year(year) => {
                    if let Some(year) = year {
                        let r = Rect::new(rail.x + 4.0, y - 9.0, 37.0, 18.0);
                        let c = t.ink(0.60 + 0.32 * pointer.max(marker));
                        g.text(&year.to_string(), Font::Digits, r, Align::Right, c);
                    }
                    (13.0, 0.62)
                }
            };
            let w = w + (22.0 - w) * (0.62 * marker).max(0.72 * pointer);
            line(y, w, 1.6, t.ink(a + 0.4 * pointer * (1.0 - a)));
            // The colour of the marker runs out into the lines beside it.
            line(y, w, 1.6, t.accent(0.85 * marker));
        }
        line(at, 24.0 + 2.0 * near, 3.0, t.accent(1.0));
    }

    /// The month under the pointer on the timeline.
    fn time_bubble(&self, g: &Gfx) {
        let (Some(rail), Some((_, y))) = (self.rail(), self.mouse) else { return };
        if !self.in_time() && self.hover != Some(Id::Timeline) {
            return;
        }
        let y = y.clamp(rail.y, rail.bottom());
        let Some(date) = self.gallery.month_at((y - rail.y) / rail.h) else { return };
        let name = match date {
            [year, 0] => year.to_string(),
            date => shell::format_month(date, &self.locale),
        };
        let w = g.text_width(&name, Font::Strong) + 26.0;
        let r = Rect::new(rail.right(), y - 17.0, w, 34.0);
        self.blended(g, r.inset(-14.0), self.opened(Card::Bubble), || {
            self.flyout(g, r, 17.0);
            g.text(&name, Font::Strong, r, Align::Center, self.theme.text());
        });
        self.keep_card(g, Card::Bubble, r, 17.0, None);
    }

    /// Minimize, maximize, close: each lights up in a colour of its own.
    fn caption_buttons(&self, g: &Gfx) {
        let t = &self.theme;
        for (id, [red, green, blue]) in [
            (Id::Minimize, [0.86, 0.63, 0.17]),
            (Id::Maximize, [0.16, 0.63, 0.25]),
            (Id::Close, [1.0, 0.37, 0.34]),
        ] {
            let Some(r) = self.layout.rect(id) else { continue };
            let glow = self.glow_of(id);
            let k = if self.pressed == Some(id) && self.hover == Some(id) { 0.82 } else { 1.0 };
            let side = r.w / ui::CAPTION;
            g.fill(r, 6.0 * side, rgba(red * k, green * k, blue * k, glow));
            // The icon turns dark on the colour.
            let v = if t.dark { 1.0 - glow } else { 0.0 };
            let c = rgba(v, v, v, 0.92 - 0.2 * glow);

            let press = self.pressed == Some(id) && self.hover == Some(id);
            let grown = 1.0 + 0.24 * glow - if press { 0.2 } else { 0.0 };
            let grown = self.flow.motion.follow(Key::Press(id), grown, LIVELY);
            g.scaled(side * grown, r.center(), || self.caption_icon(g, id, r, self.maximized, c));
        }
    }

    fn caption_icon(&self, g: &Gfx, id: Id, r: Rect, maximized: bool, c: Color) {
        const WIDTH: f32 = 1.7;
        let (x, y) = r.center();
        match id {
            Id::Minimize => g.lines(&[(x - 5.0, y), (x + 5.0, y)], WIDTH, c),
            Id::Maximize if maximized => {
                g.stroke(Rect::new(x - 5.5, y - 2.5, 8.0, 8.0), 2.6, WIDTH, c);
                let (right, top) = (x + 4.7, y - 4.7);
                let back = [
                    (x - 1.6, top),
                    (right - 2.0, top),
                    (right - 0.6, top + 0.6),
                    (right, top + 2.0),
                    (right, y + 1.6),
                ];
                g.lines(&back, WIDTH, c);
            }
            Id::Maximize => g.stroke(Rect::new(x - 5.5, y - 5.5, 11.0, 11.0), 3.2, WIDTH, c),
            _ => {
                let d = 4.3;
                g.lines(&[(x - d, y - d), (x + d, y + d)], WIDTH, c);
                g.lines(&[(x + d, y - d), (x - d, y + d)], WIDTH, c);
            }
        }
    }

    /// File name and position in the folder, on a plate as wide as they are.
    fn title(&self, g: &Gfx) {
        const EDGE: f32 = 14.0;
        let t = &self.theme;
        let area = self.layout.title;
        let Some(path) = &self.current else {
            return g.text(crate::APP_NAME, Font::Body, area, Align::Center, t.dim());
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let position = match self.index() {
            Some(i) if self.files.len() > 1 => {
                format!("{} {} {}", i + 1, self.s.of, self.files.len())
            }
            _ => String::new(),
        };
        let mut side = 0.0;
        if !position.is_empty() {
            side = g.text_width(&position, Font::Digits) + 21.0;
        }
        let room = area.w - 2.0 * EDGE;
        if room < 40.0 {
            return;
        }
        if room < side + 60.0 {
            side = 0.0;
        }
        let name_w = g.text_width(&name, Font::Body).min(room - side);
        let w = name_w + side + 2.0 * EDGE;
        // Beside the first button if there is no middle to be in.
        let x = if self.layout.tray.is_some() { area.x } else { area.x + (area.w - w) / 2.0 };
        self.plate(g, Rect { x, w, ..area }, 0.0);
        let x = x + EDGE;
        g.text(&name, Font::Body, Rect { x, w: name_w, ..area }, Align::Left, t.text());
        if side > 0.0 {
            let line = Rect::new(x + name_w + 10.0, area.y + 10.0, 1.0, area.h - 20.0);
            self.dividers(g, &[line]);
            // Half a unit lower: on the same line as the larger name.
            let r = Rect::new(line.x + 11.0, area.y + 0.5, side, area.h);
            g.text(&position, Font::Digits, r, Align::Left, t.dim());
        }
    }

    /// Format, size in pixels, size on disk: as many as there is room for.
    fn facts(&self, g: &Gfx) {
        let (Some(p), Some((w, h))) = (self.picture(), self.shown_size()) else { return };
        let (t, bar) = (&self.theme, self.layout.status);
        let mut texts = Vec::new();
        let mut all = 0.0;
        for s in [p.format.to_owned(), format!("{w} × {h}"), self.s.size(p.bytes)] {
            let line = if texts.is_empty() { 0.0 } else { 19.0 };
            let width = g.text_width(&s, Font::Digits);
            if all + line + width > bar.w {
                break;
            }
            all += line + width;
            texts.push((s, width));
        }
        // Next to what is on that side of the window.
        let mut x = if self.layout.tray.is_some() { bar.right() - all } else { bar.x };
        for (n, (s, width)) in texts.iter().enumerate() {
            if n > 0 {
                let line = Rect::new(x + 9.0, bar.y + 12.0, 1.0, bar.h - 24.0);
                g.fill(line, 0.0, t.faint());
                x += 19.0;
            }
            g.text(s, Font::Digits, Rect { x, w: width + 1.0, ..bar }, Align::Left, t.dim());
            x += width;
        }
    }

    fn status_bar(&self, g: &Gfx) {
        if self.current.is_some() && self.layout.tray.is_none() {
            self.hairline(g, self.height() - ui::STATUS_H);
        }
    }

    fn zoom_controls(&self, g: &Gfx) {
        let t = &self.theme;
        match self.layout.rect(Id::Fit) {
            Some(r) if self.view.fit => {
                let c = self.button(g, Id::Fit, r, false);
                self.one_to_one(g, r, c);
            }
            _ => self.icon_button(g, Id::Fit, Symbol::Fit, false),
        }
        if let Some(r) = self.layout.rect(Id::ZoomLabel) {
            let c = self.button(g, Id::ZoomLabel, r, false);
            let s = self.zoom_text().unwrap_or_else(|| "—".to_owned());
            let label = Rect::new(r.x + 3.0, r.y, r.w - 21.0, r.h);
            g.text(&s, Font::Digits, label, Align::Center, c);
            let arrow = Rect::new(r.right() - 20.0, r.y + 1.0, 16.0, r.h);
            g.icon('\u{E70D}', Font::IconCaption, arrow, t.dim());
        }
        if let Some(r) = self.layout.rect(Id::Slider) {
            self.zoom_slider(g, r);
        }
    }

    /// In a frame, like the other icons: bare digits look like a piece of
    /// information.
    fn one_to_one(&self, g: &Gfx, r: Rect, c: Color) {
        let (x, y) = r.center();
        let frame = Rect::new(x - 13.0, y - 9.0, 26.0, 18.0);
        g.fill(frame, 5.0, Color { a: c.a * 0.16, ..c });
        g.stroke(frame, 5.0, 1.3, Color { a: c.a * 0.6, ..c });
        g.text("1:1", Font::Digits, frame, Align::Center, c);
    }

    fn zoom_slider(&self, g: &Gfx, r: Rect) {
        let Some(stage) = self.stage() else { return };
        let part = view::slider_from_scale(stage.scale_range(), self.view.target_scale());
        self.note_track(Id::Slider, r.inset_xy(10.0, 0.0), part);
        let part = match self.slides() {
            true => self.flow.motion.set(Key::Zoom, part),
            false => self.flow.motion.follow(Key::Zoom, part, SMOOTH),
        };
        self.slider_at(g, r, part, self.glow_of(Id::Slider));
    }

    fn slider_at(&self, g: &Gfx, r: Rect, part: f32, glow: f32) {
        let t = &self.theme;
        let (left, width) = (r.x + 10.0, r.w - 20.0);
        let (x, y) = (left + width * part, r.center().1);
        g.fill(Rect::new(left, y - 2.0, width, 4.0), 2.0, t.ink(0.22));
        g.fill(Rect::new(left, y - 2.0, x - left, 4.0), 2.0, t.accent(1.0));
        let knob = if t.dark { rgba(0.27, 0.27, 0.27, 1.0) } else { rgba(1.0, 1.0, 1.0, 1.0) };
        g.circle((x, y), 10.0, t.faint());
        g.circle((x, y), 9.0, knob);
        g.circle((x, y), 5.0 + 1.2 * glow, t.accent(1.0));
    }

    // ---- Picture ----

    /// Follows the shape and size of the visible part of the picture.
    fn picture_shadow(&self, g: &Gfx) {
        let area = self.layout.canvas;
        // While it flies, its shadow is below it.
        if self.flow.hidden.is_some() && self.flow.hidden == self.current {
            return;
        }
        let Some(r) = self.photo_place() else { return };
        let r = r.meet(area);
        if r.w > 0.0 && r.h > 0.0 {
            // A small picture gets a small shadow.
            let spread = SHADOW.min(r.w.min(r.h) * 0.6);
            g.shadow(r, spread, self.theme.shadow(self.edge_brightness()));
        }
    }

    /// How round the corners of the picture are where `r` of it is visible.
    fn photo_radius(&self, r: Rect) -> f32 {
        if self.fullscreen || !self.rounded {
            return 0.0;
        }
        // An icon would lose too much of its few pixels.
        PHOTO_RADIUS.min(0.04 * r.w.min(r.h))
    }

    fn canvas(&self, g: &Gfx) {
        let area = self.layout.canvas;
        if self.flow.hidden.is_some() && self.flow.hidden == self.current {
            return;
        }
        if self.picture().is_some() {
            self.draw_picture(g);
        } else if self.error().is_some() || self.only_sound {
            self.failure(g);
        } else if let Some(thumb) = self.current.as_ref().and_then(|p| self.thumb(p)) {
            // Stand-in until the picture is decoded.
            let r = stand_in(thumb, area);
            g.picture_tile(thumb, r, self.photo_radius(r).max(0.1));
        }
    }

    /// The current picture where it does not belong: it fills `r`.
    fn picture_in(&self, g: &Gfx, r: Rect, radius: f32, opacity: f32) {
        let Some(p) = self.picture().filter(|_| opacity > 0.0) else { return };
        let o = self.orientation();
        let (w, h) = o.apply_size(p.size);
        let k = (r.w / w as f32).max(r.h / h as f32);
        let size = (p.size.0 as f32, p.size.1 as f32);
        let whole = Rect::new(0.0, 0.0, self.width(), self.height());
        let radius = if radius < 0.5 { 0.0 } else { radius };
        let seen = if radius > 0.0 { r } else { r.meet(whole) };
        g.clipped(seen, radius, || {
            g.transform(&crate::drawing::placement(size, o, k, r.center()));
            if let Ok(bitmap) = p.texture.bitmap.cast::<ID2D1Bitmap>() {
                let to = rect_f(Rect::new(0.0, 0.0, size.0, size.1));
                let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                // SAFETY: plain COM call on live objects, inside a frame.
                unsafe { g.ctx.DrawBitmap(&bitmap, Some(&to), opacity, mode, None, None) };
            }
            g.strokes(self.strokes(), None);
            g.transform(&Matrix3x2::identity());
        });
    }

    fn draw_picture(&self, g: &Gfx) {
        let (Some(p), Some(stage)) = (self.picture(), self.stage()) else { return };
        let (w, h) = (p.size.0 as f32, p.size.1 as f32);
        let scale = self.view.scale();
        let r = self.view.image_rect(&stage);
        let Some(matrix) = self.placement() else { return };
        let o = self.orientation();
        // The middle of the picture, on the screen.
        let cx = w / 2.0 * matrix.m11 + h / 2.0 * matrix.m21 + matrix.m31;
        let cy = w / 2.0 * matrix.m12 + h / 2.0 * matrix.m22 + matrix.m32;

        // Shrinking needs a filter that looks at every source pixel.
        let per_texel = scale * self.scale / p.detail;
        let mode = if scale * self.scale >= PIXEL_ZOOM {
            D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
        } else if (per_texel - 1.0).abs() < 1e-4 {
            D2D1_INTERPOLATION_MODE_LINEAR
        } else {
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
        };

        let area = self.layout.canvas;
        let shown = Rect::new(cx - r.w / 2.0, cy - r.h / 2.0, r.w, r.h).meet(area);
        let radius = self.photo_radius(shown);
        let blend = self.blend();
        let thumb = self.current.as_ref().and_then(|p| self.thumb(p));
        g.clipped(if radius > 0.0 { shown } else { area }, radius, || {
            if let Some(thumb) = thumb.filter(|_| blend < 1.0 && self.view.fit && o.turns == 0) {
                g.picture_tile(thumb, stand_in(thumb, area), 0.1);
            }
            g.transform(&matrix);
            if let Ok(bitmap) = p.texture.bitmap.cast::<ID2D1Bitmap>() {
                let to = rect_f(Rect::new(0.0, 0.0, w, h));
                // SAFETY: plain COM call on live objects, inside a frame.
                unsafe { g.ctx.DrawBitmap(&bitmap, Some(&to), blend, mode, None, None) };
            }
            g.transform(&Matrix3x2::identity());
            self.drawing(g, shown);
            self.text_marks(g, shown);
        });
        self.faces_on_picture(g);
        self.codes_on_picture(g);
    }

    /// Fine frames around those who are known, as long as the pointer is on the
    /// picture, and a card with the name of the one it is at.
    fn faces_on_picture(&self, g: &Gfx) {
        let t = &self.theme;
        let near = [Id::Canvas, Id::Prev, Id::Next, Id::FaceCard].map(|id| self.glow_of(id));
        let near = near.into_iter().fold(0.0, f32::max);
        if near <= 0.0 {
            return;
        }
        let card = self.face_card();
        g.clipped(self.layout.canvas, 0.0, || {
            for (i, who) in self.sights().iter().enumerate() {
                let Some(r) = self.face_frame(i) else { continue };
                let radius = (0.16 * r.w.min(r.h)).clamp(5.0, 14.0);
                if card.is_some_and(|(other, _)| std::ptr::eq(other, who)) {
                    g.stroke(r.inset(-1.0), radius + 1.0, 4.0, rgba(0.0, 0.0, 0.0, 0.16));
                    g.stroke(r, radius, 2.0, t.accent(1.0));
                } else {
                    // One of the two can be seen on anything.
                    g.stroke(r.inset(-1.0), radius + 1.0, 1.0, rgba(0.0, 0.0, 0.0, 0.22 * near));
                    g.stroke(r, radius, 1.4, rgba(1.0, 1.0, 1.0, 0.62 * near));
                }
            }
        });
        let Some((who, r)) = card else { return };
        self.flyout(g, r, 9.0);
        let glow = self.glow_of(Id::FaceCard);
        g.fill(r.inset(4.0), 6.0, t.ink(0.06 * glow));
        let tile = Rect::new(r.x + 11.0, r.center().1 - 16.0, 32.0, 32.0);
        g.fill(tile, 16.0, t.ink(0.06));
        g.symbol(Symbol::People, 18.0, tile, t.accent(1.0));
        let (name, count) = self.face_words(who);
        let line = |y: f32, h: f32| Rect::new(tile.right() + 11.0, r.y + y, r.w - 94.0, h);
        let name = shortened(&name, r.w - 94.0, |s| g.text_width(s, Font::Strong));
        g.text(&name, Font::Strong, line(8.0, 20.0), Align::Left, t.text());
        g.text(&count, Font::Caption, line(28.0, 17.0), Align::Left, t.dim());
        let at = Rect::new(r.right() - 32.0, r.y, 22.0, r.h);
        g.symbol(Symbol::Next, 16.0, at, t.ink(0.55 + 0.4 * glow));
    }

    /// Brings forward what is written on the picture, and what was picked of it.
    fn text_marks(&self, g: &Gfx, picture: Rect) {
        let blocks = self.blocks_on_screen();
        if blocks.is_empty() {
            return;
        }
        let t = &self.theme;
        let level = |s: &Slab| Rect::new(s.x - s.w / 2.0, s.y - s.h / 2.0, s.w, s.h);
        let holes: Vec<_> = blocks.iter().map(|b| (level(b), b.angle)).collect();
        let seen = picture.meet(self.layout.canvas);
        g.cover_except(seen, rgba(0.0, 0.0, 0.0, 0.34), &holes, 5.0);
        let over = self.block_over();
        for (i, (r, angle)) in holes.into_iter().enumerate() {
            g.turned(angle, r.center(), || {
                if over == Some(i) {
                    g.fill(r, 5.0, t.accent(0.10));
                    g.stroke(r, 5.0, 1.2, t.accent(0.85));
                } else {
                    // One of the two can be seen on anything.
                    g.stroke(r, 5.0, 1.0, rgba(1.0, 1.0, 1.0, 0.26));
                    g.stroke(r.inset(1.0), 4.0, 1.0, rgba(0.0, 0.0, 0.0, 0.10));
                }
            });
        }
        for s in self.picked_on_screen() {
            g.turned(s.angle, (s.x, s.y), || g.fill(level(&s), 2.0, t.accent(0.38)));
        }
    }

    /// Frames around codes, and a card that tells where the one under the pointer
    /// leads.
    fn codes_on_picture(&self, g: &Gfx) {
        let t = &self.theme;
        let card = self.code_card();
        g.clipped(self.layout.canvas, 0.0, || {
            for (i, code) in self.codes().iter().enumerate() {
                let Some(c) = self.code_shape(i) else { continue };
                let over = card.is_some_and(|(other, _)| std::ptr::eq(other, code));
                // Of the same stuff as the card, with the same fine edge.
                let glass = Color { a: 0.86, ..t.flyout() };
                g.corners(&c, 12.0, Some(7.0), rgba(0.0, 0.0, 0.0, 0.10));
                g.corners(&c, 12.0, Some(5.0), glass);
                if over {
                    g.corners(&c, 12.0, None, t.accent(0.08));
                    g.corners(&c, 12.0, Some(2.0), t.accent(1.0));
                }
            }
        });
        let Some((code, r)) = card else { return };
        self.flyout(g, r, 9.0);
        let glow = self.glow_of(Id::CodeCard);
        g.fill(r.inset(4.0), 6.0, t.ink(0.06 * glow));
        let tile = Rect::new(r.x + 11.0, r.center().1 - 16.0, 32.0, 32.0);
        g.fill(tile, 7.0, t.ink(0.06));
        let icon = code.host().and_then(|h| self.sites.get(h)?.as_ref());
        match icon.and_then(|i| i.bitmap.cast::<ID2D1Bitmap1>().ok()) {
            Some(b) => g.image(&b, tile.inset(6.0)),
            None => g.symbol(Symbol::Link, 18.0, tile, t.accent(1.0)),
        }
        let (title, whole) = self.code_words(code);
        let line = |y: f32, h: f32| Rect::new(tile.right() + 11.0, r.y + y, r.w - 96.0, h);
        let fitting = |s: &str, font| shortened(s, r.w - 96.0, |s| g.text_width(s, font));
        let title = fitting(&title, Font::Strong);
        g.text(&title, Font::Strong, line(8.0, 20.0), Align::Left, t.text());
        g.text(
            &end_cut(&whole, r.w - 96.0, g),
            Font::Caption,
            line(28.0, 17.0),
            Align::Left,
            t.dim(),
        );
        let symbol = if code.link().is_some() { Symbol::Open } else { Symbol::Copy };
        let at = Rect::new(r.right() - 34.0, r.y, 22.0, r.h);
        g.symbol(symbol, 16.0, at, t.ink(0.55 + 0.4 * glow));
    }

    fn welcome(&self, g: &Gfx) {
        let t = &self.theme;
        let c = self.layout.canvas;
        let (cx, cy) = c.center();
        if self.gallery.loaded || self.slow {
            g.icon(
                '\u{E8B9}',
                Font::IconHuge,
                Rect::new(cx - 40.0, cy - 100.0, 80.0, 60.0),
                t.dim(),
            );
        }
        let line = Rect::new(c.x + 16.0, cy - 10.0, c.w - 32.0, 26.0);
        if !self.gallery.loaded && !self.slow {
            return;
        }
        let looks = match &self.only {
            Only::Everything => None,
            Only::People(_) | Only::Person(_) => {
                let still = !self.gallery.loaded || self.unseen.left > 0;
                Some(if still { self.s.looking_people } else { self.s.nobody })
            }
            Only::Map if self.gallery.loaded => Some(self.s.no_places),
            Only::Map => Some(self.s.looking_places),
            Only::Around(_) if self.gallery.loaded => Some(self.s.no_places),
            Only::Around(_) => Some(self.s.searching),
            _ if !self.gallery.loaded || self.unseen.left > 0 => Some(self.s.looking_alike),
            _ => Some(self.s.none_alike),
        };
        if let Some(text) = looks {
            return g.text(text, Font::Strong, line, Align::Center, t.text());
        }
        if !self.gallery.loaded {
            return g.text(self.s.searching, Font::Body, line, Align::Center, t.dim());
        }
        if !self.how.search.is_empty() {
            // More may turn up as long as not every picture has been looked at.
            let text = if self.unseen.left > 0 { self.s.searching } else { self.s.nothing_found };
            return g.text(text, Font::Strong, line, Align::Center, t.text());
        }
        let note = Rect { y: line.y - 20.0, ..line };
        g.text(self.s.no_pictures, Font::Strong, note, Align::Center, t.text());
        g.text(self.s.drop_hint, Font::Body, line, Align::Center, t.dim());
        if let Some(r) = self.layout.rect(Id::OpenFile) {
            // Text on the accent colour is black on dark themes, as in Windows.
            let ink = if t.dark { rgba(0.0, 0.0, 0.0, 0.9) } else { rgba(1.0, 1.0, 1.0, 1.0) };
            g.fill(r, 6.0, t.accent(1.0 - 0.12 * self.glow_of(Id::OpenFile)));
            g.icon('\u{E8E5}', Font::Icon, Rect::new(r.x + 12.0, r.y, 24.0, r.h), ink);
            let label = Rect::new(r.x + 41.0, r.y, r.w - 45.0, r.h);
            g.text(self.s.open_file, Font::Body, label, Align::Left, ink);
        }
    }

    /// In place of a picture that is damaged, or was never there.
    fn failure(&self, g: &Gfx) {
        let t = if self.fullscreen { &Theme { dark: true, ..self.theme } } else { &self.theme };
        let c = self.layout.canvas;
        let (cx, cy) = c.center();
        let side = ui::failure_icon(c);
        // The texts belong to it: together they are in the middle.
        let icon = Rect::new(cx - side / 2.0, cy - side / 2.0 - 36.0, side, side);
        g.symbol(Symbol::Broken, side, icon, t.ink(if t.dark { 0.42 } else { 0.36 }));
        let below = icon.bottom() + 8.0;
        let line = |y: f32, h: f32| Rect::new(c.x + 72.0, below + y, c.w - 144.0, h);
        if self.only_sound && self.error().is_none() {
            return g.text(
                self.s.only_sound,
                Font::Strong,
                line(0.0, 26.0),
                Align::Center,
                t.dim(),
            );
        }
        let title = match self.harm() {
            Some(_) => self.s.damaged_video,
            None if self.is_video() => self.s.cannot_play,
            None => self.s.cannot_open,
        };
        g.text(title, Font::Strong, line(0.0, 26.0), Align::Center, t.text());
        if let Some(harm) = self.harm() {
            // Neither the words of Windows nor a codec would help.
            let why = match harm {
                Harm::Empty => self.s.empty_file,
                Harm::Unfinished => self.s.unfinished_video,
                Harm::Other => self.s.incomplete_video,
            };
            return g.text(why, Font::Caption, line(26.0, 20.0), Align::Center, t.dim());
        }
        let reason = self.error().unwrap_or_default().trim();
        g.text(reason, Font::Caption, line(26.0, 20.0), Align::Center, t.dim());
        let ext = self.current.as_ref().and_then(|p| p.extension()).unwrap_or_default();
        let ext = ext.to_string_lossy().to_lowercase();
        let built_in = ["jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "ico"];
        if !built_in.contains(&ext.as_str()) {
            g.text(self.s.codec_hint, Font::Caption, line(45.0, 20.0), Align::Center, t.dim());
        }
        if let Some(r) = self.layout.rect(Id::Rescue) {
            self.plate(g, r, self.glow_of(Id::Rescue));
            let label = if self.is_rescuing() { self.s.rescuing } else { self.s.rescue };
            g.text(label, Font::Body, r, Align::Center, t.text());
        }
    }

    fn side_buttons(&self, g: &Gfx) {
        let mx = self.mouse.map_or(f32::MIN, |(x, _)| x);
        let area = self.layout.canvas;
        let over = matches!(self.hover, Some(Id::Canvas | Id::Prev | Id::Next));
        let index = self.index().unwrap_or(0);
        let zone = ui::side_zone(area);
        for (id, icon, exists, near) in [
            (Id::Prev, Symbol::Previous, index > 0, mx < area.x + zone),
            (Id::Next, Symbol::Next, index + 1 < self.files.len(), mx > area.right() - zone),
        ] {
            let Some(r) = self.layout.rect(id) else { continue };
            let part = self.near(id, over && near && exists && self.mouse.is_some());
            if part > 0.01 {
                self.blended(g, r.inset(-14.0), part, || self.glass_button(g, id, icon, r, part));
            }
        }
    }

    /// Round button that may lie on anything. `a` lets it grow out of its middle.
    fn glass_button(&self, g: &Gfx, id: Id, icon: Symbol, r: Rect, a: f32) {
        let t = &self.theme;
        let pressed = self.pressed == Some(id) && self.hover == Some(id);
        let shrink = (r.w / 2.0) * 0.6 * (1.0 - a) + if pressed { 1.0 } else { 0.0 };
        let disc = r.inset(shrink);
        self.flyout(g, disc, disc.w / 2.0);
        g.circle(disc.center(), disc.w / 2.0, t.ink(0.075 * self.glow_of(id) * a));
        let c = t.text();
        self.live(g, id, r, || g.symbol(icon, SYMBOL, r, Color { a: c.a * a, ..c }));
    }

    /// Controls of the video, at the bottom of the picture.
    fn video_bar(&self, g: &Gfx) {
        if self.waits_for_start() {
            let (x, y) = self.layout.canvas.center();
            let disc = Rect::new(x - 32.0, y - 32.0, 64.0, 64.0);
            self.flyout(g, disc, 32.0);
            g.symbol(Symbol::Play, 28.0, disc, self.theme.text());
        }
        if !self.video_controls() || self.layout.rect(Id::VideoBar).is_none() {
            return;
        }
        // On the floating bar, they are part of it.
        let Some(plate) = self.layout.video_plate else { return self.player(g) };
        let part = self.opened(Card::Player);
        self.floating(g, plate, PLATE_RADIUS, 14.0, part, || {
            self.flyout(g, plate, PLATE_RADIUS);
            self.player(g);
        });
        self.keep_card(g, Card::Player, plate, PLATE_RADIUS, None);
    }

    fn player(&self, g: &Gfx) {
        let (Some(v), t) = (&self.video, &self.theme) else { return };
        for line in &self.layout.video_lines {
            g.fill(*line, 0.0, t.faint());
        }
        self.play_button(g, Id::Play, v.is_playing());
        let (again, on) = match self.repeat {
            Repeat::Off => (Symbol::RepeatAll, false),
            Repeat::One => (Symbol::RepeatOne, true),
            Repeat::All => (Symbol::RepeatAll, true),
        };
        self.icon_button(g, Id::Repeat, again, on);
        let sound = match self.volume {
            _ if self.muted => Symbol::Muted,
            v if v <= 0.0 => Symbol::Muted,
            v if v < 0.34 => Symbol::SoundLeast,
            v if v < 0.67 => Symbol::SoundLess,
            _ => Symbol::Sound,
        };
        self.icon_button(g, Id::Mute, sound, false);

        let (time, length) = (v.time(), v.duration());
        if let Some(r) = self.layout.rect(Id::Seek) {
            let left = Rect::new(r.x - ui::TIME_W, r.y, ui::TIME_W, r.h);
            g.text(&clock(time), Font::Digits, left, Align::Center, t.text());
            let right = Rect::new(r.right(), r.y, ui::TIME_W, r.h);
            g.text(&clock(length), Font::Digits, right, Align::Center, t.dim());
            let at = if length > 0.0 { (time / length).clamp(0.0, 1.0) as f32 } else { 0.0 };
            self.track(g, Id::Seek, r, at);
        }
        if let Some(r) = self.layout.rect(Id::Volume) {
            let volume = if self.muted { 0.0 } else { self.volume };
            self.track(g, Id::Volume, r.inset_xy(10.0, 0.0), volume);
        }
    }

    /// A line filled up to `at`, with a knob.
    fn track(&self, g: &Gfx, id: Id, r: Rect, at: f32) {
        self.note_track(id, r, at);
        let t = &self.theme;
        let wide = if self.pressed == Some(id) { 1.0 } else { self.glow_of(id) };
        let (h, y, x) = (4.0 + 1.5 * wide, r.center().1, r.x + r.w * at);
        g.fill(Rect::new(r.x, y - h / 2.0, r.w, h), h / 2.0, t.ink(0.22));
        g.fill(Rect::new(r.x, y - h / 2.0, x - r.x, h), h / 2.0, t.accent(1.0));
        g.circle((x, y), 5.0 + 2.0 * wide, t.accent(1.0));
    }

    fn fullscreen_bar(&self, g: &Gfx) {
        let Some(b) = self.layout.rect(Id::Fullscreen) else { return };
        let a = self.layout.rect(Id::Slideshow).unwrap_or(b);
        let t = &self.theme;
        let bar = Rect::new(a.x, a.y, b.right() - a.x, a.h).inset(-ui::PLATE);
        self.blended(g, bar.inset(-16.0), self.opened(Card::Corner), || {
            g.frosted(bar, 10.0, t.flyout());
            g.stroke(bar, 10.0, 1.0, t.faint());
            if a != b {
                self.play_button(g, Id::Slideshow, self.slideshow);
            }
            self.icon_button(g, Id::Fullscreen, Symbol::LeaveFullscreen, false);
        });
        self.keep_card(g, Card::Corner, bar, 10.0, None);
    }

    // ---- Gallery ----

    fn gallery_view(&self, g: &Gfx) {
        let (t, gallery, area) = (&self.theme, &self.gallery, self.layout.canvas);
        if gallery.is_empty() {
            return self.welcome(g);
        }
        // Items react only while nothing lies on top of them.
        let mouse = self.mouse.filter(|_| self.hover == Some(Id::Canvas));
        let over_folder = mouse.and_then(|(x, y)| gallery.folder_at(x, y));
        let radius = TILE_RADIUS * self.look.spread();
        let top = gallery.band().map_or(area.y, |b| b.bottom());
        g.clipped(Rect { y: top, h: area.bottom() - top, ..area }, 0.0, || {
            for (i, dir) in gallery.folders().iter().enumerate() {
                let (r, part) = self.risen(self.moved_folder(gallery.folder(i)));
                if r.bottom() <= area.y || r.y >= area.bottom() || part <= 0.0 {
                    continue;
                }
                g.faint(r.inset(-2.0), part, || {
                    g.fill(r, 7.0, t.ink(if over_folder == Some(i) { 0.09 } else { 0.045 }));
                    g.stroke(r, 7.0, 1.0, t.faint());
                    let icon = Rect::new(r.x + 10.0, r.y, 24.0, r.h);
                    let (mut name, mut symbol) = self.folder_label(dir);
                    // Further down, names alone may not tell the folders apart.
                    if let (Place::Near(_), Some(parent)) = (&gallery.place, dir.parent()) {
                        name = format!("{} › {name}", self.folder_label(parent).0);
                    }
                    let mut label = Rect::new(r.x + 42.0, r.y, r.w - 52.0, r.h);
                    if let Kind::Drive { name: called, removable } = &gallery.list.kinds[i] {
                        symbol = if *removable { Symbol::Usb } else { Symbol::Drive };
                        g.text(&name, Font::Strong, label, Align::Left, t.text());
                        let w = g.text_width(&name, Font::Strong) + 7.0;
                        label = Rect { x: label.x + w, w: (label.w - w).max(0.0), ..label };
                        g.text(called, Font::Caption, label, Align::Left, t.dim());
                    } else {
                        g.text(&name, Font::Body, label, Align::Left, t.text());
                    }
                    g.symbol(symbol, 20.0, icon, t.accent(1.0));
                });
            }
            for (i, person) in gallery.list.people.iter().enumerate() {
                let to = gallery.folder(i);
                let (r, part) = self.risen(to);
                if r.bottom() > area.y && r.y < area.bottom() && part > 0.0 {
                    let face = gallery.face(i);
                    let face = Rect { y: face.y + r.y - to.y, ..face };
                    g.faint(r.inset(-14.0), part, || {
                        self.person_card(g, person, r, (face, self.lit(i)));
                    });
                }
            }
            for (suggested, count, r) in gallery.folder_headings() {
                let name = if suggested { self.s.suggested } else { self.s.other_folders };
                let (r, part) = self.risen(self.moved_folder(r));
                g.faint(r, part, || self.section(g, name, count, r, Font::Section));
            }
            for (heading, files, to) in gallery.headings() {
                let (r, part) = self.risen(self.moved_head(files.start, to));
                g.faint(r, part, || {
                    let name = self.heading_name(heading, files.start);
                    let font = match heading {
                        Heading::Named | Heading::Written | Heading::Nearly => Font::Found,
                        Heading::Seen | Heading::Like(_) | Heading::Called(_) => Font::Found,
                        _ => Font::Section,
                    };
                    self.section(g, &name, files.len(), r, font);
                    if *heading == Heading::Alike {
                        let over = self.is_over_keep(files.start);
                        let r = self.best_button(&files, r);
                        g.fill(r, 7.0, t.ink(if over { 0.10 } else { 0.05 }));
                        g.stroke(r, 7.0, 1.0, t.ink(0.08));
                        g.text(self.s.keep_best, Font::Note, r, Align::Center, t.text());
                    }
                });
            }
            for i in self.shown_cells() {
                let (r, part) = self.shown_cell(i);
                let path = &gallery.files()[i].path;
                if part <= 0.0 || self.flow.hidden.as_ref() == Some(path) {
                    continue;
                }
                self.photo_tile(g, path, r, radius, part);
                if part < 0.9 {
                    continue;
                }
                self.badge(g, path, r, 7.0, self.look.size);
                if gallery.is_best(i) {
                    self.best_mark(g, r);
                }
                let chosen = self.is_chosen(path);
                self.tile_ring(g, r, radius, chosen || gallery.selected == Some(i), self.lit(i));
                if chosen {
                    let side = 22.0f32.min(r.w.min(r.h) * 0.45);
                    let apart = side * 0.3;
                    let mark = Rect::new(r.right() - side - apart, r.y + apart, side, side);
                    g.lift(mark, side * TICK_ROUND);
                    self.tick(g, mark);
                }
            }
        });
        self.gallery_edges(g);
        self.stuck_heading(g);
        if let Some((bar, thumb)) = gallery.bar() {
            let held = self.pressed == Some(Id::GalleryBar);
            let wide = if held { 1.0 } else { self.glow_of(Id::GalleryBar) };
            let w = 3.0 + 3.0 * wide;
            let line = |r: Rect| Rect::new(r.center().0 - w / 2.0, r.y, w, r.h);
            g.fill(line(bar), w / 2.0, t.ink(0.07 * wide));
            g.fill(line(thumb), w / 2.0, t.ink(0.38 + 0.17 * wide));
        }
    }

    fn person_card(&self, g: &Gfx, person: &Person, r: Rect, (face, lit): (Rect, f32)) {
        let (t, s) = (&self.theme, self.s);
        let bottom = face.bottom();
        let face = face.inset(-2.0 * lit);
        let radius = face.w / 2.0;
        g.lift(face, radius);
        match self.portraits.get(&person.id).and_then(Option::as_ref) {
            Some(b) => g.picture_tile(&b.bitmap, face, radius),
            None => {
                g.fill(face, radius, t.ink(0.06));
                g.symbol(Symbol::People, 34.0, face, t.ink(0.30));
            }
        }
        g.stroke(face.inset(0.5), radius - 0.5, 1.0, t.ink(0.10));
        if lit > 0.0 {
            g.stroke(face.inset(-1.5), radius + 1.5, 2.0, t.accent(lit));
        }
        let line = |y: f32, h: f32| Rect::new(r.x + 4.0, bottom + y, r.w - 8.0, h);
        let (name, font, ink) = match person.name.as_str() {
            "" => (s.nameless, Font::Body, t.dim()),
            name => (name, Font::Section, t.text()),
        };
        g.text(name, font, line(9.0, 20.0), Align::Center, ink);
        let count = s.count(person.files.len(), s.photos);
        g.text(&count, Font::Caption, line(28.0, 18.0), Align::Center, t.dim());
    }

    /// Tells which of several pictures is worth keeping.
    fn best_mark(&self, g: &Gfx, r: Rect) {
        let w = g.text_width(self.s.best, Font::Digits) + 14.0;
        if w > r.w - 12.0 {
            return;
        }
        let at = Rect::new(r.x + 7.0, r.y + 7.0, w, 21.0);
        g.fill(at, 5.0, rgba(0.0, 0.0, 0.0, 0.58));
        g.text(self.s.best, Font::Digits, at, Align::Center, rgba(1.0, 1.0, 1.0, 0.95));
    }

    /// A box to tick, where more than one thing can be chosen.
    fn check(&self, g: &Gfx, r: Rect, on: bool) {
        let (symbol, c) = match on {
            true => (Symbol::Checked, self.theme.accent(1.0)),
            false => (Symbol::SubfoldersOff, self.theme.dim()),
        };
        g.symbol(symbol, 22.0, r, c);
    }

    /// The square of something that is chosen.
    fn tick(&self, g: &Gfx, r: Rect) {
        let t = &self.theme;
        // The box in the icon lets the picture through.
        let v = if t.dark { 0.09 } else { 1.0 };
        g.fill(r, r.w * TICK_ROUND, rgba(v, v, v, 0.96));
        g.symbol(Symbol::Checked, r.w / TICK_BOX, r, t.accent(1.0));
    }

    /// `first` is the first file below it.
    fn heading_name(&self, heading: &Heading, first: usize) -> String {
        match heading {
            Heading::Day([y, m, d]) => shell::format_date([*y, *m, *d, 0, 0], &self.locale).0,
            Heading::Month(date) => shell::format_month(*date, &self.locale),
            Heading::Year(y) => y.to_string(),
            Heading::Format(ext) => ext.to_uppercase(),
            Heading::NoDate => self.s.no_date.to_owned(),
            Heading::Named => self.s.found_by_name.to_owned(),
            Heading::Written => self.s.found_by_text.to_owned(),
            Heading::Nearly => self.s.found_nearly.to_owned(),
            Heading::Seen => self.s.found_by_content.to_owned(),
            Heading::Called(name) => name.clone(),
            Heading::Alike => {
                let time = self.gallery.files().get(first).and_then(|e| e.modified);
                let date = time.and_then(shell::local_time);
                date.map_or(String::new(), |d| shell::format_date(d, &self.locale).0)
            }
            Heading::Like(name) => format!("{} «{name}»", self.s.alike_to),
        }
    }

    /// Stays at the top while what belongs to it goes by.
    fn stuck_heading(&self, g: &Gfx) {
        let (Some((heading, count, _)), Some(band)) = (self.gallery.stuck(), self.gallery.band())
        else {
            return;
        };
        // The pictures go under it, as under the bar above: what is seen behind it is
        // the window itself.
        let line = Rect { x: band.x + PAD, y: band.bottom() - STUCK, w: band.w, h: STUCK - 6.0 };
        g.clipped(band, 0.0, || {
            let name = self.heading_name(heading, 0);
            self.section(g, &name, count, line, Font::Found);
        });
        let (from, to) = (band.bottom(), band.bottom() + 12.0);
        let shadow = Rect::new(band.x + PAD, from, band.w - 2.0 * PAD, to - from);
        let a = if self.theme.dark { 0.6 } else { 0.28 };
        let stops = [(0.0, a), (0.3, 0.45 * a), (0.65, 0.12 * a), (1.0, 0.0)];
        g.faded(shadow, (0.0, from), (0.0, to), &stops, || {
            g.fill(shadow, 0.0, rgba(0.0, 0.0, 0.0, 1.0));
        });
    }

    /// Heading above a part of the gallery, with the number of things in it.
    fn section(&self, g: &Gfx, name: &str, count: usize, r: Rect, font: Font) {
        let t = &self.theme;
        let line = Rect { y: r.y + 6.0, h: r.h - 6.0, ..r };
        g.text(name, font, line, Align::Left, t.text());
        let x = line.x + g.text_width(name, font) + 10.0;
        // On the same line as the larger name.
        let rest = Rect::new(x, line.y - 0.8, 80.0, line.h);
        g.text(&count.to_string(), Font::Note, rest, Align::Left, t.dim());
    }

    /// A thumbnail, or what takes its place until it is there.
    fn photo_tile(&self, g: &Gfx, path: &std::path::Path, r: Rect, radius: f32, part: f32) {
        let t = &self.theme;
        let bitmap = self.tile(path);
        let fresh = if bitmap.is_some() { self.freshness(path) } else { 0.0 };
        if fresh < 1.0 {
            let left = part * (1.0 - fresh);
            g.fill(r, radius, t.ink(0.045 * left));
            g.icon('\u{E8B9}', Font::Icon, r, t.ink(0.22 * left));
        }
        let Some(b) = bitmap else { return };
        g.faint_tile(b, r, radius, part * fresh);
        let line = t.tile_line(self.tile_brightness(path).unwrap_or(0.5));
        if line.a > 0.0 {
            g.stroke(r.inset(0.5), radius, 1.0, Color { a: line.a * part * fresh, ..line });
        }
    }

    /// A ring at a small distance: it can be told from any picture.
    fn tile_ring(&self, g: &Gfx, r: Rect, radius: f32, selected: bool, lit: f32) {
        let ring = |d: f32, c| g.stroke(r.inset(-d), radius + d, 2.0, c);
        if selected {
            ring(3.0, self.theme.accent(1.0));
        } else if lit > 0.0 {
            ring(1.0 + 2.0 * lit, self.theme.ink(0.85 * lit));
        }
    }

    /// Shadow or light behind a thumbnail.
    fn shade_of(&self, path: &std::path::Path, r: Rect) -> (Rect, Shade) {
        (r, self.theme.tile_shade(self.tile_brightness(path).unwrap_or(0.5)))
    }

    /// The same for all in the gallery, also a little below the window.
    fn gallery_shades(&self) -> Vec<(Rect, Shade)> {
        let (gallery, area) = (&self.gallery, self.layout.canvas);
        let below: Vec<usize> = gallery.shapes(SOFT_REACH).map(|(i, _)| i).collect();
        let mut all = self.shown_cells();
        all.extend(below.into_iter().filter(|i| !all.contains(i)).collect::<Vec<_>>());
        let one = |i: usize| {
            let path = &gallery.files()[i].path;
            let (r, part) = self.shown_cell(i);
            let y = r.y.max(area.y);
            let r = Rect { y, h: r.bottom() - y, ..r };
            if part <= 0.0 || r.h <= 0.0 || self.flow.hidden.as_ref() == Some(path) {
                return None;
            }
            let (r, shade) = self.shade_of(path, r);
            Some((r, Shade { black: shade.black * part, white: shade.white * part }))
        };
        all.into_iter().filter_map(one).collect()
    }

    /// Softens the pictures where they are cut off at the top and the bottom.
    /// Only them: on the window beside them it would show as a bar.
    fn gallery_edges(&self, g: &Gfx) {
        let (gallery, area) = (&self.gallery, self.layout.canvas);
        let start = gallery.band().map_or(area.y, |b| b.bottom());
        let area = Rect { y: start, h: area.bottom() - start, ..area };
        let more = gallery.clamp(f32::MAX) - gallery.scroll;
        let radius = TILE_RADIUS * self.look.spread();
        let black = rgba(0.0, 0.0, 0.0, if self.theme.dark { 0.55 } else { 0.26 });
        for (top, room) in [(true, gallery.scroll), (false, more)] {
            let a = (room / 24.0).clamp(0.0, 1.0);
            let zone = |h: f32| {
                let y = if top { area.y } else { area.bottom() - h };
                Rect { y, h, ..area }
            };
            let end = zone(GALLERY_FADE.min(area.h / 2.0));
            let tiles: Vec<Rect> = self
                .shown_cells()
                .into_iter()
                .map(|i| self.shown_cell(i))
                .filter(|(_, part)| *part > 0.9)
                .map(|(r, _)| r)
                .filter(|r| r.y < end.bottom() && r.bottom() > end.y)
                .collect();
            if a <= 0.0 || tiles.is_empty() {
                continue;
            }
            let glass = g.blurred(zone(end.h + 9.0), 3.0);
            let (from, to) = if top { (end.y, end.bottom()) } else { (end.bottom(), end.y) };
            let stops = [(0.0, a), (0.35, 0.55 * a), (0.7, 0.15 * a), (1.0, 0.0)];
            g.faded(end, (0.0, from), (0.0, to), &stops, || {
                for r in tiles {
                    if let Ok(brush) = &glass {
                        g.fill_with(r, radius, brush);
                    }
                    g.fill(r, radius, black);
                }
            });
        }
    }

    /// Marks videos and moving pictures, this far from the corner. `size` is that of
    /// all pictures around it: their marks are to be alike.
    fn badge(&self, g: &Gfx, path: &std::path::Path, r: Rect, edge: f32, size: f32) {
        let video = folder::is_video(path);
        let text = if video {
            self.length(path).map(clock).unwrap_or_default()
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) {
            "GIF".to_owned()
        } else {
            return;
        };
        let white = rgba(1.0, 1.0, 1.0, 0.95);
        let plate = rgba(0.0, 0.0, 0.0, 0.58);
        // Smaller among small pictures, and closer to their corner.
        let k = (size / 130.0).clamp(BADGE_LEAST, 1.0);
        let edge = (edge * (k - BADGE_LEAST) / (1.0 - BADGE_LEAST)).max(3.0);
        let icon = if video { 16.0 } else { 0.0 };
        let words = if text.is_empty() { 0.0 } else { g.text_width(&text, Font::Digits) + 5.0 };
        let w = icon + words + 9.0;
        // Where there is little room, the letters come first.
        let edge = if video { edge } else { edge.min((r.w - w * k) / 2.0) };
        if w * k > r.w - 2.0 * edge + 0.1 {
            if video {
                // Too narrow for the length, but it has to be told from a photo.
                let half = (r.w.min(r.h) * 0.22).clamp(6.5, 12.0);
                let (x, y) = r.center();
                g.circle((x, y), half, plate);
                // The weight of a triangle is not in the middle of its frame.
                let at = Rect::new(x - half + half * 0.08, y - half, 2.0 * half, 2.0 * half);
                g.symbol(Symbol::Play, half * 1.15, at, white);
            }
            return;
        }
        let corner = (r.x + edge, r.bottom() - edge);
        g.scaled(k, corner, || {
            let b = Rect::new(corner.0, corner.1 - 21.0, w, 21.0);
            g.fill(b, 5.0, plate);
            if video {
                g.symbol(Symbol::Play, 12.0, Rect::new(b.x + 5.0, b.y, 14.0, b.h), white);
            }
            let rest = Rect::new(b.x + icon + 7.0, b.y, words, b.h);
            g.text(&text, Font::Digits, rest, Align::Left, white);
        });
    }

    // ---- Filmstrip and panel ----

    /// The handle on the upper edge of the filmstrip.
    fn film_grip(&self, g: &Gfx, film: Rect) {
        let Some(r) = self.layout.rect(Id::FilmGrip) else { return };
        let t = &self.theme;
        let held = self.pressed == Some(Id::FilmGrip);
        let near = if held { 1.0 } else { self.glow_of(Id::FilmGrip) };
        // Grows out of the strip: its lower corners are cut off with the rest.
        let above = Rect { h: film.y - r.y, ..r }.inset_xy(-1.0, 0.0);
        let whole = Rect { h: r.h + 12.0, ..r };
        g.clipped(above, 0.0, || {
            g.fill(whole, 7.0, t.card());
            g.fill(whole, 7.0, t.ink(0.05 + 0.07 * near));
            g.stroke(whole, 7.0, 1.0, t.faint());
        });
        g.symbol(Symbol::DoubleUp, 11.0, r, t.ink(0.6 + 0.3 * near));
    }

    fn film(&self, g: &Gfx) {
        let Some(film) = self.layout.film else { return };
        // The grip rises above it.
        let area = Rect { y: film.y - 22.0, h: film.h + 30.0, ..film.inset(-8.0) };
        self.arriving(g, area, (0.0, 34.0), self.opened(Card::Film), || self.film_card(g, film));
        self.keep_card(g, Card::Film, film, CARD_RADIUS, None);
    }

    fn film_card(&self, g: &Gfx, film: Rect) {
        let t = &self.theme;
        // Lifts the card off the window a little. Only around it: the card is
        // translucent, and a shadow below it would show.
        for i in 0..6 {
            let (d, k) = (i as f32 + 1.0, 1.0 - i as f32 / 6.0);
            let ring = film.inset(-d);
            let c = rgba(0.0, 0.0, 0.0, if t.dark { 0.17 } else { 0.05 } * k * k);
            g.stroke(Rect { y: ring.y + 1.0, ..ring }, CARD_RADIUS + d, 1.0, c);
        }
        g.fill(film, CARD_RADIUS, t.card());
        let current = self.index();
        let (before, after) = self.film_room();
        // The ends turn to glass as soon as there is something beyond them.
        let (before, after) = ((before / 48.0).min(1.0), (after / 48.0).min(1.0));
        let seen = self.strip.visible(film, self.film_scroll);
        let cell = |i| self.strip.cell(film, self.film_scroll, i);
        // Those just out of sight still shade what can be seen.
        let near = seen.start.saturating_sub(2)..(seen.end + 2).min(self.files.len());
        let shades: Vec<_> = near
            .filter(|_| self.shades)
            .map(|i| self.shade_of(&self.files[i].path, cell(i)))
            .collect();
        let cells = || {
            g.soft_shades(&shades);
            for i in seen.clone() {
                let cell = cell(i);
                self.photo_tile(g, &self.files[i].path, cell, 5.0, 1.0);
                self.badge(g, &self.files[i].path, cell, 4.0, cell.h);
                self.tile_ring(g, cell, 5.0, current == Some(i), self.lit(i));
            }
        };
        let inner = film.inset(1.0);
        let strip = || g.clipped(inner, CARD_RADIUS - 1.0, cells);
        let empty = g.snapshot(film).ok().filter(|_| before + after > 0.0);
        strip();
        if let Some(empty) = empty {
            self.film_ends(g, film, (before, after), &empty, strip);
        }
        g.stroke(film, CARD_RADIUS, 1.0, t.faint());
        self.film_grip(g, film);

        if let Some(bar) = self.layout.film_bar {
            let held = self.pressed == Some(Id::FilmBar);
            let wide = if held { 1.0 } else { self.glow_of(Id::FilmBar) };
            let thumb = self.strip.thumb(bar, self.film_scroll);
            let h = 3.0 + 3.0 * wide;
            let line = |r: Rect| Rect::new(r.x, r.center().1 - h / 2.0, r.w, h);
            g.fill(line(bar), h / 2.0, t.ink(0.07 * wide));
            g.fill(line(thumb), h / 2.0, t.ink(0.38 + 0.17 * wide));
        }
        for (id, icon, a) in
            [(Id::FilmPrev, Symbol::Previous, before), (Id::FilmNext, Symbol::Next, after)]
        {
            if let Some(r) = self.layout.rect(id).filter(|_| a > 0.02) {
                self.glass_button(g, id, icon, r, a);
            }
        }
    }

    /// Lets the pictures at the ends of the filmstrip turn to glass, and that to
    /// the plain card. `empty` is the card without them, `strip` draws them.
    fn film_ends(
        &self,
        g: &Gfx,
        film: Rect,
        (before, after): (f32, f32),
        empty: &(Rect, ID2D1Bitmap1),
        strip: impl FnOnce(),
    ) {
        let t = &self.theme;
        // The scroll bar below the pictures stays clear.
        let (inner, cells) = (film.inset(1.0), self.strip.row(film));
        let row = Rect { y: cells.y, h: cells.h, ..inner };
        let wide = FILM_FADE.min(row.w / 2.0);
        let near = (wide + 45.0).min(row.w);
        let side = |left: bool, w: f32| {
            let x = if left { row.x } else { row.right() - w };
            Rect { x, w, ..row }
        };
        // Has to be taken from the pictures before they fade.
        let glass = [(true, before), (false, after)]
            .map(|(left, a)| (left, a, g.blurred(side(left, near), 14.0)));

        g.put_back(empty);
        let k = wide / film.w;
        let left = [(0.0, 0.0), (0.2, 0.0), (0.5, 0.4), (1.0, 1.0)];
        let right = left.iter().rev().map(|(at, a)| (1.0 - at * k, 1.0 - after * (1.0 - a)));
        let left = left.iter().map(|(at, a)| (at * k, 1.0 - before * (1.0 - a)));
        let stops: Vec<_> = left.chain(right).collect();
        g.faded(film, (film.x, 0.0), (film.right(), 0.0), &stops, strip);

        for (left, a, brush) in glass {
            let Ok(brush) = brush else { continue };
            let end = side(left, wide);
            let (from, to) = if left { (end.x, end.right()) } else { (end.right(), end.x) };
            let stops =
                [(0.0, 0.0), (0.14, 0.3), (0.34, 1.0), (0.5, 0.85), (0.75, 0.3), (1.0, 0.0)]
                    .map(|(at, v)| (at, v * a));
            g.faded(end, (from, 0.0), (to, 0.0), &stops, || {
                // The gaps between the pictures leave the blur translucent.
                // Twice, it is dense enough to hide the sharp edges below it.
                g.fill_with(end, 0.0, &brush);
                g.fill_with(end, 0.0, &brush);
                if t.dark {
                    g.cap(end, 0.45);
                }
                g.fill(end, 0.0, t.flyout());
            });
        }
    }

    fn panel(&self, g: &Gfx) {
        let (Some(r), Some(kind)) = (self.layout.panel, self.panel) else { return };
        let part = self.opened(Card::Panel);
        self.blended(g, r.inset(-2.0), part, || {
            let aside = Matrix3x2::translation(34.0 * (1.0 - part), 0.0);
            g.within(&aside, || self.panel_card(g, r, kind));
        });
        self.keep_card(g, Card::Panel, r, CARD_RADIUS, None);
    }

    fn panel_card(&self, g: &Gfx, r: Rect, kind: Panel) {
        let t = &self.theme;
        g.fill(r, CARD_RADIUS, t.card());
        g.stroke(r, CARD_RADIUS, 1.0, t.faint());
        let title = match kind {
            Panel::Info => self.s.info,
            Panel::Text => self.s.text_title,
        };
        let (plate, lines) = &self.layout.panel_plate;
        let head = Rect::new(r.x + 18.0, r.y + 6.0, plate.x - r.x - 26.0, 36.0);
        g.text(title, Font::Title, head, Align::Left, t.text());
        g.fill(*plate, 7.0, t.ink(0.05));
        g.stroke(*plate, 7.0, 1.0, t.ink(0.08));
        self.dividers(g, lines);
        for (id, symbol) in [(Id::PanelCopy, Symbol::Copy), (Id::PanelClose, Symbol::Close)] {
            if let Some(r) = self.layout.rect(id) {
                let c = self.button_in(g, id, r, false, inner(7.0, ui::PLATE));
                g.symbol(symbol, 15.0, r, c);
            }
        }
        if let Some(r) = self.layout.rect(Id::PanelMarkdown) {
            let radius = inner(7.0, ui::PLATE);
            let c = self.button_in(g, Id::PanelMarkdown, r, false, radius);
            g.text("MD", Font::Digits, r, Align::Center, c);
        }
        let held = self.pressed == Some(Id::PanelEdge);
        let near = if held { 1.0 } else { self.glow_of(Id::PanelEdge) };
        if near > 0.0 {
            // Only shows itself to those who look for it.
            let h = 44.0f32.min(r.h);
            let line = Rect::new(r.x - ui::GAP / 2.0 - 1.5, r.center().1 - h / 2.0, 3.0, h);
            g.fill(line, 1.5, t.ink(0.45 * near));
        }
        g.clipped(r.inset(1.0), 0.0, || match kind {
            Panel::Info => self.info_panel(g, r),
            Panel::Text => self.text_panel(g, r),
        });
    }

    /// What pictures look like.
    fn view_switches(&self, g: &Gfx) {
        let s = self.s;
        let note = if self.wheel_leafs { s.wheel_leafs_note } else { s.wheel_zooms_note };
        self.switch(g, Id::Wheel, self.wheel_leafs, s.wheel_leafs, note);
        self.switch(g, Id::Shades, self.shades, s.shades, s.shades_note);
        self.switch(g, Id::Rounded, self.rounded, s.rounded, s.rounded_note);
        self.switch(g, Id::QuickDraw, self.quick_draw, s.quick_draw, s.quick_draw_note);
    }

    /// Rows with small buttons.
    fn choice_rows(&self, g: &Gfx) {
        let (t, s) = (&self.theme, self.s);
        for (choice, name) in [
            (Choice::Language, s.language),
            (Choice::Face, s.font),
            (Choice::UiScale, s.ui_scale),
            (Choice::TextScale, s.text_scale),
            (Choice::Scan, s.scan_pace),
            (Choice::Motion, s.animations),
            (Choice::Slide, s.slide_time),
            (Choice::Updates, s.updates),
        ] {
            let Some(r) = self.layout.rect(Id::Choice(choice)) else { continue };
            if self.prefs.is_none() {
                g.fill(r, 7.0, t.ink(0.035));
                g.stroke(r, 7.0, 1.0, t.faint());
            }
            let line = Rect::new(r.x + 13.0, r.y + 7.0, r.w - 26.0, 20.0);
            g.text(name, Font::Strong, line, Align::Left, t.text());
        }
        for l in Language::ALL {
            // In themselves, for whoever does not understand the current one.
            let name = match l {
                Language::Auto => s.automatic,
                Language::English => "English",
                Language::Russian => "Русский",
            };
            self.chip(g, Id::Language(l), name, self.language == l);
        }
        for m in Motion::ALL {
            let name = match m {
                Motion::System => s.motion_system,
                Motion::On => s.motion_on,
                Motion::Off => s.motion_off,
            };
            self.chip(g, Id::Motion(m), name, self.motion == m);
        }
        for u in Updates::ALL {
            let name = match u {
                Updates::Tell => s.updates_tell,
                Updates::Install => s.updates_install,
                Updates::Off => s.updates_off,
            };
            self.chip(g, Id::Updates(u), name, self.updates == u);
        }
        for p in SLIDES {
            self.chip(g, Id::Slide(p), &p.to_string(), self.slide == p);
        }
        for p in SCALES {
            self.chip(g, Id::UiScale(p), &p.to_string(), self.ui_scale == p);
        }
        for p in Pace::ALL {
            let name = format!("{}, {} %", self.pace_name(p), p.percent());
            self.chip(g, Id::Scan(p), &name, self.scan == Some(p));
        }
        for p in TEXT_SCALES {
            self.chip(g, Id::TextScale(p), &p.to_string(), self.text_scale == p);
        }
        for f in 0..FACES.len() as u8 {
            let Some(r) = self.layout.rect(Id::Face(f)) else { continue };
            let chosen = self.face == f;
            let c = self.button_in(g, Id::Face(f), r, chosen, 6.0);
            g.stroke(r, 6.0, 1.0, if chosen { t.accent(0.6) } else { t.ink(0.10) });
            let name = FACES[usize::from(f)];
            if r.h < 40.0 {
                // There is no room for more.
                let short = name.split(' ').next().unwrap_or(name);
                g.sample(short, (f, 11, false), r, c);
                continue;
            }
            let line = |y: f32, h: f32| Rect::new(r.x, r.y + y, r.w, h);
            g.sample(s.letters, (f, 20, true), line(5.0, 26.0), c);
            let c = if chosen { c } else { t.dim() };
            g.sample(name, (f, 11, false), line(33.0, 16.0), c);
        }
    }

    /// With a few words about it.
    fn scheme_name(&self, scheme: Scheme) -> (&'static str, &'static str) {
        let s = self.s;
        match scheme {
            Scheme::System => (s.scheme_system, s.scheme_system_note),
            Scheme::Light => (s.scheme_light, s.scheme_light_note),
            Scheme::Dark => (s.scheme_dark, s.scheme_dark_note),
        }
    }

    fn pace_name(&self, pace: Pace) -> &'static str {
        match pace {
            Pace::Slow => self.s.scan_slow,
            Pace::Fast => self.s.scan_fast,
        }
    }

    fn about_model(&self, brain: Brain) -> &'static str {
        match brain {
            Brain::Text => self.s.about_text,
            Brain::Formulas => self.s.about_formulas,
            Brain::Eraser => self.s.about_eraser,
            Brain::Cutter => self.s.about_cutter,
            Brain::Search => self.s.about_search,
            Brain::People => self.s.about_people,
            Brain::Icons => "",
        }
    }

    fn model_name(&self, brain: Brain) -> &'static str {
        match brain {
            Brain::Text => self.s.model_text,
            Brain::Formulas => self.s.model_formulas,
            Brain::Eraser => self.s.model_eraser,
            Brain::Cutter => self.s.model_cutter,
            Brain::Search => self.s.model_search,
            Brain::People => self.s.model_people,
            Brain::Icons => self.s.icons_section,
        }
    }

    /// Something in the settings that is either on or off.
    fn switch(&self, g: &Gfx, id: Id, on: bool, name: &str, note: &str) {
        let (Some(r), t) = (self.layout.rect(id), &self.theme) else { return };
        self.row(g, id, r);
        let top = r.center().1 - 25.0;
        let line = |y: f32, h: f32| Rect::new(r.x + 13.0, top + y, r.w - 72.0, h);
        g.text(name, Font::Strong, line(6.0, 20.0), Align::Left, t.text());
        g.text(note, Font::Caption, line(26.0, 18.0), Align::Left, t.dim());

        self.toggle(g, id, (r.right() - 52.0, r.center().1), on);
    }

    /// Below something that can be set.
    fn row(&self, g: &Gfx, id: Id, r: Rect) {
        if self.prefs.is_some() {
            // It lies on a plate together with others.
            return g.fill(r.inset(4.0), 6.0, self.theme.ink(0.05 * self.glow_of(id)));
        }
        g.fill(r, 7.0, self.theme.ink(0.035 + 0.04 * self.glow_of(id)));
        g.stroke(r, 7.0, 1.0, self.theme.faint());
    }

    /// Begins at `x`, with its middle at `y`.
    fn toggle(&self, g: &Gfx, id: Id, (x, y): (f32, f32), on: bool) {
        let (t, track) = (&self.theme, Rect::new(x, y - 10.0, 40.0, 20.0));
        self.note_state(id, on);
        let held = self.pressed == Some(id) && self.hover == Some(id);
        let to = if on { 1.0 } else { 0.0 };
        let part = self.flow.motion.follow(Key::Knob(id), to, SMOOTH).clamp(0.0, 1.0);
        // The knob gets longer where it is held.
        let long = self.flow.motion.follow(Key::Press(id), if held { 1.0 } else { 0.0 }, SMOOTH);
        g.fill(track, 10.0, t.accent(part));
        g.stroke(track, 10.0, 1.2, t.ink(0.5 * (1.0 - part)));
        let inside = if t.dark { rgba(0.0, 0.0, 0.0, 0.9) } else { rgba(1.0, 1.0, 1.0, 1.0) };
        let (radius, long) = (mix(5.8, 6.5, part), 4.0 * long.max(0.0));
        let at = mix(track.x + 10.0, track.right() - 10.0 - long, part);
        let knob = Rect::new(at - radius, y - radius, 2.0 * radius + long, 2.0 * radius);
        g.fill(knob, radius, blend(t.ink(0.65), inside, part));
    }

    fn info_panel(&self, g: &Gfx, r: Rect) {
        let info = self.info(Some(g));
        let over = self.mouse.filter(|_| self.hover == Some(Id::Panel));
        let tones = self.picture().and_then(|p| p.tones.as_ref());
        self.info_blocks(g, r, &info, tones, over);
        let area = Rect { y: r.y + INFO_TOP - 2.0, h: r.h - INFO_TOP, ..r };
        let room = info.height - r.h;
        if room > 0.0 {
            // How far down one is.
            let h = area.h * r.h / info.height;
            let y = area.y + (area.h - h) * (self.text_scroll / room).clamp(0.0, 1.0);
            let bar = Rect::new(r.right() - 8.0, y + 4.0, 3.0, h - 12.0);
            g.fill(bar, 1.5, self.theme.ink(0.3));
        }
    }

    fn info_blocks(
        &self,
        g: &Gfx,
        r: Rect,
        info: &Info,
        tones: Option<&Tones>,
        over: Option<(f32, f32)>,
    ) {
        let (t, s) = (&self.theme, self.s);
        let area = Rect { y: r.y + INFO_TOP - 2.0, h: r.h - INFO_TOP, ..r };
        g.clipped(area, 0.0, || {
            for plate in &info.plates {
                g.fill(*plate, 7.0, t.ink(0.035));
                g.stroke(*plate, 7.0, 1.0, t.faint());
            }
            for (block, at) in &info.blocks {
                let line = |y: f32, h: f32| Rect::new(at.x + 13.0, at.y + y, at.w - 26.0, h);
                let first = info.plates.iter().any(|p| p.y == at.y);
                let pointed = over.is_some_and(|(x, y)| y > area.y && at.contains(x, y));
                let react = || {
                    if pointed {
                        g.fill(at.inset(3.0), 5.0, t.ink(0.055));
                    }
                };
                match block {
                    Block::Name(name, kind) => {
                        react();
                        g.text(name, Font::Strong, line(5.0, 20.0), Align::Left, t.text());
                        g.text(kind, Font::Caption, line(24.0, 18.0), Align::Left, t.dim());
                    }
                    Block::Tones | Block::Sound => {
                        if !first {
                            g.fill(line(0.0, 1.0), 0.0, t.faint());
                        }
                        let colors = matches!(block, Block::Tones);
                        let (title, note) = match colors {
                            true => (s.chart_colors, s.chart_colors_note),
                            false => (s.chart_sound, s.chart_sound_note),
                        };
                        g.text(title, Font::Strong, line(8.0, 20.0), Align::Left, t.text());
                        g.text(note, Font::Caption, line(27.0, 18.0), Align::Left, t.dim());
                        let chart = line(53.0, 52.0);
                        match tones.filter(|_| colors) {
                            Some(tones) => self.tones_of(g, chart, tones),
                            None if colors => {}
                            None => self.sound(g, chart),
                        }
                    }
                    Block::Fact(f) => {
                        if !first {
                            g.fill(line(0.0, 1.0), 0.0, t.faint());
                        }
                        react();
                        let icon = Rect::new(at.x + 9.0, at.y, 28.0, 52.0);
                        self.any_icon(g, f.icon, icon, t.ink(if t.dark { 0.8 } else { 0.7 }));
                        let line = |y, h| Rect::new(at.x + 46.0, at.y + y, at.w - 58.0, h);
                        g.text(f.label, Font::Caption, line(7.0, 18.0), Align::Left, t.dim());
                        let aside = match f.aside.as_str() {
                            "" => 0.0,
                            s => g.text_width(s, Font::Caption) + 8.0,
                        };
                        let all = line(25.0, 20.0);
                        let value = Rect { w: all.w - aside, ..all };
                        g.text(&f.value, Font::Strong, value, Align::Left, t.text());
                        g.text(&f.aside, Font::Digits, all, Align::Right, t.dim());
                        if !f.below.is_empty() {
                            let r = line(44.0, 18.0);
                            let s = shortened(&f.below, r.w, |s| g.text_width(s, Font::Caption));
                            g.text(&s, Font::Caption, r, Align::Left, t.dim());
                        }
                    }
                    Block::Settings(all, columns) => {
                        if !first {
                            g.fill(line(0.0, 1.0), 0.0, t.faint());
                        }
                        let w = at.w / *columns as f32;
                        for (i, (value, label)) in all.iter().enumerate() {
                            let (row, column) = (i / columns, i % columns);
                            let (x, top) = (at.x + column as f32 * w, at.y + row as f32 * 50.0);
                            let cell = |y, h| Rect::new(x + 6.0, top + y, w - 12.0, h);
                            g.text(value, Font::Strong, cell(7.0, 20.0), Align::Center, t.text());
                            g.text(label, Font::Caption, cell(26.0, 18.0), Align::Center, t.dim());
                            if column > 0 {
                                g.fill(Rect::new(x, top + 11.0, 1.0, 28.0), 0.0, t.faint());
                            } else if row > 0 {
                                g.fill(line(row as f32 * 50.0, 1.0), 0.0, t.faint());
                            }
                        }
                    }
                    Block::Folder(f) => {
                        react();
                        // Stands out by its icon, however short or plain the name is.
                        let tile = Rect::new(at.x + 11.0, at.y + 11.0, 40.0, 40.0);
                        g.fill(tile, 8.0, t.accent(0.15));
                        g.symbol(f.icon, 22.0, tile, t.accent(1.0));
                        let line = |y, h| Rect::new(at.x + 62.0, at.y + y, at.w - 92.0, h);
                        let up = if f.inside.is_empty() { 9.0 } else { 0.0 };
                        let name = line(11.0 + up, 22.0);
                        g.text(&f.name, Font::Section, name, Align::Left, t.text());
                        let r = line(33.0, 18.0);
                        let nice = |s: &str| s.trim_end_matches('\\').replace('\\', " › ");
                        let width = |s: &str| g.text_width(&nice(s), Font::Caption);
                        let inside = nice(&shortened(&f.inside, r.w, width));
                        g.text(&inside, Font::Caption, r, Align::Left, t.dim());
                        let arrow = Rect::new(at.right() - 28.0, at.y, 18.0, at.h);
                        g.icon('\u{E76C}', Font::IconCaption, arrow, t.dim());
                    }
                    Block::Note(text) => {
                        g.text(text, Font::Caption, line(1.0, 20.0), Align::Center, t.dim());
                    }
                }
            }
        });
    }

    /// How often which brightness occurs, from dark to bright. More room means
    /// more steps, not wider ones.
    fn tones_of(&self, g: &Gfx, r: Rect, tones: &Tones) {
        let t = &self.theme;
        let steps = (r.w / 4.0).round().clamp(48.0, 128.0) as usize;
        let mut bars = tones.each_ref().map(|channel| spread(channel, steps));
        // Plain black and white at the ends would dwarf everything else.
        let inner = bars.iter().flat_map(|c| &c[1..steps - 1]).copied().fold(0.0, f32::max);
        let most = if inner > 0.0 { inner } else { 1.0 };
        // The root lets one see what there is little of.
        bars.iter_mut().flatten().for_each(|v| *v = (*v / most).min(1.0).sqrt());

        // Whole pixels: otherwise, there would be fine lines between the steps.
        let k = if t.dark { 1.0 } else { 0.80 };
        g.fill(Rect { y: r.bottom(), h: 1.0, ..r }, 0.0, t.ink(0.14));
        for i in 0..steps {
            let [left, right] =
                [i, i + 1].map(|i| g.snapped((r.x + r.w * i as f32 / steps as f32, r.y)).0);
            // From the lowest to the highest; up to each of them, light of that
            // channel is mixed with that of those that reach farther.
            let mut order = [0, 1, 2];
            order.sort_by(|a, b| bars[*a][i].total_cmp(&bars[*b][i]));
            let mut y = r.bottom();
            for (n, channel) in order.into_iter().enumerate() {
                let top = g.snapped((r.x, r.bottom() - bars[channel][i] * r.h)).1;
                if top < y {
                    let mixed = order[n..].iter().fold(0, |all, c| all | 1 << c);
                    let [cr, cg, cb] = MIXED[mixed].map(|v| v * k);
                    let part = Rect::new(left, top, right - left, y - top);
                    g.fill(part, 0.0, rgba(cr, cg, cb, 0.88));
                    y = top;
                }
            }
        }
        let below = Rect::new(r.x, r.bottom() + 4.0, r.w, 16.0);
        for (name, align) in [
            (self.s.shadows, Align::Left),
            (self.s.midtones, Align::Center),
            (self.s.highlights, Align::Right),
        ] {
            g.text(name, Font::Caption, below, align, t.dim());
        }
    }

    /// How loud which notes are, from low to high. Here too, there are more bars if
    /// there is more room.
    fn sound(&self, g: &Gfx, r: Rect) {
        let t = &self.theme;
        const SIDE: f32 = 34.0;
        for db in [-10.0f32, -30.0, -50.0] {
            let y = r.bottom() - sound::height(db) * r.h;
            g.fill(Rect::new(r.x + SIDE, y, r.w - SIDE, 1.0), 0.0, t.ink(0.07));
            let label = Rect::new(r.x, y - 7.5, SIDE - 6.0, 16.0);
            let number = format!("−{:.0}", -db);
            g.text(&number, Font::Digits, label, Align::Right, t.dim());
        }
        let r = Rect::new(r.x + SIDE, r.y, r.w - SIDE, r.h);
        let count = (r.w / 7.5).round().clamp(20.0, 64.0) as usize;
        let wide = r.w / count as f32;
        let w = (wide - 2.5).max(1.5);
        for i in 0..count {
            let [from, to] = [i, i + 1].map(|i| i * BANDS / count);
            let v = self.live.sound[from..to].iter().copied().fold(0.0, f32::max);
            let h = 2.0 + v * (r.h - 2.0);
            let bar = Rect::new(r.x + i as f32 * wide + (wide - w) / 2.0, r.bottom() - h, w, h);
            g.fill(bar, (w / 2.0).min(h / 2.0), t.accent(0.45 + 0.55 * v));
        }

        // As many frequencies as fit.
        let name = |f: f32| match f {
            f if f < 1000.0 => format!("{f:.0}"),
            f => format!("{:.0}{}", f / 1000.0, self.s.thousand),
        };
        let choices: [&[f32]; 4] = [
            &[50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0],
            &[50.0, 200.0, 1000.0, 5000.0, 10_000.0],
            &[100.0, 1000.0, 10_000.0],
            &[1000.0],
        ];
        let labels = |all: &[f32]| -> Vec<(String, Rect)> {
            let one = |f: &f32| {
                let name = name(*f);
                let w = g.text_width(&name, Font::Digits) + 2.0;
                let x = r.x + sound::place(*f) * r.w - w / 2.0;
                // Those at the ends stay below the chart.
                let x = x.min(r.right() - w).max(r.x);
                (name, Rect::new(x, r.bottom() + 4.0, w, 16.0))
            };
            all.iter().map(one).collect()
        };
        let apart =
            |all: &Vec<(String, Rect)>| all.windows(2).all(|p| p[1].1.x > p[0].1.right() + 9.0);
        let fitting = choices.into_iter().map(labels).find(apart).unwrap_or_default();
        for (name, at) in fitting {
            g.text(&name, Font::Digits, at, Align::Center, t.dim());
        }
    }

    // ---- Saving in another format or size ----

    fn export_window(&self, g: &Gfx) {
        if let (Some(e), Some(d)) = (&self.export, &self.layout.dialog) {
            self.window(g, Card::Export, d.card, || self.export_card(g, e, d));
        }
    }

    /// Something that has to be answered before anything else, on top of everything.
    fn window(&self, g: &Gfx, card: Card, r: Rect, draw: impl FnOnce()) {
        let whole = Rect::new(0.0, 0.0, self.width(), self.height());
        let part = self.opened(card);
        self.blended(g, whole, part, || {
            g.veil(whole, if self.theme.dark { 0.40 } else { 0.18 });
            g.scaled(0.95 + 0.05 * part, r.center(), || {
                self.flyout(g, r, 12.0);
                draw();
            });
        });
        self.keep_card(g, card, whole, 0.0, None);
    }

    fn export_card(&self, g: &Gfx, e: &Export, d: &Dialog) {
        let (t, s) = (&self.theme, self.s);
        let line = |y: f32, h: f32| Rect::new(d.preview.x, d.card.y + y, d.card.w - 36.0, h);
        let title = if e.resizing { s.resize } else { s.save_as };
        g.text(title, Font::Section, line(11.0, 24.0), Align::Left, t.text());
        let name = e.path.file_name().unwrap_or_default().to_string_lossy();
        g.text(&name, Font::Caption, line(34.0, 16.0), Align::Left, t.dim());

        g.fill(d.preview, 8.0, t.ink(0.045));
        let place = self.preview_place().unwrap_or_default();
        let seen = place.meet(d.preview);
        // The corners of the picture, or of the hole it is seen through.
        let radius = if e.view.fit { 4.0f32.min(place.w.min(place.h) / 4.0) } else { 8.0 };
        let made = e.made.as_ref().and_then(|m| m.texture.as_ref());
        if let Some(texture) = made {
            g.clipped(seen, radius, || g.image(&texture.bitmap, place));
        } else if let Some(thumb) = self.thumb(&e.path).filter(|_| self.orientation().turns == 0) {
            g.clipped(seen, radius, || g.picture_tile(thumb, place, 0.0));
        }
        if let Some(r) = self.layout.rect(Id::PreviewFit).filter(|_| !e.view.fit) {
            self.flyout(g, r, PLATE_RADIUS);
            let c = self.button_in(g, Id::PreviewFit, r.inset(4.0), false, STATE_RADIUS);
            self.one_to_one(g, r, c);
        }

        let half = d.sizes.h / 2.0;
        let about = |what: &str, format: &str, (w, h): (u32, u32), bytes: &str| {
            format!("{what}: {format}  ·  {w} × {h}  ·  {bytes}")
        };
        let before = about(s.before, e.was, e.from, &s.size(e.bytes));
        let row = Rect { h: half, ..d.sizes };
        g.text(&before, Font::Caption, row, Align::Left, t.dim());
        let bytes = match &e.made {
            _ if e.failed => s.failed.to_owned(),
            Some(m) => s.size(m.bytes()),
            None => s.counting.to_owned(),
        };
        let after = about(s.after, e.format.name(), e.size, &bytes);
        let c = if e.is_ready() { t.text() } else { t.dim() };
        g.text(&after, Font::Caption, Rect { y: row.bottom(), ..row }, Align::Left, c);

        for (label, name) in d.labels.iter().zip([s.format, s.quality, s.size_title]) {
            g.text(name, Font::Caption, *label, Align::Left, t.dim());
        }
        for f in Format::ALL {
            self.chip(g, Id::Format(f), f.name(), e.format == f);
        }
        let label = d.labels[1];
        if let Some(r) = self.layout.rect(Id::Quality) {
            g.text(&e.quality.to_string(), Font::Caption, label, Align::Right, t.text());
            self.track(g, Id::Quality, r.inset_xy(8.0, 0.0), e.quality_at());
        } else {
            let r = Rect { y: label.bottom() + 4.0, h: 22.0, ..label };
            g.text(s.lossless, Font::Body, r, Align::Left, t.text());
        }
        for (i, field) in e.sides.iter().enumerate() {
            let id = Id::Side(i as u8);
            let (Some(r), Some((area, moved))) = (self.layout.rect(id), self.side_area(i)) else {
                continue;
            };
            self.plate(g, r, self.glow_of(id));
            if field.active {
                g.stroke(r, PLATE_RADIUS, 1.5, t.accent(0.9));
            }
            self.typed_text(g, field, area, moved, "");
            if i == 0 {
                let between = Rect { x: r.right(), w: 24.0, ..r };
                g.text("×", Font::Body, between, Align::Center, t.dim());
            }
        }
        for p in PERCENTS {
            self.chip(g, Id::Percent(p), &format!("{p} %"), e.size == e.percent(p));
        }
        let kept = e.format.holds_exif();
        let note = if kept { s.keep_exif_note } else { s.no_exif_note };
        self.switch(g, Id::KeepExif, e.exif && kept, s.keep_exif, note);

        let note = if e.replaces() { s.original_goes } else { s.original_stays };
        g.text(note, Font::Caption, d.note, Align::Center, t.dim());
        if let Some(r) = self.layout.rect(Id::Cancel) {
            self.plate(g, r, self.glow_of(Id::Cancel));
            g.text(s.cancel, Font::Body, r, Align::Center, t.text());
        }
        if let (Some(a), Some(b)) = (self.layout.rect(Id::Save), self.layout.rect(Id::SaveMenu)) {
            let both = Rect { w: b.right() - a.x, ..a };
            let ink = if t.dark { rgba(0.0, 0.0, 0.0, 0.9) } else { rgba(1.0, 1.0, 1.0, 1.0) };
            g.fill(both, PLATE_RADIUS, t.accent(if e.failed { 0.35 } else { 0.74 }));
            g.stroke(both, PLATE_RADIUS, 1.0, t.ink(0.12));
            for (r, id) in [(a, Id::Save), (b, Id::SaveMenu)] {
                let glow = self.glow_of(id);
                g.clipped(r, 0.0, || {
                    g.fill(both, PLATE_RADIUS, Color { a: 0.12 * glow, ..ink });
                });
            }
            let line = Rect::new(a.right(), a.y + 8.0, 1.0, a.h - 16.0);
            g.fill(line, 0.0, Color { a: 0.35, ..ink });
            let wide = 18.0 + 8.0 + g.text_width(s.save, Font::Strong);
            let at = Rect::new(a.center().0 - wide / 2.0, a.y, 18.0, a.h);
            g.symbol(Symbol::Save, 18.0, at, ink);
            let label = Rect::new(at.right() + 8.0, a.y, wide, a.h);
            g.text(s.save, Font::Strong, label, Align::Left, ink);
            g.icon('\u{E70D}', Font::IconCaption, b, ink);
        }
    }

    /// Asks whether to delete several files.
    fn question_window(&self, g: &Gfx) {
        if let (Some(q), Some(card)) = (&self.question, self.layout.question) {
            self.window(g, Card::Question, card, || self.question_card(g, q, card));
        }
    }

    fn question_card(&self, g: &Gfx, q: &Question, card: Rect) {
        let (t, s) = (&self.theme, self.s);
        let line = |y: f32, h: f32| Rect::new(card.x + 20.0, card.y + y, card.w - 40.0, h);
        let [no, yes] = q.answers(s, self.for_good);
        let many_new = format!("{}: {}", s.new_files, self.unseen.waiting);
        let (title, note) = match &q.about {
            About::Leaving if self.editor.is_some() => (s.unsaved_drawing.to_owned(), s.edits_lost),
            About::Discarding if self.editor.is_some() => {
                (s.discard_drawing.to_owned(), s.edits_note)
            }
            About::Applying(files) => {
                let title = format!("{} {}?", s.apply_question, s.count(files.len(), s.files));
                (title, s.apply_note)
            }
            About::Networks => (s.ask_networks.to_owned(), s.ask_networks_note),
            About::Finding => (s.ask_search.to_owned(), s.ask_search_note),
            About::Likeness => (s.ask_likeness.to_owned(), s.ask_likeness_note),
            About::People => (s.ask_people.to_owned(), s.ask_people_note),
            About::Map => (s.ask_map.to_owned(), s.ask_map_note),
            About::Texts if !self.has(Brain::Text) => (s.ask_texts.to_owned(), s.ask_texts_get),
            About::Texts => (s.ask_texts.to_owned(), s.ask_texts_note),
            About::ForgettingTexts => (s.forget_texts.to_owned(), s.forget_texts_note),
            About::Hiding(_) => (s.ask_hide.to_owned(), s.ask_hide_note),
            About::Resetting => (s.ask_reset.to_owned(), s.ask_reset_note),
            About::Crashed(_) => (s.crashed.to_owned(), s.crashed_note),
            About::NoIcons => (s.ask_no_icons.to_owned(), s.ask_no_icons_note),
            About::Scanning(_) if self.unseen.waiting > 0 => {
                (s.ask_scan.to_owned(), many_new.as_str())
            }
            About::Scanning(_) if self.is_getting(Brain::Search) => {
                (s.ask_scan.to_owned(), s.ask_scan_later_note)
            }
            About::Scanning(_) => (s.ask_scan.to_owned(), s.ask_scan_note),
            About::Forgetting(brain) => {
                let title = format!("{} «{}»?", s.delete_model, self.model_name(*brain));
                let note = match brain {
                    Brain::Text => s.without_text,
                    Brain::Formulas => s.without_formulas,
                    Brain::Eraser => s.without_eraser,
                    Brain::Cutter => s.without_cutter,
                    Brain::Search => s.without_search,
                    Brain::People => s.without_people,
                    // Asked in other words.
                    Brain::Icons => s.ask_no_icons_note,
                };
                (title, note)
            }
            About::Leaving => (s.unsaved_drawing.to_owned(), s.unsaved_note),
            About::Discarding => (s.discard_drawing.to_owned(), s.discard_note),
            About::Deleting(files) | About::DeletingAlike(files) => {
                let what = if self.for_good { s.delete_forever } else { s.to_bin };
                let title = format!("{what}: {}?", s.count(files.len(), s.files));
                let note = match (&q.about, self.for_good) {
                    (About::DeletingAlike(_), true) => s.destroy_alike_note,
                    (_, true) => s.destroy_note,
                    (About::DeletingAlike(_), _) => s.delete_alike_note,
                    _ => s.delete_note,
                };
                (title, note)
            }
        };
        // Some names are long.
        let fits = |f: &Font| g.text_width(&title, *f) <= card.w - 40.0;
        let font = [Font::Title, Font::Section].into_iter().find(fits).unwrap_or(Font::Strong);
        g.text(&title, font, line(15.0, 26.0), Align::Left, t.text());
        g.text(note, Font::Caption, line(44.0, 20.0), Align::Left, t.dim());
        for id in self.choices(q) {
            let Some(r) = self.layout.rect(id) else { continue };
            let mut aside = String::new();
            let (on, label) = match (id, &q.about) {
                (Id::HideOther, _) => (false, s.add_folder.to_owned()),
                (Id::Want(n), About::Hiding(folders)) => {
                    let f = &folders[usize::from(n)];
                    aside = s.count(f.count, s.files);
                    (f.hide, f.label.clone())
                }
                (Id::Want(n), About::Scanning(chosen)) => {
                    let pace = Pace::ALL[usize::from(n)];
                    aside = format!("{} {} {}", s.up_to, pace.percent(), s.of_processor);
                    (pace == *chosen, self.pace_name(pace).to_owned())
                }
                (Id::Want(n), About::Finding) => {
                    let brain = FINDERS[usize::from(n)];
                    let mb = (brain.bytes() as f64 / 1e6).round();
                    aside = match self.models[brain as usize] {
                        true => s.model_here.to_owned(),
                        false => format!("{mb} {}", s.mb),
                    };
                    let name = if n == 0 { s.finds_content } else { s.finds_text };
                    (q.wants[usize::from(n)], name.to_owned())
                }
                (Id::Want(n), _) => {
                    let brain = NETWORKS[usize::from(n)];
                    let mb = (brain.bytes() as f64 / 1e6).round();
                    let label = format!("{}, {mb} {}", self.model_name(brain), s.mb);
                    (q.wants[usize::from(n)], label)
                }
                _ => (q.not_again, s.not_again.to_owned()),
            };
            g.fill(r, 6.0, t.ink(0.06 * self.glow_of(id)));
            self.note_state(id, on);
            let mark = Rect::new(r.x + 8.0, r.center().1 - 9.0, 18.0, 18.0);
            if id == Id::HideOther {
                g.symbol(Symbol::Plus, 18.0, mark, t.text());
            } else if matches!(q.about, About::Scanning(_)) {
                // Only one of them can be chosen.
                g.ring(mark.center(), 8.2, 1.5, if on { t.accent(1.0) } else { t.ink(0.45) });
                if on {
                    g.circle(mark.center(), 4.4, t.accent(1.0));
                }
            } else {
                self.check(g, mark, on);
            }
            let at = Rect::new(mark.right() + 10.0, r.y, r.right() - mark.right() - 14.0, r.h);
            let at = Rect { w: at.w - 8.0, ..at };
            g.text(&aside, Font::Caption, at, Align::Right, t.dim());
            let beside =
                if aside.is_empty() { 0.0 } else { g.text_width(&aside, Font::Caption) + 10.0 };
            let at = Rect { w: at.w - beside, ..at };
            g.text(&label, Font::Body, at, Align::Left, t.text());
        }
        if q.prefers_no() {
            self.main_button(g, Id::No, no);
            return self.plain_button(g, Id::Yes, yes);
        }
        self.plain_button(g, Id::No, no);
        self.main_button(g, Id::Yes, yes);
    }

    fn plain_button(&self, g: &Gfx, id: Id, name: &str) {
        if let Some(r) = self.layout.rect(id) {
            self.plate(g, r, self.glow_of(id));
            g.text(name, Font::Body, r, Align::Center, self.theme.text());
        }
    }

    /// What most people are going to click on.
    fn main_button(&self, g: &Gfx, id: Id, name: &str) {
        let (Some(r), t) = (self.layout.rect(id), &self.theme) else { return };
        let v = if t.dark { 0.0 } else { 1.0 };
        let ink = rgba(v, v, v, 0.92);
        g.fill(r, PLATE_RADIUS, t.accent(1.0));
        g.fill(r, PLATE_RADIUS, Color { a: 0.12 * self.glow_of(id), ..ink });
        g.text(name, Font::Strong, r, Align::Center, ink);
    }

    /// A small button that is one of several choices.
    fn chip(&self, g: &Gfx, id: Id, name: &str, chosen: bool) {
        let (Some(r), t) = (self.layout.rect(id), &self.theme) else { return };
        let c = self.button_in(g, id, r, chosen, 6.0);
        g.stroke(r, 6.0, 1.0, blend(t.ink(0.10), t.accent(0.6), self.on_part(id, chosen)));
        g.text(name, Font::Caption, r, Align::Center, c);
    }

    // ---- Overlays ----

    /// Card for things that float above the window.
    fn flyout(&self, g: &Gfx, r: Rect, radius: f32) {
        g.frosted(r, radius, self.theme.flyout());
        g.stroke(r, radius, 1.0, self.theme.faint());
    }

    fn menu(&self, g: &Gfx, m: &Menu) {
        if let Some(parent) = &m.parent {
            self.menu(g, parent);
        }
        let r = m.rect;
        let card = Card::Menu(r.x as i32, r.y as i32);
        // Unfolds away from what it belongs to.
        let up = self.layout.rect(m.owner).is_some_and(|o| o.h < r.h && o.y > r.center().1);
        let part = self.opened(card);
        let h = r.h * (0.45 + 0.55 * part);
        let y = if up { r.bottom() - h } else { r.y };
        let left = (r.h - h) * if up { 0.35 } else { -0.35 };
        self.blended(g, r.inset(-16.0), between(part, 0.0, 0.6), || {
            let shown = Rect { y, h, ..r };
            self.flyout(g, shown, 8.0);
            g.clipped(shown.inset(1.0), 0.0, || {
                g.within(&Matrix3x2::translation(0.0, left), || self.menu_items(g, m));
            });
        });
        self.keep_card(g, card, r, 8.0, None);
    }

    fn menu_items(&self, g: &Gfx, m: &Menu) {
        let t = &self.theme;
        for (i, item) in m.items.iter().enumerate() {
            let r = if i < m.buttons { m.button(i) } else { m.row(i) };
            if r.bottom() < m.rect.y || r.y > m.rect.bottom() {
                continue;
            }
            if item.line_above {
                let y = r.y - crate::app::MENU_LINE / 2.0;
                g.fill(Rect::new(m.rect.x + 1.0, y, m.rect.w - 2.0, 1.0), 0.0, t.faint());
            }
            if item.action == Action::ZoomSlider {
                self.zoom_slider(g, r);
                continue;
            }
            let glow = self.row_glow(m.rect, i, m.selected == Some(i));
            if glow > 0.0 {
                let part = if i < m.buttons { r } else { r.inset_xy(0.0, 1.0) };
                g.fill(part, 5.0, t.ink(0.075 * glow));
            }
            if i < m.buttons {
                if let Some(icon) = item.icon {
                    self.any_icon(g, icon, r, t.text());
                }
                continue;
            }
            let mut x = r.x + 12.0;
            if let Some(icon) = item.icon {
                let at = Rect::new(r.x + 9.0, r.y, 22.0, r.h);
                let program = match item.action {
                    Action::OpenWith(i) => self.program_icon(i),
                    _ => None,
                };
                match program {
                    Some(b) => g.image(b, at.inset_xy(1.0, 8.0)),
                    None => self.any_icon(g, icon, at, t.text()),
                }
                x = r.x + 41.0;
            }
            if let Some(on) = item.checked {
                let at = Rect::new(r.x + 9.0, r.y, 22.0, r.h);
                if m.owner == Id::Formats {
                    self.check(g, at, on);
                } else if on {
                    g.symbol(Symbol::Done, SYMBOL, at, t.accent(1.0));
                }
                x = r.x + 41.0;
            }
            let label = Rect::new(x, r.y, r.right() - x - 10.0, r.h);
            g.text(&item.label, Font::Body, label, Align::Left, t.text());
            g.text(&item.keys, Font::Caption, label, Align::Right, t.dim());
            if item.action.leads_on() {
                let at = Rect::new(r.right() - 26.0, r.y, 18.0, r.h);
                g.icon('\u{E76C}', Font::IconCaption, at, t.dim());
            }
        }
    }

    /// A short message drops in from above, tells how long it is going to stay, and
    /// can be sent away.
    fn toast(&self, g: &Gfx) {
        let (Some(text), Some([r, close])) = (&self.toast, self.toast_card(Some(g))) else {
            return;
        };
        let t = &self.theme;
        let card = Card::Toast(self.flow.toasts);
        let part = self.flow.motion.from(Key::Card(card), 0.0, 1.0, LIVELY);
        let down = -(r.bottom() + 6.0).min(64.0) * (1.0 - part);
        let [r, close] = [r, close].map(|r| Rect { y: r.y + down, ..r });
        self.blended(g, r.inset(-28.0), between(part, 0.0, 0.7), || {
            g.halo(r, BAR_RADIUS, 22.0, if t.dark { 0.16 } else { 0.05 });
            self.flyout(g, r, BAR_RADIUS);
            let label = Rect { x: r.x + 18.0, w: r.w - 58.0, ..r };
            g.text(text, Font::Body, label, Align::Left, t.text());
            let glow = self.glow_of(Id::ToastClose);
            g.fill(close, STATE_RADIUS, t.ink(0.08 * glow));
            g.symbol(Symbol::Close, 13.0, close, Color { a: 0.55 + 0.4 * glow, ..t.text() });
            self.countdown(g, r, BAR_RADIUS, self.toast_left());
        });
        self.keep_card(g, card, r, BAR_RADIUS, None);
    }

    /// A line at the bottom of a card that gets shorter until the card leaves.
    fn countdown(&self, g: &Gfx, card: Rect, radius: f32, left: f32) {
        // From edge to edge: where the card is round, its shape cuts the line off.
        let line = Rect { y: card.bottom() - 2.5, w: card.w * left, h: 2.5, ..card };
        if line.w > 0.5 {
            g.clipped(card, radius, || g.fill(line, 0.0, self.theme.accent(0.85)));
        }
    }

    fn tooltip(&self, g: &Gfx) {
        let button = self.menu.as_ref().and_then(|m| {
            let i = m.selected.filter(|_| m.tip)?;
            let MenuItem { label, keys, .. } = &m.items[i];
            // Keeps clear of the items below it.
            let above = Rect { y: m.rect.y, h: 0.0, ..m.row(i) };
            Some((above, above.center().0, format!("{label} ({keys})")))
        });
        let name = self.named.filter(|_| self.browsing && self.menu.is_none()).and_then(|i| {
            let file = self.gallery.files().get(i)?.path.file_name()?;
            let r = self.gallery.cell(i).meet(self.layout.canvas).inset(-3.0);
            Some((r, r.center().0, file.to_string_lossy().into_owned()))
        });
        let (at, middle, s) = if let Some(what) = button.or(name) {
            what
        } else {
            let id = self.tip.filter(|id| self.hover == Some(*id) && self.menu.is_none());
            let Some(id) = id else { return };
            let (Some(at), Some(s)) = (self.layout.plate(id), self.tip_text(id)) else { return };
            (at, self.layout.rect(id).unwrap_or(at).center().0, s)
        };
        let w = (g.text_width(&s, Font::Caption) + 20.0).min(self.width() - 12.0);
        let h = 28.0;
        let x = (middle - w / 2.0).clamp(6.0, (self.width() - w - 6.0).max(6.0));
        let below = if self.menu.is_some() { at.y < 40.0 } else { at.y < self.height() / 2.0 };
        let y = if below { at.bottom() + 7.0 } else { at.y - h - 7.0 };
        let r = Rect::new(x, y, w, h);
        let card = Card::Tip(x as i32, y as i32);
        let part = self.opened(card);
        let away = 5.0 * (1.0 - part) * if below { -1.0 } else { 1.0 };
        self.blended(g, r.inset(-14.0), part, || {
            let r = Rect { y: r.y + away, ..r };
            self.flyout(g, r, 5.0);
            g.text(&s, Font::Caption, r, Align::Center, self.theme.text());
        });
        self.keep_card(g, card, r, 5.0, None);
    }
}

/// A colour on the way from one to another.
fn blend(a: Color, b: Color, part: f32) -> Color {
    let one = |a, b| mix(a, b, part);
    rgba(one(a.r, b.r), one(a.g, b.g), one(a.b, b.b), one(a.a, b.a))
}

/// As much of a text as there is room for: of an address, its beginning counts.
fn end_cut(s: &str, width: f32, g: &Gfx) -> String {
    // Nobody reads that much on a small card.
    let mut s: String = s.chars().take(200).collect();
    if g.text_width(&s, Font::Caption) <= width {
        return s;
    }
    while s.pop().is_some() && g.text_width(&(s.clone() + "…"), Font::Caption) > width {}
    s + "…"
}

/// Light of the three colours mixed; the bits say which of them there are.
const MIXED: [[f32; 3]; 8] = [
    [0.0, 0.0, 0.0],
    [0.92, 0.32, 0.35],
    [0.28, 0.76, 0.44],
    [0.88, 0.76, 0.34],
    [0.29, 0.51, 0.95],
    [0.78, 0.42, 0.86],
    [0.30, 0.76, 0.84],
    [0.78, 0.78, 0.78],
];

/// The same curve in fewer steps.
fn spread(from: &[f32], steps: usize) -> Vec<f32> {
    let wide = from.len() as f32 / steps as f32;
    let one = |i: usize| {
        let (a, b) = (i as f32 * wide, (i + 1) as f32 * wide);
        let part = |k: usize| (b.min(k as f32 + 1.0) - a.max(k as f32)).max(0.0);
        let last = (b.ceil() as usize).min(from.len());
        (a as usize..last).map(|k| from[k] * part(k)).sum::<f32>() / wide
    };
    (0..steps).map(one).collect()
}

/// "1:02:03"
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Where a thumbnail takes the place of its picture.
pub fn stand_in(thumb: &ID2D1Bitmap1, area: Rect) -> Rect {
    // SAFETY: plain COM call on a live object.
    let s = unsafe { thumb.GetSize() };
    let k = (area.w / s.width).min(area.h / s.height);
    let ((cx, cy), w, h) = (area.center(), s.width * k, s.height * k);
    Rect::new(cx - w / 2.0, cy - h / 2.0, w, h)
}
