//! Editing a picture: what one can do in each room, and the steps one has taken.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use windows_numerics::Matrix3x2;

use super::{About, Action, App, Drag, Effect, INKS, MenuItem, Panel, Timer};
use crate::decode::{Orientation, Tones};
use crate::drawing::{self, Content, Layer, Point, Stroke, Tool};
use crate::edit::{self, Behind, Cover, Dial, Geometry, Hidden, Look, Mask, Recipe, Rub, WHOLE};
use crate::fetch::{self, Brain};
use crate::gfx::{Symbol, Texture};
use crate::studio::{Base, DRAFT, Made, Subject, Task};
use crate::ui::{self, Cell, EditInput, Id, Rect, Room, Set};
use crate::view::{self, Stage, View};

/// Steps one can go back. There are only so many numbers for them.
const STEPS: usize = 200;
/// Sizes of the brush for erasing, on the screen.
const RUBS: (f32, f32) = (8.0, 160.0);
/// This close to the edge of what is cropped, one takes hold of it.
const REACH: f32 = 15.0;
/// What the background can be filled with, of `INKS`.
const FILLS: [u8; 6] = [9, 10, 11, 5, 3, 1];
/// Proportions to crop to.
pub const ASPECTS: [(u8, u8); 5] = [(1, 1), (4, 3), (3, 2), (16, 9), (21, 9)];

/// Something to choose in a room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Angle,
    Turn,
    Flip,
    Aspect,
    Reset,
    Auto,
    Dial(Dial),
    Borrow,
    Look(Look),
    Pen(Tool),
    Ink(u8),
    Rub,
    /// Offers to download the network again.
    Network,
    Keep,
    Blur,
    Remove,
    Fill(u8),
    Cover(Cover),
    Find(Subject),
}

/// The proportions of what is cropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aspect {
    Free,
    Original,
    Fixed(u8, u8),
}

/// A scale that is turned to have more or less of something.
pub struct Scale {
    pub value: f32,
    pub from: f32,
    pub to: f32,
    /// Where nothing is changed.
    pub rest: f32,
    /// Length of one of its units on the screen.
    pub unit: f32,
    pub text: String,
}

/// What the mouse holds.
#[derive(Clone, Copy, Debug)]
pub enum Hold {
    Ruler {
        from: f32,
        value: f32,
        moved: bool,
    },
    /// Edges of the crop: -1 for left or top, 1 for right or bottom.
    Crop {
        edges: (i8, i8),
        from: Point,
        was: Rect,
    },
    Stroke,
    Eraser {
        last: Point,
        kept: bool,
    },
    Rub,
    Hide {
        from: Point,
        to: Point,
    },
    Curtain,
    Pan {
        from: Point,
    },
}

/// What the pointer looks like on the picture.
pub enum EditCursor {
    Usual,
    /// The size of the brush is drawn instead.
    Hidden,
    Cross,
    Move,
    Wide,
    High,
    Falling,
    Rising,
}

/// What is being worked on, longer than one would like to wait.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Busy {
    Erasing,
    Cutting(Behind),
    Finding(Subject),
}

pub struct Step {
    pub name: String,
    /// How much of it, or which one.
    pub value: String,
    /// None is what everything began with.
    pub room: Option<Room>,
    /// What was changed. The same again does not become another step.
    by: Option<Control>,
    recipe: Recipe,
}

/// Until a picture that has been changed has given way to the new one, in seconds.
const FADING: f32 = 0.2;

pub struct Editor {
    pub path: PathBuf,
    /// Upright, at full size; nothing is known about it before it is loaded.
    pub size: (u32, u32),
    draft: Option<Arc<Base>>,
    full: Option<Arc<Base>>,
    asked_full: bool,
    /// The picture as it was, and as it is now.
    pub before: Option<Texture>,
    pub now: Option<Texture>,
    /// What gives way to that, and how much of it has.
    pub fading: Option<(Texture, f32)>,
    /// The part of the frame one saw, how large the frame was, and what of the window it
    /// was in.
    laid: Option<(Rect, (f32, f32), Rect)>,
    /// The place for the picture.
    middle: Option<Rect>,
    /// Into which direction one has gone from one room to the next.
    pub way: f32,
    pub tones: Option<Box<Tones>>,
    pub recipe: Recipe,
    pub steps: Vec<Step>,
    pub step: usize,
    /// What it was like when the editor was opened.
    begun: Recipe,
    pub room: Room,
    light: Dial,
    /// None stands for the colours of another picture.
    color: Option<Dial>,
    cover: Cover,
    aspect: Aspect,
    pub view: View,
    pub panel: bool,
    /// Between before and after, if both are shown.
    pub curtain: Option<f32>,
    /// Shows how it was as long as a key is held.
    pub held: bool,
    pub stroke: Option<Stroke>,
    pub rub: Option<Rub>,
    rub_size: f32,
    /// What belongs to the background. It is found only once.
    mask: Option<Arc<Mask>>,
    /// Go on without the network.
    simple: bool,
    pub(super) warm: bool,
    pub busy: Option<Busy>,
    pub busy_since: Instant,
    /// How many of the last steps one has scrolled past.
    back: usize,
    /// What is being made, and what is on screen.
    number: u64,
    running: bool,
    made: Option<(Recipe, bool)>,
    asked: Option<(Recipe, bool)>,
    pub looks: Vec<Texture>,
    looks_of: Option<Recipe>,
}

impl Editor {
    /// Everything one has asked for can be seen.
    #[cfg(test)]
    pub fn is_ready(&self) -> bool {
        let made = self.made.as_ref().is_some_and(|(r, _)| r.same_pixels(&self.recipe));
        let looks = self.room != Room::Look || !self.looks.is_empty();
        made && looks && !self.running && self.busy.is_none()
    }

    pub fn changed(&self) -> bool {
        !self.recipe.is_empty()
    }

    /// There is something that would be lost.
    pub fn is_unsaved(&self) -> bool {
        // What is still being worked on would be lost as well.
        let soon = matches!(self.busy, Some(Busy::Erasing | Busy::Cutting(_)));
        soon || self.stroke.is_some() || !self.recipe.same_as(&self.begun)
    }

    fn start(&mut self, busy: Busy) {
        (self.busy, self.busy_since) = (Some(busy), Instant::now());
    }

    fn cropping(&self) -> bool {
        self.room == Room::Crop
    }

    /// The part of the frame one sees.
    fn seen(&self) -> Rect {
        if self.cropping() { WHOLE } else { self.recipe.geometry.crop }
    }

    fn commit(&mut self, name: &str, by: Option<Control>) {
        self.commit_as(self.room, name, "", by);
    }

    fn commit_as(&mut self, room: Room, name: &str, value: &str, by: Option<Control>) {
        self.back = 0;
        let last = &self.steps[self.step];
        if self.recipe.same_as(&last.recipe) {
            return;
        }
        self.steps.truncate(self.step + 1);
        let step = Step {
            name: name.to_owned(),
            value: value.to_owned(),
            room: Some(room),
            by,
            recipe: self.recipe.clone(),
        };
        let again = self.step > 0 && by.is_some() && self.steps[self.step].by == by;
        if again {
            if self.recipe.same_as(&self.steps[self.step - 1].recipe) {
                // Taken back by hand.
                self.steps.pop();
                self.step -= 1;
            } else {
                self.steps[self.step] = step;
            }
            return;
        }
        if self.steps.len() >= STEPS {
            // The first one is the original.
            self.steps.remove(1);
        }
        self.steps.push(step);
        self.step = self.steps.len() - 1;
    }
}

/// How much larger things are on the screen.
fn scale_of(m: &Matrix3x2) -> f32 {
    (m.m11 * m.m22 - m.m12 * m.m21).abs().sqrt().max(1e-6)
}

fn on_screen(m: &Matrix3x2, (x, y): Point) -> Point {
    (x * m.m11 + y * m.m21 + m.m31, x * m.m12 + y * m.m22 + m.m32)
}

fn between((least, most): (f32, f32), t: f32) -> f32 {
    least * (most / least).powf(t.clamp(0.0, 1.0))
}

impl App {
    // ---- Coming and going ----

