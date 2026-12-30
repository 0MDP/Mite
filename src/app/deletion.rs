//! Deleting files, being asked about it before, and bringing them back.

use std::path::{Path, PathBuf};

use super::{App, Effect, Offered};
use crate::catalog::Only;
use crate::fetch::Brain;
use crate::i18n::Strings;
use crate::meaning::Pace;
use crate::shell::Recycled;
use crate::ui::Id;

/// Deletions that can be undone, one after the other.
const MOST: usize = 50;

/// Those that read, in the order they are offered in.
pub const NETWORKS: [Brain; 2] = [Brain::Text, Brain::Formulas];
/// Those that find pictures.
pub const FINDERS: [Brain; 2] = [Brain::Search, Brain::Text];

/// What a question is about.
#[derive(Clone, Debug, PartialEq)]
pub enum About {
    /// Whether these files are to be deleted.
    Deleting(Vec<PathBuf>),
    /// The same for files that were chosen because others are like them.
    DeletingAlike(Vec<PathBuf>),
    /// Closing the window although something that was drawn has not been saved.
    Leaving,
    /// Forgetting what was drawn on the current picture, or how it was edited.
    Discarding,
    /// Whether the copied edits are to be applied to these files.
    Applying(Vec<PathBuf>),
    /// Which networks to download before text is read for the first time.
    Networks,
    /// Which networks to download to find pictures by what they show, and by what is
    /// written on them.
    Finding,
    /// Only the first of them: to find pictures that are like others.
    Likeness,
    /// The one that tells people apart.
    People,
    /// Whether a map may come from the internet.
    Map,
    /// Whether pictures are to be read for that.
    Texts,
    /// Whether to forget what was read on them.
    ForgettingTexts,
    /// Which folders to hide before pictures are looked at.
    Hiding(Vec<Offered>),
    /// Whether to look at them now, and how fast.
    Scanning(Pace),
    /// Whether to do without the icons by Icons8, and to delete them.
    NoIcons,
    /// Whether everything in the settings is to be as it was at first.
    Resetting,
    /// Whether to delete a network.
    Forgetting(Brain),
    /// Whether to report that Mite has crashed, and the link that does it.
    Crashed(String),
}

pub struct Question {
    pub about: About,
    pub not_again: bool,
    /// Which of the two networks that are offered are wanted.
    pub wants: [bool; 2],
}

impl Question {
    /// No and yes, in words.
    pub fn answers(&self, s: &'static Strings, for_good: bool) -> [&'static str; 2] {
        match self.about {
            About::Deleting(_) | About::DeletingAlike(_) if for_good => [s.cancel, s.delete_all],
            About::Deleting(_) | About::DeletingAlike(_) => [s.cancel, s.to_bin],
            About::Leaving => [s.cancel, s.close],
            About::Applying(_) => [s.cancel, s.apply],
            About::Networks => [s.as_it_is, s.get],
            About::Finding => [s.names_only, s.get],
            About::Likeness | About::People => [s.cancel, s.get],
            About::Map => [s.cancel, s.show_map],
            About::Texts => [s.not_needed, s.turn_on],
            About::ForgettingTexts => [s.cancel, s.turn_off],
            About::Hiding(_) => [s.skip, s.go_on],
            About::Scanning(_) => [s.later, s.scan_now],
            About::NoIcons => [s.go_back, s.without_them],
            About::Forgetting(_) => [s.cancel, s.delete_all],
            About::Resetting => [s.cancel, s.reset_it],
            About::Crashed(_) => [s.not_needed, s.report_it],
            // "Cancel" could mean either of the two here.
            About::Discarding => [s.go_back, s.discard],
        }
    }

    /// Whether "no" is what most people should answer.
    pub fn prefers_no(&self) -> bool {
        self.about == About::NoIcons
    }

    /// The choice with this number was clicked.
    pub fn want(&mut self, n: u8) {
        let n = usize::from(n);
        match &mut self.about {
            About::Hiding(folders) => folders.iter_mut().skip(n).take(1).for_each(|f| {
                f.hide = !f.hide;
            }),
            About::Scanning(pace) => *pace = *Pace::ALL.get(n).unwrap_or(pace),
            _ => self.wants.iter_mut().skip(n).take(1).for_each(|w| *w = !*w),
        }
    }
}

impl App {
    pub(super) fn delete(&mut self, paths: Vec<PathBuf>) {
        if paths.len() > 1 && self.browsing && self.only == Only::Alike {
            return self.ask(About::DeletingAlike(paths));
        }
        // What is gone for good is always asked about.
        if self.for_good || paths.len() > 1 && self.ask_delete {
            return self.ask(About::Deleting(paths));
        }
        self.delete_now(paths);
    }

