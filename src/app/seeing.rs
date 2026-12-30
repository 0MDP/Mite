//! Finding pictures by what they show, by what is written on them, and those that
//! are like others: whether that is wanted, and having them looked at for it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{About, App, Effect, Timer};
#[cfg(test)]
use crate::catalog::Hits;
use crate::catalog::{Known, Only, Place, Query, within};
use crate::fetch::Brain;
use crate::gallery::Gallery;
use crate::loader::Job;
use crate::meaning::{Pace, Shelf};
use crate::seeker::{Scan, Senses, Task};
use crate::shell;
use crate::ui::Id;

/// Folders offered to be hidden before pictures are looked at.
const OFFERED: usize = 6;
/// Fewer new pictures are looked at without asking or telling.
const WORTH_ASKING: usize = 100;
/// How often the sign for work in the background moves.
const TURN: Duration = Duration::from_millis(50);

/// A folder that may be hidden, with the number of files in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Offered {
    pub dir: PathBuf,
    pub label: String,
    pub count: usize,
    pub hide: bool,
}

impl App {
    fn wants_texts(&self) -> bool {
        self.find_text == Some(true)
    }

    /// There is, or will soon be, something to find pictures with.
    fn can_find(&self) -> bool {
        let there = |brain| self.has(brain) || self.is_getting(brain);
        there(Brain::Search) || (self.wants_texts() && there(Brain::Text))
    }

    /// Whether the button for that is on. It may still be waiting for its network.
    pub fn is_clever(&self) -> bool {
        self.clever && self.can_find()
    }

    /// How pictures can be found right now, besides by their names.
    pub(super) fn senses(&self) -> Senses {
        Senses {
            seen: self.clever && self.has(Brain::Search),
            written: self.clever && self.wants_texts() && self.has(Brain::Text),
            // Names are only names.
            met: self.has(Brain::People),
        }
    }

    /// Another window has been told.
    pub fn learn_scan(&mut self, scan: Option<Pace>, find_text: Option<bool>) {
        self.scan = self.scan.or(scan);
        self.find_text = self.find_text.or(find_text);
        self.look_at_pictures();
    }

    // ---- Questions ----

    /// Asks what has to be known before something is searched for, if anything.
    pub(super) fn ask_before_search(&mut self) -> bool {
        let about = if !self.can_find() && !self.asked_search {
            About::Finding
        } else if !self.is_clever() {
            return false;
        } else if self.find_text.is_none() {
            About::Texts
        } else if let Some(about) = self.about_scan() {
            about
        } else {
            return false;
        };
        self.then_type = true;
        self.ask(about);
        true
    }

    /// What has to be known before pictures are looked at. There is something if
    /// they never were, or if there are many new ones.
    pub(super) fn about_scan(&mut self) -> Option<About> {
        if self.scan.is_none() {
            // An older version may have dropped the answer, but not the results.
            let done = |path: PathBuf| std::fs::metadata(path).is_ok_and(|m| m.len() > 0);
            if !Shelf::place().is_some_and(done) {
                return Some(self.first_about_scan());
            }
            self.scan = Some(Pace::Slow);
            self.look_at_pictures();
        }
        let pace = self.scan.unwrap_or(Pace::Slow);
        let many = self.unseen.waiting >= WORTH_ASKING && !self.may_scan();
        many.then_some(About::Scanning(pace))
    }

    pub(super) fn answer_finding(&mut self, [seen, written]: [bool; 2]) {
        (self.asked_search, self.find_text) = (true, Some(written));
        self.effects.push(Effect::SaveSettings);
        if !seen && !written {
            // Names can still be searched.
            return self.end_questions();
        }
        self.clever = true;
        for (brain, wanted) in [(Brain::Search, seen), (Brain::Text, written)] {
            if wanted && !self.has(brain) {
                self.get(brain);
            }
        }
        // All at once, so that nobody is asked again when it is there.
        let next = self.first_about_scan();
        self.ask(next);
    }

    pub(super) fn answer_texts(&mut self, yes: bool) {
        if yes {
            self.read_all();
        }
        self.find_text = Some(yes);
        self.effects.push(Effect::SaveSettings);
        match self.about_scan() {
            Some(about) => self.ask(about),
            None => self.end_questions(),
        }
    }

    /// From now on, pictures are read as well. That was asked for: there is no need to
    /// ask again because of their number.
    fn read_all(&mut self) {
        (self.find_text, self.clever) = (Some(true), true);
        if !self.has(Brain::Text) {
            self.get(Brain::Text);
        }
        if self.scan.is_some() {
            self.allow_scan();
        }
    }