    pub(super) fn start_editor(&mut self) {
        let Some(path) = self.current.clone() else { return };
        if self.board.is_keeping() || self.saving {
            return;
        }
        if !self.can_draw() || self.is_rescued() {
            return self.notify(self.s.cannot_edit);
        }
        let turns = self.turns.get(&path).copied().unwrap_or(0);
        let (file, upright) = match self.picture() {
            Some(p) => (p.size, p.orientation),
            None => return,
        };
        let size = upright.apply_size(file);
        // Takes over what was done outside.
        let mut recipe = Recipe::default();
        recipe.geometry.orientation = Orientation::default().rotated(turns);
        let middle = (size.0 as f32 / 2.0, size.1 as f32 / 2.0);
        let place = drawing::placement((file.0 as f32, file.1 as f32), upright, 1.0, middle);
        let moved = |s: &Arc<Stroke>| {
            let points = s.points.iter().map(|p| on_screen(&place, *p)).collect();
            Arc::new(Stroke { points, width: s.width, color: s.color })
        };
        recipe.strokes = self.strokes().iter().map(moved).collect();
        let s = self.s;
        let first = Step {
            name: s.original.to_owned(),
            value: String::new(),
            room: None,
            by: None,
            recipe: Recipe::default(),
        };
        let mut e = Editor {
            path: path.clone(),
            size,
            draft: None,
            full: None,
            asked_full: false,
            before: None,
            now: None,
            fading: None,
            laid: None,
            middle: None,
            way: 1.0,
            tones: None,
            recipe: Recipe::default(),
            steps: vec![first],
            step: 0,
            begun: recipe.clone(),
            room: Room::Light,
            light: Dial::Exposure,
            color: Some(Dial::Saturation),
            cover: Cover::Blocks,
            aspect: Aspect::Free,
            view: View::default(),
            panel: self.width() >= 980.0,
            curtain: None,
            held: false,
            stroke: None,
            rub: None,
            rub_size: 0.45,
            mask: None,
            simple: false,
            warm: false,
            busy: None,
            busy_since: Instant::now(),
            back: 0,
            number: 0,
            running: false,
            made: None,
            asked: None,
            looks: Vec::new(),
            looks_of: None,
        };
        if turns != 0 {
            e.recipe.geometry = recipe.geometry;
            e.commit_as(Room::Crop, s.rotate, "", None);
        }
        e.recipe = recipe;
        e.commit_as(Room::Draw, s.room_draw, "", None);
        let flight = self.photo_place().filter(|_| !self.fullscreen);
        if self.fullscreen {
            self.slideshow = false;
            self.effects.push(Effect::ToggleFullscreen);
        }
        self.keep_for_editor(flight);
        self.forget_text();
        self.board.open = false;
        self.board.extra = None;
        if self.board.tool == Tool::Laser {
            self.board.tool = Tool::Brush;
        }
        (self.menu, self.tip) = (None, None);
        self.panel = self.panel.filter(|p| *p == Panel::Info);
        self.set_hover(None);
        self.editor = Some(e);
        self.loader.studio().ask(Task::Open(path, Some(DRAFT)));
        self.relayout();
    }

    /// Back to the picture, whatever has not been saved.
    pub(super) fn leave_editor(&mut self) {
        let Some(e) = &self.editor else { return };
        // What was changed looks different there.
        let same = !e.is_unsaved() && e.room != Room::Crop && e.curtain.is_none();
        let from = self.edit_stage().filter(|_| same).map(|s| e.view.image_rect(&s));
        self.keep_for_editor(from);
        self.editor = None;
        (self.drag, self.menu, self.pressed) = (None, None, None);
        self.set_hover(None);
        self.view = View::default();
        self.relayout();
        self.load();
    }

    #[cfg(test)]
    pub fn leave_editor_for_test(&mut self) {
        self.leave_editor();
    }

    /// Returns whether one has to answer first.
    pub(super) fn ask_to_leave_editor(&mut self, about: About) -> bool {
        self.end_drag();
        let unsaved = self.editor.as_ref().is_some_and(|e| e.is_unsaved());
        if unsaved {
            self.end_export();
            self.end_printing();
            self.ask(about);
        }
        unsaved
    }

    fn close_editor(&mut self) {
        if !self.board.is_keeping() && !self.ask_to_leave_editor(About::Discarding) {
            self.leave_editor();
        }
    }

    /// Everything that is to be saved, if a picture is being edited.
    pub(super) fn edited(&self) -> Option<((u32, u32), Layer)> {
        let e = self.editor.as_ref()?;
        let recipe = Some(e.recipe.clone());
        let content = Content { strokes: Vec::new(), base: None, recipe };
        Some((e.recipe.geometry.result(e.size), Layer(Arc::new(content))))
    }

    /// The textures belong to a renderer that is gone.
    pub(super) fn redo_editor(&mut self) {
        let Some(e) = &mut self.editor else { return };
        (e.before, e.now, e.made, e.looks_of) = (None, None, None, None);
        e.looks.clear();
        self.show_base();
        self.render();
        self.make_looks();
    }

    // ---- Making the picture ----

    fn show_base(&mut self) {
        let (Some(e), Some(g)) = (&mut self.editor, &self.gfx) else { return };
        if let Some(b) = e.full.as_ref().or(e.draft.as_ref()) {
            e.before = g.upload(b.pixels.clone(), b.profile.clone()).ok();
        }
    }

    /// Has the picture made, unless that is going on already: only the latest
    /// wishes matter when it is finished.
    pub(super) fn render(&mut self) {
        self.dirty = true;
        let moving = self.drag.is_some();
        let studio = self.loader.studio();
        let Some(e) = &mut self.editor else { return };
        let Some(draft) = &e.draft else { return };
        // Every pixel only counts when it is seen, and nothing has to be quick.
        let close =
            e.view.target_scale() * self.scale * e.size.0 as f32 > draft.pixels.w as f32 * 1.1;
        if close && !e.asked_full && !draft.is_full() {
            e.asked_full = true;
            studio.ask(Task::Open(e.path.clone(), None));
        }
        let full = e.full.as_ref().filter(|_| close && !moving);
        let base = full.unwrap_or(draft).clone();
        let sharp = full.is_some();
        let done = |m: &Option<(Recipe, bool)>| {
            m.as_ref().is_some_and(|(r, s)| *s >= sharp && r.same_pixels(&e.recipe))
        };
        if e.running || done(&e.made) {
            return;
        }
        e.number += 1;
        e.running = true;
        e.asked = Some((e.recipe.clone(), sharp));
        studio.ask(Task::Render(e.number, base, e.recipe.clone()));
    }

    fn make_looks(&mut self) {
        let studio = self.loader.studio();
        let Some(e) = self.editor.as_mut().filter(|e| e.room == Room::Look) else { return };
        let Some(base) = &e.draft else { return };
        let plain = Recipe { look: Look::Plain, look_strength: 1.0, ..e.recipe.transferable() };
        if !e.looks_of.as_ref().is_some_and(|r| r.same_as(&plain)) {
            e.looks_of = Some(plain.clone());
            studio.ask(Task::Looks(base.clone(), plain));
        }
    }

