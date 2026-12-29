//! The settings: what they are about on the left, what can be set in the middle, and
//! a window in miniature that shows at once what comes of it.

use super::miniature::Shows;
use super::welcome::{at_rest, seen};
use super::*;
use crate::app::flow::Marked;
use crate::app::{ICONS8, Prefs};
use crate::motion::ease_out;
use crate::ui::{Head, Topic};

impl App {
    pub(super) fn prefs_window(&self, g: &Gfx) {
        let (Some(p), Some(l)) = (&self.prefs, &self.layout.prefs) else { return };
        self.islands(g);
        self.icon_button(g, Id::PrefsBack, Symbol::Previous, false);
        g.text(self.s.settings, Font::Title, l.title, Align::Left, self.theme.text());
        self.caption_buttons(g);
        self.topics(g, p, l.narrow);

        let whole = Rect::new(0.0, 0.0, self.width(), self.height());
        let k = ease_out(p.turned);
        if let Some(stage) = l.stage {
            let look = self.sample_look();
            let (now, before) = (shows(p.topic), shows(p.before));
            let same = before == now;
            // The window itself stays; only what is in it changes.
            if let Some(before) = before.filter(|_| !same && k < 1.0) {
                self.sample_window(g, stage, look, before);
            }
            let part = if same { 1.0 } else { k };
            seen(g, whole, part, || {
                self.sample_window(g, stage, look, now.unwrap_or(Shows::Photo));
            });
        }
        let Some(area) = self.layout.settings else { return };
        let from = if p.onward { 34.0 } else { -34.0 };
        seen(g, area, k, || {
            let below = Matrix3x2::translation(0.0, from * (1.0 - k));
            g.within(&below, || self.prefs_page(g, p, l));
        });
        self.settings_bar(g, area);
    }

    /// How far down one is.
    pub(super) fn settings_bar(&self, g: &Gfx, area: Rect) {
        let room = self.layout.settings_room;
        if room > 0.0 {
            let h = area.h * area.h / (area.h + room);
            let y = area.y + (area.h - h) * self.settings_scroll / room;
            let bar = Rect::new(area.right() - 5.0, y + 4.0, 3.0, h - 8.0);
            g.fill(bar, 1.5, self.theme.ink(0.3));
        }
    }

    fn topics(&self, g: &Gfx, p: &Prefs, narrow: bool) {
        let t = &self.theme;
        if let Some(r) = self.layout.rect(Id::Topic(p.topic)) {
            self.mark(g, Marked::Topic, r, true, 0.0);
        }
        for topic in Topic::ALL {
            let id = Id::Topic(topic);
            let Some(r) = self.layout.rect(id) else { continue };
            let symbol = match topic {
                Topic::Looks => Symbol::Palette,
                Topic::Text => Symbol::Letters,
                Topic::Viewing => Symbol::Photos,
                Topic::Gallery => Symbol::Grid,
                Topic::Video => Symbol::Play,
                Topic::Files => Symbol::Folder,
                Topic::Models => Symbol::Sparkles,
                Topic::About => Symbol::Info,
            };
            g.fill(
                r,
                STATE_RADIUS,
                t.ink(0.07 * self.glow_of(id) * (1.0 - self.on_part(id, topic == p.topic))),
            );
            let c = blend(t.text(), t.accent(1.0), self.on_part(id, topic == p.topic));
            if narrow {
                self.live(g, id, r, || g.symbol(symbol, SYMBOL, r, c));
                continue;
            }
            let icon = Rect::new(r.x + 11.0, r.y, 24.0, r.h);
            self.live(g, id, icon, || g.symbol(symbol, SYMBOL, icon, c));
            let label = Rect::new(r.x + 47.0, r.y, r.w - 53.0, r.h);
            g.text(self.topic_texts(topic).0, Font::Body, label, Align::Left, c);
        }
    }

