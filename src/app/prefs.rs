//! The settings, which take the place of whatever the window shows.

use super::flow::TURN;
use super::welcome::Samples;
use super::{About, Action, App, Effect};
use crate::gfx::Font;
use crate::settings::{Language, Settings};
use crate::ui::{self, LINE_H, Topic};

pub struct Prefs {
    pub topic: Topic,
    /// The one before it, which gives way to it.
    pub before: Topic,
    /// How far this one has appeared, 0 to 1.
    pub turned: f32,
    /// Whether it is further down than the last one.
    pub onward: bool,
    /// The video goes on when they are closed.
    plays: bool,
}

impl App {
    pub(super) fn open_prefs(&mut self) {
        if self.fullscreen {
            self.slideshow = false;
            self.effects.push(Effect::ToggleFullscreen);
        }
        self.end_drag();
        self.keep_view(TURN, None);
        self.make_samples();
        self.forget_reading();
        self.stop_typing();
        self.forget_text();
        self.forget_name();
        let plays = self.video.as_ref().is_some_and(|v| v.is_playing());
        if let Some(v) = self.video.as_mut().filter(|_| plays) {
            v.play(false);
        }
        (self.menu, self.tip, self.pressed) = (None, None, None);
        self.set_hover(None);
        let topic = self.last_topic;
        let prefs = Prefs { topic, before: topic, turned: 1.0, onward: true, plays };
        self.prefs = Some(prefs);
        self.unscroll();
        self.count_stored();
        self.relayout();
    }

    pub(super) fn close_prefs(&mut self) {
        if self.prefs.is_none() {
            return;
        }
        self.keep_view(TURN, None);
        let plays = self.prefs.take().is_some_and(|p| p.plays);
        self.pressed = None;
        self.set_hover(None);
        self.samples = Samples::default();
        self.effects.push(Effect::SaveSettings);
        self.relayout();
        self.load();
        self.show_tray();
        if let Some(v) = self.video.as_mut().filter(|_| plays && !self.browsing) {
            v.play(true);
        }
    }

    pub(super) fn turn_to(&mut self, topic: Topic) {
        let Some(p) = self.prefs.as_mut().filter(|p| p.topic != topic) else { return };
        p.onward = topic as usize > p.topic as usize;
        (p.before, p.topic, p.turned) = (p.topic, topic, 0.0);
        self.last_topic = topic;
        self.unscroll();
        self.pressed = None;
        self.relayout();
    }

    pub(super) fn unscroll(&mut self) {
        (self.settings_scroll, self.settings_target) = (0.0, 0.0);
    }

    /// Heading of a topic and what is said below it.
    pub fn topic_texts(&self, topic: Topic) -> (&'static str, &'static str) {
        let s = self.s;
        match topic {
            Topic::Looks => (s.topic_looks, s.topic_looks_note),
            Topic::Text => (s.page_text, s.page_text_note),
            Topic::Viewing => (s.viewing, s.topic_viewing_note),
            Topic::Gallery => (s.gallery, s.topic_gallery_note),
            Topic::Video => (s.video, s.topic_video_note),
            Topic::Files => (s.topic_files, s.topic_files_note),
            Topic::Models => (s.topic_models, s.topic_models_note),
            Topic::About => (s.topic_about, s.topic_about_note),
        }
    }

    pub(super) fn prefs_layout(&self) -> Option<ui::Layout> {
        let p = self.prefs.as_ref()?;
        let width = |text: &str| self.gfx.as_ref().map_or(80.0, |g| g.text_width(text, Font::Body));
        let mut input = ui::PrefsInput {
            w: self.width(),
            h: self.height(),
            topic: p.topic,
            faces: self.faces,
            scroll: self.settings_scroll,
            note: 1,
            line: LINE_H * f32::from(self.text_scale) / 100.0,
            topic_w: Topic::ALL
                .map(|t| width(self.topic_texts(t).0))
                .into_iter()
                .fold(0.0, f32::max),
            excluded: self.excluded.len(),
            stored: self.stored > 0,
            scan: self.has_scan(),
            install: !crate::setup::is_installed(),
        };
        let wide = ui::prefs(&input).prefs?.note.w;
        let note = self.topic_texts(p.topic).1;
        input.note = Self::welcome_lines(self.gfx.as_ref(), note, wide).len();
        let mut l = ui::prefs(&input);
        // What is behind stays as it is.
        l.canvas = self.layout.canvas;
        Some(l)
    }

