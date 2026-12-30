//! What goes on between one state of the window and the next: the view that gives way,
//! the picture that flies from the gallery to its place, cards that leave, and pictures
//! on their way to where they belong.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};
use std::path::{Path, PathBuf};
use std::time::Instant;

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows_numerics::Matrix3x2;

use super::reading::TextScan;
use super::waiting::NEWS_TIME;
use super::{App, Effect, Panel, TOAST_TIME, Timer};
use crate::gfx::{Font, Gfx};
use crate::motion::{Motions, SMOOTH, between, ease, ease_both, ease_out, mix, travel};
use crate::settings::Motion;
use crate::shell;
use crate::ui::{Extra, Id, Rect, Room, TITLE_H};

/// Seconds a view takes to give way to another one, and a picture to fly.
pub const TURN: f32 = 0.22;
pub const FLIGHT: f32 = 0.44;
/// The way back is known already.
const RETURN: f32 = 0.36;
/// The same between the window and the full screen.
const LEAP: f32 = 0.38;
/// The same for one picture of a slideshow.
pub const DISSOLVE: f32 = 0.7;
/// Until the pictures of a gallery have appeared, and how long one of them takes.
const WAVE: f32 = 0.62;
const WAVE_ONE: f32 = 0.32;
/// Until pictures have moved to where they are in a gallery of another size.
const SHIFT: f32 = 0.26;
/// The way to another part of a gallery.
const TRAVEL: f32 = 0.5;
/// One page of the filmstrip.
const RIDE: f32 = 0.75;
/// A picture is turned or mirrored.
const SPIN: f32 = 0.34;
/// A small picture that has just been loaded.
const FRESH: f32 = 0.18;
/// What an icon does when it is clicked.
const PULSE: f32 = 0.45;

/// What moves on its own. Nothing else may have the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Card(Card),
    /// A button is on, is held down, or is needed where the pointer is.
    On(Id),
    Press(Id),
    Near(Id),
    /// The highlight of a row in a menu that begins there.
    Row(i32, i32, usize),
    /// The part of a switch that moves.
    Knob(Id),
    /// The text that was found on the picture appears.
    Read,
    Zoom,
    Marker,
    /// Where the heading of the gallery begins: beside the timeline, if there is one.
    Aside,
    /// In the editor: the middle of what is below the picture, and its width, the scale in
    /// a room, the sides of the frame, and what divides before and after.
    Middle,
    Width,
    Scale(Room),
    Frame(u8),
    Curtain,
    /// The paper in the window for printing, and what is on it.
    Sheet(u8),
    /// The mark on the small scale of something that can be turned up or down.
    Level(Id),
    /// Where a button is, and how wide.
    Place(Id),
    Wide(Id),
    /// What marks one of several things next to each other: where it is, and its size.
    Mark(Marked),
    MarkSize(Marked),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Marked {
    Tab,
    Topic,
    Room,
    Step,
}

/// Something that appears, and leaves again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Card {
    /// By where they are.
    Menu(i32, i32),
    Tip(i32, i32),
    Toast(u32),
    Notice,
    /// These with what is behind them, which is blurred.
    Question,
    Export,
    Printing,
    Panel,
    Film,
    Board,
    Beside(Extra),
    /// What can be changed in a room of the editor.
    Room(Room),
    /// Histogram and steps beside it.
    Steps,
    Player,
    /// The floating bar, and what is left when it is put away.
    Tray,
    Handle,
    /// The buttons of the full screen.
    Corner,
    Bubble,
}

impl Card {
    /// How long it takes to leave.
    fn time(self) -> f32 {
        match self {
            Self::Toast(_) | Self::Notice => 0.32,
            Self::Board => 0.22,
            Self::Panel | Self::Steps | Self::Film | Self::Question => 0.17,
            Self::Export | Self::Printing => 0.17,
            _ => 0.13,
        }
    }

    /// It belongs to the picture, and leaves together with it.
    pub fn is_part(self) -> bool {
        matches!(
            self,
            Self::Panel
                | Self::Steps
                | Self::Film
                | Self::Board
                | Self::Beside(_)
                | Self::Player
                | Self::Tray
                | Self::Corner
        )
    }
}

pub type Shot = (Rect, ID2D1Bitmap1);

/// What a card looked like in the last frame.
pub struct Kept {
    pub card: Card,
    pub shot: Shot,
    pub radius: f32,
    /// What it goes back into.
    pub into: Option<Rect>,
    pub seen: bool,
}

