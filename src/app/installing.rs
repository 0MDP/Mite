//! The pages that put Mite among the programs of the user, and take it away again.
//! They are in the same window as the welcome.

use std::path::PathBuf;

use super::{Action, App, Effect};
use crate::setup::Task;
use crate::ui::Page;

impl App {
    /// `alone` is a window that is there for nothing else.
    pub fn start_setup(&mut self, task: Task, alone: bool) {
        self.start_welcome();
        self.setup = alone;
        if let Some(w) = &mut self.welcome {
            w.page = if task == Task::Install { Page::Install } else { Page::Remove };
            w.before = w.page;
            // A shortcut is usual; forgetting everything is not.
            w.marked = task == Task::Install;
        }
        self.relayout();
    }

    /// None if that is not one of these pages, otherwise whether that is all there is
    /// to do about this command.
    pub(super) fn act_in_setup(&mut self, action: &Action) -> Option<bool> {
        let w = self.welcome.as_mut()?;
        let main = match w.page {
            Page::Install => Action::Install,
            Page::Installed => Action::Launch,
            Page::Remove => Action::Uninstall,
            Page::Removed => Action::Close,
            _ => return None,
        };
        let action = if *action == Action::Onward { &main } else { action };
        match action {
            Action::Install => self.effects.push(Effect::Install { on_desktop: w.marked }),
            Action::Uninstall => self.effects.push(Effect::Uninstall { forget: w.marked }),
            Action::Mark => w.marked = !w.marked,
            Action::Launch => {
                let exe = w.exe.take();
                self.effects.extend(exe.map(Effect::Launch));
                self.effects.push(Effect::Close);
            }
            Action::MakeDefault => self.effects.push(Effect::MakeDefault),
            Action::Close => self.effects.push(Effect::Close),
            Action::Escape | Action::Backward if self.setup => self.effects.push(Effect::Close),
            Action::Escape | Action::Backward => self.close_welcome(),
            Action::Minimize | Action::Maximize | Action::NoticeStop => return Some(false),
            _ => {}
        }
        Some(true)
    }

    pub fn on_installed(&mut self, exe: Option<PathBuf>) {
        if exe.is_none() {
            return self.notify(self.s.not_installed);
        }
        if let Some(w) = &mut self.welcome {
            w.exe = exe;
            self.turn_page(Page::Installed);
        }
    }

    pub fn on_removed(&mut self, done: bool) {
        if done {
            self.turn_page(Page::Removed);
        } else {
            self.notify(self.s.not_removed);
        }
    }
}
