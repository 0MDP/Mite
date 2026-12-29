//! What is asked the first time: how everything should look, and whether the terms for
//! the icons are accepted. Until somebody has answered, it is asked again.

use std::path::PathBuf;

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

use super::flow::TURN;
use super::reading::wrap;
use super::{About, Action, App, Effect};
use crate::decode::Tones;
use crate::fetch::Brain;
use crate::gfx::{Font, Gfx, Symbol};
use crate::settings::{Backdrop, Bars, Language, Scheme, Settings};
use crate::ui::{self, Page};
use crate::{icons, scenery};

/// How many landscapes there are for the window in miniature.
const PHOTOS: usize = 14;

pub struct Welcome {
    pub page: Page,
    /// Nothing else is asked: everything is to be as usual.
    pub short: bool,
    pub agreed: bool,
    /// Which networks are to be downloaded.
    pub ahead: [bool; Brain::ALL.len()],
    /// How far this page has appeared, and the whole window, 0 to 1.
    pub turned: f32,
    pub opened: f32,
    /// Whether the last page came before this one.
    pub onward: bool,
    /// How much larger than usual everything is.
    pub zoom: f32,
    /// The page before this one, which gives way to it.
    pub before: Page,
    /// When installing or removing: what can be chosen about that, and where the
    /// program is now.
    pub marked: bool,
    pub exe: Option<PathBuf>,
}

/// What windows in miniature show. None of it belongs to anybody.
#[derive(Default)]
pub struct Samples {
    /// The first one is seen best.
    pub photos: Vec<ID2D1Bitmap1>,
    /// How bright it is, for the chart beside it.
    pub tones: Option<Tones>,
}

impl Samples {
    fn new(g: &Gfx) -> Self {
        let size = |n| if n == 0 { (1080, 720) } else { (330, 220) };
        let made = std::thread::scope(|s| {
            let one = |n| s.spawn(move || scenery::landscape(n, size(n).0, size(n).1));
            let all: Vec<_> = (0..PHOTOS).map(one).collect();
            all.into_iter().filter_map(|t| t.join().ok()).collect::<Vec<_>>()
        });
        let tones = made.first().and_then(|p| p.tones());
        Self { photos: made.iter().filter_map(|p| g.bitmap(p, None).ok()).collect(), tones }
    }
}

impl App {
    pub fn start_welcome(&mut self) {
        self.stop_typing();
        (self.menu, self.panel) = (None, None);
        self.unscroll();
        self.make_samples();
        self.welcome = Some(Welcome {
            page: Page::Hello,
            short: false,
            agreed: self.icons == Some(true),
            ahead: Default::default(),
            turned: 1.0,
            opened: 0.0,
            onward: true,
            zoom: 1.0,
            before: Page::Hello,
            marked: false,
            exe: None,
        });
        self.rescale();
        self.relayout();
    }

    pub(super) fn make_samples(&mut self) {
        if let Some(g) = self.gfx.as_ref().filter(|_| self.samples.photos.is_empty()) {
            self.samples = Samples::new(g);
        }
    }

    /// They belong to a renderer that is gone.
    pub(super) fn redo_samples(&mut self) {
        self.samples = Samples::default();
        if self.welcome.is_some() || self.prefs.is_some() {
            self.make_samples();
        }
    }

    /// A longer text in lines that fit into the page.
    pub fn welcome_lines(g: Option<&Gfx>, text: &str, width: f32) -> Vec<String> {
        wrap(text, width, |s| g.map_or(80.0, |g| g.text_width(s, Font::Body)))
    }

