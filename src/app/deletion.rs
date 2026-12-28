//! Deleting files, being asked about it before, and bringing them back.

use std::path::{Path, PathBuf};

use super::{App, Effect, Offered};
use crate::fetch::Brain;
use crate::i18n::Strings;
use crate::meaning::Pace;
use crate::shell::Recycled;
use crate::ui::Id;

/// Deletions that can be undone, one after the other.
const MOST: usize = 50;

/// Those that read, in the order they are offered in.
pub const NETWORKS: [Brain; 2] = [Brain::Text, Brain::Formulas];

/// What a question is about.
#[derive(Clone, Debug, PartialEq)]
pub enum About {
    /// Whether these files are to be deleted.
    Deleting(Vec<PathBuf>),
    /// Closing the window although something that was drawn has not been saved.
    Leaving,
    /// Forgetting what was drawn on the current picture, or how it was edited.
    Discarding,
    /// Whether the copied edits are to be applied to these files.
    Applying(Vec<PathBuf>),
    /// Which networks to download before text is read for the first time.
    Networks,
    /// Whether to download what finds pictures by what they show.
    Finding,
    /// Which folders to hide before pictures are looked at.
    Hiding(Vec<Offered>),
    /// Whether to look at them now, and how fast.
    Scanning(Pace),
    /// Whether to delete a network.
    Forgetting(Brain),
}

pub struct Question {
    pub about: About,
    pub not_again: bool,
    /// Whether the networks for text and for formulas are wanted.
    pub wants: [bool; 2],
}

impl Question {
    /// No and yes, in words.
    pub fn answers(&self, s: &'static Strings) -> [&'static str; 2] {
        match self.about {
            About::Deleting(_) => [s.cancel, s.delete_all],
            About::Leaving => [s.cancel, s.close],
            About::Applying(_) => [s.cancel, s.apply],
            About::Networks => [s.as_it_is, s.get],
            About::Finding => [s.names_only, s.get],
            About::Hiding(_) => [s.skip, s.go_on],
            About::Scanning(_) => [s.later, s.scan_now],
            About::Forgetting(_) => [s.cancel, s.delete_all],
            // "Cancel" could mean either of the two here.
            About::Discarding => [s.go_back, s.discard],
        }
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
        if paths.len() > 1 && self.ask_delete {
            return self.ask(About::Deleting(paths));
        }
        // Lets go of the files.
        self.video = self.video.take().filter(|v| !paths.contains(&v.path));
        self.prepared.retain(|p| !paths.contains(&p.path));
        self.preparing.retain(|p| !paths.contains(p));
        self.effects.push(Effect::Recycle(paths));
    }

    pub(super) fn ask(&mut self, about: About) {
        self.menu = None;
        self.stop_typing();
        self.question = Some(Question { about, not_again: false, wants: [true, false] });
        self.set_hover(None);
        self.relayout();
    }

    /// What can be ticked in a question.
    pub fn choices(&self, q: &Question) -> Vec<Id> {
        let missing = |n: &u8| !self.has(NETWORKS[usize::from(*n)]);
        match &q.about {
            About::Deleting(_) => vec![Id::NotAgain],
            About::Hiding(folders) => {
                // As many as there is room for.
                let most = ((self.height() - 220.0) / 38.0).max(1.0) as usize;
                let some = folders.len().min(most) as u8;
                (0..some).map(Id::Want).chain([Id::HideOther]).collect()
            }
            About::Scanning(_) => vec![Id::Want(0), Id::Want(1)],
            About::Networks => [0, 1].into_iter().filter(missing).map(Id::Want).collect(),
            _ => Vec::new(),
        }
    }

    pub(super) fn answer(&mut self, yes: bool) {
        let Some(q) = self.question.take() else { return };
        self.pressed = None;
        self.set_hover(None);
        self.relayout();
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
            About::Finding => {
                self.asked_search = true;
                self.effects.push(Effect::SaveSettings);
                if yes {
                    self.get(Brain::Search);
                    // All at once, so that nobody is asked again when it is there.
                    let next = self.first_about_scan();
                    return self.ask(next);
                }
                // Names can still be searched.
                self.end_questions();
            }
            About::Hiding(folders) if yes => self.answer_hiding(folders),
            About::Hiding(_) => self.ask(About::Scanning(Pace::Slow)),
            About::Scanning(pace) => self.answer_scanning(yes.then_some(pace)),
            _ if !yes => {}
            About::Forgetting(brain) => self.forget_model(brain),
            About::Leaving => self.give_up_drawing(),
            About::Applying(files) => self.apply_to(files),
            About::Discarding if self.editor.is_some() => self.leave_editor(),
            About::Discarding => {
                self.discard_drawing();
                // There may be others.
                self.ask_to_discard();
            }
            About::Deleting(files) => {
                if q.not_again {
                    self.ask_delete = false;
                    self.effects.push(Effect::SaveSettings);
                }
                // Has been confirmed just now, whatever the settings say.
                let ask = std::mem::replace(&mut self.ask_delete, false);
                self.delete(files);
                self.ask_delete = ask;
            }
        }
    }

    /// These are in the Recycle Bin now.
    pub fn on_recycled(&mut self, files: Vec<Recycled>) {
        if !files.is_empty() {
            self.recycled.push(files);
            let extra = self.recycled.len().saturating_sub(MOST);
            self.recycled.drain(..extra);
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