    fn prefs_page(&self, g: &Gfx, p: &Prefs, l: &ui::PrefsLayout) {
        let (t, s) = (&self.theme, self.s);
        let (title, note) = self.topic_texts(p.topic);
        g.text(title, Font::Headline, l.head, Align::Left, t.text());
        self.welcome_text(g, note, l.note);
        if let Some(r) = l.logo {
            self.logo(g, r, 1.0);
            let version = concat!("v", env!("CARGO_PKG_VERSION"));
            g.text(version, Font::Body, r, Align::Right, t.dim());
        }
        for (head, r) in &l.heads {
            let name = match head {
                Head::Scheme => s.scheme,
                Head::Backdrop => s.window_back,
                Head::Bars => s.bars,
                Head::Photo => s.head_photo,
                Head::Leafing => s.head_leafing,
                Head::Hidden => s.hidden_folders,
                Head::Stored => s.stored,
                Head::Search => s.head_search,
            };
            g.text(name, Font::Strong, *r, Align::Left, t.text());
        }
        for r in &l.plates {
            g.fill(*r, at_rest::RADIUS, t.ink(at_rest::INK));
            g.stroke(*r, at_rest::RADIUS, 1.0, t.faint());
        }
        // Between two rows, but not above the first one.
        for (_, r) in &l.rows {
            if !l.plates.iter().any(|p| (p.y - r.y).abs() < 0.5) {
                g.fill(Rect::new(r.x + 14.0, r.y - 0.5, r.w - 28.0, 1.0), 0.0, t.ink(0.07));
            }
        }
        self.look_choices(g);
        self.choice_rows(g);
        self.view_switches(g);
        self.switch(g, Id::Enlarge, self.enlarge, s.enlarge, s.enlarge_note);
        self.switch(g, Id::Endless, self.endless, s.endless, s.endless_note);
        self.switch(g, Id::Consent, self.icons == Some(true), s.icons_consent, self.icons_state());
        self.switch(g, Id::AskDelete, self.ask_delete, s.ask_delete, s.ask_delete_note);
        self.switch(g, Id::ForGood, self.for_good, s.for_good, s.for_good_note);
        self.switch(g, Id::FaceNames, self.face_names, s.face_names, s.face_names_note);
        self.switch(g, Id::Autoplay, self.autoplay, s.autoplay, s.autoplay_note);
        self.switch(g, Id::Even, self.even, s.even, s.even_note);
        let texts = self.find_text == Some(true);
        self.switch(g, Id::FindText, texts, s.find_text, s.find_text_note);
        self.switch(g, Id::MapOn, self.map == Some(true), s.map_on, s.map_on_note);
        self.switch(g, Id::SiteIcons, self.site_icons, s.site_icons, s.site_icons_note);
        self.models(g);
        self.slides_of_settings(g);
        self.folders_of_settings(g, l);
        for (id, symbol, name) in [
            (Id::Exclude, Symbol::Plus, s.add_folder),
            (Id::MakeDefault, Symbol::Photos, s.make_default),
            (Id::Install, Symbol::Desktop, s.install_here),
            (Id::CheckNow, Symbol::FolderDownloads, s.check_now),
            (Id::Welcome, Symbol::Sparkles, s.welcome_again),
            (Id::Bug, Symbol::Bug, s.report),
            (Id::Credit, Symbol::Link, s.icons_by),
            (Id::Terms, Symbol::Info, s.icon_terms),
            (Id::Reset, Symbol::Reset, s.reset_all),
        ] {
            let Some(r) = self.layout.rect(id) else { continue };
            self.row(g, id, r);
            let icon = Rect::new(r.x + 12.0, r.y, 24.0, r.h);
            self.live(g, id, icon, || g.symbol(symbol, 18.0, icon, t.text()));
            let label = Rect::new(r.x + 48.0, r.y, r.w - 62.0, r.h);
            g.text(name, Font::Body, label, Align::Left, t.text());
            if id == Id::Credit {
                g.text(ICONS8, Font::Body, label, Align::Right, t.accent(1.0));
            }
        }
    }

