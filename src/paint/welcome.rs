//! The window that welcomes people. What it asks is on the left; on the right, a
//! window in miniature shows at once what comes of it.

use super::miniature::{Look, Shows};
use super::*;
use crate::app::{ICONS8, Welcome};
use crate::ui::{LINE_H, Page};

/// The tiles of the program's icon: where they are in it, from 0 to 1, and in which
/// colours. The white one is the open picture.
const TILES: [([f32; 4], u32); 9] = [
    ([0.000, 0.000, 0.405, 0.305], 0xff6f91),
    ([0.445, 0.000, 0.239, 0.305], 0xff9671),
    ([0.724, 0.000, 0.276, 0.305], 0xffc75f),
    ([0.000, 0.347, 0.212, 0.305], 0xd65db1),
    ([0.252, 0.347, 0.479, 0.305], 0xffffff),
    ([0.770, 0.347, 0.230, 0.305], 0xf9f871),
    ([0.000, 0.695, 0.322, 0.305], 0x845ec2),
    ([0.362, 0.695, 0.193, 0.305], 0x4b8bf5),
    ([0.595, 0.695, 0.405, 0.305], 0x3fd0c9),
];
/// The name beside it runs through some of them.
const NAME: [(f32, u32); 4] =
    [(0.0, 0xa86be0), (0.35, 0xe562b0), (0.68, 0xff7a86), (1.0, 0xffa45f)];

/// Some of them, to compare.
const SAMPLES: [Symbol; 10] = [
    Symbol::Home,
    Symbol::Edit,
    Symbol::Rotate,
    Symbol::Delete,
    Symbol::Share,
    Symbol::Search,
    Symbol::Info,
    Symbol::Print,
    Symbol::Sound,
    Symbol::Settings,
];

impl App {
    pub(super) fn welcome_window(&self, g: &Gfx) {
        let (Some(w), Some(l)) = (&self.welcome, &self.layout.welcome) else { return };
        for r in &self.layout.islands {
            let radius = PLATE_RADIUS / w.zoom;
            g.fill(*r, radius, self.theme.ink(0.05));
            g.stroke(*r, radius, 1.0 / w.zoom, self.theme.ink(0.08));
        }
        self.caption_buttons(g);
        let ease = |t: f32| 1.0 - (1.0 - t).powi(3);
        if let Some(stage) = l.stage {
            let ours = if w.page == Page::Icons { w.agreed } else { true };
            let look = Look { ours, ..self.sample_look() };
            let (shows, before) = (shows(w.page), shows(w.before));
            let k = ease(w.opened);
            let whole = Rect::new(0.0, 0.0, self.width(), self.height());
            seen(g, whole, k, || {
                g.scaled(0.94 + 0.06 * k, stage.center(), || {
                    let turned = ease(w.turned);
                    if shows != before && turned < 1.0 {
                        self.sample_window(g, stage, look, before);
                    }
                    if shows == before || turned >= 1.0 {
                        return self.sample_window(g, stage, look, shows);
                    }
                    seen(g, whole, turned, || self.sample_window(g, stage, look, shows));
                });
            });
        }
        if let Some((first, second)) = w.page.buttons() {
            let s = self.s;
            let (one, two) = match w.page {
                Page::Install if crate::setup::is_there() => (s.update, s.on_desktop),
                Page::Install => (s.install, s.on_desktop),
                Page::Installed => (s.launch, s.make_default),
                Page::Remove => (s.uninstall, s.forget_all),
                Page::Removed => (s.close, ""),
                _ => (s.set_up, s.just_usual),
            };
            self.welcome_head(g);
            self.logo(g, l.logo, ease(w.opened));
            self.main_button(g, first, one);
            return match second {
                Some(Id::Mark) => self.mark_row(g, two, w.marked),
                Some(id) => self.plain_button(g, id, two),
                None => {}
            };
        }
        self.plain_button(g, Id::Backward, self.s.backward);
        let last = w.page == Page::Icons;
        self.main_button(g, Id::Onward, if last { self.s.ready } else { self.s.go_on });
        self.steps(g, w, l.steps);
        let Some(area) = self.layout.settings else { return };
        let k = ease(w.turned);
        let from = if w.onward { 26.0 } else { -26.0 };
        seen(g, area, k, || {
            let aside = Matrix3x2::translation(from * (1.0 - k), 0.0);
            g.within(&aside, || self.welcome_page(g, w));
        });
        self.settings_bar(g, area);
    }