    pub(super) fn on_studio(&mut self, made: Made) {
        if let Made::Forgotten = made {
            self.count_stored();
            return self.relayout();
        }
        if let Made::Read(number, read) = made {
            return self.on_read(number, read);
        }
        let s = self.s;
        let Some(e) = &mut self.editor else { return };
        let here = |p: &Path| p == e.path;
        match made {
            Made::Opened(path, Ok(base)) if here(&path) => {
                e.size = base.size;
                if e.draft.is_some() {
                    e.full = Some(base);
                } else {
                    e.draft = Some(base);
                }
                self.show_base();
                self.relayout();
                self.render();
                self.make_looks();
            }
            Made::Opened(path, Err(_)) if here(&path) => {
                // It stays as sharp as it is if it was only to be sharper.
                if e.draft.is_none() {
                    self.leave_editor();
                    self.notify(s.cannot_edit);
                }
            }
            Made::Rendered(number, pixels, tones) if number == e.number => {
                e.running = false;
                e.made = e.asked.take();
                let base = e.full.as_ref().or(e.draft.as_ref());
                let profile = base.and_then(|b| b.profile.clone());
                let now = self.gfx.as_ref().and_then(|g| g.upload(pixels, profile).ok());
                let old = std::mem::replace(&mut e.now, now);
                // What follows the pointer has no time for that.
                let slow = self.drag.is_none() && !self.flow.motion.is_still();
                e.fading = old.filter(|_| slow).map(|old| (old, 0.0));
                e.tones = tones;
                self.render();
            }
            Made::Looks(path, small) if here(&path) => {
                let profile = e.draft.as_ref().and_then(|b| b.profile.clone());
                if let Some(g) = &self.gfx {
                    let one = |p| g.upload(p, profile.clone()).ok();
                    e.looks = small.into_iter().filter_map(one).collect();
                }
            }
            Made::Borrowed(None) => self.notify(s.failed),
            Made::Borrowed(Some(b)) => {
                let from = b.name.clone();
                (e.recipe.borrowed, e.color) = (Some(Arc::new(b)), None);
                e.commit_as(Room::Color, s.borrow_step, &from, None);
                self.after_step();
            }
            Made::Erased(path, patch) if here(&path) && e.busy == Some(Busy::Erasing) => {
                (e.busy, e.rub) = (None, None);
                match patch {
                    Some(p) => {
                        e.recipe.patches.push(Arc::new(p));
                        e.commit_as(Room::Erase, s.erased, "", None);
                        self.after_step();
                    }
                    None => self.notify(s.failed),
                }
            }
            Made::Cut(path, mask) if here(&path) => {
                if let Some(Busy::Cutting(behind)) = e.busy.take() {
                    match mask {
                        Some(mask) => {
                            e.mask = Some(Arc::new(mask));
                            self.set_behind(behind);
                        }
                        None => self.notify(s.failed),
                    }
                }
            }
            Made::Found(path, what, places)
                if here(&path) && e.busy == Some(Busy::Finding(what)) =>
            {
                e.busy = None;
                if places.is_empty() {
                    return self.notify(s.none_found);
                }
                let cover = e.cover;
                let (round, count) = (what == Subject::Faces, places.len());
                let hidden = places.into_iter().map(|at| Hidden { at, cover, round });
                e.recipe.hidden.extend(hidden);
                let name = if round { s.find_faces } else { s.find_texts };
                e.commit_as(Room::Hide, name, &count.to_string(), None);
                self.after_step();
            }
            _ => {}
        }
    }

    /// The picture is another one now.
    fn after_step(&mut self) {
        self.relayout();
        self.render();
        self.make_looks();
    }

    // ---- Steps ----

    pub(super) fn go_to_step(&mut self, n: usize) {
        let Some(e) = &mut self.editor else { return };
        if n >= e.steps.len() || e.busy.is_some() {
            return;
        }
        let turned = e.recipe.geometry != e.steps[n].recipe.geometry;
        (e.step, e.back) = (n, 0);
        e.recipe = e.steps[n].recipe.clone();
        if turned {
            e.view.fit = true;
        }
        self.after_step();
    }

    // ---- Rooms ----

    fn enter(&mut self, room: Room) {
        let Some(e) = &mut self.editor else { return };
        if e.cropping() != (room == Room::Crop) {
            e.view.fit = true;
        }
        e.way = if (room as u8) < e.room as u8 { -1.0 } else { 1.0 };
        e.room = room;
        (e.stroke, self.menu) = (None, None);
        self.warm_up_eraser();
        self.relayout();
        self.render();
        self.make_looks();
    }

    pub fn has(&self, brain: Brain) -> bool {
        fetch::folder().is_some_and(|dir| brain.is_here(&dir))
    }

    pub(super) fn warm_up_eraser(&mut self) {
        let here = self.has(Brain::Eraser);
        let Some(e) = &mut self.editor else { return };
        if here && e.room == Room::Erase && !e.warm {
            e.warm = true;
            self.loader.studio().ask(Task::WarmUp);
        }
    }

    /// The network this room could use if it were there.
    pub fn missing(&self) -> Option<Brain> {
        let e = self.editor.as_ref()?;
        let brain = match e.room {
            Room::Erase if !e.simple => Brain::Eraser,
            // Once it is cut out, nothing else is needed.
            Room::Behind if e.mask.is_none() => Brain::Cutter,
            _ => return None,
        };
        (!self.has(brain)).then_some(brain)
    }

    pub fn drag_of_editor(&self) -> Option<Hold> {
        match self.drag {
            Some(Drag::Edit(hold)) => Some(hold),
            _ => None,
        }
    }

    pub fn get_label(&self, brain: Brain) -> String {
        let mb = (brain.bytes() as f64 / 1e6).round();
        format!("{} ({mb} {})", self.s.get, self.s.mb)
    }

    pub fn controls(&self) -> Vec<Control> {
        let Some(e) = &self.editor else { return Vec::new() };
        match e.room {
            Room::Crop => {
                let mut all = vec![Control::Angle, Control::Turn, Control::Flip, Control::Aspect];
                all.push(Control::Reset);
                all
            }
            Room::Light => {
                let dials = Dial::LIGHT.into_iter().map(Control::Dial);
                std::iter::once(Control::Auto).chain(dials).collect()
            }
            Room::Color => {
                let dials = Dial::COLOR.into_iter().map(Control::Dial);
                dials.chain([Control::Borrow]).collect()
            }
            Room::Look => Look::ALL.map(Control::Look).to_vec(),
            Room::Draw => {
                let pens = [Tool::Brush, Tool::Marker, Tool::Eraser].map(Control::Pen);
                let inks = (0..INKS.len() as u8).map(Control::Ink);
                pens.into_iter().chain(inks).collect()
            }
            Room::Erase if self.has(Brain::Eraser) => vec![Control::Rub],
            Room::Erase => vec![Control::Rub, Control::Network],
            Room::Behind => {
                let fills = FILLS.map(Control::Fill);
                let ways = [Control::Keep, Control::Blur, Control::Remove];
                ways.into_iter().chain(fills).collect()
            }
            Room::Hide => [Cover::Blocks, Cover::Blur, Cover::Black]
                .map(Control::Cover)
                .into_iter()
                .chain([Subject::Faces, Subject::Texts].map(Control::Find))
                .collect(),
        }
    }

    /// Which of the controls belong together, and what is written before them.
    pub fn edit_sets(&self) -> Vec<(Option<&'static str>, usize)> {
        let Some(e) = &self.editor else { return Vec::new() };
        let s = self.s;
        match e.room {
            Room::Crop => vec![(None, 1), (None, 2), (None, 2)],
            Room::Light => vec![(None, 1), (None, Dial::LIGHT.len())],
            Room::Color => vec![(None, Dial::COLOR.len()), (None, 1)],
            Room::Look => vec![(None, Look::ALL.len())],
            Room::Draw => vec![(None, 3), (None, INKS.len())],
            Room::Erase => vec![(None, self.controls().len()), (Some(s.hint_erase), 0)],
            Room::Behind => vec![(None, 3), (Some(s.fill_with), FILLS.len())],
            Room::Hide => vec![(Some(s.cover_with), 3), (Some(s.find_and_hide), 2)],
        }
    }