pub struct Ghost {
    pub kept: Kept,
    pub t: f32,
}

/// The view that gives way to the current one.
pub struct Past {
    pub view: Shot,
    pub t: f32,
    time: f32,
    pub flight: Option<Flight>,
    pub origin: Origin,
}

/// How the view that gives way lies on the one that comes.
#[derive(Clone, Copy, PartialEq)]
pub enum Origin {
    Same,
    /// It was a gallery whose heading began there, and ended there: what is on the left
    /// moves with the heading.
    Gallery(f32, f32),
    /// The window was another one, whose corner is here in the new one.
    Window(f32, f32),
}

pub struct Flight {
    pub path: PathBuf,
    pub from: Rect,
    pub way: Way,
    /// The part of the window it can be seen in at first.
    pub seen: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Out of the gallery, or back into it.
    Out,
    Back,
    /// Between the window and the full screen.
    Leap,
    /// Into the editor, or out of it.
    Edit,
}

/// The picture is turned by a quarter, or mirrored.
#[derive(Clone, Copy)]
pub struct Spin {
    t: f32,
    /// How large it was before, compared with how large it will be; without that it is
    /// mirrored.
    size: Option<f32>,
}

/// Where everything in the gallery was on screen before its size was changed.
pub struct Shift {
    cells: Vec<Rect>,
    heads: HashMap<usize, f32>,
    scroll: f32,
    t: f32,
}

struct Travel {
    from: f32,
    to: f32,
    t: f32,
}

#[derive(Default)]
pub struct Flow {
    pub motion: Motions<Key>,
    pub cards: RefCell<Vec<Kept>>,
    pub ghosts: RefCell<Vec<Ghost>>,
    pub past: Option<Past>,
    /// It is flying, so it is not where it belongs.
    pub hidden: Option<PathBuf>,
    wave: Option<f32>,
    /// The next list shows something else, not the same in another order.
    pub turned: bool,
    shift: Option<Shift>,
    travel: Option<Travel>,
    /// The filmstrip goes one page on.
    ride: Option<Travel>,
    spin: Option<Spin>,
    /// How long something has been waited for, for what shows that.
    pub waited: f32,
    fresh: HashMap<PathBuf, f32>,
    pulses: HashMap<Id, f32>,
    /// How many short messages there have been, and since when the last one is there.
    pub toasts: u32,
    pub told: Option<Instant>,
    /// The pointer rests on it.
    held: bool,
    /// The same for what has ended in the background.
    pub news: Option<Instant>,
}

impl Flow {
    /// The window has another size. Only on the way to the full screen, the old view
    /// is still of use.
    pub fn resized(&mut self) {
        self.motion.jump();
        let past = self.past.take_if(|p| matches!(p.origin, Origin::Window(..)));
        let hidden = self.hidden.take_if(|_| past.is_some());
        self.forget();
        (self.past, self.hidden) = (past, hidden);
    }

    /// Bitmaps belong to a renderer, and have the size of the window.
    pub fn forget(&mut self) {
        self.cards.borrow_mut().clear();
        self.ghosts.borrow_mut().clear();
        (self.past, self.hidden, self.shift, self.spin) = (None, None, None, None);
    }

    fn step(&mut self, dt: f32, loaded: bool) -> bool {
        let mut moving = self.motion.step(dt);
        let turn = self.past.as_ref().map_or(1.0, |p| p.time);
        moving |= go_on(&mut self.past, |p| &mut p.t, dt / turn);
        if self.past.is_none() {
            self.hidden = None;
        }
        // There is nothing to appear before it is known what there is.
        if loaded {
            moving |= go_on(&mut self.wave, |t| t, dt / WAVE);
        }
        moving |= go_on(&mut self.shift, |s| &mut s.t, dt / SHIFT);
        moving |= go_on(&mut self.spin, |s| &mut s.t, dt / SPIN);
        moving |= go_on_with_all(&mut self.fresh, dt / FRESH);
        moving |= go_on_with_all(&mut self.pulses, dt / PULSE);
        let mut ghosts = self.ghosts.borrow_mut();
        for g in ghosts.iter_mut() {
            g.t += dt / g.kept.card.time();
            moving = true;
        }
        ghosts.retain(|g| g.t < 1.0);
        moving
    }

    /// A frame has been drawn. Returns whether the next one will look different.
    pub fn end_frame(&self) -> bool {
        self.motion.end_frame() || !self.ghosts.borrow().is_empty()
    }
}

