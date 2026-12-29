//! The map with the pictures on it: moving about, and what lies where.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

use super::{About, Action, App, Drag, Effect, MenuItem, Timer};
use crate::catalog::{Only, Place, These};
use crate::decode::Pixels;
use crate::gfx::Symbol;
use crate::map::source::{self, Got, Tiles};
use crate::map::tile::{Kind, Label, Look};
use crate::map::{self, Camera, Cluster, Spot, Tile};
use crate::ui::{Id, Rect};

/// Side of a picture on the map, and how far apart they are at least.
const PICTURE: f32 = 52.0;
const APART: f64 = 74.0;
/// To show all pictures, one does not have to go closer than this, and to show where
/// one of them was taken, one goes this close.
const CLOSE_ALL: f64 = 13.0;
const CLOSE_ONE: f64 = 14.5;
/// How long new pieces take to appear, and pictures to part, in seconds.
const APPEAR: f32 = 0.18;
const PART: f32 = 0.26;
/// Pieces of the map that are kept in memory.
const PIECES: usize = 110;
/// Until a server is asked again that has not answered.
const PAUSE: Duration = Duration::from_secs(8);
/// So long the map goes on when it is let go while moving, in seconds.
const GLIDE: f32 = 0.16;

/// A tile that is there.
pub struct Piece {
    pub bitmap: ID2D1Bitmap1,
    pub labels: Vec<Label>,
    /// How far it has appeared, 0 to 1.
    pub shown: f32,
    used: u64,
}

#[derive(Default)]
pub struct Atlas {
    pub view: Camera,
    /// Where it is going to.
    target: Camera,
    /// What it was last moved to, to show all pictures there.
    of: Option<Place>,
    /// Somebody wants to see this place.
    focus: Option<Spot>,
    spots: Vec<(f64, f64)>,
    pub clusters: Vec<Cluster>,
    /// The step of the zoom they were made for.
    step: Option<f64>,
    /// Where they were before, and how far they are on their way.
    from: Vec<(f64, f64)>,
    parted: f32,
    pub pieces: HashMap<Tile, Piece>,
    tiles: Option<Tiles>,
    /// What was asked for last, and how often that was.
    asked: Option<(Camera, Rect, Look)>,
    turn: u64,
    pub failed: bool,
}

impl Atlas {
    pub fn place_of(&self, cluster: usize) -> (f64, f64) {
        let (Some(c), Some(from)) = (self.clusters.get(cluster), self.from.get(cluster)) else {
            return (0.0, 0.0);
        };
        let k = 1.0 - (1.0 - f64::from(self.parted)).powi(3);
        (from.0 + (c.at.0 - from.0) * k, from.1 + (c.at.1 - from.1) * k)
    }

    /// Puts pictures together that are too close to each other now. New groups come
    /// out of those that their first picture was in.
    fn gather(&mut self) {
        let step = map::step_of(self.target.zoom);
        if self.step == Some(step) {
            return;
        }
        let mut before = vec![None; self.spots.len()];
        for n in 0..self.clusters.len() {
            let at = self.place_of(n);
            for i in &self.clusters[n].files {
                if let Some(b) = before.get_mut(*i) {
                    *b = Some(at);
                }
            }
        }
        let first = self.step.is_none();
        self.clusters = map::clusters(&self.spots, step, APART);
        let from = |c: &Cluster| before[c.files[0]].filter(|_| !first).unwrap_or(c.at);
        self.from = self.clusters.iter().map(from).collect();
        self.parted = if first { 1.0 } else { 0.0 };
        self.step = Some(step);
    }
}

impl App {
    /// The map is shown in place of the pictures.
    pub fn is_mapped(&self) -> bool {
        self.browsing && self.only == Only::Map
    }

    pub(super) fn show_map(&mut self) {
        self.set_only(Only::Map);
        if self.map != Some(true) {
            self.ask(About::Map);
        }
    }

    pub(super) fn answer_map(&mut self, yes: bool) {
        if yes {
            self.map = Some(true);
            self.effects.push(Effect::SaveSettings);
            self.want_tiles();
        } else {
            self.set_only(Only::Everything);
        }
    }

    /// Without it, nothing is asked for any more, and what was seen is forgotten.
    pub(super) fn switch_map(&mut self) {
        let on = self.map != Some(true);
        self.map = Some(on);
        if !on {
            self.atlas = Atlas::default();
            if let Some(dir) = source::folder().filter(|_| !cfg!(test)) {
                std::thread::spawn(|| std::fs::remove_dir_all(dir));
            }
            if matches!(self.only, Only::Map | Only::Around(_)) {
                self.set_only(Only::Everything);
            }
            self.ahead.clear();
        }
    }