    /// Heading of the page and what is said below it.
    pub fn welcome_texts(&self, page: Page) -> (&'static str, &'static str) {
        let s = self.s;
        match page {
            Page::Hello => (s.hello, s.hello_note),
            Page::Text => (s.page_text, s.page_text_note),
            Page::Backdrop => (s.page_theme, s.page_theme_note),
            Page::Bars => (s.page_bars, s.page_bars_note),
            Page::Ahead => (s.page_ahead, s.page_ahead_note),
            Page::Icons => (s.page_icons, s.page_icons_note),
            Page::Install => (s.page_install, s.page_install_note),
            Page::Installed => (s.page_installed, s.page_installed_note),
            Page::Remove => (s.page_remove, s.page_remove_note),
            Page::Removed => (s.page_removed, s.page_removed_note),
        }
    }

    pub(super) fn welcome_layout(&self) -> Option<ui::Layout> {
        let w = self.welcome.as_ref()?;
        let label = |text: &str, font, extra: f32| {
            self.gfx.as_ref().map_or(80.0, |g| g.text_width(text, font)) + extra
        };
        let s = self.s;
        let mut input = ui::WelcomeInput {
            w: self.width(),
            h: self.height(),
            zoom: w.zoom,
            text: f32::from(self.text_scale) / 100.0,
            page: w.page,
            faces: self.faces,
            scroll: self.settings_scroll,
            note: 1,
            about: 1,
            back_w: label(s.backward, Font::Body, 48.0),
            on_w: label(s.go_on, Font::Strong, 72.0).max(label(s.ready, Font::Strong, 72.0)),
            links: [label(ICONS8, Font::Body, 4.0), label(s.icon_terms, Font::Body, 4.0)],
        };
        // How wide a line is does not depend on how many there are.
        let wide = ui::welcome(&input).welcome?.note.w;
        input.note =
            Self::welcome_lines(self.gfx.as_ref(), self.welcome_texts(w.page).1, wide).len();
        input.about = Self::welcome_lines(self.gfx.as_ref(), s.icons_about, wide).len();
        Some(ui::welcome(&input))
    }

    pub(super) fn step_welcome(&mut self, dt: f32) -> bool {
        let Some(w) = self.welcome.as_mut().filter(|w| w.turned < 1.0 || w.opened < 1.0) else {
            return false;
        };
        w.turned = (w.turned + dt / 0.26).min(1.0);
        w.opened = (w.opened + dt / 0.7).min(1.0);
        self.dirty = true;
        true
    }

    pub(super) fn turn_page(&mut self, page: Page) {
        let Some(w) = &mut self.welcome else { return };
        w.onward = page as usize > w.page as usize;
        (w.before, w.page, w.turned) = (w.page, page, 0.0);
        self.unscroll();
        self.pressed = None;
        self.set_hover(None);
        self.relayout();
    }

    /// Whether that is all there is to do about this command.
    pub(super) fn act_in_welcome(&mut self, action: Action) -> bool {
        if let Some(done) = self.act_in_setup(&action) {
            return done;
        }
        let Some(w) = &mut self.welcome else { return false };
        let at = w.page as usize;
        match action {
            Action::SetUp => {
                w.short = false;
                self.turn_page(Page::Text);
            }
            Action::Usual => {
                w.short = true;
                w.ahead = Default::default();
                self.make_usual();
                self.turn_page(Page::Icons);
            }
            Action::Onward if w.page == Page::Hello => return self.act_in_welcome(Action::SetUp),
            Action::Onward if w.page == Page::Icons => {
                if w.agreed {
                    self.end_welcome(true);
                } else {
                    self.ask(About::NoIcons);
                }
            }
            Action::Onward => self.turn_page(Page::ALL[at + 1]),
            Action::Backward | Action::Escape if w.page != Page::Hello => {
                let to = if w.short { Page::Hello } else { Page::ALL[at - 1] };
                self.turn_page(to);
            }
            // Whoever has answered before may leave everything as it is.
            Action::Escape if self.icons.is_some() => self.close_welcome(),
            Action::Consent => w.agreed = !w.agreed,
            Action::Ahead(n) => {
                let n = usize::from(n);
                if !self.models.get(n).copied().unwrap_or(true) {
                    w.ahead[n] = !w.ahead[n];
                }
            }
            Action::Scheme(_)
            | Action::Backdrop(_)
            | Action::Language(_)
            | Action::UiScale(_)
            | Action::Face(_) => {
                return false;
            }
            Action::TextScale(_) | Action::Bars(_) | Action::Shades | Action::Rounded => {
                return false;
            }
            Action::QuickDraw | Action::Wheel | Action::Credit | Action::Terms => return false,
            Action::Minimize | Action::Maximize | Action::Close => return false,
            Action::NoticeStop => return false,
            _ => {}
        }
        true
    }