    fn welcome_head(&self, g: &Gfx) {
        let (Some(w), Some(l)) = (&self.welcome, &self.layout.welcome) else { return };
        let (title, note) = self.welcome_texts(w.page);
        // On the first page it leads to the logo.
        let c = if w.page.buttons().is_some() { self.theme.dim() } else { self.theme.text() };
        g.text(title, Font::Headline, l.head, Align::Left, c);
        self.welcome_text(g, note, l.note);
    }

    /// Something to choose below the button that does it.
    fn mark_row(&self, g: &Gfx, name: &str, on: bool) {
        let Some(r) = self.layout.rect(Id::Mark) else { return };
        g.fill(r, PLATE_RADIUS, self.theme.ink(0.06 * self.glow_of(Id::Mark)));
        let mark = Rect::new(r.x + 12.0, r.center().1 - 10.0, 20.0, 20.0);
        self.check(g, mark, on);
        self.note_state(Id::Mark, on);
        let line = Rect::new(r.x + 44.0, r.y, r.w - 52.0, r.h);
        g.text(name, Font::Body, line, Align::Left, self.theme.text());
    }

    /// The icon, whose tiles come together, and the name in its colours.
    pub(super) fn logo(&self, g: &Gfx, r: Rect, part: f32) {
        let side = r.h - 8.0;
        let (x, y) = (r.x, r.center().1 - side / 2.0);
        for (n, ([tx, ty, tw, th], c)) in TILES.into_iter().enumerate() {
            // One after the other, from where they are farther apart.
            let k = ((part * 1.8 - n as f32 * 0.1).clamp(0.0, 1.0) - 1.0).powi(3) + 1.0;
            let away = 1.0 + 0.9 * (1.0 - k);
            let middle = (tx + tw / 2.0 - 0.5, ty + th / 2.0 - 0.5);
            let at = Rect::new(
                x + (0.5 + middle.0 * away - tw / 2.0) * side,
                y + (0.5 + middle.1 * away - th / 2.0) * side,
                tw * side,
                th * side,
            );
            g.fill(at, 0.055 * side, hex(c, k));
            if c == 0xffffff && !self.theme.dark {
                g.stroke(at, 0.055 * side, 1.0, self.theme.ink(0.14 * k));
            }
        }
        let name = Rect::new(x + side + 18.0, r.y - 14.0, r.w - side - 18.0, r.h + 28.0);
        g.text_colored(crate::APP_NAME, Font::Logo, name, &NAME.map(|(at, c)| (at, hex(c, part))));
    }

    pub(super) fn welcome_text(&self, g: &Gfx, text: &str, r: Rect) {
        let h = LINE_H * f32::from(self.text_scale) / 100.0;
        for (n, line) in Self::welcome_lines(Some(g), text, r.w).iter().enumerate() {
            let at = Rect { y: r.y + n as f32 * h, h, w: r.w + 4.0, ..r };
            g.text(line, Font::Body, at, Align::Left, self.theme.dim());
        }
    }

    /// How far one is; there is nothing to count if only one question is asked.
    fn steps(&self, g: &Gfx, w: &Welcome, r: Rect) {
        const GAP: f32 = 6.0;
        let count = Page::ALL.len() - 1;
        let one = 18.0f32.min((r.w - 14.0) / count as f32 - GAP);
        if w.short || one < 4.0 {
            return;
        }
        let all = count as f32 * (one + GAP) - GAP + 14.0;
        let mut x = r.center().0 - all / 2.0;
        for n in 1..=count {
            let at = w.page as usize;
            let wide = if n == at { one + 14.0 } else { one };
            let c = if n <= at { self.theme.accent(1.0) } else { self.theme.ink(0.16) };
            g.fill(Rect::new(x, r.center().1 - 2.0, wide, 4.0), 2.0, c);
            x += wide + GAP;
        }
    }

