//! What leaves this computer when the user asks for it: a picture that is to be
//! searched for on the web, and files that are shown on a TV.

use std::sync::Arc;

use super::{Action, App, Effect, Menu, MenuItem};
use crate::cast::{Caster, Device, News, Way};
use crate::decode::Pixels;
use crate::gfx::{Icon, Symbol};
use crate::loader::{Job, Shot, Subject};
use crate::search::Engine;
use crate::ui::Id;

/// Where Windows lists the wireless displays it knows about.
const WIRELESS: &str = "ms-settings-connectabledevices:devicediscovery";

/// The devices files can be shown on, and the one that is in use.
#[derive(Default)]
pub struct Tv {
    pub devices: Vec<Device>,
    looking: bool,
    caster: Option<Caster>,
    pub name: String,
    /// Tells news of this connection from those of earlier ones.
    number: u64,
    /// Something has been shown there already.
    shown: bool,
}

impl Tv {
    pub fn is_on(&self) -> bool {
        self.caster.is_some()
    }
}

impl App {
    fn item(icon: impl Into<Icon>, label: &str, action: Action) -> MenuItem {
        MenuItem {
            icon: Some(icon.into()),
            label: label.to_owned(),
            keys: String::new(),
            action,
            line_above: false,
            checked: None,
        }
    }

    // ---- Searching the web ----

    pub(super) fn search_menu(&mut self) {
        let s = self.s;
        let items = Engine::ALL.map(|engine| {
            let (icon, name): (Icon, _) = match engine {
                Engine::Google => (Symbol::Google.into(), s.google),
                Engine::Yandex => (Icon::Letter("Я"), s.yandex),
                Engine::Bing => (Icon::Letter("b"), s.bing),
            };
            Self::item(icon, name, Action::FindWith(engine))
        });
        self.open_beside(Id::More, items.into());
    }

    /// The frame of the video that can be seen, which stays there from now on.
    pub(super) fn still(&mut self) -> Option<Arc<Pixels>> {
        // Without a frame there is nothing to look at yet.
        let v = self.video.as_mut().filter(|v| v.has_frame())?;
        v.play(false);
        match v.frame() {
            Ok(frame) => Some(Arc::new(frame)),
            Err(_) => {
                self.notify(self.s.failed);
                None
            }
        }
    }

    pub(super) fn find_with(&mut self, engine: Engine) {
        let Some(path) = self.current.clone() else { return };
        let turns = self.turns.get(&path).copied().unwrap_or(0);
        let subject = if self.is_video() {
            let Some(frame) = self.still() else { return };
            self.finds += 1;
            Subject::Frame(Shot(self.finds, frame))
        } else {
            Subject::File(path)
        };
        self.notify(self.s.opening_browser);
        self.queue(Job::Find(engine, subject, turns), true);
    }

    pub(super) fn on_found(&mut self, job: Job, page: Result<String, String>) {
        self.pending.remove(&job);
        match page {
            Ok(url) => self.effects.push(Effect::OpenLink(url)),
            Err(_) => self.notify(self.s.failed),
        }
    }

    // ---- Showing files on a TV ----

    pub(super) fn cast_menu(&mut self) {
        let s = self.s;
        if !self.tv.looking {
            self.tv.looking = true;
            self.effects.push(Effect::LookForDevices);
        }
        let devices = self.tv.devices.iter().enumerate();
        let mut items: Vec<MenuItem> = devices
            .map(|(i, d)| {
                let kind = if d.way == Way::Cast { "Google Cast" } else { "DLNA" };
                let on = self.tv.is_on() && self.tv.name == d.name;
                let item = Self::item('\u{E7F4}', &d.name, Action::CastTo(i));
                // The tick takes the place of the icon.
                let icon = item.icon.filter(|_| !on);
                MenuItem { icon, keys: kind.to_owned(), checked: on.then_some(true), ..item }
            })
            .collect();
        if items.is_empty() {
            items.push(Self::item(Symbol::Search, s.looking_for_devices, Action::LookAgain));
        }
        if self.tv.is_on() {
            let stop = Self::item(Symbol::Close, s.stop_casting, Action::StopCasting);
            items.push(MenuItem { line_above: true, ..stop });
        }
        let wireless = Self::item(Symbol::Desktop, s.wireless_display, Action::WirelessDisplay);
        items.push(MenuItem { line_above: true, ..wireless });
        self.open_beside(Id::Cast, items);
    }

