//! Deleting files, being asked about it before, and bringing them back.

use std::path::{Path, PathBuf};

use super::{App, Effect};
use crate::shell::Recycled;

/// Deletions that can be undone, one after the other.
const MOST: usize = 50;

/// Whether these files are to be deleted.
pub struct Question {
    pub files: Vec<PathBuf>,
    pub not_again: bool,
}

impl App {
    pub(super) fn delete(&mut self, paths: Vec<PathBuf>) {
        if paths.len() > 1 && self.ask_delete {
            self.menu = None;
            self.stop_typing();
            self.question = Some(Question { files: paths, not_again: false });
            self.set_hover(None);
            return self.relayout();
        }
        // Lets go of the files.
        self.video = self.video.take().filter(|v| !paths.contains(&v.path));
        self.prepared.retain(|p| !paths.contains(&p.path));
        self.preparing.retain(|p| !paths.contains(p));
        self.effects.push(Effect::Recycle(paths));
    }

    pub(super) fn answer(&mut self, yes: bool) {
        let Some(q) = self.question.take() else { return };
        self.pressed = None;
        self.set_hover(None);
        self.relayout();
        if yes {
            if q.not_again {
                self.ask_delete = false;
                self.effects.push(Effect::SaveSettings);
            }
            // Has been confirmed just now, whatever the settings say.
            let ask = std::mem::replace(&mut self.ask_delete, false);
            self.delete(q.files);
            self.ask_delete = ask;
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