    pub(super) fn answer_likeness(&mut self, yes: bool) {
        if !yes {
            return self.set_only(Only::Everything);
        }
        self.asked_search = true;
        self.get(Brain::Search);
        if let Some(about) = self.about_scan() {
            self.ask(about);
        }
    }

    /// Before the first time, one can hide folders.
    pub(super) fn first_about_scan(&self) -> About {
        let offered = if self.put_off { Vec::new() } else { self.offered_folders() };
        if offered.is_empty() { About::Scanning(Pace::Slow) } else { About::Hiding(offered) }
    }

    pub(super) fn answer_hiding(&mut self, folders: Vec<Offered>) {
        let mut new = false;
        for f in folders.into_iter().filter(|f| f.hide) {
            new |= self.leave_out(f.dir);
        }
        if new {
            self.list_again();
        }
        self.ask(About::Scanning(Pace::Slow));
    }

    pub(super) fn answer_scanning(&mut self, pace: Option<Pace>) {
        if pace.is_some() {
            (self.scan, self.put_off) = (pace, false);
            self.allow_scan();
        } else {
            // Whoever says so twice does not want it.
            self.clever &= !self.put_off;
            self.put_off = true;
        }
        self.effects.push(Effect::SaveSettings);
        self.end_questions();
    }

    /// Everything at this place may be looked at, however much it is.
    pub(super) fn allow_scan(&mut self) {
        self.scan_on = Some(self.gallery.place.key());
        self.scan_card = true;
        self.looked_at = None;
        self.look(true);
    }

    /// One wanted to search in the first place.
    pub(super) fn end_questions(&mut self) {
        if std::mem::take(&mut self.then_type) && self.browsing {
            self.type_search();
        }
        self.relayout();
    }

    /// The folders with the most files here, without those that are hidden already.
    fn offered_folders(&self) -> Vec<Offered> {
        let Some(known) = &self.gallery.known else { return Vec::new() };
        let home = self.gallery.place == Place::Home;
        let roots = match self.gallery.place.dir() {
            Some(dir) => vec![dir.to_owned()],
            None => shell::picture_roots(),
        };
        let mut counts: HashMap<PathBuf, usize> = HashMap::new();
        let hidden = |path: &Path| self.excluded.iter().any(|e| within(path, e));
        for e in known.0.files.iter().filter(|e| !hidden(&e.path)) {
            let Some(root) = roots.iter().find(|r| within(&e.path, r)) else { continue };
            if home {
                *counts.entry(root.clone()).or_default() += 1;
            }
            // One level down, if it is not right inside.
            let inside = e.path.parent().and_then(|dir| dir.strip_prefix(root).ok());
            if let Some(first) = inside.and_then(|i| i.components().next()) {
                *counts.entry(root.join(first)).or_default() += 1;
            }
        }
        // Nobody hides all of their pictures.
        let pictures = shell::usual_folders()[0].clone().filter(|_| home);
        let mut all: Vec<_> =
            counts.into_iter().filter(|(dir, _)| Some(dir) != pictures.as_ref()).collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let one = |(dir, count): (PathBuf, usize)| {
            let label = self.label_of(&dir, home && !roots.contains(&dir));
            Offered { dir, label, count, hide: false }
        };
        all.into_iter().take(OFFERED).map(one).collect()
    }

    fn label_of(&self, dir: &Path, with_parent: bool) -> String {
        let name = self.folder_label(dir).0;
        match dir.parent().filter(|_| with_parent) {
            Some(parent) => format!("{} › {name}", self.folder_label(parent).0),
            None => name,
        }
    }

    /// Adds a folder to the question on screen, if that is about hiding some.
    /// Otherwise it is returned.
    pub(super) fn offer_to_hide(&mut self, dir: PathBuf) -> Option<PathBuf> {
        let label = self.label_of(&dir, false);
        let Some(About::Hiding(folders)) = self.question.as_mut().map(|q| &mut q.about) else {
            return Some(dir);
        };
        let known = self.gallery.known.as_ref();
        let count = known.map_or(0, |k| k.0.files.iter().filter(|e| within(&e.path, &dir)).count());
        folders.retain(|f| f.dir != dir);
        folders.insert(0, Offered { dir, label, count, hide: true });
        self.relayout();
        None
    }