    fn delete_now(&mut self, paths: Vec<PathBuf>) {
        // Lets go of the files.
        self.video = self.video.take().filter(|v| !paths.contains(&v.path));
        self.prepared.retain(|p| !paths.contains(&p.path));
        self.preparing.retain(|p| !paths.contains(p));
        let gone = if self.for_good { Effect::Destroy } else { Effect::Recycle };
        self.effects.push(gone(paths));
    }

    pub(super) fn ask(&mut self, about: About) {
        self.menu = None;
        self.stop_typing();
        let wants = [true, about == About::Finding];
        self.question = Some(Question { about, not_again: false, wants });
        self.set_hover(None);
        self.relayout();
    }

    /// The last time, Mite has crashed.
    pub fn offer_report(&mut self, link: String) {
        self.ask(About::Crashed(link));
    }

    /// What can be ticked in a question.
    pub fn choices(&self, q: &Question) -> Vec<Id> {
        let missing = |n: &u8| !self.has(NETWORKS[usize::from(*n)]);
        match &q.about {
            About::Deleting(_) if !self.for_good => vec![Id::NotAgain],
            About::Hiding(folders) => {
                // As many as there is room for.
                let most = ((self.height() - 220.0) / 38.0).max(1.0) as usize;
                let some = folders.len().min(most) as u8;
                (0..some).map(Id::Want).chain([Id::HideOther]).collect()
            }
            About::Scanning(_) => vec![Id::Want(0), Id::Want(1)],
            About::Finding => vec![Id::Want(0), Id::Want(1)],
            About::Networks => [0, 1].into_iter().filter(missing).map(Id::Want).collect(),
            _ => Vec::new(),
        }
    }

    pub(super) fn answer(&mut self, yes: bool) {
        let Some(q) = self.question.take() else { return };
        self.pressed = None;
        self.set_hover(None);
        self.relayout();
        // Whoever stays after all does not want another start, either.
        self.updater.restart &= yes;
        match q.about {
            About::Networks => {
                self.asked_text = true;
                self.effects.push(Effect::SaveSettings);
                for (brain, wanted) in NETWORKS.into_iter().zip(q.wants) {
                    if yes && wanted && !self.has(brain) {
                        self.get(brain);
                    }
                }
                // For now with what there is.
                self.read_again();
            }
            About::Finding => self.answer_finding(q.wants.map(|w| w && yes)),
            About::Likeness => self.answer_likeness(yes),
            About::People => self.answer_people(yes),
            About::Map => self.answer_map(yes),
            About::Texts => self.answer_texts(yes),
            About::Hiding(folders) if yes => self.answer_hiding(folders),
            About::Hiding(_) => self.ask(About::Scanning(Pace::Slow)),
            About::Scanning(pace) => self.answer_scanning(yes.then_some(pace)),
            _ if !yes => {}
            About::NoIcons => self.answer_no_icons(),
            About::Resetting => self.reset(),
            About::Crashed(link) => self.effects.push(Effect::OpenLink(link)),
            About::Forgetting(brain) => self.forget_model(brain),
            About::ForgettingTexts => self.forget_texts(false),
            About::Leaving => self.give_up_drawing(),
            About::Applying(files) => self.apply_to(files),
            About::Discarding if self.editor.is_some() => self.leave_editor(),
            About::Discarding => {
                self.discard_drawing();
                // There may be others.
                self.ask_to_discard();
            }
            About::DeletingAlike(files) => self.delete_now(files),
            About::Deleting(files) => {
                if q.not_again {
                    self.ask_delete = false;
                    self.effects.push(Effect::SaveSettings);
                }
                self.delete_now(files);
            }
        }
    }

    /// These are in the Recycle Bin now.
    pub fn on_recycled(&mut self, files: Vec<Recycled>) {
        if !files.is_empty() {
            self.recycled.push(files);
            let extra = self.recycled.len().saturating_sub(MOST);
            self.recycled.drain(..extra);
            if self.browsing {
                // They would come back with the next search.
                self.forget_lists();
                self.refresh();
            }
        }
    }

    /// Brings back what was deleted last.
    pub(super) fn undo(&mut self) {
        match self.recycled.pop() {
            Some(files) => self.effects.push(Effect::Restore(files)),
            None => self.notify(self.s.nothing_deleted),
        }
    }

    /// Files are where they were before.
    pub fn on_restored(&mut self, files: &[PathBuf]) {
        let s = self.s;
        let Some(first) = files.first() else { return self.notify(s.cannot_restore) };
        let what = match files {
            [one] => one.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            _ => s.count(files.len(), s.files),
        };
        self.notify(&format!("{}: {what}", s.restored));
        let folder = self.current.as_deref().and_then(Path::parent);
        if !self.browsing && (self.source.is_some() || folder == first.parent()) {
            self.show(first.clone());
        }
        // Lists made in the meantime do not have them.
        self.forget_lists();
        self.refresh();
        self.load();
    }
}