    /// What is written where the scale would be.
    pub fn scale_note(&self) -> &'static str {
        let s = self.s;
        match self.editor.as_ref().map(|e| e.room) {
            Some(Room::Look) => s.note_look,
            Some(Room::Color) => s.note_borrow,
            Some(Room::Behind) => s.note_behind,
            Some(Room::Hide) => s.note_black,
            _ => "",
        }
    }

    pub fn is_picked(&self, c: Control) -> bool {
        let Some(e) = &self.editor else { return false };
        match c {
            Control::Angle | Control::Rub => true,
            Control::Dial(d) if e.room == Room::Light => e.light == d,
            Control::Dial(d) => e.color == Some(d),
            Control::Borrow => e.color.is_none(),
            Control::Look(l) => e.recipe.look == l,
            Control::Pen(tool) => self.board.tool == tool,
            Control::Ink(n) => self.board.ink() == INKS[usize::from(n)],
            Control::Keep => e.recipe.behind == Behind::Kept,
            Control::Blur => e.recipe.behind == Behind::Blurred,
            Control::Remove => e.recipe.behind == Behind::Removed,
            Control::Fill(n) => e.recipe.behind == Behind::Filled(INKS[usize::from(n)]),
            Control::Cover(c) => e.cover == c,
            Control::Aspect => e.aspect != Aspect::Free,
            _ => false,
        }
    }

    pub fn dial_name(&self, d: Dial) -> &'static str {
        let s = self.s;
        match d {
            Dial::Exposure => s.light_exposure,
            Dial::Brightness => s.brightness,
            Dial::Contrast => s.contrast,
            Dial::Shadows => s.shadows,
            Dial::Highlights => s.highlights,
            Dial::Sharpness => s.sharpness,
            Dial::Vignette => s.vignette,
            Dial::Saturation => s.saturation,
            Dial::Warmth => s.warmth,
            Dial::Tint => s.tint,
        }
    }

    pub fn control_name(&self, c: Control) -> String {
        let s = self.s;
        let aspect = self.editor.as_ref().map_or(Aspect::Free, |e| e.aspect);
        match c {
            Control::Angle => s.angle,
            Control::Turn => s.rotate_short,
            Control::Flip => s.flip,
            Control::Aspect => return self.aspect_name(aspect),
            Control::Reset => s.reset,
            Control::Auto => s.auto_light,
            Control::Dial(d) => self.dial_name(d),
            Control::Borrow => s.borrow_short,
            Control::Look(l) => match l {
                Look::Plain => s.look_plain,
                Look::Film => s.look_film,
                Look::Warm => s.look_warm,
                Look::Cold => s.look_cold,
                Look::Faded => s.look_faded,
                Look::Sepia => s.look_sepia,
                Look::Mono => s.look_mono,
                Look::Noir => s.look_noir,
            },
            Control::Pen(Tool::Marker) => s.marker,
            Control::Pen(Tool::Eraser) => s.eraser_short,
            Control::Pen(_) => s.brush,
            Control::Rub => s.eraser_short,
            Control::Network => s.network,
            Control::Keep => s.behind_keep,
            Control::Blur => s.behind_blur,
            Control::Remove => s.behind_remove,
            Control::Cover(Cover::Blocks) => s.cover_blocks,
            Control::Cover(Cover::Blur) => s.cover_blur,
            Control::Cover(Cover::Black) => s.cover_black,
            Control::Find(Subject::Faces) => s.find_faces,
            Control::Find(Subject::Texts) => s.find_texts,
            Control::Ink(_) | Control::Fill(_) => "",
        }
        .to_owned()
    }

    fn aspect_name(&self, a: Aspect) -> String {
        match a {
            Aspect::Free => self.s.aspect_free.to_owned(),
            Aspect::Original => self.s.aspect_original.to_owned(),
            Aspect::Fixed(w, h) => format!("{w}:{h}"),
        }
    }

    pub fn room_name(&self, r: Room) -> &'static str {
        let s = self.s;
        match r {
            Room::Crop => s.room_crop,
            Room::Light => s.room_light,
            Room::Color => s.room_color,
            Room::Look => s.room_look,
            Room::Draw => s.room_draw,
            Room::Erase => s.room_erase,
            Room::Behind => s.room_behind,
            Room::Hide => s.room_hide,
        }
    }

    pub(super) fn act_in_editor(&mut self, action: Action) {
        // What is being saved is what is on screen.
        let saving = self.board.is_keeping() || self.saving;
        match action {
            Action::Minimize => self.effects.push(Effect::Minimize),
            Action::Maximize => self.effects.push(Effect::ToggleMaximize),
            Action::Close => self.effects.push(Effect::Close),
            Action::Escape if self.menu.is_some() => self.escape(),
            Action::Escape if self.export.is_some() => self.end_export(),
            Action::Escape | Action::EditClose | Action::Edit => self.close_editor(),
            Action::NoticeStop => self.stop_waiting(),
            Action::Renew => self.go_on_with_update(),
            Action::Print => self.start_printing(),
            Action::Compare => {
                if let Some(e) = &mut self.editor {
                    e.curtain = if e.curtain.is_some() { None } else { Some(0.5) };
                }
            }
            Action::EditPanel => {
                if let Some(e) = &mut self.editor {
                    e.panel = !e.panel;
                }
                self.relayout();
            }
            Action::Room(room) => self.enter(room),
            Action::Fit | Action::ZoomTo(_) | Action::ZoomStep(_) => {
                let (Some(stage), Some(e)) = (self.edit_stage(), &mut self.editor) else { return };
                let middle = stage.viewport.center();
                match action {
                    Action::ZoomTo(z) => e.view.zoom_at(&stage, z / self.scale, middle),
                    Action::ZoomStep(k) => e.view.zoom_by(&stage, k, middle),
                    _ => e.view.zoom_to_fit(&stage),
                }
                self.render();
            }
            _ if saving => {}
            Action::Undo | Action::Redo => {
                self.end_drag();
                let at = self.editor.as_ref().map_or(0, |e| e.step);
                let back = action == Action::Undo;
                self.go_to_step(if back { at.saturating_sub(1) } else { at + 1 });
            }
            Action::Past(n) => self.go_to_step(usize::from(n)),
            Action::Cell(n) => {
                if let Some(c) = self.controls().get(usize::from(n)) {
                    self.choose_control(*c);
                }
            }
            // The scale follows the arrow keys.
            Action::Go(d) => self.nudge(d as f32),
            Action::SetAspect(a) => self.set_aspect(a),
            Action::Borrow => self.effects.push(Effect::AskPicture),
            Action::StopBorrowing => {
                let name = self.s.borrow_stop;
                if let Some(e) = &mut self.editor {
                    e.recipe.borrowed = None;
                    e.commit(name, None);
                }
                self.after_step();
            }
            Action::Get => {
                if let Some(brain) = self.missing() {
                    self.get(brain);
                }
            }
            Action::Later => {
                if let Some(e) = &mut self.editor {
                    e.simple = true;
                }
                self.relayout();
            }
            Action::KeepMenu => self.edit_menu(),
            Action::Revert => self.revert(),
            Action::CopyEdits => {
                let Some(e) = &self.editor else { return };
                let some = e.recipe.transferable();
                if some.is_empty() {
                    return self.notify(self.s.nothing_to_copy);
                }
                self.copied = Some(some);
                self.notify(self.s.edits_copied);
            }
            Action::Keep { copy } if self.editor.as_ref().is_some_and(|e| e.changed()) => {
                self.keep(copy);
            }
            Action::SaveAs => self.start_export(false),
            Action::Resize => self.start_export(true),
            Action::Copy => self.copy_drawn(),
            _ => {}
        }
    }

    fn edit_menu(&mut self) {
        let s = self.s;
        let item = |icon: Symbol, label: &str, action, line_above| MenuItem {
            icon: Some(icon.into()),
            label: label.to_owned(),
            keys: String::new(),
            action,
            line_above,
            checked: None,
        };
        let mut items = vec![
            item(Symbol::Save, s.save_copy, Action::Keep { copy: true }, false),
            item(Symbol::SaveAs, s.save_as, Action::SaveAs, false),
            item(Symbol::Copy, s.copy, Action::Copy, true),
            item(Symbol::Link, s.copy_edits, Action::CopyEdits, false),
        ];
        if self.has_original() {
            items.push(item(Symbol::Reset, s.revert, Action::Revert, true));
        }
        self.open_menu(Id::KeepMenu, items);
    }

    fn choose_control(&mut self, c: Control) {
        let (s, name) = (self.s, self.control_name(c));
        if self.editor.as_ref().is_none_or(|e| e.busy.is_some()) {
            return;
        }
        match c {
            Control::Pen(tool) => return self.take_tool(tool),
            Control::Ink(n) => {
                if self.board.tool == Tool::Eraser {
                    self.take_tool(Tool::Brush);
                }
                return self.take_ink(INKS[usize::from(n)]);
            }
            Control::Aspect => return self.aspect_menu(),
            Control::Borrow => return self.borrow_menu(),
            Control::Blur => return self.want_behind(Behind::Blurred),
            Control::Remove => return self.want_behind(Behind::Removed),
            Control::Fill(n) => return self.want_behind(Behind::Filled(INKS[usize::from(n)])),
            Control::Keep => return self.set_behind(Behind::Kept),
            _ => {}
        }
        let studio = self.loader.studio();
        let was = self.edit_stage().zip(self.editor.as_ref()).map(|(s, e)| e.view.image_rect(&s));
        let Some(e) = &mut self.editor else { return };
        let (by, mut spin) = (Some(c), None);
        match c {
            Control::Turn => {
                spin = Some(was);
                e.recipe.geometry = e.recipe.geometry.turned(true);
                if let Aspect::Fixed(w, h) = e.aspect {
                    e.aspect = Aspect::Fixed(h, w);
                }
                e.view.fit = true;
                e.commit(s.rotate, None);
            }
            Control::Flip => {
                spin = Some(None);
                e.recipe.geometry = e.recipe.geometry.flipped();
                e.commit(&name, None);
            }
            Control::Reset => {
                (e.recipe.geometry, e.aspect) = (Geometry::default(), Aspect::Free);
                e.view.fit = true;
                e.commit(&name, None);
            }
            Control::Auto => {
                let Some(base) = &e.draft else { return };
                let good = edit::suggested(&base.pixels);
                let light = Dial::LIGHT.map(|d| d as usize);
                // The second time takes it back.
                let there = light.iter().all(|d| e.recipe.dials[*d] == good[*d]);
                for d in light {
                    e.recipe.dials[d] = if there { 0.0 } else { good[d] };
                }
                e.commit(&name, by);
            }
            Control::Dial(d) if e.room == Room::Light => e.light = d,
            Control::Dial(d) => e.color = Some(d),
            Control::Look(look) => {
                e.recipe.look = look;
                let by = Some(Control::Look(Look::Plain));
                e.commit_as(Room::Look, s.room_look, &name, by);
            }
            Control::Network => e.simple = false,
            Control::Cover(cover) => {
                e.cover = cover;
                // The one before was not meant to look like that.
                if let Some(last) = e.recipe.hidden.last_mut() {
                    last.cover = cover;
                    e.commit_as(Room::Hide, s.room_hide, &name, by);
                }
            }
            Control::Find(what) => {
                if let Some(base) = e.draft.clone() {
                    e.start(Busy::Finding(what));
                    studio.ask(Task::Find(base, what));
                }
            }
            _ => {}
        }
        self.after_step();
        if let Some(was) = spin {
            if let Some(e) = &mut self.editor {
                e.view.arrive();
            }
            self.spin(was);
        }
    }

    fn want_behind(&mut self, behind: Behind) {
        let studio = self.loader.studio();
        let Some(e) = &mut self.editor else { return };
        if e.mask.is_some() {
            return self.set_behind(behind);
        }
        if let Some(base) = e.draft.clone() {
            e.start(Busy::Cutting(behind));
            studio.ask(Task::Cut(base));
        }
    }

    fn set_behind(&mut self, behind: Behind) {
        let s = self.s;
        let Some(e) = &mut self.editor else { return };
        e.recipe.behind = behind;
        e.recipe.mask = e.mask.clone().filter(|_| behind != Behind::Kept);
        let how = match behind {
            Behind::Kept => s.behind_keep,
            Behind::Blurred => s.behind_blur,
            Behind::Removed => s.behind_remove,
            Behind::Filled(_) => s.behind_fill,
        };
        e.commit_as(Room::Behind, s.room_behind, how, Some(Control::Keep));
        self.after_step();
    }

    fn borrow_menu(&mut self) {
        let Some(e) = &mut self.editor else { return };
        let Some(b) = e.recipe.borrowed.clone() else {
            return self.effects.push(Effect::AskPicture);
        };
        if e.color.is_some() {
            // First its scale.
            e.color = None;
            return self.relayout();
        }
        let item = |icon: Symbol, label: String, action| MenuItem {
            icon: Some(icon.into()),
            label,
            keys: String::new(),
            action,
            line_above: false,
            checked: None,
        };
        let other = format!("{} ({})", self.s.borrow_other, b.name);
        let items = vec![
            item(Symbol::FolderPictures, other, Action::Borrow),
            item(Symbol::Close, self.s.borrow_stop.to_owned(), Action::StopBorrowing),
        ];
        self.open_cell_menu(Control::Borrow, items);
    }

    fn open_cell_menu(&mut self, c: Control, items: Vec<MenuItem>) {
        if let Some(n) = self.controls().iter().position(|o| *o == c) {
            self.open_menu(Id::Cell(n as u8), items);
        }
    }

    /// The colours of this picture are to be used.
    pub fn borrow_from(&mut self, path: PathBuf) {
        if self.editor.is_some() {
            self.loader.studio().ask(Task::Borrow(path));
        }
    }

    // ---- Cropping ----

    fn aspect_menu(&mut self) {
        let Some(e) = &self.editor else { return };
        let mut all = vec![Aspect::Free, Aspect::Original];
        let (w, h) = e.recipe.geometry.frame(e.size);
        // As the picture is, lying or standing.
        all.extend(
            ASPECTS
                .map(|(a, b)| if h > w { (b, a) } else { (a, b) })
                .map(|(a, b)| Aspect::Fixed(a, b)),
        );
        let now = e.aspect;
        let items = all.into_iter().map(|a| MenuItem {
            icon: None,
            label: self.aspect_name(a),
            keys: String::new(),
            action: Action::SetAspect(a),
            line_above: false,
            checked: Some(a == now),
        });
        let items = items.collect();
        self.open_cell_menu(Control::Aspect, items);
    }

    /// Width divided by height.
    fn ratio(e: &Editor) -> Option<f32> {
        match e.aspect {
            Aspect::Free => None,
            Aspect::Original => {
                let (w, h) = e.recipe.geometry.frame(e.size);
                Some(w / h.max(1.0))
            }
            Aspect::Fixed(w, h) => Some(f32::from(w) / f32::from(h)),
        }
    }

    fn set_aspect(&mut self, a: Aspect) {
        let name = self.aspect_name(a);
        let Some(e) = &mut self.editor else { return };
        e.aspect = a;
        if let Some(ratio) = Self::ratio(e) {
            let (fw, fh) = e.recipe.geometry.frame(e.size);
            let w = fw.min(fh * ratio);
            let (w, h) = (w / fw, w / ratio / fh);
            let (cx, cy) = e.recipe.geometry.crop.center();
            let place = |c: f32, side: f32| (c - side / 2.0).clamp(0.0, (1.0 - side).max(0.0));
            e.recipe.geometry.crop = Rect::new(place(cx, w), place(cy, h), w, h);
            e.commit_as(Room::Crop, self.s.room_crop, &name, Some(Control::Aspect));
        }
        self.after_step();
    }

    /// What is left of the picture, on the screen.
    pub fn crop_on_screen(&self) -> Option<Rect> {
        let e = self.editor.as_ref().filter(|e| e.cropping())?;
        let r = e.view.image_rect(&self.edit_stage()?);
        let c = e.recipe.geometry.crop;
        Some(Rect::new(r.x + c.x * r.w, r.y + c.y * r.h, c.w * r.w, c.h * r.h))
    }

    pub(super) fn edges_at(&self, (x, y): Point) -> Option<(i8, i8)> {
        let r = self.crop_on_screen()?;
        if !r.inset(-REACH).contains(x, y) {
            return None;
        }
        // Of a tiny one, the middle can still be taken.
        let reach = |side: f32| REACH.min(side / 3.0);
        let one = |v: f32, from: f32, to: f32| {
            let k = reach(to - from);
            i8::from(v > to - k) - i8::from(v < from + k)
        };
        Some((one(x, r.x, r.right()), one(y, r.y, r.bottom())))
    }

    fn crop_to(&mut self, (ex, ey): (i8, i8), from: Point, was: Rect, at: Point) {
        let Some(stage) = self.edit_stage() else { return };
        let Some(e) = &mut self.editor else { return };
        let r = e.view.image_rect(&stage);
        let (dx, dy) = ((at.0 - from.0) / r.w, (at.1 - from.1) / r.h);
        if (ex, ey) == (0, 0) {
            let x = (was.x + dx).clamp(0.0, 1.0 - was.w);
            let y = (was.y + dy).clamp(0.0, 1.0 - was.h);
            e.recipe.geometry.crop = Rect { x, y, ..was };
            return;
        }
        // The point that stays, and how much room there is around it.
        let side = |edge: i8, start: f32, length: f32| match edge {
            -1 => (start + length, start + length, 1.0),
            1 => (start, 1.0 - start, 0.0),
            _ => {
                let c = start + length / 2.0;
                (c, 2.0 * c.min(1.0 - c), 0.5)
            }
        };
        let ((ax, most_w, kx), (ay, most_h, ky)) = (side(ex, was.x, was.w), side(ey, was.y, was.h));
        let least = |side: f32| (28.0 / side).min(1.0);
        let mut w = was.w + dx * f32::from(ex);
        let mut h = was.h + dy * f32::from(ey);
        if let Some(ratio) = Self::ratio(e) {
            // In units of the frame, which has proportions of its own.
            let ratio = ratio * r.h / r.w;
            if ex == 0 || (ey != 0 && (h - was.h).abs() * ratio > (w - was.w).abs()) {
                w = h * ratio;
            }
            w = w.min(most_w).min(most_h * ratio).max(least(r.w).max(least(r.h) * ratio));
            h = w / ratio;
        } else {
            w = if ex == 0 { was.w } else { w.min(most_w).max(least(r.w)) };
            h = if ey == 0 { was.h } else { h.min(most_h).max(least(r.h)) };
            if ex == 0 || ey == 0 {
                let free = Rect::new(
                    if ex == 0 { was.x } else { ax - w * kx },
                    if ey == 0 { was.y } else { ay - h * ky },
                    w,
                    h,
                );
                e.recipe.geometry.crop = free.meet(WHOLE);
                return;
            }
        }
        e.recipe.geometry.crop = Rect::new(ax - w * kx, ay - h * ky, w, h).meet(WHOLE);
    }

    // ---- The scale ----

    pub fn scale_now(&self) -> Option<Scale> {
        let e = self.editor.as_ref()?;
        let whole = |v: f32| format!("{}", v.round());
        let signed = |v: f32| match v.round() {
            v if v > 0.0 => format!("+{v}"),
            v if v < 0.0 => format!("−{}", -v),
            _ => "0".to_owned(),
        };
        let part = |v: f32, rest: f32| Scale {
            value: v * 100.0,
            from: 0.0,
            to: 100.0,
            rest: rest * 100.0,
            unit: 6.0,
            text: whole(v * 100.0),
        };
        let dial = |d: Dial| Scale {
            value: e.recipe.dial(d) * 100.0,
            from: -100.0,
            to: 100.0,
            rest: 0.0,
            unit: 5.0,
            text: signed(e.recipe.dial(d) * 100.0),
        };
        Some(match e.room {
            Room::Crop => {
                let a = e.recipe.geometry.angle;
                let sign = if a < -0.04 { "−" } else { "" };
                Scale {
                    value: a,
                    from: -45.0,
                    to: 45.0,
                    rest: 0.0,
                    unit: 14.0,
                    text: format!("{sign}{}°", self.s.number(a.abs().into(), 1)),
                }
            }
            Room::Light => dial(e.light),
            Room::Color => match e.color {
                Some(d) => dial(d),
                None if e.recipe.borrowed.is_none() => return None,
                None => part(e.recipe.borrowed_strength, 0.8),
            },
            Room::Look if e.recipe.look == Look::Plain => return None,
            Room::Look => part(e.recipe.look_strength, 1.0),
            Room::Draw => {
                let text = format!("{} px", whole(self.board.width().max(1.0)));
                Scale { text, ..part(self.board.width_at(), 0.3) }
            }
            Room::Erase => {
                let text = format!("{} px", whole(between(RUBS, e.rub_size)));
                Scale { text, ..part(e.rub_size, 0.45) }
            }
            Room::Behind if e.recipe.behind == Behind::Blurred => part(e.recipe.behind_blur, 0.5),
            Room::Behind => return None,
            Room::Hide if e.cover == Cover::Black => return None,
            Room::Hide => part(e.recipe.coarse, 0.4),
        })
    }

    /// Does not make a step of it yet.
    pub(super) fn set_scale(&mut self, value: f32) {
        let Some(scale) = self.scale_now() else { return };
        if self.board.is_keeping() {
            return;
        }
        let v = value.clamp(scale.from, scale.to);
        // The place where nothing is changed is easy to find.
        let v = if (v - scale.rest).abs() * scale.unit < 5.0 { scale.rest } else { v };
        let Some(e) = &mut self.editor else { return };
        let r = &mut e.recipe;
        let part = v / 100.0;
        match e.room {
            Room::Crop => r.geometry.angle = (v * 10.0).round() / 10.0,
            Room::Light => r.dials[e.light as usize] = v.round() / 100.0,
            Room::Color => match e.color {
                Some(d) => r.dials[d as usize] = v.round() / 100.0,
                None => r.borrowed_strength = part,
            },
            Room::Look => r.look_strength = part,
            Room::Draw => self.board.set_width_at(part),
            Room::Erase => e.rub_size = part,
            Room::Behind => r.behind_blur = part,
            Room::Hide => r.coarse = part,
        }
        self.render();
    }

    /// What the scale changes.
    fn scaled(&self) -> Option<(&'static str, Control)> {
        let (s, e) = (self.s, self.editor.as_ref()?);
        Some(match e.room {
            Room::Crop => (s.angle, Control::Angle),
            Room::Light => (self.dial_name(e.light), Control::Dial(e.light)),
            Room::Color => match e.color {
                Some(d) => (self.dial_name(d), Control::Dial(d)),
                None => (s.borrow_step, Control::Borrow),
            },
            Room::Look => (s.look_strength, Control::Look(e.recipe.look)),
            Room::Behind => (s.behind_blur, Control::Blur),
            Room::Hide => (s.room_hide, Control::Find(Subject::Faces)),
            Room::Draw | Room::Erase => return None,
        })
    }

    pub fn scale_name(&self) -> &'static str {
        self.scaled().map_or(self.s.thickness, |(name, _)| name)
    }

    pub(super) fn commit_scale(&mut self) {
        let Some(scale) = self.scale_now() else { return };
        let Some((name, by)) = self.scaled() else {
            self.dirty = true;
            return;
        };
        if let Some(e) = &mut self.editor {
            e.commit_as(e.room, name, &scale.text, Some(by));
        }
        self.after_step();
    }

    pub(super) fn nudge(&mut self, by: f32) {
        if let Some(scale) = self.scale_now().filter(|_| self.missing().is_none()) {
            // Beyond the place that holds it.
            let least =
                if (scale.value - scale.rest).abs() < 0.01 { 5.0 / scale.unit } else { 0.0 };
            let step = if scale.unit > 10.0 { 0.5 } else { 2.0 };
            self.set_scale(scale.value + by * f32::max(step, least * 1.05));
            self.commit_scale();
        }
    }

    // ---- The picture on the screen ----

    pub fn edit_stage(&self) -> Option<Stage> {
        let e = self.editor.as_ref()?;
        let ((w, h), seen) = (e.recipe.geometry.frame(e.size), e.seen());
        Some(Stage {
            image: (w * seen.w, h * seen.h),
            viewport: self.layout.canvas,
            dpi: self.scale,
            max_fit: view::MAX_FIT_ZOOM,
        })
    }

    /// From the upright picture to the screen.
    pub fn edit_placement(&self) -> Option<Matrix3x2> {
        let (e, stage) = (self.editor.as_ref()?, self.edit_stage()?);
        let r = e.view.image_rect(&stage);
        let snap = |v: f32| (v * self.scale).round() / self.scale;
        let ((w, h), seen, k) = (e.recipe.geometry.frame(e.size), e.seen(), e.view.scale());
        let place = e.recipe.geometry.matrix(e.size)
            * Matrix3x2::translation(-seen.x * w, -seen.y * h)
            * Matrix3x2::scale(k, k)
            * Matrix3x2::translation(snap(r.x), snap(r.y));
        Some(self.spun(r.center()).map_or(place, |spun| place * spun))
    }

    /// Diameter of what one draws or erases with, on the screen.
    pub fn edit_pen(&self) -> Option<f32> {
        let e = self.editor.as_ref().filter(|e| e.busy.is_none())?;
        match e.room {
            Room::Draw => Some(self.board.width()),
            Room::Erase if self.missing().is_none() => Some(between(RUBS, e.rub_size)),
            _ => None,
        }
    }

    pub(super) fn fit_editor(&mut self) {
        let glides = self.drag.is_none() && !self.is_still();
        let window = Rect::new(0.0, 0.0, self.width(), self.height());
        let Some(stage) = self.edit_stage() else { return };
        let Some(e) = &mut self.editor else { return };
        let (seen, frame) = (e.seen(), e.recipe.geometry.frame(e.size));
        let before = e.laid.replace((seen, frame, window)).zip(e.middle.replace(stage.viewport));
        match before.filter(|((_, f, w), _)| glides && *f == frame && *w == window) {
            Some(((was, ..), place)) => {
                // Every part of it goes on from where it was, whatever else there is to see.
                e.view.glide(&stage, place.center());
                let ((x, y), (from_x, from_y)) = (seen.center(), was.center());
                let k = e.view.scale();
                e.view.shift((x - from_x) * frame.0 * k, (y - from_y) * frame.1 * k);
            }
            None => e.view.relayout(&stage),
        }
    }

    pub(super) fn zoom_editor(&mut self, ticks: f32, at: Point) {
        let (Some(stage), Some(e)) = (self.edit_stage(), &mut self.editor) else { return };
        let to = e.view.target_scale() * 1.25f32.powf(ticks);
        if to <= stage.fit_scale() * 1.001 {
            e.view.zoom_to_fit(&stage);
        } else {
            e.view.zoom_at(&stage, to, at);
        }
        self.render();
    }

    pub(super) fn wheel_in_editor(&mut self, hit: Option<Id>, at: Point, ticks: f32, ctrl: bool) {
        match hit {
            Some(Id::Canvas) if ctrl == self.wheel_leafs => self.zoom_editor(ticks, at),
            Some(Id::Canvas | Id::Ruler | Id::Cell(_)) => self.nudge(ticks),
            Some(Id::Past(_)) => {
                if let Some(e) = &mut self.editor {
                    let most = e.steps.len() as f32;
                    e.back = (e.back as f32 + ticks.round()).clamp(0.0, most) as usize;
                }
                self.relayout();
            }
            _ => {}
        }
    }

    pub(super) fn editor_layout(&self) -> Option<ui::Layout> {
        let e = self.editor.as_ref()?;
        let label = |text: &str, font, extra: f32| {
            self.gfx.as_ref().map_or(80.0, |g| g.text_width(text, font)) + extra
        };
        let body = |text: &str, extra| label(text, crate::gfx::Font::Body, extra);
        let cells: Vec<Cell> = self
            .controls()
            .iter()
            .map(|c| match c {
                Control::Look(_) => Cell::Picture,
                Control::Ink(_) | Control::Fill(_) => Cell::Color,
                _ => Cell::Usual,
            })
            .collect();
        let sets: Vec<Set> = self
            .edit_sets()
            .into_iter()
            .map(|(name, count)| {
                let label = name.map_or(0.0, |n| label(n, crate::gfx::Font::Caption, 2.0));
                Set { count, label }
            })
            .collect();
        let offer = self.missing().map(|brain| {
            if self.is_getting(brain) {
                return (body(self.s.getting, 40.0), None);
            }
            let later = brain == Brain::Eraser;
            (body(&self.get_label(brain), 48.0), later.then(|| body(self.s.without_network, 40.0)))
        });
        Some(ui::editor(&EditInput {
            w: self.width(),
            h: self.height(),
            text: f32::from(self.text_scale) / 100.0,
            room: e.room,
            room_w: body(self.room_name(e.room), 50.0),
            cells: &cells,
            sets: &sets,
            scale: self.scale_now().is_some(),
            offer,
            panel: e.panel,
            steps: e.steps.len(),
            step: e.step,
            back: e.back,
            changed: e.changed(),
            keep_w: body(self.s.save, 48.0),
        }))
    }

    // ---- The mouse ----

    fn paper(&self, at: Point) -> Option<(Point, f32)> {
        let m = self.edit_placement()?;
        Some((drawing::back(&m, at), scale_of(&m)))
    }

    /// Where the line between before and after is.
    pub fn curtain_at(&self) -> Option<f32> {
        let e = self.editor.as_ref()?;
        let r = e.view.image_rect(&self.edit_stage()?).meet(self.layout.canvas);
        Some(r.x + r.w * e.curtain?)
    }

    pub(super) fn press_in_editor(&mut self, hit: Option<Id>, at: Point) {
        if self.board.is_keeping() || self.saving {
            return;
        }
        let hold = match hit {
            Some(Id::Ruler) => {
                let value = self.scale_now().map_or(0.0, |s| s.value);
                Some(Hold::Ruler { from: at.0, value, moved: false })
            }
            Some(Id::Canvas) => self.press_on_picture(at),
            _ => None,
        };
        self.drag = hold.map(Drag::Edit);
        if let Some(Hold::Eraser { .. }) = hold {
            self.move_in_editor(at);
        }
    }

    fn press_on_picture(&mut self, at: Point) -> Option<Hold> {
        if self.curtain_at().is_some_and(|x| (x - at.0).abs() < 14.0) {
            return Some(Hold::Curtain);
        }
        let stage = self.edit_stage()?;
        let pan = |a: &Self| {
            let e = a.editor.as_ref()?;
            e.view.can_drag(&stage).then_some(Hold::Pan { from: at })
        };
        if self.ctrl {
            return pan(self);
        }
        let ((p, scale), tool) = (self.paper(at)?, self.board.tool);
        let missing = self.missing().is_some();
        let edges = self.edges_at(at);
        let ink = self.board.ink();
        let width = self.edit_pen().unwrap_or(1.0) / scale;
        let e = self.editor.as_mut()?;
        e.draft.as_ref()?;
        match e.room {
            _ if e.busy.is_some() => pan(self),
            Room::Crop => match edges {
                Some(edges) => Some(Hold::Crop { edges, from: at, was: e.recipe.geometry.crop }),
                None => pan(self),
            },
            Room::Draw if tool == Tool::Eraser => Some(Hold::Eraser { last: p, kept: false }),
            Room::Draw => {
                let [r, g, b] = ink;
                let color = [r, g, b, tool.opacity()];
                e.stroke = Some(Stroke { points: vec![p], width, color });
                Some(Hold::Stroke)
            }
            Room::Erase if !missing => {
                e.rub = Some(Rub { points: vec![p], width });
                Some(Hold::Rub)
            }
            Room::Hide => Some(Hold::Hide { from: at, to: at }),
            _ => pan(self),
        }
    }

    pub(super) fn move_in_editor(&mut self, at: Point) {
        let Some(Drag::Edit(hold)) = self.drag else { return };
        self.dirty = true;
        let paper = self.paper(at);
        let radius = self.board.width() / 2.0;
        match hold {
            Hold::Ruler { from, value, moved } => {
                let (Some(scale), now) = (self.scale_now(), at.0) else { return };
                let moved = moved || (now - from).abs() > 2.0;
                self.drag = Some(Drag::Edit(Hold::Ruler { from, value, moved }));
                if moved {
                    // The scale itself is moved, below a mark that stays.
                    self.set_scale(value + (from - now) / scale.unit);
                }
            }
            Hold::Crop { edges, from, was } => self.crop_to(edges, from, was, at),
            Hold::Hide { from, .. } => self.drag = Some(Drag::Edit(Hold::Hide { from, to: at })),
            Hold::Curtain => {
                let Some(stage) = self.edit_stage() else { return };
                let canvas = self.layout.canvas;
                if let Some(e) = &mut self.editor {
                    let r = e.view.image_rect(&stage).meet(canvas);
                    e.curtain = Some(((at.0 - r.x) / r.w.max(1.0)).clamp(0.0, 1.0));
                }
            }
            Hold::Pan { from } => {
                self.drag = Some(Drag::Edit(Hold::Pan { from: at }));
                if let (Some(stage), Some(e)) = (self.edit_stage(), &mut self.editor) {
                    e.view.drag(&stage, at.0 - from.0, at.1 - from.1);
                }
            }
            Hold::Stroke => {
                let Some(stroke) = self.editor.as_mut().and_then(|e| e.stroke.as_mut()) else {
                    return;
                };
                if let Some((p, scale)) = paper {
                    stroke.extend(p, 1.2 / scale);
                }
            }
            Hold::Rub => {
                let Some(rub) = self.editor.as_mut().and_then(|e| e.rub.as_mut()) else { return };
                if let Some((p, scale)) = paper
                    && rub.points.last().is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) * scale > 2.0)
                {
                    rub.points.push(p);
                }
            }
            Hold::Eraser { last, kept } => {
                let (Some((p, scale)), Some(e)) = (paper, &mut self.editor) else { return };
                let left = drawing::erase(&e.recipe.strokes, last, p, radius / scale);
                let touched = left.is_some();
                if let Some(left) = left {
                    e.recipe.strokes = left;
                }
                self.drag = Some(Drag::Edit(Hold::Eraser { last: p, kept: kept || touched }));
            }
        }
    }

    pub(super) fn release_in_editor(&mut self, hold: Hold) {
        let s = self.s;
        let missing = self.missing().is_some();
        let network = self.has(Brain::Eraser);
        let studio = self.loader.studio();
        match hold {
            Hold::Ruler { from, value, moved } => {
                if !moved
                    && let (Some(r), Some(scale)) = (self.layout.rect(Id::Ruler), self.scale_now())
                {
                    // Only a click: brings what is there to the mark.
                    self.set_scale(value + (from - r.center().0) / scale.unit);
                }
                self.commit_scale();
            }
            Hold::Crop { .. } => {
                if let Some(e) = &mut self.editor {
                    e.commit(s.room_crop, Some(Control::Aspect));
                }
                self.after_step();
            }
            Hold::Stroke => {
                let Some(e) = &mut self.editor else { return };
                if let Some(stroke) = e.stroke.take() {
                    e.recipe.strokes.push(Arc::new(stroke));
                    e.commit(s.room_draw, None);
                }
                self.after_step();
            }
            Hold::Eraser { kept: true, .. } => {
                if let Some(e) = &mut self.editor {
                    e.commit(s.eraser_short, None);
                }
                self.after_step();
            }
            Hold::Rub => {
                let Some(e) = &mut self.editor else { return };
                let (Some(base), Some(rub)) = (e.draft.clone(), e.rub.clone()) else { return };
                if missing {
                    e.rub = None;
                    return;
                }
                e.start(Busy::Erasing);
                let patches = e.recipe.patches.clone();
                studio.ask(Task::Erase(base, patches, rub, network));
            }
            Hold::Hide { from, to } => self.hide_between(from, to),
            Hold::Curtain | Hold::Pan { .. } | Hold::Eraser { .. } => self.render(),
        }
    }

    /// Hides what is between two points of the screen, or shows it again if one
    /// has only clicked.
    fn hide_between(&mut self, from: Point, to: Point) {
        let (Some((a, _)), Some((b, _)), s) = (self.paper(from), self.paper(to), self.s) else {
            return;
        };
        let Some(e) = &mut self.editor else { return };
        if (from.0 - to.0).hypot(from.1 - to.1) < 6.0 {
            let under = e.recipe.hidden.iter().rposition(|h| h.at.contains(a.0, a.1));
            if let Some(n) = under {
                e.recipe.hidden.remove(n);
                e.commit(s.shown_again, None);
                self.after_step();
            }
            return;
        }
        let whole = Rect::new(0.0, 0.0, e.size.0 as f32, e.size.1 as f32);
        let at = Rect::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
        let at = at.meet(whole);
        if at.w >= 1.0 && at.h >= 1.0 {
            e.recipe.hidden.push(Hidden { at, cover: e.cover, round: false });
            e.commit(s.room_hide, None);
            self.after_step();
        }
    }

    pub fn edit_cursor(&self) -> EditCursor {
        let (Some(e), Some(at)) = (&self.editor, self.mouse) else { return EditCursor::Usual };
        if self.curtain_at().is_some_and(|x| (x - at.0).abs() < 14.0) {
            return EditCursor::Wide;
        }
        let edges = match self.drag {
            Some(Drag::Edit(Hold::Crop { edges, .. })) => Some(edges),
            _ => self.edges_at(at),
        };
        match (e.room, edges) {
            (Room::Crop, Some((0, 0))) => EditCursor::Move,
            (Room::Crop, Some((_, 0))) => EditCursor::Wide,
            (Room::Crop, Some((0, _))) => EditCursor::High,
            (Room::Crop, Some((x, y))) if x == y => EditCursor::Falling,
            (Room::Crop, Some(_)) => EditCursor::Rising,
            _ if self.edit_pen().is_some() && !self.ctrl => EditCursor::Hidden,
            (Room::Hide, _) => EditCursor::Cross,
            _ => EditCursor::Usual,
        }
    }

    /// Returns whether it meant something here.
    pub(super) fn double_click_in_editor(&mut self, hit: Option<Id>, at: Point) -> bool {
        let Some(e) = &self.editor else { return false };
        match hit {
            Some(Id::Ruler) => {
                if let Some(scale) = self.scale_now() {
                    self.set_scale(scale.rest);
                    self.commit_scale();
                }
            }
            Some(Id::Canvas) if matches!(e.room, Room::Light | Room::Color | Room::Look) => {
                if e.view.fit {
                    let ticks = (1.0 / self.scale / e.view.target_scale()).ln() / 1.25f32.ln();
                    self.zoom_editor(ticks.max(3.0), at);
                } else {
                    self.act(Action::Fit);
                }
            }
            _ => return false,
        }
        true
    }

    /// Shows the picture as it was, as long as a key is held.
    pub fn hold_original(&mut self, on: bool) {
        if let Some(e) = &mut self.editor
            && e.held != on
        {
            (e.held, self.dirty) = (on, true);
        }
    }

    // ---- The original ----

    pub fn has_original(&self) -> bool {
        let path = self.editor.as_ref().map(|e| &e.path).or(self.current.as_ref());
        path.is_some_and(|p| crate::originals::find(p).is_some())
    }

    pub(super) fn revert(&mut self) {
        let Some(path) = self.current.clone() else { return };
        if self.ask_to_leave_editor(About::Discarding) {
            return;
        }
        self.leave_editor();
        self.effects.push(Effect::Revert(path));
    }

    /// A file has other contents under the same name.
    pub fn on_reverted(&mut self, path: &Path) {
        self.turns.remove(path);
        self.pictures.remove(path);
        self.thumbs.remove(path);
        self.forget_drawing(path);
        self.exif = None;
        self.view = View::default();
        self.notify(self.s.reverted);
        self.forget_lists();
        self.refresh();
        self.load();
        self.relayout();
    }

    /// Something moves as long as the editor is busy.
    pub(super) fn step_editor(&mut self, dt: f32) -> bool {
        let Some(e) = &mut self.editor else { return false };
        if let Some((_, t)) = &mut e.fading {
            *t += dt / FADING;
        }
        e.fading.take_if(|(_, t)| *t >= 1.0);
        e.view.step(dt) || e.busy.is_some() || e.fading.is_some()
    }

    // ---- Settings ----

    /// Which networks there are, and how much room the originals take up.
    pub(super) fn count_stored(&mut self) {
        self.models = Brain::ALL.map(|b| self.has(b));
        self.stored = crate::originals::size();
    }

    pub(super) fn delete_stored(&mut self) {
        crate::originals::clear();
        self.count_stored();
        self.effects.push(Effect::StopTimer(Timer::Tip));
        self.relayout();
    }
}