/// Something goes from 0 to 1 and is forgotten then. Returns whether there was any.
fn go_on<T>(what: &mut Option<T>, time: impl Fn(&mut T) -> &mut f32, by: f32) -> bool {
    let Some(v) = what else { return false };
    *time(v) += by;
    what.take_if(|v| *time(v) >= 1.0);
    true
}

fn go_on_with_all<K>(all: &mut HashMap<K, f32>, by: f32) -> bool {
    let any = !all.is_empty();
    all.retain(|_, t| {
        *t += by;
        *t < 1.0
    });
    any
}

pub fn between_rects(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::new(mix(a.x, b.x, t), mix(a.y, b.y, t), mix(a.w, b.w, t), mix(a.h, b.h, t))
}

impl App {
    /// Whether things are to move at all.
    pub fn set_motion(&mut self, motion: Motion) {
        self.motion = motion;
        self.flow.motion.keep_still(match motion {
            Motion::System => !shell::wants_animations(),
            Motion::On => false,
            Motion::Off => true,
        });
        if self.flow.motion.is_still() {
            self.flow.forget();
            (self.flow.wave, self.flow.travel, self.flow.ride) = (None, None, None);
        }
        self.dirty = true;
    }

    pub fn is_still(&self) -> bool {
        self.flow.motion.is_still()
    }

    /// What the current picture is the view of flies into the editor or out of it.
    pub(super) fn keep_for_editor(&mut self, from: Option<Rect>) {
        let flight = self.current.clone().zip(from);
        let flight = flight.map(|(path, from)| Flight { path, from, way: Way::Edit, seen: from });
        let time = if flight.is_some() { FLIGHT } else { TURN };
        self.keep_view(time, flight);
    }

    /// The view is about to change: what it looks like now gives way to what comes
    /// next. A picture may fly from one to the other.
    pub(super) fn keep_view(&mut self, time: f32, flight: Option<Flight>) {
        if self.is_still() || self.minimized || self.size.0 == 0 {
            return;
        }
        let Some(mut g) = self.gfx.take() else { return };
        self.flow.past = None;
        self.flow.hidden = flight.as_ref().map(|f| f.path.clone());
        let whole = Rect::new(0.0, 0.0, self.width(), self.height());
        let shot = g.begin(self.size, self.scale * 96.0).ok().and_then(|()| {
            self.paint(&g);
            let shot = g.snapshot(whole).ok();
            g.discard();
            shot
        });
        self.gfx = Some(g);
        let head = self.layout.header;
        let origin = match self.browsing && self.prefs.is_none() {
            true => Origin::Gallery(head.x - self.aside(), head.right()),
            false => Origin::Same,
        };
        self.flow.past = shot.map(|view| Past { view, t: 0.0, time, flight, origin });
        if self.flow.past.is_none() {
            self.flow.hidden = None;
        }
        self.dirty = true;
    }

    /// The same if the picture at this place of the gallery is opened.
    pub(super) fn keep_gallery(&mut self, index: usize) {
        let Some(path) = self.gallery.files().get(index).map(|e| e.path.clone()) else { return };
        let seen = self.gallery_window();
        let there = |r: &Rect| self.tile(&path).is_some() && r.meet(seen).h > 0.0;
        let from = self.gallery.cell_of(index).filter(there);
        let flight = from.map(|from| Flight { path, from, way: Way::Out, seen });
        let time = if flight.is_some() { FLIGHT } else { TURN };
        self.keep_view(time, flight);
    }

    /// Where the pictures of the gallery can be seen: from one side of the window to the
    /// other, below everything that stays when they are scrolled.
    pub fn gallery_window(&self) -> Rect {
        let area = self.layout.canvas;
        let top = self.gallery.band().map_or(area.y, |b| b.bottom());
        Rect::new(0.0, top, self.width(), area.bottom() - top)
    }

    /// The same if the current picture is left for a gallery, which may be known.
    pub(super) fn keep_picture(&mut self, known: bool) {
        if self.fullscreen {
            return;
        }
        let there = |p: &PathBuf| {
            known && self.view.fit && self.tile(p).is_some() && self.gallery.index_of(p).is_some()
        };
        let path = self.current.clone().filter(there);
        let from = self.photo_place();
        let flight =
            path.zip(from).map(|(path, from)| Flight { path, from, way: Way::Back, seen: from });
        self.keep_view(RETURN, flight);
    }

