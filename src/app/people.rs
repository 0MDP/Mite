//! The people on the pictures: all of them, the pictures of one, and their names.

use std::path::PathBuf;

use super::{About, Action, App, Effect, Item, MenuItem};
use crate::catalog::{Only, Place, within};
use crate::fetch::Brain;
use crate::field::Edit;
use crate::gfx::{Font, Gfx, Icon, Symbol};
use crate::loader::Job;
use crate::people::{self, Person};
use crate::seeker::Sight;
use crate::ui::{Id, Rect};

/// How high the card with a name is.
const CARD_H: f32 = 52.0;

/// Faces that are kept in memory.
const MOST: usize = 300;

impl App {
    /// The list of everybody, after asking for what that takes.
    pub(super) fn show_people(&mut self) {
        self.set_only(Only::People(false));
        if !self.has(Brain::People) && !self.is_getting(Brain::People) {
            self.then_type = false;
            return self.ask(About::People);
        }
        if let Some(about) = self.about_scan() {
            self.then_type = false;
            self.ask(about);
        }
    }

    pub(super) fn answer_people(&mut self, yes: bool) {
        if !yes {
            return self.set_only(Only::Everything);
        }
        self.get(Brain::People);
        if self.scan.is_some() {
            // Whoever wants this wants all pictures to be looked at.
            self.allow_scan();
        } else if let Some(about) = self.about_scan() {
            self.ask(about);
        }
    }

    /// The pictures of one of them.
    pub(super) fn show_person(&mut self, index: usize) {
        let Some(person) = self.gallery.list.people.get(index).cloned() else { return };
        self.set_only(Only::Person(person.id));
        self.fill_name(&person);
        self.person = Some(person);
        self.relayout();
    }

    /// Whose pictures these are.
    pub fn person(&self) -> Option<&Person> {
        self.person.as_ref().filter(|_| matches!(self.only, Only::Person(_)))
    }

    /// The pictures of somebody have been listed again.
    pub(super) fn on_person(&mut self, person: Person) {
        if matches!(self.only, Only::Person(_)) {
            if !self.who.active {
                self.fill_name(&person);
            }
            self.person = Some(person);
        }
    }

    /// The network is gone, or about to be, and with it everything it has found out.
    pub(super) fn forget_people(&mut self) {
        self.loader.urgent(Job::ForgetLooks(Brain::People, true));
        (self.sights, self.face_over) = (None, None);
        self.portraits.clear();
        self.look_again();
        if matches!(self.only, Only::People(_) | Only::Person(_)) {
            self.set_only(Only::Everything);
        }
        self.ahead.clear();
    }