    fn models(&self, g: &Gfx) {
        let (t, s) = (&self.theme, self.s);
        for (n, (id, brain)) in model_rows().enumerate() {
            let Some(r) = self.layout.rect(id) else { continue };
            let (here, getting) = (self.models[n], self.is_getting(brain));
            let size = format!("{} {}", (brain.bytes() as f64 / 1e6).round(), s.mb);
            let state = if getting { s.getting } else { &size };
            self.row(g, id, r);
            let wide = r.w - 13.0 - 64.0;
            let line = |y: f32, h: f32| Rect::new(r.x + 13.0, r.y + y, wide, h);
            g.text(state, Font::Caption, line(10.0, 20.0), Align::Right, t.dim());
            let name =
                Rect { w: wide - g.text_width(state, Font::Caption) - 10.0, ..line(10.0, 20.0) };
            g.text(self.model_name(brain), Font::Strong, name, Align::Left, t.text());
            g.text(self.about_model(brain), Font::Caption, line(30.0, 18.0), Align::Left, t.dim());
            self.toggle(g, id, (r.right() - 52.0, r.center().1), here || getting);
        }
    }

    /// What is set on a line.
    fn slides_of_settings(&self, g: &Gfx) {
        let (t, s) = (&self.theme, self.s);
        let side = self.how.small_side;
        let percent = format!("{} %", (self.default_volume * 100.0).round());
        let up_to = format!("{} {side} × {side}", s.up_to);
        for (id, name, value, part) in [
            (Id::DefaultVolume, s.default_volume, percent, self.default_volume),
            (Id::IconSide, s.icon_side, up_to, small_side_part(side)),
        ] {
            let Some(r) = self.layout.rect(id) else { continue };
            let line = Rect::new(r.x + 14.0, r.y + 10.0, r.w - 28.0, 20.0);
            g.text(name, Font::Strong, line, Align::Left, t.text());
            g.text(&value, Font::Digits, line, Align::Right, t.dim());
            self.track(g, id, ui::volume_track(r), part);
        }
    }

    /// Those that are hidden, and what is stored of edited pictures.
    fn folders_of_settings(&self, g: &Gfx, l: &ui::PrefsLayout) {
        let (t, s) = (&self.theme, self.s);
        for (id, r) in &l.rows {
            let line = |x: f32, y: f32, h: f32| Rect::new(r.x + x, r.y + y, r.w - x - 54.0, h);
            match *id {
                Id::Stored => {
                    let (name, size) = (line(14.0, 10.0, 20.0), line(14.0, 30.0, 18.0));
                    g.text(s.stored_originals, Font::Strong, name, Align::Left, t.text());
                    g.text(&s.size(self.stored), Font::Caption, size, Align::Left, t.dim());
                    self.icon_button(g, *id, Symbol::Delete, false);
                }
                Id::Include(n) => {
                    let Some(dir) = self.excluded.get(usize::from(n)) else { continue };
                    let (name, symbol) = self.folder_label(dir);
                    let icon = Rect::new(r.x + 12.0, r.y, 24.0, r.h);
                    g.symbol(symbol, 20.0, icon, t.accent(1.0));
                    g.text(&name, Font::Strong, line(48.0, 10.0, 20.0), Align::Left, t.text());
                    let path = dir.parent().map(|p| p.display().to_string()).unwrap_or_default();
                    let at = line(48.0, 30.0, 18.0);
                    let path = shortened(&path, at.w, |s| g.text_width(s, Font::Caption));
                    g.text(&path, Font::Caption, at, Align::Left, t.dim());
                    self.icon_button(g, *id, Symbol::Close, false);
                }
                _ => {}
            }
        }
    }
}

/// What stands beside a topic.
fn shows(topic: Topic) -> Option<Shows> {
    match topic {
        Topic::Looks | Topic::Viewing => Some(Shows::Photo),
        Topic::Text => Some(Shows::Facts),
        Topic::Gallery => Some(Shows::Gallery),
        _ => None,
    }
}