    /// As in any other application, without anything one would have to get used to.
    fn make_usual(&mut self) {
        let usual = Settings::default();
        self.set_language(Language::Auto);
        self.set_scheme(Scheme::System);
        self.set_ui_scale(usual.ui_scale);
        self.set_text_scale(usual.text_scale);
        self.set_face(usual.face);
        (self.bars, self.wheel_leafs) = (Bars::Islands, usual.wheel_leafs);
        (self.shades, self.rounded, self.quick_draw) = (false, false, false);
        (self.clever, self.face_names) = (false, false);
        self.effects.push(Effect::Backdrop(Backdrop::Mica));
    }

    fn end_welcome(&mut self, agreed: bool) {
        let ahead = self.welcome.as_ref().map(|w| w.ahead).unwrap_or_default();
        self.close_welcome();
        self.set_icons(agreed);
        for (brain, wanted) in Brain::ALL.into_iter().zip(ahead) {
            if wanted && !self.has(brain) {
                self.get(brain);
            }
        }
    }

    pub(super) fn close_welcome(&mut self) {
        self.keep_view(TURN, None);
        self.welcome = None;
        self.rescale();
        self.unscroll();
        self.samples = Samples::default();
        self.set_hover(None);
        self.effects.push(Effect::SaveSettings);
        self.relayout();
        self.load();
        // It was not to be heard before it could be seen.
        self.start_video();
    }

    pub(super) fn set_face(&mut self, face: u8) {
        self.face = face;
        if let Some(g) = &self.gfx {
            g.use_face(face);
        }
        self.relayout();
    }

    // ---- Icons ----

    /// In the settings.
    pub(super) fn switch_icons(&mut self) {
        match (self.icons, &self.pack) {
            (Some(true), Some(_)) => self.ask(About::NoIcons),
            (Some(true), None) if self.is_getting(Brain::Icons) => self.ask(About::NoIcons),
            _ => self.set_icons(true),
        }
    }

    pub(super) fn answer_no_icons(&mut self) {
        if self.welcome.is_some() { self.end_welcome(false) } else { self.set_icons(false) }
    }

    fn set_icons(&mut self, on: bool) {
        self.icons = Some(on);
        if on {
            self.take_icons();
            if self.pack.is_none() {
                self.get(Brain::Icons);
            }
        } else {
            if self.is_getting(Brain::Icons) {
                self.stop_getting(Brain::Icons);
            }
            self.pack = None;
            self.effects.push(Effect::DropIcons { tell: true });
        }
        if let Some(g) = &self.gfx {
            g.use_icons(self.pack.clone());
        }
        self.effects.push(Effect::SaveSettings);
        self.relayout();
    }

    /// Uses them if they are there and wanted.
    pub(super) fn take_icons(&mut self) {
        if self.icons == Some(false) {
            return;
        }
        self.pack = icons::load(Symbol::COUNT);
        if let Some(g) = &self.gfx {
            g.use_icons(self.pack.clone());
        }
    }

    /// Whether they are shown, in words.
    pub fn icons_state(&self) -> &'static str {
        let s = self.s;
        match (self.icons, &self.pack) {
            (Some(false), _) => s.icons_usual,
            (_, Some(_)) => s.icons_shown,
            _ if self.is_getting(Brain::Icons) => s.getting,
            _ => s.icons_missing,
        }
    }
}

/// Where the icons come from.
pub const ICONS8: &str = "icons8.com";