    /// The window is about to fill the screen, or to get smaller again. Its corner will be
    /// at `corner` in the new one.
    pub fn leap(&mut self, corner: (f32, f32)) {
        if self.browsing || self.prefs.is_some() || self.editor.is_some() {
            return;
        }
        let from = self.photo_place().filter(|_| self.picture().is_some());
        let flight = self.current.clone().zip(from).map(|(path, r)| Flight {
            path,
            from: Rect { x: r.x + corner.0, y: r.y + corner.1, ..r },
            way: Way::Leap,
            seen: r,
        });
        self.keep_view(LEAP, flight);
        if let Some(past) = &mut self.flow.past {
            past.origin = Origin::Window(corner.0, corner.1);
        }
    }

    /// How far what is beside the timeline still is from its place.
    pub fn aside(&self) -> f32 {
        let to = self.layout.header.x;
        let off = self.flow.motion.follow(Key::Aside, to, SMOOTH) - to;
        if off.abs() < 0.3 { 0.0 } else { off }
    }

    /// The gallery is there: is the picture that flies back seen in it?
    pub(super) fn land(&mut self) {
        let Some(past) = &mut self.flow.past else { return };
        let Some(flight) = past.flight.as_ref().filter(|f| f.way == Way::Back) else { return };
        let (g, canvas) = (&self.gallery, self.layout.canvas);
        let seen = |i: usize| g.cell_of(i).is_some_and(|r| r.meet(canvas).h > 0.0);
        if !g.index_of(&flight.path).is_some_and(seen) {
            past.flight = None;
            self.flow.hidden = None;
        }
    }

    /// Where the current picture is, or what stands in for it.
    pub fn photo_place(&self) -> Option<Rect> {
        match (self.stage(), self.error()) {
            (Some(stage), _) => Some(self.view.image_rect(&stage)),
            (None, None) if !self.only_sound => {
                let thumb = self.thumb(self.current.as_ref()?)?;
                Some(crate::paint::stand_in(thumb, self.layout.canvas))
            }
            _ => None,
        }
    }

    pub(super) fn step_flow(&mut self, dt: f32) -> bool {
        let mut moving = self.flow.step(dt, self.gallery.loaded || !self.browsing);
        if let Some(t) = &mut self.flow.travel {
            t.t = (t.t + dt / TRAVEL).min(1.0);
            // The gallery may have become shorter in the meantime.
            let to = self.gallery.clamp(t.to);
            self.gallery.scroll = travel(t.from, to, self.layout.canvas.h, t.t);
            self.gallery.target = to;
            if t.t >= 1.0 {
                self.flow.travel = None;
                self.gallery.scroll = to;
            }
            self.scrolled = true;
            moving = true;
        }
        if let Some(t) = &mut self.flow.ride {
            t.t = (t.t + dt / RIDE).min(1.0);
            self.film_scroll = mix(t.from, t.to, ease_both(t.t));
            if t.t >= 1.0 {
                self.flow.ride = None;
            }
            moving = true;
        }
        let waits = self.panel == Some(Panel::Text) && matches!(self.text, TextScan::Running);
        self.flow.waited = if waits { self.flow.waited + dt } else { 0.0 };
        if waits {
            // It begins anew when it is there.
            self.flow.motion.set(Key::Read, 0.0);
        }
        moving || (waits && !self.is_still())
    }

    /// The current picture has just been turned, or mirrored if it is not known how large
    /// it was on the screen.
    pub(super) fn spin(&mut self, was: Option<Rect>) {
        let now = match &self.editor {
            Some(e) => self.edit_stage().map(|s| e.view.image_rect(&s)),
            None => self.photo_place(),
        };
        let size = was.zip(now).map(|(a, b)| a.w / b.h.max(1.0));
        self.flow.spin = (!self.is_still()).then_some(Spin { t: 0.0, size });
    }

    pub fn is_spinning(&self) -> bool {
        self.flow.spin.is_some()
    }

    /// How the picture has to be turned back for that, around its middle.
    pub fn spun(&self, (x, y): (f32, f32)) -> Option<Matrix3x2> {
        let spin = self.flow.spin?;
        let k = ease(spin.t);
        let (a, b) = match spin.size {
            Some(size) => {
                let (sin, cos) = (-FRAC_PI_2 * (1.0 - k)).sin_cos();
                let size = mix(size, 1.0, k);
                ((cos * size, sin * size), (-sin * size, cos * size))
            }
            // It cannot be seen at all from the side.
            None => (((PI * (1.0 - k)).cos(), 0.0), (0.0, 1.0)),
        };
        let m = Matrix3x2 { m11: a.0, m12: a.1, m21: b.0, m22: b.1, m31: 0.0, m32: 0.0 };
        Some(Matrix3x2::translation(-x, -y) * m * Matrix3x2::translation(x, y))
    }

