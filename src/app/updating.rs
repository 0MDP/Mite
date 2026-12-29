//! Newer versions: when to ask for one, and the card that offers it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{App, Effect, Notice, Timer};
use crate::fetch::{Brain, Progress};
use crate::gfx::Symbol;
use crate::settings::Updates;
use crate::update::{self, Found, News};

/// How far it is with a newer version.
enum Stage {
    Offered,
    Loading(Progress, Arc<AtomicBool>),
    /// It is there, and the next start will be its first one.
    Ready,
}

pub struct Updating {
    found: Found,
    stage: Stage,
    /// The card is not shown (any more).
    hidden: bool,
}

#[derive(Default)]
pub struct Updater {
    pub(super) current: Option<Updating>,
    /// Somebody waits for the answer.
    wanted: bool,
    /// The newer version is started as soon as this window is gone.
    pub restart: bool,
}

impl App {
    /// From now on, unless that is switched off.
    pub fn look_for_updates(&mut self) {
        self.effects.push(Effect::SetTimer(Timer::Update, update::FIRST_LOOK));
    }

    pub(super) fn on_update_timer(&mut self) {
        self.effects.push(Effect::SetTimer(Timer::Update, update::LOOK_EVERY));
        if self.welcome.is_some() || self.setup {
            return;
        }
        // Another version may not have brought the icons that belong to it.
        if self.icons == Some(true) && self.pack.is_none() && !self.is_getting(Brain::Icons) {
            self.get(Brain::Icons);
        }
        let due = update::is_due(self.updates_asked, update::now());
        if self.updates != Updates::Off && self.updater.current.is_none() && due {
            self.ask_for_update(false);
        }
    }

    fn ask_for_update(&mut self, wanted: bool) {
        self.updater.wanted = wanted;
        self.updates_asked = update::now();
        self.effects.push(Effect::SaveSettings);
        self.loader.ask_for_update();
    }

    /// Somebody wants to know it now.
    pub(super) fn check_now(&mut self) {
        match &mut self.updater.current {
            Some(u) => {
                u.hidden = false;
                (self.news, self.flow.news) = (None, None);
                self.relayout();
            }
            None if self.updater.wanted => {}
            None => self.ask_for_update(true),
        }
    }

    pub fn on_update(&mut self, news: News) {
        let s = self.s;
        match news {
            News::Asked(answer) => {
                let wanted = std::mem::take(&mut self.updater.wanted);
                match answer {
                    Ok(Some(found)) if self.updater.current.is_none() => {
                        let quiet = self.updates == Updates::Install && !wanted;
                        let stage = Stage::Offered;
                        self.updater.current = Some(Updating { found, stage, hidden: quiet });
                        if quiet {
                            self.load_update();
                        }
                    }
                    Ok(None) if wanted => {
                        let own = format!("Mite {}", env!("CARGO_PKG_VERSION"));
                        self.tell(s.up_to_date.to_owned(), own, true);
                    }
                    Err(()) if wanted => {
                        self.tell(s.not_checked.to_owned(), s.not_checked_note.to_owned(), false);
                    }
                    _ => {}
                }
            }
            News::Loading(progress) => {
                let Some(u) = &mut self.updater.current else { return };
                let Stage::Loading(now, _) = &mut u.stage else { return };
                *now = progress;
                match progress {
                    // Offered again another time.
                    Progress::Cancelled => self.updater.current = None,
                    Progress::Failed => self.fail_update(),
                    _ => self.dirty = true,
                }
            }
            News::Replaced(true) => {
                if let Some(u) = &mut self.updater.current {
                    (u.stage, u.hidden) = (Stage::Ready, false);
                }
            }
            News::Replaced(false) => self.fail_update(),
        }
        self.relayout();
    }

    /// Only said if somebody waits for it.
    fn fail_update(&mut self) {
        let u = self.updater.current.take();
        if u.is_some_and(|u| !u.hidden) {
            let s = self.s;
            self.tell(s.not_updated.to_owned(), s.not_updated_note.to_owned(), false);
        }
    }

    fn load_update(&mut self) {
        let Some(u) = &mut self.updater.current else { return };
        let stop = Arc::new(AtomicBool::new(false));
        u.stage = Stage::Loading(Progress::Looking, stop.clone());
        self.loader.update(u.found.clone(), self.icons != Some(false), stop);
        self.relayout();
    }

    /// The button on the card.
    pub(super) fn go_on_with_update(&mut self) {
        match self.updater.current.as_ref().map(|u| &u.stage) {
            Some(Stage::Offered) => self.load_update(),
            Some(Stage::Ready) => {
                self.updater.restart = true;
                self.effects.push(Effect::Close);
            }
            _ => {}
        }
    }

    /// The card, unless there is none or it has been put away.
    pub(super) fn update_notice(&self) -> Option<Notice> {
        let s = self.s;
        let u = self.updater.current.as_ref().filter(|u| !u.hidden)?;
        let title = format!("Mite {}", u.found.version);
        let detail = |text: &str| (text.to_owned(), None);
        let ((detail, part), button) = match &u.stage {
            Stage::Offered => (detail(s.new_version), Some(s.update)),
            Stage::Ready => (detail(s.new_version_here), Some(s.restart)),
            Stage::Loading(progress, _) => (self.how_far(*progress, u.found.file.bytes), None),
        };
        let symbol = Symbol::FolderDownloads;
        Some(Notice { title, detail, part, ended: None, symbol, goes_on: false, button })
    }

    /// Later, or not at all while it is on its way.
    pub(super) fn put_update_away(&mut self) {
        let Some(u) = &mut self.updater.current else { return };
        match &u.stage {
            Stage::Loading(_, stop) => stop.store(true, Ordering::Relaxed),
            Stage::Offered => self.updater.current = None,
            Stage::Ready => u.hidden = true,
        }
    }

    pub(super) fn set_updates(&mut self, updates: Updates) {
        self.updates = updates;
        self.effects.push(Effect::SaveSettings);
    }
}