    fn welcome_page(&self, g: &Gfx, w: &Welcome) {
        let (t, s) = (&self.theme, self.s);
        self.welcome_head(g);
        self.choice_rows(g);
        self.view_switches(g);
        self.look_choices(g);
        let labels = self.layout.welcome.as_ref().and_then(|l| l.labels);
        for (r, name) in labels.into_iter().flatten().zip([s.scheme, s.window_back]) {
            g.text(name, Font::Strong, r, Align::Left, t.text());
        }
        for (n, (_, brain)) in model_rows().enumerate() {
            let id = Id::Ahead(n as u8);
            let Some(r) = self.layout.rect(id) else { continue };
            let here = self.models[n];
            let glow = if here { 0.0 } else { self.glow_of(id) };
            g.fill(r, 7.0, t.ink(0.035 + 0.04 * glow));
            g.stroke(r, 7.0, 1.0, if w.ahead[n] { t.accent(0.7) } else { t.faint() });
            let mark = Rect::new(r.x + 14.0, r.center().1 - 9.0, 18.0, 18.0);
            self.check(g, mark, w.ahead[n] || here);
            self.note_state(id, w.ahead[n] || here);
            let line = Rect::new(mark.right() + 12.0, r.y, r.right() - mark.right() - 26.0, r.h);
            let size = format!("{} {}", (brain.bytes() as f64 / 1e6).round(), s.mb);
            let aside = if here { s.model_here } else { &size };
            let below = Rect { y: r.y + 29.0, h: 20.0, ..line };
            g.text(aside, Font::Caption, below, Align::Right, t.dim());
            let w = line.w - g.text_width(aside, Font::Caption) - 12.0;
            let c = if here { t.dim() } else { t.text() };
            let name = Rect { y: r.y + 7.0, w: line.w, h: 22.0, ..line };
            g.text(self.model_name(brain), Font::Strong, name, Align::Left, c);
            let note = Rect { y: r.y + 29.0, w, h: 20.0, ..line };
            g.text(self.about_model(brain), Font::Caption, note, Align::Left, t.dim());
        }
        if w.page == Page::Icons {
            self.icons_page(g, w);
        }
    }

    /// Windows in miniature to choose from.
    pub(super) fn look_choices(&self, g: &Gfx) {
        let (t, s, look) = (&self.theme, self.s, self.sample_look());
        for scheme in Scheme::ALL {
            let theme = Theme { dark: scheme.dark().unwrap_or(t.dark), ..*t };
            let (id, look) = (Id::Scheme(scheme), Look { theme, ..look });
            self.picture_choice(g, id, self.scheme == scheme, self.scheme_name(scheme), |r| {
                if scheme == Scheme::System {
                    self.both_miniatures(g, r, look);
                } else {
                    self.miniature(g, r, look);
                }
            });
        }
        for b in Backdrop::ALL {
            let (name, note) = match b {
                Backdrop::Plain => (s.plain, s.plain_short),
                Backdrop::Mica => (s.mica, s.mica_short),
                Backdrop::MicaAlt => (s.mica_alt, s.mica_alt_short),
            };
            let look = Look { backdrop: b, ..look };
            self.picture_choice(g, Id::Backdrop(b), self.backdrop == b, (name, note), |r| {
                self.miniature(g, r, look)
            });
        }
        for b in Bars::ALL {
            let texts = match b {
                Bars::Islands => (s.islands, s.islands_note),
                Bars::Floating => (s.floating, s.floating_note),
            };
            let look = Look { bars: b, ..look };
            self.picture_choice(g, Id::Bars(b), self.bars == b, texts, |r| {
                self.miniature(g, r, look)
            });
        }
    }