    /// The filmstrip goes on by a page, slowly enough to be followed.
    pub(super) fn ride_film(&mut self, to: f32) {
        self.scroll_film(to);
        if !self.is_still() && (self.film_target - self.film_scroll).abs() > 1.0 {
            let (from, to) = (self.film_scroll, self.film_target);
            self.flow.ride = Some(Travel { from, to, t: 0.0 });
        }
    }

    /// Whether the filmstrip is on its way to this place.
    pub(super) fn rides_to(&mut self, to: f32) -> bool {
        // It may have been sent elsewhere.
        self.flow.ride.take_if(|t| (t.to - to).abs() > 0.5);
        self.flow.ride.is_some()
    }

    /// Ends everything that moves.
    #[cfg(test)]
    pub fn finish_motion(&mut self) {
        self.flow.motion.finish();
        self.flow.forget();
        (self.flow.wave, self.flow.travel, self.flow.ride) = (None, None, None);
        self.flow.fresh.clear();
        self.flow.pulses.clear();
    }

    // ---- The gallery ----

    /// Its pictures appear one row after the other.
    pub(super) fn start_wave(&mut self) {
        self.flow.wave = (!self.is_still()).then_some(0.0);
    }

    /// Goes to another part of the gallery.
    pub fn travel_to(&mut self, to: f32) {
        let to = self.gallery.clamp(to);
        if self.is_still() || (to - self.gallery.scroll).abs() < 1.0 {
            self.scroll_gallery(to);
            self.gallery.scroll = to;
            return;
        }
        self.scroll_gallery(to);
        self.flow.travel = Some(Travel { from: self.gallery.scroll, to, t: 0.0 });
    }

    /// The way goes on to another place.
    pub(super) fn bend_travel(&mut self, to: f32) {
        let to = self.gallery.clamp(to);
        if let Some(t) = &mut self.flow.travel {
            t.to = to;
        }
    }

    pub(super) fn stop_travel(&mut self) {
        self.flow.travel = None;
    }

    pub fn is_travelling(&self) -> bool {
        self.flow.travel.is_some()
    }

    /// Everything in the gallery is about to have another place, except for a file that
    /// goes.
    pub(super) fn shift_gallery(&mut self, gone: Option<usize>) {
        if self.is_still() || self.gallery.is_empty() || self.is_mapped() {
            return;
        }
        let count = self.gallery.files().len();
        let mut cells: Vec<Rect> = (0..count).map(|i| self.moved_cell(i)).collect();
        if let Some(i) = gone.filter(|i| *i < count) {
            cells.remove(i);
        }
        let heads = self
            .gallery
            .all_headings()
            .map(|(_, files, r)| (files.start, self.moved_head(files.start, r).y));
        let heads = heads.collect();
        self.flow.shift = Some(Shift { cells, heads, scroll: self.gallery.scroll, t: 0.0 });
    }

    pub(super) fn end_shift(&mut self) {
        self.flow.shift = None;
    }

    /// Where a picture is on its way to its place.
    fn moved_cell(&self, index: usize) -> Rect {
        let to = self.gallery.cell(index);
        let from = self.flow.shift.as_ref().and_then(|s| Some((s.cells.get(index)?, s.t)));
        from.map_or(to, |(from, t)| between_rects(*from, to, ease(t)))
    }

    /// The same for the heading above the file at `first`.
    pub fn moved_head(&self, first: usize, to: Rect) -> Rect {
        let from = self.flow.shift.as_ref().and_then(|s| Some((s.heads.get(&first)?, s.t)));
        from.map_or(to, |(y, t)| Rect { y: mix(*y, to.y, ease(t)), ..to })
    }

    /// And for what does not depend on the size of the pictures.
    pub fn moved_folder(&self, to: Rect) -> Rect {
        self.flow.shift.as_ref().map_or(to, |s| Rect {
            y: to.y + (self.gallery.scroll - s.scroll) * (1.0 - ease(s.t)),
            ..to
        })
    }