    /// Where the current picture was taken, among all others.
    pub(super) fn show_on_map(&mut self, lat: f64, lon: f64) {
        let place = self.widest_gallery();
        self.open_gallery(place);
        self.atlas.focus = Spot::new(lat, lon);
        self.show_map();
        // It may be there already.
        if self.gallery.loaded {
            self.on_spots();
        }
    }

    /// The pictures that belong on the map are known.
    pub(super) fn on_spots(&mut self) {
        if !self.is_mapped() {
            return;
        }
        self.gallery.selected = None;
        let spots: Vec<_> = self.gallery.list.spots.iter().map(|s| s.on_map()).collect();
        let a = &mut self.atlas;
        if a.spots != spots {
            (a.spots, a.step) = (spots, None);
        }
        let area = self.layout.canvas;
        let place = &self.gallery.place;
        let to = match a.focus.take() {
            Some(spot) => {
                let (x, y) = spot.on_map();
                Some(Camera { x, y, zoom: CLOSE_ONE }.within(area))
            }
            None if a.of.as_ref() == Some(place) => None,
            None => Camera::around(area, a.spots.iter().copied(), CLOSE_ALL),
        };
        if let Some(to) = to {
            a.of = Some(place.clone());
            a.target = to;
            // Comes a little closer, to say what this is.
            a.view = Camera { zoom: to.zoom - 0.7, ..to }.within(area);
            a.step = None;
        }
        self.lit.clear();
        self.move_map(self.atlas.target);
    }

    fn move_map(&mut self, to: Camera) {
        self.atlas.target = to.within(self.layout.canvas);
        let before = self.atlas.step;
        self.atlas.gather();
        if self.atlas.step != before {
            self.lit.clear();
            self.load_map();
        }
        self.want_tiles();
        self.dirty = true;
    }

    /// The window has another size.
    pub(super) fn fit_map(&mut self) {
        if self.is_mapped() && !self.atlas.spots.is_empty() {
            self.atlas.view = self.atlas.view.within(self.layout.canvas);
            self.move_map(self.atlas.target);
        }
    }

    /// The thumbnails that are to be seen.
    pub(super) fn load_map(&mut self) {
        for job in self.loader.cancel(|_| false) {
            self.forget_request(&job);
        }
        let area = self.layout.canvas.inset(-200.0);
        let a = &self.atlas;
        let seen = a.clusters.iter().filter(|c| {
            let (x, y) = a.target.to_screen(self.layout.canvas, c.at);
            area.contains(x, y)
        });
        let first = seen.filter_map(|c| self.gallery.files().get(c.files[0]));
        let wanted: Vec<PathBuf> = first.map(|e| e.path.clone()).collect();
        self.limit_thumbs(&wanted);
        self.request_thumbs(wanted);
    }

    fn map_look(&self) -> Look {
        // A little sharper than it has to be, as it is mostly shown larger or smaller.
        let side = (512.0 * self.scale * 1.2 / 8.0).round() as u32 * 8;
        Look { dark: self.theme.dark, russian: self.s.is_russian(), side }
    }

    /// Asks for the parts of the map that are missing.
    fn want_tiles(&mut self) {
        let (area, look) = (self.layout.canvas, self.map_look());
        let a = &mut self.atlas;
        if self.map != Some(true) || a.spots.is_empty() || a.asked == Some((a.target, area, look)) {
            return;
        }
        if a.asked.is_some_and(|(_, _, before)| before != look) {
            a.pieces.clear();
        }
        a.asked = Some((a.target, area, look));
        a.turn += 1;
        let base = Tile { level: 0, x: 0, y: 0 };
        let seen: Vec<Tile> = a.target.tiles(area).into_iter().map(|(t, _)| t).collect();
        // What takes the place of the others as long as they are not there.
        let coarse = seen.iter().filter_map(|t| t.above()?.above()?.above());
        let mut wanted = vec![base];
        for tile in seen.iter().copied().chain(coarse) {
            if !wanted.contains(&tile) {
                wanted.push(tile);
            }
        }
        for tile in &wanted {
            if let Some(p) = a.pieces.get_mut(tile) {
                p.used = a.turn;
            }
        }
        if a.pieces.len() > PIECES {
            let mut used: Vec<u64> = a.pieces.values().map(|p| p.used).collect();
            used.sort_unstable();
            let old = used[used.len() - PIECES * 2 / 3];
            let turn = a.turn;
            a.pieces.retain(|_, p| p.used >= old || p.used == turn);
        }
        wanted.retain(|t| !a.pieces.contains_key(t));
        a.tiles.get_or_insert_with(|| self.loader.tiles()).want(wanted, look);
    }

