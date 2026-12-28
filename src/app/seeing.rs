//! Finding pictures by what they show: whether that is wanted, and having them
//! looked at for it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{About, App, Effect};
use crate::catalog::{Place, Query, within};
use crate::fetch::Brain;
use crate::loader::Job;
use crate::meaning::Pace;
use crate::shell;

/// Folders offered to be hidden before pictures are looked at.
const OFFERED: usize = 6;
/// Fewer new pictures are looked at without telling.
const WORTH_TELLING: usize = 100;

/// A folder that may be hidden, with the number of files in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Offered {
    pub dir: PathBuf,
    pub label: String,
    pub count: usize,
    pub hide: bool,
}

impl App {
    /// Whether the button for that is on. It may still be waiting for its network.
    pub fn is_clever(&self) -> bool {
        self.clever && (self.has(Brain::Search) || self.is_getting(Brain::Search))
    }

    pub(super) fn finds_by_content(&self) -> bool {
        self.clever && self.has(Brain::Search)
    }

    // ---- Questions ----

    /// Asks what has to be known before something is searched for, if anything.
    pub(super) fn ask_before_search(&mut self) -> bool {
        let here = self.has(Brain::Search);
        let about = if !here && !self.asked_search && !self.is_getting(Brain::Search) {
            About::Finding
        } else if here && self.clever && self.scan.is_none() {
            self.first_about_scan()
        } else {
            return false;
        };
        self.then_type = true;
        self.ask(about);
        true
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
            (self.scan, self.put_off, self.scan_card) = (pace, false, true);
            self.look_again();
        } else {
            // Whoever says so twice does not want it.
            self.clever &= !self.put_off;
            self.put_off = true;
        }
        self.effects.push(Effect::SaveSettings);
        self.end_questions();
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
    pub fn seen_for_test(&mut self, left: usize, all: usize) {
        self.on_seen(left, all);
    }

    // ---- Switching ----

    pub(super) fn switch_clever(&mut self) {
        let here = self.has(Brain::Search);
        if !here && !self.is_getting(Brain::Search) {
            self.then_type = false;
            return self.ask(About::Finding);
        }
        self.clever = !self.clever;
        self.effects.push(Effect::SaveSettings);
        if !self.clever {
            self.stop_looking();
        } else if self.scan.is_some() {
            self.look_again();
        } else if here {
            self.then_type = self.search.active;
            let about = self.first_about_scan();
            self.ask(about);
        }
        // What was found may be something else now.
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
        (self.scan, self.put_off) = (None, false);
        self.effects.push(Effect::SaveSettings);
        self.stop_looking();
        self.loader.urgent(Job::ForgetLooks);
    }

    // ---- Looking ----

    fn stop_looking(&mut self) {
        self.looked_at = None;
        (self.scan_card, self.unseen) = (false, (0, 0));
        self.loader.urgent(Job::StopLooking);
    }

    fn look_again(&mut self) {
        self.looked_at = None;
        self.look_at_pictures();
    }

    /// Has the pictures of this gallery looked at, so that they can be found by what
    /// they show.
    pub(super) fn look_at_pictures(&mut self) {
        let Some(pace) = self.scan.filter(|_| self.finds_by_content()) else { return };
        let Some(known) = self.gallery.known.clone() else { return };
        let these = Some((known.clone(), self.excluded.clone()));
        if self.looked_at == these {
            return;
        }
        self.looked_at = these;
        let (place, how) = (self.gallery.place.clone(), self.how.clone());
        let excluded = self.excluded.clone();
        let query = Query { place, how, meaning: false, excluded, known: Some(known) };
        self.loader.later(Job::Look(query, pace));
    }

    /// Some more pictures have been looked at.
    pub(super) fn on_seen(&mut self, left: usize, all: usize) {
        if self.scan.is_none() || !self.clever {
            // Told before it was stopped.
            return;
        }
        let begins = self.unseen.0 == 0 && left > 0;
        self.unseen = (left, all);
        self.dirty = true;
        if begins && left >= WORTH_TELLING {
            self.scan_card = true;
        }
        if left == 0 && std::mem::take(&mut self.scan_card) {
            let s = self.s;
            let what = if all > 0 { s.count(all, s.files) } else { s.nothing_new.to_owned() };
            self.tell(s.scanned.to_owned(), what, true);
        }
        if begins || left == 0 {
            self.relayout();
        }
        // Whoever has begun to look through what was found is not to lose their place.
        let still = self.gallery.target <= 0.0;
        if left == 0 || (still && self.sought.elapsed() > Duration::from_secs(2)) {
            self.search_anew();
        }
    }

    /// How far it is, if that is to be told.
    pub(super) fn scan_progress(&self) -> Option<(usize, usize)> {
        let (left, all) = self.unseen;
        (self.scan_card && left > 0).then_some((all - left, all))
    }

    /// What is searched for may be found on more pictures now.
    pub(super) fn search_anew(&mut self) {
        if self.browsing && !self.how.search.trim().is_empty() {
            self.sought = Instant::now();
            self.change_how(false, |_| {});
        }
    }
}