    #[cfg(test)]
    pub fn ask_about_scan_for_test(&mut self) {
        self.then_type = true;
        let about = self.first_about_scan();
        self.ask(about);
    }

    #[cfg(test)]
    pub fn seen_for_test(&mut self, scan: Scan) {
        let known = self.gallery.known.clone().unwrap();
        self.looked_at = Some((known, self.excluded.clone(), Senses::default(), true));
        self.on_seen(scan);
    }

    /// As if these had been found to be nearly the same.
    #[cfg(test)]
    pub fn alike_for_test(&mut self, hits: &Hits) {
        let only = self.only.clone();
        let known = self.gallery.known.clone().unwrap();
        let (how, excluded) = (self.how.clone(), self.excluded.clone());
        let place = self.gallery.place.clone();
        let by = Senses::default();
        let query = Query { place, how, only, by, excluded, known: Some(known.clone()) };
        let list = query.arrange(&known.0, hits);
        let aspects = vec![1.4; list.files.len()];
        self.pending.clear();
        self.on_gallery(query, known, list, aspects);
    }

    // ---- Switching ----

    pub(super) fn switch_clever(&mut self) {
        if !self.can_find() {
            self.then_type = false;
            return self.ask(About::Finding);
        }
        self.clever = !self.clever;
        self.effects.push(Effect::SaveSettings);
        if !self.clever {
            self.stop_looking();
        } else if let Some(about) = self.about_scan() {
            self.then_type = self.search.active;
            self.ask(about);
        } else {
            self.look_again();
        }
        // What was found may be something else now.
        self.search_anew();
        self.relayout();
    }

    /// In the settings.
    pub(super) fn switch_find_text(&mut self) {
        if self.wants_texts() {
            return self.ask(About::ForgettingTexts);
        }
        self.read_all();
        self.effects.push(Effect::SaveSettings);
        self.relayout();
    }

    /// Deletes what was read, as it may be private. The network may be gone, too.
    pub(super) fn forget_texts(&mut self, network: bool) {
        if self.find_text.is_some() {
            self.find_text = Some(false);
        }
        self.effects.push(Effect::SaveSettings);
        self.loader.urgent(Job::ForgetLooks(Brain::Text, network));
        self.look_again();
        self.search_anew();
        self.relayout();
    }

    pub(super) fn set_pace(&mut self, pace: Pace) {
        if self.scan != Some(pace) {
            self.scan = Some(pace);
            self.effects.push(Effect::SaveSettings);
            // Also what has only just been asked for.
            self.look_again();
            self.relayout();
        }
    }

    /// Its network is gone, or about to be.
    pub(super) fn forget_looks(&mut self) {
        if !self.wants_texts() && !self.has(Brain::People) {
            (self.scan, self.put_off, self.scan_on) = (None, false, None);
        }
        self.effects.push(Effect::SaveSettings);
        self.loader.urgent(Job::ForgetLooks(Brain::Search, true));
        self.look_again();
        if self.only != Only::Everything {
            self.set_only(Only::Everything);
        }
    }

    // ---- Looking ----

    fn stop_looking(&mut self) {
        self.looked_at = None;
        (self.scan_card, self.unseen) = (false, Scan::default());
        self.loader.urgent(Job::StopLooking);
    }

    pub(super) fn look_again(&mut self) {
        let begun = self.looked_at.take().is_some_and(|l| l.3);
        self.look(begun);
    }

    /// Somebody is searching, or wants to see which pictures are alike.
    fn seeks(&self) -> bool {
        self.browsing
            && (self.search.active
                || !self.how.search.trim().is_empty()
                || !matches!(self.only, Only::Everything | Only::Map | Only::Around(_)))
    }

    /// Whether everything here may be looked at, however much it is.
    fn may_scan(&self) -> bool {
        let here = self.gallery.place.key();
        self.scan_on.as_ref().is_some_and(|d| d.as_os_str().is_empty() || within(&here, d))
    }

    /// The network for it has arrived.
    pub(super) fn look_after_getting(&mut self) {
        self.look(self.scan_on.is_some());
    }

    /// Has the pictures of this gallery looked at, so that they can be found. Until
    /// somebody searches for something, they are only counted.
    pub(super) fn look_at_pictures(&mut self) {
        if self.browsing {
            self.look(false);
        }
    }