    fn icons_page(&self, g: &Gfx, w: &Welcome) {
        let Some(l) = &self.layout.welcome else { return };
        let (t, s) = (&self.theme, self.s);
        for (n, r) in l.samples.into_iter().flatten().enumerate() {
            let ours = n == 0;
            let chosen = ours == w.agreed;
            g.fill(r, 7.0, t.ink(0.035));
            g.stroke(r, 7.0, 1.0, t.faint());
            let name = if ours { "Icons8" } else { "Windows" };
            let c = if chosen { t.text() } else { t.dim() };
            let label = Rect::new(r.x + 14.0, r.y, 76.0, r.h);
            g.text(name, Font::Strong, label, Align::Left, c);
            let one = (r.right() - 8.0 - label.right()) / SAMPLES.len() as f32;
            for (i, symbol) in SAMPLES.into_iter().enumerate() {
                let at = Rect::new(label.right() + i as f32 * one, r.y, one, r.h);
                let c = t.ink(if chosen { 0.9 } else { 0.42 });
                if ours && self.pack.is_some() {
                    g.symbol(symbol, 21.0, at, c);
                } else if !ours {
                    g.usual_symbol(symbol, 21.0, at, c);
                }
            }
            if ours && self.pack.is_none() {
                let rest = Rect { x: label.right(), w: r.right() - 14.0 - label.right(), ..r };
                g.text(s.icons_gone, Font::Caption, rest, Align::Right, t.dim());
            }
        }
        self.welcome_text(g, s.icons_about, l.about);
        for (id, text) in [(Id::Credit, ICONS8), (Id::Terms, s.icon_terms)] {
            let Some(r) = self.layout.rect(id) else { continue };
            let c = t.accent(0.85 + 0.15 * self.glow_of(id));
            g.text(text, Font::Body, Rect { w: r.w + 4.0, ..r }, Align::Left, c);
            let under = Rect::new(r.x, r.center().1 + 9.0, r.w - 4.0, 1.0);
            g.fill(under, 0.0, t.accent(0.35 + 0.65 * self.glow_of(id)));
        }
        if let Some(r) = self.layout.rect(Id::Consent) {
            g.fill(r, 7.0, t.ink(0.035 + 0.04 * self.glow_of(Id::Consent)));
            if w.agreed {
                g.fill(r, 7.0, t.accent(0.07));
            }
            // This is what everything depends on here.
            g.stroke(r, 7.0, 1.5, t.accent(if w.agreed { 1.0 } else { 0.55 }));
            let mark = Rect::new(r.x + 14.0, r.center().1 - 11.0, 22.0, 22.0);
            self.check(g, mark, w.agreed);
            self.note_state(Id::Consent, w.agreed);
            let line = |y: f32, h: f32| Rect::new(r.x + 50.0, r.y + y, r.w - 62.0, h);
            g.text(s.consent, Font::Strong, line(10.0, 20.0), Align::Left, t.text());
            g.text(s.consent_note, Font::Caption, line(31.0, 18.0), Align::Left, t.dim());
        }
    }

    /// A window in miniature with a name below, to choose it.
    fn picture_choice(
        &self,
        g: &Gfx,
        id: Id,
        chosen: bool,
        (name, note): (&str, &str),
        miniature: impl FnOnce(Rect),
    ) {
        let (Some(r), t) = (self.layout.rect(id), &self.theme) else { return };
        g.fill(r, 9.0, t.ink(0.035 + 0.04 * self.glow_of(id)));
        self.note_state(id, chosen);
        if chosen {
            g.stroke(r, 9.0, 1.5, t.accent(1.0));
        } else {
            g.stroke(r, 9.0, 1.0, t.faint());
        }
        miniature(Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, r.h - 60.0));
        let line = |y: f32, h: f32| Rect::new(r.x + 11.0, r.bottom() + y, r.w - 18.0, h);
        g.text(name, Font::Strong, line(-46.0, 20.0), Align::Left, t.text());
        g.text(note, Font::Caption, line(-26.0, 18.0), Align::Left, t.dim());
    }
}

/// What lies below something that can be set.
pub(super) mod at_rest {
    pub const RADIUS: f32 = 9.0;
    pub const INK: f32 = 0.035;
}

/// Draws something that is only partly there yet.
pub(super) fn seen(g: &Gfx, r: Rect, part: f32, draw: impl FnOnce()) {
    if part >= 1.0 {
        g.clipped(r, 0.0, draw);
    } else {
        g.faded(r, (0.0, 0.0), (1.0, 0.0), &[(0.0, part), (1.0, part)], draw);
    }
}

/// What stands beside the questions on a page.
fn shows(page: Page) -> Shows {
    match page {
        Page::Text => Shows::Facts,
        Page::Ahead => Shows::Gallery,
        _ => Shows::Photo,
    }
}

fn hex(c: u32, a: f32) -> Color {
    let one = |at: u32| (c >> at & 255) as f32 / 255.0;
    rgba(one(16), one(8), one(0), a)
}