    /// The way back from the pictures of somebody, from those who are hidden, or from a
    /// place on the map.
    pub fn back_label(&self) -> Option<&'static str> {
        match self.only {
            Only::Person(_) | Only::People(true) => Some(self.s.all_people),
            Only::Around(_) => Some(self.s.whole_map),
            _ => None,
        }
    }

    // ---- Hiding ----

    /// What the button that leads to them says, if there are any.
    pub(super) fn unseen_label(&self) -> Option<String> {
        let n = self.gallery.list.unseen;
        (self.only == Only::People(false) && n > 0).then(|| format!("{}: {n}", self.s.unseen))
    }

    pub(super) fn person_menu(&mut self, index: usize, at: (f32, f32)) {
        let Some(p) = self.gallery.list.people.get(index) else { return };
        let (id, hidden, s) = (p.id, p.hidden, self.s);
        self.stop_typing();
        let item = |icon: Icon, label: &str, action, line_above| MenuItem {
            icon: Some(icon),
            label: label.to_owned(),
            keys: String::new(),
            action,
            line_above,
            checked: None,
        };
        let hide = match hidden {
            true => item('\u{E7B3}'.into(), s.show_again, Action::HidePerson(id, false), true),
            false => item('\u{ED1A}'.into(), s.hide_person, Action::HidePerson(id, true), true),
        };
        let open = item(Symbol::Open.into(), s.open, Action::ShowPerson(id), false);
        self.place_menu(Id::Canvas, vec![open, hide], 0, at);
    }

    pub(super) fn hide_person(&mut self, id: people::Id, hidden: bool) {
        let Some(p) = self.gallery.list.people.iter().find(|p| p.id == id) else { return };
        let job = Job::HidePerson(p.faces.clone(), p.name.clone(), hidden);
        self.loader.urgent(job);
        self.notify(if hidden { self.s.person_hidden } else { self.s.person_shown });
        // Those were all.
        if !hidden && self.gallery.list.people.len() == 1 {
            self.set_only(Only::People(false));
        }
    }

    pub(super) fn show_person_with(&mut self, id: people::Id) {
        if let Some(i) = self.gallery.list.people.iter().position(|p| p.id == id) {
            self.show_person(i);
        }
    }

    // ---- On a picture ----

    /// Finds out who is on the current photo, once it can be seen.
    pub(super) fn look_for_faces(&mut self) {
        let Some(path) = self.current.clone().filter(|_| !self.browsing) else { return };
        let there = self.face_names
            && self.has(Brain::People)
            && !self.is_video()
            && self.pictures.contains_key(&path)
            // Nobody is to be looked for there.
            && !self.excluded.iter().any(|dir| within(&path, dir));
        if !there {
            if self.sights.take().is_some() {
                self.face_over = None;
            }
        } else if self.sights.as_ref().is_none_or(|(p, _)| *p != path) {
            (self.sights, self.face_over) = (None, None);
            self.queue(Job::Who(path), false);
        }
    }

    pub(super) fn on_sights(&mut self, path: PathBuf, who: Option<Vec<Sight>>) {
        self.pending.remove(&Job::Who(path.clone()));
        if self.current.as_ref() == Some(&path)
            && let Some(who) = who
        {
            self.sights = Some((path, who));
        }
    }

    /// Somebody has got a name, or is not to be shown any more.
    pub(super) fn on_named(&mut self) {
        (self.sights, self.face_over) = (None, None);
        self.search_anew();
    }

    /// Those that are to be seen now.
    pub fn sights(&self) -> &[Sight] {
        let busy = self.browsing || self.slideshow || self.board.open || self.editor.is_some();
        // The text is there to be picked.
        if busy || self.export.is_some() || self.printing.is_some() || self.reading().is_some() {
            return &[];
        }
        match &self.sights {
            Some((path, who)) if self.current.as_ref() == Some(path) => who,
            _ => &[],
        }
    }

    /// Where a face is on the screen, with some room around it.
    pub fn face_frame(&self, index: usize) -> Option<Rect> {
        let r = self.view.image_rect(&self.stage()?);
        let path = self.current.as_ref()?;
        let turns = self.turns.get(path).copied().unwrap_or(0);
        let at = turned(self.sights().get(index)?.at, turns);
        let face = Rect::new(r.x + at.x * r.w, r.y + at.y * r.h, at.w * r.w, at.h * r.h);
        Some(face.inset(-0.10 * face.w.min(face.h) - 2.0))
    }

    /// The person the pointer is at, and the card with their name.
    pub fn face_card(&self) -> Option<(&Sight, Rect)> {
        let (index, w) = self.face_over?;
        let who = self.sights().get(index)?;
        let (r, c) = (self.face_frame(index)?, self.layout.canvas);
        let x = (r.center().0 - w / 2.0).clamp(c.x + 8.0, (c.right() - w - 8.0).max(c.x + 8.0));
        let below = r.bottom() + 6.0;
        let y = if below + CARD_H < c.bottom() - 8.0 { below } else { r.y - 6.0 - CARD_H };
        let y = y.clamp(c.y + 8.0, (c.bottom() - CARD_H - 8.0).max(c.y + 8.0));
        Some((who, Rect::new(x, y, w, CARD_H)))
    }

    /// What is written on the card.
    pub fn face_words(&self, who: &Sight) -> (String, String) {
        let name = if who.name.is_empty() { self.s.nameless } else { &who.name };
        (name.to_owned(), self.s.count(who.count, self.s.photos))
    }

    /// The pointer has moved.
    pub(super) fn track_face(&mut self, x: f32, y: f32) {
        let on_card = self.face_card().is_some_and(|(_, r)| r.inset(-10.0).contains(x, y));
        if on_card || self.menu.is_some() {
            return;
        }
        let free = matches!(self.layout.hit(x, y), Some(Id::Canvas | Id::Prev | Id::Next))
            && self.code_card().is_none();
        let near = |i: &usize| self.face_frame(*i).is_some_and(|r| r.contains(x, y));
        // Of two that overlap, the smaller one is in front.
        let size = |i: &usize| self.face_frame(*i).map_or(0.0, |r| r.w * r.h);
        let all = (0..self.sights().len()).filter(near).filter(|_| free);
        let over = all.min_by(|a, b| size(a).total_cmp(&size(b)));
        if over == self.face_over.map(|o| o.0) {
            return;
        }
        self.dirty = true;
        let Some(i) = over else { return self.face_over = None };
        let (name, count) = self.face_words(&self.sights()[i]);
        let width = |g: &Gfx| {
            let (a, b) = (g.text_width(&name, Font::Strong), g.text_width(&count, Font::Caption));
            a.max(b) + 96.0
        };
        let w = self.gfx.as_ref().map_or(200.0, width).clamp(150.0, 340.0);
        self.face_over = Some((i, w));
    }

    /// All pictures of the person the pointer is at.
    pub(super) fn open_face(&mut self) {
        let Some((who, _)) = self.face_card() else { return };
        let id = who.id;
        self.face_over = None;
        self.open_gallery(Place::Home);
        self.set_only(Only::Person(id));
    }

    // ---- Names ----

    fn fill_name(&mut self, person: &Person) {
        self.who.clear();
        self.who.insert(&person.name);
    }

    /// Where the name is typed, and how far it is moved to the left.
    pub fn name_area(&self) -> Option<(Rect, f32)> {
        let r = self.layout.rect(Id::PersonName)?;
        Some(self.typing_area(&self.who, Rect::new(r.x + 34.0, r.y, (r.w - 46.0).max(10.0), r.h)))
    }

    pub(super) fn click_name(&mut self, x: f32) {
        if self.who.active {
            return self.click_typed(Id::PersonName, x);
        }
        self.stop_typing();
        self.who.active = true;
        self.who.edit(Edit::SelectAll);
        self.show_caret();
    }

    /// Gives the person this name, or goes back to the one they had.
    pub fn end_name(&mut self, keep: bool) {
        if !std::mem::take(&mut self.who.active) {
            return;
        }
        self.who.unselect();
        self.effects.push(Effect::StopTimer(super::Timer::Caret));
        self.dirty = true;
        let Some(person) = &mut self.person else { return };
        let name = self.who.text().split_whitespace().collect::<Vec<_>>().join(" ");
        if keep && name != person.name {
            person.name = name.clone();
            self.loader.urgent(Job::Name(person.faces.clone(), name));
        }
        let person = person.clone();
        self.fill_name(&person);
    }

    // ---- Faces ----

    /// Has the faces that can be seen cut out of their pictures.
    pub(super) fn load_portraits(&mut self) {
        let near = self.gallery.people_near();
        let wanted: Vec<Job> = near
            .filter_map(|i| self.gallery.list.people.get(i))
            .filter(|p| !self.portraits.contains_key(&p.id))
            .map(|p| Job::Portrait(p.id, p.cover.clone(), people::corner(p.at)))
            .collect();
        if self.portraits.len() > MOST {
            self.portraits.clear();
        }
        for job in wanted {
            if !self.pending.contains(&job) {
                self.queue(job, false);
            }
        }
    }

    #[cfg(test)]
    pub fn sights_for_test(&mut self, who: Vec<Sight>) {
        self.models = [true; Brain::ALL.len()];
        self.sights = self.current.clone().map(|path| (path, who));
    }

    #[cfg(test)]
    pub fn people_for_test(&mut self, people: Vec<Person>) {
        let hidden = self.only == Only::People(true);
        let (people, others): (Vec<_>, Vec<_>) =
            people.into_iter().partition(|p| p.hidden == hidden);
        let unseen = others.len();
        let hits = crate::catalog::Hits { people, unseen, ..Default::default() };
        self.alike_for_test(&hits);
    }
}

/// A place on a picture that was turned to the right this often.
fn turned(at: Rect, turns: u8) -> Rect {
    (0..turns % 4).fold(at, |r, _| Rect::new(1.0 - r.y - r.h, r.x, r.h, r.w))
}

/// What was clicked: a person if the gallery shows these, or a folder.
pub(super) fn item_of(app: &App, index: usize) -> Item {
    if matches!(app.only, Only::People(_)) { Item::Person(index) } else { Item::Folder(index) }
}