    /// Where something in the gallery is while it appears, and how much of it is there.
    pub fn risen(&self, r: Rect) -> (Rect, f32) {
        let Some(t) = self.flow.wave else { return (r, 1.0) };
        let area = self.layout.canvas;
        let down = between(r.y, area.y, area.bottom());
        let along = between(r.x, area.x, area.right());
        // Row by row, from the left.
        let begin = (WAVE - WAVE_ONE) * (0.86 * down + 0.14 * along);
        let part = ease_out((t * WAVE - begin) / WAVE_ONE);
        let r = Rect { y: r.y + 26.0 * (1.0 - part), ..r };
        (r, part)
    }

    /// The same for a picture, which grows a little.
    pub fn shown_cell(&self, index: usize) -> (Rect, f32) {
        let (r, part) = self.risen(self.moved_cell(index));
        let less = 0.04 * (1.0 - part);
        (r.inset_xy(r.w * less, r.h * less), part)
    }

    /// All pictures that can be seen on their way.
    pub fn shown_cells(&self) -> Vec<usize> {
        let (g, area) = (&self.gallery, self.layout.canvas);
        let new = g.visible(g.scroll);
        let Some(s) = &self.flow.shift else { return new.collect() };
        let first = s.cells.partition_point(|r| r.bottom() <= area.y);
        let old = first..s.cells.partition_point(|r| r.y < area.bottom()).max(first);
        let mut all: Vec<usize> = new.chain(old).filter(|i| *i < g.files().len()).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The picture takes the place of what stood in for it.
    pub(super) fn freshen(&mut self, path: &Path) {
        // Of very many at once, nobody could follow any.
        if !self.is_still() && self.flow.fresh.len() < 300 {
            self.flow.fresh.insert(path.to_owned(), 0.0);
        }
    }

    pub fn freshness(&self, path: &Path) -> f32 {
        if self.flow.fresh.is_empty() {
            return 1.0;
        }
        self.flow.fresh.get(path).map_or(1.0, |t| ease_out(*t))
    }

    // ---- Buttons ----

    pub(super) fn pulse(&mut self, id: Id) {
        if !self.is_still() {
            self.flow.pulses.insert(id, 0.0);
        }
    }

    pub fn pulse_of(&self, id: Id) -> Option<f32> {
        self.flow.pulses.get(&id).copied()
    }

    // ---- Short messages ----

    pub fn notify(&mut self, text: &str) {
        self.toast = Some(text.to_owned());
        self.flow.toasts += 1;
        self.flow.told = Some(Instant::now());
        self.effects.push(Effect::SetTimer(Timer::Toast, TOAST_TIME));
        self.dirty = true;
    }

    /// The card with the message, and the cross on it.
    pub fn toast_card(&self, g: Option<&Gfx>) -> Option<[Rect; 2]> {
        let text = self.toast.as_ref()?;
        let g = g.or(self.gfx.as_ref())?;
        let w = (g.text_width(text, Font::Body) + 66.0).min(self.width() - 32.0);
        let y = if self.fullscreen { 14.0 } else { TITLE_H + 8.0 };
        let r = Rect::new((self.width() - w) / 2.0, y, w, 42.0);
        Some([r, Rect::new(r.right() - 36.0, r.y + 7.0, 28.0, 28.0)])
    }

    pub(super) fn drop_toast(&mut self) {
        (self.toast, self.flow.told, self.flow.held) = (None, None, false);
        self.effects.push(Effect::StopTimer(Timer::Toast));
    }

    /// Whoever reads a message has the time for it.
    pub(super) fn hold_toast(&mut self) {
        let over = self.toast.is_some() && matches!(self.hover, Some(Id::Toast | Id::ToastClose));
        if over != self.flow.held {
            self.flow.held = over;
            self.flow.told = Some(Instant::now());
            self.effects.push(match over {
                true => Effect::StopTimer(Timer::Toast),
                false => Effect::SetTimer(Timer::Toast, TOAST_TIME),
            });
        }
    }

    /// How much of its time is left.
    pub fn toast_left(&self) -> f32 {
        match self.flow.told {
            Some(t) if !self.flow.held => {
                (1.0 - t.elapsed().as_secs_f32() / TOAST_TIME.as_secs_f32()).max(0.0)
            }
            _ => 1.0,
        }
    }

    pub fn news_left(&self) -> f32 {
        let gone = self.flow.news.map_or(0.0, |t| t.elapsed().as_secs_f32());
        (1.0 - gone / NEWS_TIME.as_secs_f32()).max(0.0)
    }

    /// Something on screen shows how its time goes by.
    pub fn counts_down(&self) -> bool {
        let still = self.is_still();
        !still && ((self.toast.is_some() && !self.flow.held) || self.flow.news.is_some())
    }
}
