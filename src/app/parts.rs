//! Everything in the window as a list of parts with names: what a screen reader tells
//! about, and what one can get to with the Tab key.
//!
//! The names are the texts that were drawn on the parts, so nothing can be on screen
//! that a screen reader does not know. Only what has no text needs a name of its own.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::editor::Control;
use super::{Action, App, Item};
use crate::catalog::Only;
use crate::folder;
use crate::paint::clock;
use crate::ui::{self, Id, Press, Rect, is_setting};

/// How much of a slider one press of an arrow key is.
const NUDGE: f32 = 0.05;
/// Nobody wants to hear more at once.
const LONGEST: usize = 600;

/// What painting tells about the parts, for the time until the next frame.
#[derive(Default)]
pub struct Drawn {
    states: Vec<(Id, bool)>,
    /// Where the line of a slider is, and its knob on it, 0 to 1.
    tracks: Vec<(Id, Rect, f32)>,
    /// Only while a screen reader listens.
    words: Vec<(String, Rect)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    /// What the window is there for: a picture, a gallery, or a question.
    Content(u64),
    Button(Id),
    /// Those of a gallery.
    File(u64),
    Folder(u64),
    /// An item of the open menu.
    Choice(usize),
    Text(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Content,
    Button,
    Switch,
    /// One of several, such as a tab.
    Option,
    Slider,
    Field,
    Tile,
    MenuItem,
    Text,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub what: What,
    pub role: Role,
    pub name: String,
    pub rect: Rect,
    /// Whether it is on or chosen, if it can be.
    pub on: Option<bool>,
    /// Of a slider, 0 to 1.
    pub at: Option<f32>,
    /// What was typed, or how a slider is set.
    pub text: Option<String>,
    /// Its number among all others of its kind, from 1, and how many there are.
    pub count: Option<(usize, usize)>,
    /// Not in the part of the window that can be seen.
    pub hidden: bool,
}

impl What {
    /// The same for the same part, as long as it exists.
    pub fn number(&self) -> i32 {
        hash(self) as i32
    }
}

impl Part {
    fn new(what: What, role: Role, name: String, rect: Rect) -> Self {
        let (on, at, text, count) = (None, None, None, None);
        Self { what, role, name, rect, on, at, text, count, hidden: false }
    }
}

fn hash(of: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

/// `None` for what only holds or frames other parts, or needs a pointer.
fn role_of(id: Id) -> Option<Role> {
    Some(match id {
        Id::Slider
        | Id::Seek
        | Id::Volume
        | Id::DefaultVolume
        | Id::IconSide
        | Id::Quality
        | Id::Thickness
        | Id::Ruler => Role::Slider,
        Id::Search | Id::Path | Id::PersonName | Id::Side(_) => Role::Field,
        Id::Filmstrip | Id::Info | Id::Ocr | Id::Draw | Id::Clever | Id::EditPanel => Role::Switch,
        Id::Compare | Id::Wheel | Id::Shades | Id::Rounded | Id::Autoplay | Id::Even => {
            Role::Switch
        }
        Id::SiteIcons | Id::MapOn | Id::FaceNames | Id::ForGood | Id::AskDelete => Role::Switch,
        Id::NotAgain | Id::Want(_) | Id::Enlarge | Id::Endless | Id::QuickDraw => Role::Switch,
        Id::Model(_) | Id::FindText | Id::KeepExif | Id::Ahead(_) | Id::Mark => Role::Switch,
        Id::Consent => Role::Switch,
        Id::Tab(_) | Id::Topic(_) | Id::Scheme(_) | Id::Backdrop(_) | Id::Language(_) => {
            Role::Option
        }
        Id::UiScale(_) | Id::TextScale(_) | Id::Bars(_) | Id::Motion(_) | Id::Slide(_) => {
            Role::Option
        }
        Id::Updates(_) | Id::Face(_) | Id::Scan(_) | Id::Format(_) | Id::Percent(_) => Role::Option,
        Id::Room(_) | Id::Tool(_) | Id::Cell(_) | Id::Past(_) | Id::Ink(_) => Role::Option,
        Id::Printing(Press::More | Press::Fewer | Press::Go | Press::Setup | Press::Add) => {
            Role::Button
        }
        Id::Printing(_) => Role::Option,
        Id::Canvas | Id::Film | Id::FilmBar | Id::GalleryBar | Id::Panel | Id::Timeline => {
            return None;
        }
        Id::Choice(_) | Id::Board | Id::Beside | Id::Hue | Id::Dialog | Id::Around => return None,
        Id::Tray | Id::Notice | Id::Toast | Id::ToastClose | Id::VideoBar => return None,
        // The pages are turned otherwise.
        Id::FilmPrev | Id::FilmNext => return None,
        Id::FilmGrip | Id::PanelEdge | Id::Preview => return None,
        _ => Role::Button,
    })
}

impl App {
    // ---- What painting tells ----

    pub fn forget_drawn(&self) {
        *self.drawn.borrow_mut() = Drawn::default();
    }

    pub fn note_state(&self, id: Id, on: bool) {
        self.drawn.borrow_mut().states.push((id, on));
    }

    pub fn note_track(&self, id: Id, r: Rect, at: f32) {
        self.drawn.borrow_mut().tracks.push((id, r, at));
    }

    pub fn note_words(&self, words: Vec<(String, Rect)>) {
        self.drawn.borrow_mut().words = words;
    }

    fn state_of(&self, id: Id) -> Option<bool> {
        let drawn = self.drawn.borrow();
        drawn.states.iter().rev().find(|(i, _)| *i == id).map(|(_, on)| *on)
    }

    fn track_of(&self, id: Id) -> Option<(Rect, f32)> {
        let drawn = self.drawn.borrow();
        drawn.tracks.iter().rev().find(|(i, ..)| *i == id).map(|(_, r, at)| (*r, *at))
    }

    // ---- The parts ----

    /// The buttons and fields that can be used now, in the order they are laid out in.
    fn buttons(&self) -> impl Iterator<Item = (Id, Rect, Role)> + '_ {
        let blocked = self.layout.blocked();
        let usable = move |id: &Id| {
            let there = self.button_action(*id).is_some() || role_of(*id) != Some(Role::Button);
            there && (!blocked || ui::in_dialog(*id))
        };
        let all = self.layout.items.iter().filter(move |(id, _)| usable(id));
        all.filter_map(|(id, r)| {
            // Some of those in the editor are chosen, others do something at once.
            let control = match id {
                Id::Cell(n) => self.controls().get(usize::from(*n)).copied(),
                _ => None,
            };
            let role = match control {
                Some(
                    Control::Turn
                    | Control::Flip
                    | Control::Aspect
                    | Control::Reset
                    | Control::Auto
                    | Control::Network
                    | Control::Find(_),
                ) => Role::Button,
                _ => role_of(*id)?,
            };
            Some((*id, *r, role))
        })
    }

    pub fn parts(&self) -> Vec<Part> {
        let buttons: Vec<_> = self.buttons().collect();
        let (mut named, rest) = self.words_on(&buttons);
        let mut all = vec![self.content(&rest)];
        if let Some(menu) = &self.menu {
            for (i, item) in menu.items.iter().enumerate() {
                let r = if i < menu.buttons { menu.button(i) } else { menu.row(i) };
                let name = match item.action {
                    Action::ZoomSlider => self.s.zoom.to_owned(),
                    _ => item.label.clone(),
                };
                let mut part = Part::new(What::Choice(i), Role::MenuItem, name, r);
                (part.on, part.count) = (item.checked, Some((i + 1, menu.items.len())));
                part.hidden = r.bottom() < menu.rect.y || r.y > menu.rect.bottom();
                all.push(part);
            }
        }
        for (n, (id, r, role)) in buttons.iter().enumerate() {
            let words = std::mem::take(&mut named[n]);
            let mut part = Part::new(What::Button(*id), *role, self.part_name(*id, *r, words), *r);
            part.on = match role {
                Role::Switch | Role::Option => self.state_of(*id),
                _ => None,
            };
            part.at = self.track_of(*id).map(|(_, at)| at).filter(|_| *role == Role::Slider);
            part.text = match role {
                Role::Field => Some(self.typed_in(*id)),
                Role::Slider => self.setting_of(*id),
                _ => None,
            };
            let area = self.layout.settings.filter(|_| is_setting(*id));
            part.hidden = area.is_some_and(|a| r.bottom() <= a.y || r.y >= a.bottom());
            all.push(part);
        }
        all.extend(self.tiles());
        let mut texts: Vec<Part> = Vec::new();
        for (s, r) in rest {
            let what = What::Text(hash((&s, r.x as i32, r.y as i32)));
            if !texts.iter().any(|t| t.what == what) {
                texts.push(Part::new(what, Role::Text, s, r));
            }
        }
        all.extend(texts);
        all
    }

    /// The files and folders of a gallery that can be seen.
    fn tiles(&self) -> Vec<Part> {
        let mut all = Vec::new();
        if !self.shows_tiles() {
            return all;
        }
        let area = self.layout.canvas;
        let folders = self.gallery.folders();
        for (i, dir) in folders.iter().enumerate() {
            let r = self.gallery.folder(i);
            if r.bottom() <= area.y || r.y >= area.bottom() {
                continue;
            }
            let name = match self.gallery.list.people.get(i) {
                Some(p) if matches!(self.only, Only::People(_)) => {
                    if p.name.is_empty() {
                        self.s.nameless.to_owned()
                    } else {
                        p.name.clone()
                    }
                }
                _ => format!("{}, {}", self.folder_label(dir).0, self.s.folder),
            };
            let what = What::Folder(hash((dir, i)));
            let mut part = Part::new(what, Role::Tile, name, r.meet(area));
            part.count = Some((i + 1, folders.len()));
            all.push(part);
        }
        let files = self.gallery.files();
        for i in self.gallery.visible(area.y) {
            let Some(file) = files.get(i) else { continue };
            let path = &file.path;
            let mut name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if folder::is_video(path) {
                name += &format!(", {}", self.s.video_file);
                name.extend(self.length(path).map(|s| format!(" {}", clock(s))));
            }
            let r = self.gallery.cell(i).meet(area);
            let mut part = Part::new(What::File(hash(path)), Role::Tile, name, r);
            part.on = Some(self.chosen.contains(path));
            part.count = Some((i + 1, files.len()));
            all.push(part);
        }
        all
    }

    fn shows_tiles(&self) -> bool {
        let covered = self.layout.blocked()
            || self.prefs.is_some()
            || self.welcome.is_some()
            || self.editor.is_some();
        self.browsing && !covered && !self.is_mapped()
    }

    /// Gives every text to the smallest part it lies on; the others are left over.
    fn words_on(&self, on: &[(Id, Rect, Role)]) -> (Vec<Vec<String>>, Vec<(String, Rect)>) {
        let (mut named, mut rest) = (vec![Vec::new(); on.len()], Vec::new());
        let l = &self.layout;
        let card = l.question.or(l.dialog.as_ref().map(|d| d.card));
        let card = card.or(l.printing.as_ref().and_then(|_| l.rect(Id::Dialog)));
        let taken = |x: f32, y: f32| {
            let menu = self.menu.as_ref().is_some_and(|m| m.covers(x, y));
            let toast = self.toast_card(None).is_some_and(|[r, _]| r.contains(x, y));
            menu || toast || card.is_some_and(|c| !c.contains(x, y))
        };
        for (s, r) in &self.drawn.borrow().words {
            let (x, y) = r.center();
            if taken(x, y) {
                continue;
            }
            let holds =
                |(_, (_, b, _)): &(usize, &(Id, Rect, Role))| b.contains(x, y) && r.w <= b.w + 16.0;
            let size = |b: &Rect| b.w * b.h;
            let smallest = on.iter().enumerate().filter(holds);
            match smallest.min_by(|a, b| size(&a.1.1).total_cmp(&size(&b.1.1))) {
                Some((n, _)) if !named[n].contains(s) => named[n].push(s.clone()),
                Some(_) => {}
                None => rest.push((s.clone(), *r)),
            }
        }
        if self.shows_tiles() {
            // The tiles tell this themselves.
            let tiles = self.tiles();
            rest.retain(|(_, r)| {
                let (x, y) = r.center();
                !tiles.iter().any(|t| t.rect.contains(x, y))
            });
        }
        (named, rest)
    }

    fn part_name(&self, id: Id, r: Rect, words: Vec<String>) -> String {
        let s = self.s;
        let own = match id {
            Id::Minimize => Some(s.minimize),
            Id::Maximize if self.maximized => Some(s.unmaximize),
            Id::Maximize => Some(s.maximize),
            Id::Close => Some(s.close),
            Id::Seek => Some(s.position),
            Id::Volume => Some(s.volume),
            Id::Slider => Some(s.zoom),
            Id::Search => Some(s.search),
            Id::Path => Some(s.path),
            Id::PersonName => Some(s.name),
            Id::Side(0) => Some(s.width),
            Id::Side(_) => Some(s.height),
            Id::Quality => Some(s.quality),
            Id::Thickness => Some(s.thickness),
            Id::Ink(_) => Some(s.color),
            Id::Room(r) => Some(self.room_name(r)),
            Id::Ruler => Some(self.scale_name()),
            Id::Cell(n) if self.paint_in(n).is_some() => Some(s.color),
            Id::Printing(Press::More) => Some(s.more_copies),
            Id::Printing(Press::Fewer) => Some(s.fewer_copies),
            _ => None,
        };
        // What it is one of the choices for.
        let (x, y) = r.center();
        let row = |(i, r): &&(Id, Rect)| matches!(i, Id::Choice(_)) && r.contains(x, y);
        let row = self.layout.items.iter().find(row).filter(|(i, _)| *i != id);
        let head = row.and_then(|(_, row)| {
            let drawn = self.drawn.borrow();
            let on_row = |(_, w): &&(String, Rect)| {
                (w.x - row.x - 13.0).abs() < 2.0 && {
                    let (x, y) = w.center();
                    row.contains(x, y)
                }
            };
            drawn.words.iter().find(on_row).map(|(s, _)| s.clone())
        });
        let tip = own.map(str::to_owned).or_else(|| {
            let tip = self.tip_text(id)?;
            // Without the keys that do the same.
            Some(match tip.rsplit_once(" (") {
                Some((name, _)) => name.to_owned(),
                None => tip,
            })
        });
        let number = match id {
            Id::Ink(n) => Some((n + 1).to_string()),
            Id::Cell(n) => self.paint_in(n).map(|n| (n + 1).to_string()),
            _ => None,
        };
        let mut all: Vec<String> = Vec::new();
        for s in head.into_iter().chain(tip).chain(number).chain(words) {
            if !s.is_empty() && !all.contains(&s) {
                all.push(s);
            }
        }
        let letters = |s: &String| s.chars().any(char::is_alphabetic);
        if role_of(id) == Some(Role::Slider) {
            all.retain(letters);
        }
        // First what it is, then how it is set.
        all.sort_by_key(|s| !letters(s));
        all.join(", ")
    }

    /// Which colour a button of the editor stands for.
    fn paint_in(&self, n: u8) -> Option<u8> {
        match self.controls().get(usize::from(n))? {
            Control::Ink(n) | Control::Fill(n) => Some(*n),
            _ => None,
        }
    }

    pub fn zoom_text(&self) -> Option<String> {
        self.picture()?;
        let p = self.percent();
        let digits = if p < 10.0 { 1 } else { 0 };
        Some(format!("{} %", self.s.number(p.into(), digits)))
    }

    /// How a slider is set, if not in percent of its length.
    fn setting_of(&self, id: Id) -> Option<String> {
        match id {
            Id::Slider => self.zoom_text(),
            Id::Ruler => self.scale_now().map(|s| s.text),
            _ => None,
        }
    }

    fn typed_in(&self, id: Id) -> String {
        let field = match id {
            Id::Search => &self.search,
            Id::PersonName => &self.who,
            Id::Path if !self.path.active => {
                let dir = self.gallery.place.dir();
                return dir.map(|d| d.display().to_string()).unwrap_or_default();
            }
            Id::Path => &self.path,
            Id::Side(n) => match &self.export {
                Some(e) => &e.sides[usize::from(n)],
                None => return String::new(),
            },
            _ => return String::new(),
        };
        field.text().to_owned()
    }

    /// `rest` is what is written beside the buttons.
    fn content(&self, rest: &[(String, Rect)]) -> Part {
        let all = |within: Option<Rect>| {
            let there = rest.iter().filter(|(_, r)| {
                let (x, y) = r.center();
                within.is_none_or(|w| w.contains(x, y))
            });
            let mut s = there.map(|(s, _)| s.as_str()).collect::<Vec<_>>().join(". ");
            if let Some((end, _)) = s.char_indices().nth(LONGEST) {
                s.truncate(end);
            }
            s
        };
        let whole = Rect::new(0.0, 0.0, self.width(), self.height());
        if self.layout.blocked() || self.welcome.is_some() || self.prefs.is_some() {
            let name = all(None);
            let what = match (&self.question, &self.prefs) {
                (Some(q), _) => hash(format!("{:?}", q.about)),
                (_, Some(p)) => hash(p.topic as usize),
                // The step one is at.
                _ => hash(rest.first().map(|(s, _)| s)),
            };
            return Part::new(What::Content(what), Role::Content, name, whole);
        }
        let area = self.layout.canvas;
        if self.browsing {
            let name = all(Some(self.layout.header));
            let what = hash(format!("{:?} {:?}", self.gallery.place, self.only));
            return Part::new(What::Content(what), Role::Content, name, area);
        }
        let Some(path) = &self.current else {
            return Part::new(What::Content(0), Role::Content, all(Some(area)), area);
        };
        let mut name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if folder::is_video(path) {
            name += &format!(", {}", self.s.video_file);
        }
        if self.error().is_some() {
            name += &format!(". {}", all(Some(area)));
        }
        let mut part = Part::new(What::Content(hash(path)), Role::Content, name, area);
        let at = self.files.iter().position(|f| f.path == *path);
        part.count = at.map(|i| (i + 1, self.files.len()));
        part
    }

    // ---- Getting to them ----

    /// Where the keyboard is: what it would act on.
    pub fn focused(&self) -> What {
        if let Some(i) = self.menu.as_ref().and_then(|m| m.selected) {
            return What::Choice(i);
        }
        let side = |e: &super::Export| e.sides.iter().position(|f| f.active);
        let field = match () {
            _ if self.search.active => Some(Id::Search),
            _ if self.path.active => Some(Id::Path),
            _ if self.who.active => Some(Id::PersonName),
            _ => self.export.as_ref().and_then(side).map(|n| Id::Side(n as u8)),
        };
        if let Some(what) = field.map(What::Button).or(self.focus) {
            return what;
        }
        let selected = self.gallery.selected.filter(|_| self.shows_tiles());
        match selected.and_then(|i| self.gallery.files().get(i)) {
            Some(file) => What::File(hash(&file.path)),
            None => What::Content(0),
        }
    }

    /// The part the keyboard is at, among all of them.
    pub fn focused_in<'a>(&self, all: &'a [Part]) -> Option<&'a Part> {
        let at = self.focused();
        all.iter().find(|p| p.what == at).or(all.first())
    }

    /// Those that Tab stops at. The files of a gallery have the arrow keys.
    fn stops(&self) -> Vec<What> {
        let mut all: Vec<_> = self.buttons().map(|(id, ..)| What::Button(id)).collect();
        // Nobody needs the last three buttons of every window all the time.
        let caption = |w: &What| matches!(w, What::Button(Id::Minimize | Id::Maximize | Id::Close));
        all.retain(|w| !caption(w));
        all.extend(self.tiles().iter().map(|t| t.what).filter(|w| matches!(w, What::Folder(_))));
        all
    }

    fn step_focus(&mut self, back: bool) {
        let all = self.stops();
        let at = all.iter().position(|w| *w == self.focused());
        self.leave_sides();
        let next = match (at, back) {
            (None, false) => Some(0),
            (None, true) => all.len().checked_sub(1),
            (Some(i), false) => Some(i + 1),
            (Some(i), true) => i.checked_sub(1),
        };
        // After the last one comes the picture or the gallery itself.
        self.focus_on(next.and_then(|i| all.get(i)).copied());
        if !self.browsing && self.current.is_some() {
            self.show_controls();
        }
    }

    pub fn focus_on(&mut self, what: Option<What>) {
        self.focus = what.filter(|w| !matches!(w, What::Content(_) | What::Text(_)));
        self.dirty = true;
        match self.focus {
            Some(What::File(_)) => {
                let index = self
                    .gallery
                    .files()
                    .iter()
                    .position(|f| self.focus == Some(What::File(hash(&f.path))));
                self.gallery.selected = index;
                self.focus = None;
            }
            Some(What::Choice(i)) => {
                if let Some(m) = &mut self.menu {
                    m.selected = Some(i);
                }
                self.focus = None;
            }
            Some(What::Button(Id::Side(n))) => self.type_side(usize::from(n)),
            Some(What::Button(id)) if is_setting(id) => self.scroll_to_setting(id),
            _ => {}
        }
    }

    fn scroll_to_setting(&mut self, id: Id) {
        let (Some(area), Some(r)) = (self.layout.settings, self.layout.rect(id)) else { return };
        let area = area.inset_xy(0.0, 12.0);
        // It may be on its way somewhere already.
        let y = r.y + self.settings_scroll - self.settings_target;
        let hidden = (y - area.y).min(0.0) + (y + r.h - area.bottom()).max(0.0);
        self.scroll_settings(-hidden / 90.0);
    }

    /// What Tab, and the keys that use what it has got to, do. Returns whether the key
    /// was one of these.
    pub fn focus_key(&mut self, key: FocusKey) -> bool {
        // Tab is for something else there.
        if self.menu.is_some() || self.search.active || self.path.active || self.who.active {
            return false;
        }
        if let FocusKey::Tab { back } = key {
            self.step_focus(back);
            return true;
        }
        let Some(what) = self.focus else { return false };
        // It may be gone by now.
        if !self.stops().contains(&what) || self.typing() {
            self.focus = None;
            return false;
        }
        match (key, what) {
            (FocusKey::Press, _) => self.press(what),
            (FocusKey::Step(d), What::Button(id)) if role_of(id) == Some(Role::Slider) => {
                self.nudge_part(id, d);
            }
            _ => {
                self.focus = None;
                self.dirty = true;
                return false;
            }
        }
        true
    }

    fn nudge_part(&mut self, id: Id, d: f32) {
        match id {
            Id::Seek => self.act(Action::Skip(d * 5.0)),
            Id::Slider => self.act(Action::ZoomStep(1.25f32.powf(d))),
            Id::Ruler => self.nudge(d),
            _ => {
                let at = self.track_of(id).map_or(0.0, |(_, at)| at);
                self.slide_part(id, at + d * NUDGE);
            }
        }
    }

    /// Moves the knob of a slider there, as the pointer would.
    fn slide_part(&mut self, id: Id, at: f32) {
        let Some((r, _)) = self.track_of(id) else { return };
        self.pressed = Some(id);
        let (x, y) = (r.x + r.w * at.clamp(0.0, 1.0), r.center().1);
        match id {
            Id::Volume => self.volume_to(x),
            Id::DefaultVolume => self.default_volume_to(x),
            Id::IconSide => self.icon_side_to(x),
            Id::Quality => self.quality_to(x),
            Id::Thickness => self.thickness_to(x),
            Id::Slider => self.slide_to(x),
            Id::Ruler => {
                if let Some(scale) = self.scale_now() {
                    self.set_scale(scale.from + at.clamp(0.0, 1.0) * (scale.to - scale.from));
                    self.commit_scale();
                }
            }
            Id::Seek => {
                self.on_mouse_down(x, y);
                self.on_mouse_up(x, y);
            }
            _ => {}
        }
        self.pressed = None;
        if is_setting(id) {
            self.effects.push(super::Effect::SaveSettings);
        }
    }

    pub fn set_part(&mut self, number: i32, at: f32) {
        let ids: Vec<_> = self.buttons().map(|(id, ..)| id).collect();
        if let Some(id) = ids.into_iter().find(|id| What::Button(*id).number() == number) {
            self.slide_part(id, at);
            self.dirty = true;
        }
    }

    /// A screen reader wants to be there.
    pub fn focus_number(&mut self, number: i32) {
        let what = self.parts().into_iter().map(|p| p.what).find(|w| w.number() == number);
        self.focus_on(what);
    }

    /// Or presses it.
    pub fn press_number(&mut self, number: i32) {
        let what = self.parts().into_iter().map(|p| p.what).find(|w| w.number() == number);
        if let Some(what) = what {
            self.press(what);
        }
    }

    fn press(&mut self, what: What) {
        self.dirty = true;
        match what {
            What::Button(Id::Search) => self.act(Action::Search),
            What::Button(Id::Path) => self.act(Action::EditPath),
            What::Button(Id::Side(n)) => self.type_side(usize::from(n)),
            What::Button(Id::PersonName) => {
                if let Some(r) = self.layout.rect(Id::PersonName) {
                    self.click_name(r.right() - 4.0);
                }
            }
            What::Button(id) => {
                if let Some(action) = self.button_action(id) {
                    self.pulse(id);
                    self.act(action);
                }
            }
            What::Choice(i) => {
                if let Some(menu) = self.menu.take_if(|m| i < m.items.len()) {
                    self.choose(menu, i);
                }
            }
            What::File(_) => {
                let files = self.gallery.files();
                let index = files.iter().position(|f| What::File(hash(&f.path)) == what);
                if let Some(i) = index {
                    self.open_from_gallery(i);
                }
            }
            What::Folder(_) => {
                let folders = self.gallery.folders().iter().enumerate();
                let mut found = folders.filter(|f| What::Folder(hash((f.1, f.0))) == what);
                let Some((i, dir)) = found.next().map(|(i, d)| (i, d.clone())) else { return };
                self.focus = None;
                match super::people::item_of(self, i) {
                    Item::Person(i) => self.show_person(i),
                    _ => self.open_gallery(self.gallery.place.same_depth(dir)),
                }
            }
            What::Content(_) if self.video.is_some() && !self.browsing => {
                self.act(Action::PlayPause);
            }
            What::Content(_) | What::Text(_) => {}
        }
        // Whoever has no pointer goes on with the arrow keys.
        if let Some(m) = self.menu.as_mut().filter(|m| m.selected.is_none()) {
            m.selected = Some(0);
        }
    }

    /// What there is to say about something that has changed where the keyboard is.
    pub fn change_of(&self, part: &Part) -> Option<String> {
        match (part.role, part.at, part.on) {
            // This one never stands still.
            (Role::Slider, ..) if part.what == What::Button(Id::Seek) => None,
            (Role::Slider, Some(at), _) => {
                let percent = || format!("{} %", (at * 100.0).round());
                Some(part.text.clone().unwrap_or_else(percent))
            }
            (Role::Switch, _, Some(on)) => {
                Some(if on { self.s.is_on } else { self.s.is_off }.to_owned())
            }
            (Role::Content, ..) => Some(part.name.clone()),
            _ => None,
        }
    }
}

/// Keys for whoever does without a pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FocusKey {
    Tab {
        back: bool,
    },
    /// Enter or the space bar.
    Press,
    /// An arrow key.
    Step(f32),
    /// Another key that leads somewhere else.
    Away,
}