    pub(super) fn on_tile(&mut self, got: Got) {
        if got.look != self.map_look() || self.map != Some(true) {
            return;
        }
        self.dirty |= self.is_mapped();
        let bitmap = |p: &Pixels| self.gfx.as_ref().and_then(|g| g.bitmap(p, None).ok());
        let made = got.drawn.and_then(|d| Some((bitmap(&d.pixels)?, d.labels)));
        let a = &mut self.atlas;
        a.failed = made.is_none();
        match made {
            Some((bitmap, labels)) => {
                let piece = Piece { bitmap, labels, shown: 0.0, used: a.turn };
                a.pieces.insert(got.tile, piece);
            }
            None => self.effects.push(Effect::SetTimer(Timer::Map, PAUSE)),
        }
    }

    pub(super) fn ask_for_tiles_again(&mut self) {
        self.atlas.asked = None;
        if self.is_mapped() && !self.minimized {
            self.want_tiles();
        }
    }

    /// The pieces belong to a renderer that is gone.
    pub(super) fn redo_map(&mut self) {
        self.atlas.pieces.clear();
        self.ask_for_tiles_again();
    }

    pub(super) fn step_map(&mut self, dt: f32) -> bool {
        if !self.is_mapped() {
            return false;
        }
        let a = &mut self.atlas;
        let mut moving = false;
        if a.view.is_at(&a.target) {
            a.view = a.target;
        } else {
            a.view = a.view.toward(a.target, 1.0 - f64::from(-dt * 13.0).exp());
            moving = true;
        }
        if a.parted < 1.0 {
            a.parted = (a.parted + dt / PART).min(1.0);
            moving = true;
        }
        for p in a.pieces.values_mut().filter(|p| p.shown < 1.0) {
            p.shown = (p.shown + dt / APPEAR).min(1.0);
            moving = true;
        }
        moving
    }

    // ---- Moving about ----

    /// Closer by this many steps, or farther, without moving what is at `at`.
    pub(super) fn zoom_map(&mut self, steps: f64, at: Option<(f32, f32)>) {
        let area = self.layout.canvas;
        let at = at.unwrap_or(area.center());
        let held = self.atlas.view.to_world(area, at);
        let target = self.atlas.target;
        self.move_map(target.zoomed(area, held, at, target.zoom + steps));
    }

    pub(super) fn show_whole_map(&mut self) {
        let spots = self.atlas.spots.iter().copied();
        if let Some(to) = Camera::around(self.layout.canvas, spots, CLOSE_ALL) {
            self.move_map(to);
        }
    }

    /// What keys and menus do while the map is shown. Tells whether that was all.
    pub(super) fn act_on_map(&mut self, action: &Action) -> bool {
        let c = self.layout.canvas;
        let (dx, dy) = (c.w * 0.2, c.h * 0.2);
        let to = |d: isize| if d > 0 { -1.0 } else { 1.0 };
        match action {
            Action::Go(d) => self.push_map(dx * to(*d), 0.0),
            Action::Row(d) => self.push_map(0.0, dy * to(*d)),
            Action::ZoomStep(k) => self.zoom_map(if *k > 1.0 { 1.0 } else { -1.0 }, None),
            Action::Fit | Action::First => self.show_whole_map(),
            Action::Open | Action::Last | Action::Copy | Action::CopyPath | Action::Delete => {}
            _ => return false,
        }
        true
    }

    fn push_map(&mut self, dx: f32, dy: f32) {
        self.move_map(self.atlas.target.moved(self.layout.canvas, dx, dy));
    }

    pub(super) fn press_map(&mut self, at: (f32, f32)) {
        // It stops where it is.
        self.atlas.target = self.atlas.view;
        self.drag =
            Some(Drag::Map { last: at, when: Instant::now(), pace: (0.0, 0.0), moved: false });
    }