    /// The settings glide to where they are scrolled to, and a topic appears.
    pub(super) fn step_prefs(&mut self, dt: f32) -> bool {
        let mut moving = false;
        if let Some(p) = self.prefs.as_mut().filter(|p| p.turned < 1.0) {
            p.turned = (p.turned + dt / 0.28).min(1.0);
            moving = true;
        }
        let d = self.settings_target - self.settings_scroll;
        if d != 0.0 {
            self.settings_scroll += d * (1.0 - (-dt * 18.0).exp());
            if d.abs() < 0.4 {
                self.settings_scroll = self.settings_target;
            }
            self.relayout();
            moving = true;
        }
        moving
    }

    pub fn scroll_settings(&mut self, ticks: f32) {
        let to = self.settings_target - ticks * 90.0;
        self.settings_target = to.clamp(0.0, self.layout.settings_room);
        self.dirty = true;
    }

    /// Whether that is all there is to do about this command.
    pub(super) fn act_in_prefs(&mut self, action: Action) -> bool {
        let Some(p) = &self.prefs else { return false };
        match action {
            Action::Settings | Action::Escape | Action::ClosePanel => self.close_prefs(),
            Action::Topic(topic) => self.turn_to(topic),
            Action::Go(d) | Action::Row(d) => {
                let next = (p.topic as usize).checked_add_signed(d);
                if let Some(topic) = next.and_then(|n| Topic::ALL.get(n)) {
                    self.turn_to(*topic);
                }
            }
            Action::Reset => self.ask(About::Resetting),
            Action::Welcome | Action::Install => {
                self.prefs = None;
                return false;
            }
            Action::Scheme(_)
            | Action::Backdrop(_)
            | Action::Language(_)
            | Action::UiScale(_)
            | Action::TextScale(_)
            | Action::Face(_)
            | Action::Consent
            | Action::Motion(_)
            | Action::Slide(_)
            | Action::Enlarge
            | Action::Endless
            | Action::MakeDefault => return false,
            Action::Bars(_)
            | Action::Shades
            | Action::Rounded
            | Action::QuickDraw
            | Action::FaceNames
            | Action::SiteIcons
            | Action::Wheel
            | Action::MapOn
            | Action::Include(_)
            | Action::Exclude
            | Action::Autoplay
            | Action::Even
            | Action::AskDelete
            | Action::ForGood
            | Action::DeleteStored => return false,
            Action::Model(_) | Action::FindText | Action::Scan(_) => return false,
            Action::Updates(_) | Action::CheckNow | Action::Renew => return false,
            Action::Credit | Action::Terms | Action::Issues | Action::NoticeStop => return false,
            Action::Minimize | Action::Maximize | Action::Close => return false,
            _ => {}
        }
        true
    }

    /// Everything as it was at first, except for what took somebody an effort: hidden
    /// folders, networks, and what was found out about pictures.
    pub(super) fn reset(&mut self) {
        let d = Settings::default();
        self.keep_view(TURN, None);
        self.set_language(Language::Auto);
        self.set_scheme(d.scheme);
        self.set_ui_scale(d.ui_scale);
        self.set_text_scale(d.text_scale);
        self.set_face(d.face);
        self.set_motion(d.motion);
        self.effects.push(Effect::Backdrop(d.backdrop));
        (self.bars, self.tray_hidden, self.quick_draw) = (d.bars, false, d.quick_draw);
        (self.shades, self.rounded, self.enlarge) = (d.glow, d.rounded, d.enlarge);
        (self.wheel_leafs, self.endless, self.slide) = (d.wheel_leafs, d.endless, d.slide);
        (self.face_names, self.site_icons) = (d.face_names, d.site_icons);
        (self.ask_delete, self.for_good) = (d.ask_delete, d.for_good);
        (self.autoplay, self.default_volume) = (d.autoplay, d.volume);
        if self.even != d.even {
            self.switch_even();
        }
        self.updates = d.updates;
        self.set_small_side(d.how.small_side);
        self.effects.push(Effect::SaveSettings);
        self.relayout();
    }
}