    fn look(&mut self, asked: bool) {
        let begin = asked || self.seeks();
        let Some(pace) = self.scan else { return };
        let mut by = self.senses();
        // To find those that are alike, or people, that button need not be on.
        match self.only {
            Only::Everything => by.met &= self.clever,
            Only::Alike | Only::Like(_) => by.seen = self.has(Brain::Search),
            Only::People(_) | Only::Person(_) => by = Senses { met: by.met, ..Senses::default() },
            Only::Map | Only::Around(_) => return,
        }
        let Some(known) = self.gallery.known.clone().filter(|_| by.any()) else { return };
        let these = (known.clone(), self.excluded.clone(), by, begin);
        let same = |l: &(Known, Vec<PathBuf>, Senses, bool)| {
            (&l.0, &l.1, l.2) == (&these.0, &these.1, these.2) && (l.3 || !begin)
        };
        if self.looked_at.as_ref().is_some_and(same) {
            return;
        }
        self.looked_at = Some(these);
        let (place, how) = (self.gallery.place.clone(), self.how.clone());
        let limit = match begin {
            false => 0,
            true if self.may_scan() => usize::MAX,
            true => WORTH_ASKING,
        };
        let (only, excluded) = (Only::Everything, self.excluded.clone());
        let query = Query { place, how, only, by, excluded, known: Some(known) };
        self.loader.later(Job::Look(query, pace, limit));
    }

    /// Some more pictures have been looked at.
    pub(super) fn on_seen(&mut self, scan: Scan) {
        if self.looked_at.is_none() {
            // Told before it was stopped.
            return;
        }
        let before = std::mem::replace(&mut self.unseen, scan);
        let (begins, ends) = (before.left == 0 && scan.left > 0, scan.left == 0);
        self.dirty = true;
        if begins {
            self.effects.push(Effect::SetTimer(Timer::Spin, TURN));
        }
        if ends && scan.waiting == 0 && self.scan_on.as_ref() == Some(&self.gallery.place.key()) {
            self.scan_on = None;
            self.effects.push(Effect::SaveSettings);
        }
        if ends && scan.waiting == 0 && std::mem::take(&mut self.scan_card) {
            let s = self.s;
            let all = scan.all;
            let what = if all > 0 { s.count(all, s.files) } else { s.nothing_new.to_owned() };
            self.tell(s.scanned.to_owned(), what, true);
        }
        if begins || ends {
            self.relayout();
        }
        // Whoever has begun to look through what was found is not to lose their place.
        let still = self.gallery.target <= 0.0 && self.chosen.is_empty();
        let pause = if matches!(self.only, Only::Alike | Only::People(_)) { 10 } else { 2 };
        let news = before.left > 0 || scan.left > 0;
        if news && (ends || (still && self.sought.elapsed() > Duration::from_secs(pause))) {
            self.search_anew();
        }
    }

    /// The sign for it turns.
    pub(super) fn turn(&mut self) {
        self.effects.push(Effect::StopTimer(Timer::Spin));
        if self.unseen.left == 0 {
            return;
        }
        self.effects.push(Effect::SetTimer(Timer::Spin, TURN));
        if !self.minimized && self.layout.rect(Id::Busy).is_some() {
            self.spin = (self.spin + 0.05).fract();
            self.dirty = true;
        }
    }

    /// What is being done, and how far it is, if that is to be told.
    pub(super) fn scan_progress(&self) -> Option<(Task, usize, usize)> {
        let Scan { task, left, all, .. } = self.unseen;
        (self.scan_card && left > 0).then_some((task, all - left, all))
    }