    fn casts(menu: &Menu) -> bool {
        menu.items.iter().any(|i| i.action == Action::WirelessDisplay)
    }

    /// Shows in the open menu what has been found since it was opened.
    fn refresh_cast_menu(&mut self) {
        let Some(menu) = self.menu.take_if(|m| Self::casts(m)) else { return };
        let label = menu.selected.map(|i| menu.items[i].label.clone());
        self.beside = menu.parent.map(|p| *p);
        self.cast_menu();
        if let Some(m) = &mut self.menu {
            m.selected = m.items.iter().position(|i| Some(&i.label) == label.as_ref());
        }
    }

    pub fn on_device(&mut self, device: Device) {
        if !self.tv.devices.contains(&device) {
            self.tv.devices.push(device);
            self.refresh_cast_menu();
        }
    }

    /// Nobody else will answer.
    pub(super) fn on_looked(&mut self) {
        self.tv.looking = false;
        if self.tv.devices.is_empty()
            && let Some(menu) = self.menu.as_mut().filter(|m| Self::casts(m))
            && let Some(row) = menu.items.iter_mut().find(|i| i.action == Action::LookAgain)
        {
            row.label = self.s.no_devices.to_owned();
        }
    }

    pub(super) fn cast_to(&mut self, index: usize) {
        let Some(device) = self.tv.devices.get(index).cloned() else { return };
        if self.tv.is_on() && self.tv.name == device.name {
            return;
        }
        self.tv.number += 1;
        self.tv.name.clone_from(&device.name);
        self.tv.shown = false;
        self.tv.caster = Some(self.loader.caster(device, self.tv.number));
        // The sound comes from there.
        self.tell_volume();
        self.cast_current();
        self.notify(&format!("{}: {}", self.s.connecting, self.tv.name));
    }

    /// Shows the current file there too.
    pub(super) fn cast_current(&mut self) {
        if let (Some(c), Some(path)) = (&self.tv.caster, self.current.clone()) {
            let turns = self.turns.get(&path).copied().unwrap_or(0);
            c.show(path, turns);
        }
    }

    /// Has a video on the TV do what the one here does.
    pub(super) fn cast_play(&self) {
        if let (Some(c), Some(v)) = (&self.tv.caster, &self.video) {
            c.play(v.is_playing());
        }
    }

    pub(super) fn cast_seek(&self) {
        if let (Some(c), Some(v)) = (&self.tv.caster, &self.video) {
            c.seek(v.time());
        }
    }

    pub(super) fn stop_casting(&mut self) {
        if self.tv.caster.take().is_some() {
            self.tv.number += 1;
            self.tell_volume();
            self.notify(self.s.casting_stopped);
        }
    }

    /// The window is closing: waits a moment, so that the TV gets to know.
    pub fn leave_tv(&mut self) {
        if let Some(c) = self.tv.caster.take() {
            c.finish();
        }
    }

    pub(super) fn on_cast_news(&mut self, number: u64, news: News) {
        if number != self.tv.number || !self.tv.is_on() {
            return;
        }
        match news {
            News::Shown if !self.tv.shown => {
                self.tv.shown = true;
                self.notify(&format!("{}: {}", self.s.casting_to, self.tv.name));
            }
            News::Shown => {}
            News::Refused => self.notify(self.s.cannot_cast),
            News::Ended => {
                self.tv.caster = None;
                self.tell_volume();
                let text =
                    if self.tv.shown { self.s.casting_stopped } else { self.s.no_connection };
                self.notify(text);
            }
        }
    }

    /// Videos make no sound here while they are shown elsewhere.
    pub(super) fn is_silent(&self) -> bool {
        self.muted || self.tv.is_on()
    }

    /// Windows itself shows the whole screen there.
    pub(super) fn wireless_display(&mut self) {
        self.effects.push(Effect::OpenLink(WIRELESS.to_owned()));
    }
}