    pub(super) fn drag_map(&mut self, (x, y): (f32, f32)) {
        let start = self.pressed_at;
        let Some(Drag::Map { last, when, pace, moved }) = &mut self.drag else { return };
        if !*moved && (x - start.0).hypot(y - start.1) <= super::DRAG_START {
            return;
        }
        let (dx, dy) = (x - last.0, y - last.1);
        let dt = when.elapsed().as_secs_f32().max(0.001);
        // The last tenth of a second counts.
        let k = (dt / 0.05).min(1.0);
        *pace = (pace.0 + (dx / dt - pace.0) * k, pace.1 + (dy / dt - pace.1) * k);
        (*last, *when, *moved) = ((x, y), Instant::now(), true);
        self.set_hover(None);
        let to = self.atlas.view.moved(self.layout.canvas, dx, dy);
        self.atlas.view = to;
        self.move_map(to);
    }

    pub(super) fn release_map(&mut self, (vx, vy): (f32, f32), when: Instant, moved: bool) {
        if !moved {
            return self.click_map();
        }
        if when.elapsed() < Duration::from_millis(60) {
            self.push_map(vx * GLIDE, vy * GLIDE);
        }
        self.load_map();
    }

    // ---- Pictures ----

    /// Where the picture or the pile with this number is.
    pub fn pin(&self, cluster: usize) -> Rect {
        let n = self.atlas.clusters.get(cluster).map_or(1, |c| c.files.len()) as f32;
        let side = PICTURE + (n.log2() * 2.2).min(18.0);
        let at = self.atlas.place_of(cluster);
        let (x, y) = self.atlas.view.to_screen(self.layout.canvas, at);
        Rect::new(x - side / 2.0, y - side / 2.0, side, side)
    }

    pub(super) fn pin_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.is_mapped() || !self.layout.canvas.contains(x, y) {
            return None;
        }
        // The last ones are drawn on top.
        (0..self.atlas.clusters.len()).rev().find(|n| self.pin(*n).contains(x, y))
    }

    pub(super) fn click_map(&mut self) {
        let (x, y) = self.pressed_at;
        if let Some(n) = self.pin_at(x, y) {
            self.open_pin(n);
        }
    }

    /// Opens a picture, or shows all that lie there.
    pub(super) fn open_pin(&mut self, n: usize) {
        let Some(c) = self.atlas.clusters.get(n) else { return };
        if let [one] = c.files[..] {
            return self.open_from_gallery(one);
        }
        let there = c.files.iter().filter_map(|i| self.gallery.files().get(*i));
        let files = there.map(|e| e.path.clone()).collect();
        let these = These(Arc::new((self.name_of(c), files)));
        self.set_only(Only::Around(these));
    }

    /// What the closest town is called, if these pictures are from one place.
    fn name_of(&self, c: &Cluster) -> String {
        let ground = (c.at.1 - 0.5) * std::f64::consts::TAU;
        // How many kilometres the whole world is wide there.
        let wide = 40_075.0 / ground.cosh();
        let far = |(x, y): (f64, f64)| (x - c.at.0).hypot(y - c.at.1) * wide;
        let spread = c.files.iter().filter_map(|i| Some(far(*self.atlas.spots.get(*i)?)));
        let labels = self.atlas.pieces.values().flat_map(|p| &p.labels).filter_map(|l| {
            let reach = match l.kind {
                Kind::City => 20.0,
                Kind::Town => 8.0,
                Kind::Village => 4.0,
                _ => return None,
            };
            Some((far(l.at) / reach, &l.text)).filter(|(d, _)| *d < 1.0)
        });
        let near = labels.min_by(|a, b| a.0.total_cmp(&b.0));
        let together = spread.fold(0.0, f64::max) < 40.0;
        near.filter(|_| together).map(|(_, name)| name.clone()).unwrap_or_default()
    }

    pub(super) fn pin_menu(&mut self, n: usize, at: (f32, f32)) {
        let s = self.s;
        let item = |symbol: Symbol, label: &str, action| MenuItem {
            icon: Some(symbol.into()),
            label: label.to_owned(),
            keys: String::new(),
            action,
            line_above: false,
            checked: None,
        };
        let items = vec![
            item(Symbol::Open, s.open, Action::OpenPin(n)),
            item(Symbol::ZoomIn, s.zoom_in, Action::NearPin(n)),
        ];
        self.stop_typing();
        self.place_menu(Id::Canvas, items, 0, at);
    }

    /// Closer, until these pictures fill the window.
    pub(super) fn approach_pin(&mut self, n: usize) {
        let Some(c) = self.atlas.clusters.get(n) else { return };
        let spots = c.files.iter().filter_map(|i| self.atlas.spots.get(*i).copied());
        if let Some(to) = Camera::around(self.layout.canvas, spots, map::CLOSEST - 1.0) {
            let zoom = to.zoom.max(self.atlas.target.zoom);
            self.move_map(Camera { zoom, ..to });
        }
    }
}