    pub(super) fn scan_title(&self) -> &'static str {
        match self.unseen.task {
            Task::See => self.s.scanning,
            Task::Read => self.s.reading_all,
            Task::Meet => self.s.meeting_all,
        }
    }

    /// Shows the card that tells more, or puts it away.
    pub(super) fn show_scan(&mut self) {
        self.scan_card = !self.scan_card;
        self.relayout();
    }

    /// What is searched for may be found on more pictures now.
    pub(super) fn search_anew(&mut self) {
        let searching = !self.how.search.trim().is_empty() || self.only != Only::Everything;
        if self.browsing && searching {
            self.sought = Instant::now();
            self.change_how(false, |_| {});
        }
    }

    // ---- Pictures that are alike ----

    /// Shows only some of the pictures at this place, or all of them again.
    pub fn set_only(&mut self, only: Only) {
        if self.only == only || !self.browsing {
            return;
        }
        self.keep_view(super::flow::TURN, None);
        self.end_shift();
        self.start_wave();
        let before = std::mem::replace(&mut self.only, only);
        // Whoever comes back finds the place again.
        if self.gallery.loaded {
            self.left_at.retain(|(tab, _)| *tab != before);
            self.left_at.push((before.clone(), self.gallery.target));
        }
        let down = self.left_at.iter().find(|(tab, _)| *tab == self.only);
        self.resume = down.map(|(_, down)| *down);
        if self.only.is_above(&before) {
            self.ahead.push(before);
        } else if self.ahead.last() == Some(&self.only) {
            self.ahead.pop();
        } else {
            self.ahead.clear();
            self.onward.clear();
        }
        self.end_search();
        self.person = None;
        let (place, known) = (self.gallery.place.clone(), self.gallery.known.take());
        self.gallery = Gallery::new(place.clone());
        self.gallery.known.clone_from(&known);
        self.forget_name();
        self.chosen.clear();
        self.lit.clear();
        (self.menu, self.counts) = (None, (0, 0, 0));
        (self.rewind, self.slow) = (false, false);
        self.effects.push(Effect::SetTimer(Timer::Slow, super::SLOW));
        let job = self.gallery_job(place, known);
        self.queue(job, true);
        self.look_at_pictures();
        self.relayout();
    }

    /// One step up from the pictures of somebody, or from another tab. Tells whether
    /// there was one.
    pub(super) fn go_above(&mut self) -> bool {
        let Some(above) = self.only.above() else { return false };
        self.set_only(above);
        true
    }

    /// Where one has stepped back from.
    pub(super) fn go_ahead(&mut self) -> bool {
        match self.ahead.last().cloned() {
            None => return false,
            // What these take may be gone by now.
            Some(Only::People(false)) => self.show_people(),
            Some(only @ (Only::Alike | Only::Like(_))) => self.show_alike(only),
            Some(Only::Map) => self.show_map(),
            Some(only) => self.set_only(only),
        }
        true
    }

    /// The same for pictures like others, after asking for what that takes.
    pub(super) fn show_alike(&mut self, only: Only) {
        self.set_only(only);
        if !self.has(Brain::Search) && !self.is_getting(Brain::Search) {
            self.then_type = false;
            return self.ask(About::Likeness);
        }
        if let Some(about) = self.about_scan() {
            self.then_type = false;
            self.ask(about);
        }
    }

    /// Like the picture on screen: among all of them, or at least those beside it.
    pub(super) fn show_like(&mut self) {
        let Some(path) = self.current.clone() else { return };
        let place = self.widest_gallery();
        self.open_gallery(place);
        self.show_alike(Only::Like(path));
    }

    /// All pictures if the current one is among them, or at least those beside it.
    pub(super) fn widest_gallery(&self) -> Place {
        let Some(path) = &self.current else { return Place::Home };
        let home = shell::picture_roots().iter().any(|root| within(path, root))
            && !self.excluded.iter().any(|dir| within(path, dir));
        if home { Place::Home } else { self.its_gallery() }
    }

    /// Of the pictures that are nearly the same, those from this one on.
    pub(super) fn keep_best(&mut self, first: usize) {
        let mut start = 0;
        let group = self.gallery.list.groups.iter().find(|(_, n)| {
            start += n;
            start > first
        });
        let Some((_, n)) = group else { return };
        let others = &self.gallery.files()[first + 1..first + n];
        self.delete_spare(others.iter().map(|e| e.path.clone()).collect());
    }

    /// First chooses all but the best ones, then deletes what is chosen.
    pub(super) fn choose_spare(&mut self) {
        if self.chosen.is_empty() {
            self.chosen = self.gallery.spare().map(|e| e.path.clone()).collect();
            self.notify(self.s.chosen_alike);
            self.relayout();
        } else {
            self.delete_spare(self.chosen_files());
        }
    }

    /// Nobody has looked at each of them: asks whatever the settings say.
    fn delete_spare(&mut self, files: Vec<PathBuf>) {
        if !files.is_empty() {
            self.ask(About::DeletingAlike(files));
        }
    }

    /// What the button for that says, if there is one.
    pub fn spare_label(&self) -> Option<String> {
        if let Some(text) = self.unseen_label() {
            return Some(text);
        }
        let some = self.only == Only::Alike && !self.gallery.files().is_empty();
        some.then(|| match self.chosen_count() {
            0 => self.s.choose_spare.to_owned(),
            n if self.for_good => {
                format!("{}: {}", self.s.delete_all, self.s.count(n, self.s.files))
            }
            n => format!("{}: {}", self.s.to_bin, self.s.count(n, self.s.files)),
        })
    }
}
