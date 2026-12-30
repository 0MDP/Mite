//! Windows in miniature, which show what comes of the choices in the window that
//! welcomes people and in the settings. The large one has the layout of a real window.

use super::*;
use crate::app::{SAMPLE_BYTES, SAMPLE_SIZE};
use crate::ui::{Layout, PLATE_H};

/// What a window in miniature looks like.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub theme: Theme,
    pub backdrop: Backdrop,
    pub bars: Bars,
    /// The icons by Icons8, not those of Windows.
    pub ours: bool,
}

/// What the large one shows.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Shows {
    Photo,
    /// With what is known about it, everything as large as it really is.
    Facts,
    Gallery,
}

/// As wide as the large one would be if it were not shrunk: the name of the picture
/// has room in the middle of the title bar then.
const WIDE: f32 = 850.0;
/// The same for the small ones, whose icons are to be recognized.
const NARROW: f32 = 330.0;

impl App {
    pub(super) fn sample_look(&self) -> Look {
        Look { theme: self.theme, backdrop: self.backdrop, bars: self.bars, ours: true }
    }

    /// The background of a window with this backdrop.
    pub(super) fn backdrop_sample(&self, g: &Gfx, r: Rect, radius: f32, b: Backdrop, t: &Theme) {
        // How dense the backdrop is, and how much of the wallpaper it shows.
        let (dark, light, tint) = match b {
            Backdrop::Plain => (0.17, 0.95, 0.0),
            Backdrop::Mica => (0.15, 0.94, 0.10),
            Backdrop::MicaAlt => (0.03, 0.86, 0.06),
        };
        let v = if t.dark { dark } else { light };
        g.fill(r, radius, rgba(v, v, v, 1.0));
        g.fill(r, radius, t.accent(tint));
    }

    /// The large one.
    pub(super) fn sample_window(&self, g: &Gfx, r: Rect, look: Look, shows: Shows) {
        let zoom = self.welcome.as_ref().map_or(1.0, |w| w.zoom);
        let wide = if shows == Shows::Facts { (r.w * zoom).max(620.0) } else { WIDE };
        self.shrunk(g, r, wide, 12.0, look, |v| {
            let l = ui::layout(&self.sample_input(g, v, look.bars, shows));
            if shows == Shows::Gallery {
                self.gallery_sample(g, &l);
            } else {
                self.photo_sample(g, &l);
            }
            self.sample_buttons(g, &l, look);
        });
    }

    /// A small one.
    pub(super) fn miniature(&self, g: &Gfx, r: Rect, look: Look) {
        self.shrunk(g, r, NARROW, 18.0, look, |v| self.simple_sample(g, v, look));
    }

    /// The left half of it is light, the other one dark.
    pub(super) fn both_miniatures(&self, g: &Gfx, r: Rect, look: Look) {
        for (n, dark) in [false, true].into_iter().enumerate() {
            let half = Rect { x: r.x + n as f32 * r.w / 2.0, w: r.w / 2.0, ..r };
            // What is around it belongs to it, too.
            let around = Rect { y: r.y - 8.0, h: r.h + 16.0, ..half };
            let look = Look { theme: Theme { dark, ..look.theme }, ..look };
            g.clipped(around, 0.0, || self.miniature(g, r, look));
        }
    }

    /// Draws a window that would be as wide as `wide` if it were not shrunk to `r`.
    fn shrunk(
        &self,
        g: &Gfx,
        r: Rect,
        wide: f32,
        radius: f32,
        look: Look,
        inside: impl FnOnce(Rect),
    ) {
        let k = r.w / wide;
        let v = Rect::new(0.0, 0.0, wide, r.h / k);
        let shrink = Matrix3x2 { m11: k, m12: 0.0, m21: 0.0, m22: k, m31: r.x, m32: r.y };
        g.within(&shrink, || {
            g.lift(v, radius);
            self.backdrop_sample(g, v, radius, look.backdrop, &look.theme);
            g.unheard(|| g.clipped(v, radius, || inside(v)));
            g.stroke(v, radius, 1.0 / k, look.theme.ink(0.16));
        });
    }

    fn sample_input(&self, g: &Gfx, v: Rect, bars: Bars, shows: Shows) -> ui::Input {
        let s = self.s;
        let label = |text: &str, extra: f32| g.text_width(text, Font::Body) + extra;
        let gallery = shows == Shows::Gallery;
        ui::Input {
            w: v.w,
            h: v.h,
            has_image: !gallery,
            count: 40,
            slides: true,
            filmstrip: true,
            film_h: ui::FILM_H,
            film_length: 0.0,
            panel: shows == Shows::Facts,
            panel_w: ui::PANEL_W,
            panel_copy: true,
            panel_text: false,
            busy: false,
            quick_draw: self.quick_draw,
            fullscreen: false,
            floating: bars == Bars::Floating,
            tray_hidden: false,
            gallery,
            timeline: true,
            alike: false,
            people: false,
            person: false,
            tabs_w: [s.tab_photos, s.tab_people, s.tab_map, s.tab_alike].map(|t| label(t, 50.0)),
            map: None,
            spare_w: None,
            back_w: None,
            subfolders_w: None,
            searching: false,
            search_text: false,
            video: false,
            player: false,
            only_sound: false,
            length: 0.0,
            board: None,
            unsaved: false,
            rescue_w: None,
            empty: false,
            edit_w: label(s.edit, 48.0),
            keep_w: 0.0,
            open_file_w: 0.0,
        }
    }

    /// Everything one could click on.
    fn sample_buttons(&self, g: &Gfx, l: &Layout, look: Look) {
        let (t, s) = (&self.theme, self.s);
        for plate in &l.islands {
            self.plate(g, *plate, 0.0);
        }
        self.dividers(g, &l.lines);
        self.dividers(g, &l.tray_lines);
        let c = t.text();
        let put = |symbol, side: f32, r: Rect| {
            if look.ours {
                g.symbol(symbol, side, r, c)
            } else {
                g.usual_symbol(symbol, side, r, c)
            }
        };
        let arrow = |right: f32, r: Rect| {
            let at = Rect::new(right, r.y + 1.0, 16.0, r.h);
            g.icon('\u{E70D}', Font::IconCaption, at, t.dim());
        };
        for (id, r) in &l.items {
            let (id, r) = (*id, *r);
            let symbol = match id {
                Id::Minimize | Id::Maximize | Id::Close => {
                    self.caption_icon(g, id, r, false, c);
                    continue;
                }
                Id::Gallery | Id::Home => {
                    put(Symbol::Home, 21.0, r);
                    continue;
                }
                Id::Edit if !l.compact => {
                    put(Symbol::Edit, SYMBOL, Rect::new(r.x + 8.0, r.y, 24.0, r.h));
                    let label = Rect::new(r.x + 37.0, r.y, r.w - 41.0, r.h);
                    g.text(s.edit, Font::Body, label, Align::Left, c);
                    continue;
                }
                Id::Fit => {
                    self.one_to_one(g, r, c);
                    continue;
                }
                Id::ZoomLabel => {
                    let label = Rect::new(r.x + 3.0, r.y, r.w - 21.0, r.h);
                    g.text("12 %", Font::Digits, label, Align::Center, c);
                    arrow(r.right() - 20.0, r);
                    continue;
                }
                Id::Slider => {
                    self.slider_at(g, r, 0.3, 0.0);
                    continue;
                }
                Id::TrayToggle => {
                    g.icon('\u{E70D}', Font::IconCaption, r, c);
                    continue;
                }
                Id::Formats | Id::Sort | Id::Group | Id::Look => {
                    let symbol = match id {
                        Id::Formats => Symbol::Filter,
                        Id::Sort => Symbol::Sort,
                        Id::Group => Symbol::Group,
                        _ => Symbol::Grid,
                    };
                    if l.header_compact {
                        put(symbol, SYMBOL, r);
                    } else {
                        put(symbol, SYMBOL, Rect::new(r.x + 7.0, r.y, 24.0, r.h));
                        arrow(r.right() - 22.0, r);
                    }
                    continue;
                }
                Id::Edit => Symbol::Edit,
                Id::Rotate => Symbol::Rotate,
                Id::Delete => Symbol::Delete,
                Id::Print => Symbol::Print,
                Id::Share => Symbol::Share,
                Id::More if l.header.w > 0.0 => Symbol::MoreVertical,
                Id::More => Symbol::More,
                Id::Bug => Symbol::Bug,
                Id::OpenWith => Symbol::OpenWith,
                Id::Filmstrip => Symbol::Filmstrip,
                Id::Slideshow => Symbol::Slideshow,
                Id::Cast => Symbol::Cast,
                Id::Info => Symbol::Info,
                Id::Ocr => Symbol::ScanText,
                Id::ZoomOut => Symbol::ZoomOut,
                Id::ZoomIn => Symbol::ZoomIn,
                Id::Fullscreen => Symbol::Fullscreen,
                Id::Up => Symbol::Up,
                Id::Draw => {
                    let plate = r.inset(-ui::PLATE);
                    g.fill(plate, PLATE_RADIUS, self.floating_plate());
                    g.stroke(plate, PLATE_RADIUS, 1.0, t.faint());
                    Symbol::Draw
                }
                _ => continue,
            };
            put(symbol, SYMBOL, r);
        }
    }

    /// Of what floats on the picture. There is no glass in here.
    fn floating_plate(&self) -> Color {
        let v = if self.theme.dark { 0.13 } else { 0.97 };
        rgba(v, v, v, 0.88)
    }

    /// An open picture, everything but the buttons.
    fn photo_sample(&self, g: &Gfx, l: &Layout) {
        let (t, s) = (&self.theme, self.s);
        let Some(first) = self.samples.photos.first() else { return };
        let room = l.canvas;
        let wide = room.w.min(room.h * 1.5);
        let ((cx, cy), high) = (room.center(), wide / 1.5);
        let photo = on_pixels(g, Rect::new(cx - wide / 2.0, cy - high / 2.0, wide, high));
        if self.shades {
            g.shadow(photo, SHADOW, t.shadow(0.75));
        }
        // A little more than usual, or one could not tell.
        let radius = if self.rounded { 1.6 * PHOTO_RADIUS } else { 0.0 };
        g.picture_tile(first, photo, radius);

        // In the middle of the window whenever it can be there.
        const EDGE: f32 = 14.0;
        let name = g.text_width(s.sample_name, Font::Body) + 2.0 * EDGE;
        let x = match l.tray {
            Some(_) => l.title.x,
            None => (cx_of(l) - name / 2.0).min(l.title.right() - name).max(l.title.x),
        };
        let plate = Rect { x, w: name.min(l.title.w), ..l.title };
        self.plate(g, plate, 0.0);
        g.text(s.sample_name, Font::Body, plate, Align::Center, t.text());

        let (width, height) = SAMPLE_SIZE;
        let facts = format!("{width} × {height}  ·  {}", s.size(SAMPLE_BYTES));
        if g.text_width(&facts, Font::Digits) <= l.status.w {
            let align = if l.tray.is_some() { Align::Right } else { Align::Left };
            g.text(&facts, Font::Digits, l.status, align, t.dim());
        }

        if let Some(strip) = l.film {
            g.fill(strip, BAR_RADIUS, t.card());
            g.stroke(strip, BAR_RADIUS, 1.0, t.faint());
            let tile = (strip.h - 2.0 * ui::GAP) * 1.45;
            // An odd number of them, so that the open one is in the middle.
            let count = (((strip.w - 16.0) / (tile + 6.0)) as usize - 1) | 1;
            let left = strip.center().0 - (count as f32 * (tile + 6.0) - 6.0) / 2.0;
            for n in 0..count {
                let x = left + n as f32 * (tile + 6.0);
                let at = Rect::new(x, strip.y + ui::GAP, tile, strip.h - 2.0 * ui::GAP);
                let open = n == count / 2;
                // There are five that look different from the open one.
                let i = if open { 0 } else { 1 + (n + 2) % 5 };
                if let Some(photo) = self.samples.photos.get(i) {
                    g.picture_tile(photo, at, TILE_RADIUS);
                }
                if open {
                    g.stroke(at.inset(-2.0), TILE_RADIUS + 2.0, 2.0, t.accent(1.0));
                }
            }
        }
        if let Some(bar) = l.tray {
            g.fill(bar, BAR_RADIUS, self.floating_plate());
            g.stroke(bar, BAR_RADIUS, 1.0, t.faint());
        }
        if let Some(panel) = l.panel {
            g.fill(panel, CARD_RADIUS, t.card());
            g.stroke(panel, CARD_RADIUS, 1.0, t.faint());
            let (plate, lines) = &l.panel_plate;
            let head = Rect::new(panel.x + 18.0, panel.y + 6.0, plate.x - panel.x - 26.0, 36.0);
            g.text(s.info, Font::Title, head, Align::Left, t.text());
            g.fill(*plate, 7.0, t.ink(0.05));
            g.stroke(*plate, 7.0, 1.0, t.ink(0.08));
            self.dividers(g, lines);
            for (id, symbol) in [(Id::PanelCopy, Symbol::Copy), (Id::PanelClose, Symbol::Close)] {
                if let Some(r) = l.rect(id) {
                    g.symbol(symbol, 15.0, r, t.text());
                }
            }
            let info = Self::arrange_info(Some(g), self.sample_info(), panel, 0.0);
            self.info_blocks(g, panel, &info, self.samples.tones.as_ref(), None);
        }
    }

    /// A gallery, everything but its buttons.
    fn gallery_sample(&self, g: &Gfx, l: &Layout) {
        let (t, s) = (&self.theme, self.s);
        self.plate(g, l.path, 0.0);
        let path = Rect { x: l.path.x + 14.0, w: l.path.w - 40.0, ..l.path };
        g.text(s.gallery, Font::Strong, path, Align::Left, t.text());

        let head = l.header;
        let title = Rect::new(head.x, head.y + 7.0, head.w, 40.0);
        g.text(s.gallery, Font::Headline, title, Align::Left, t.text());
        let line = Rect::new(head.x, head.y + 48.0, head.w, 22.0);
        let count = format!("{}: 1284, {}: 37", s.count_photos, s.count_videos);
        g.text(&count, Font::Note, line, Align::Left, t.dim());

        self.plate(g, l.search_plate, 0.0);
        if let Some(r) = l.rect(Id::Search) {
            if l.search_compact {
                g.symbol(Symbol::Search, SYMBOL, r, t.text());
            } else {
                g.symbol(Symbol::Search, 17.0, Rect::new(r.x + 5.0, r.y, 24.0, r.h), t.dim());
                let hint = Rect::new(r.x + 34.0, r.y, r.w - 38.0, r.h);
                g.text(s.search, Font::Body, hint, Align::Left, t.dim());
            }
        }
        // Lights up as soon as there is going to be a network for it.
        let ahead = self.welcome.as_ref().map(|w| w.ahead).unwrap_or_default();
        let wanted = |b: Brain| self.models[b as usize] || ahead[b as usize];
        if let Some(r) = l.rect(Id::Clever) {
            let on = wanted(Brain::Search);
            let c = if on { t.accent(1.0) } else { t.text() };
            if on {
                g.fill(r, inner(PLATE_RADIUS, ui::PLATE), t.accent(0.20));
            }
            g.symbol(Symbol::Sparkles, SYMBOL, r, c);
        }

        if let Some(rail) = l.timeline {
            let rail = rail.inset_xy(0.0, 22.0);
            let mark = |y: f32, w: f32, h: f32, c: Color| {
                let r = Rect::new(rail.right() - 12.0 - w, y - h / 2.0, w, h);
                g.fill(r, h / 2.0, c);
            };
            let count = (rail.h / 9.0) as usize;
            for n in 0..count {
                let y = rail.y + n as f32 * 9.0;
                let (w, a) = if n % 12 == 5 { (13.0, 0.62) } else { (6.0, 0.20) };
                mark(y, w, 1.6, t.ink(a));
            }
            mark(rail.y + 4.0, 24.0, 3.0, t.accent(1.0));
            g.fill(Rect::new(rail.right() - 1.0, rail.y, 1.0, rail.h), 0.0, t.ink(0.085));
        }

        // Rows that are filled from side to side, as in the river.
        const HIGH: f32 = 128.0;
        const GAP: f32 = 7.0;
        const SHAPES: [f32; 9] = [1.5, 0.75, 1.78, 1.33, 1.0, 1.5, 0.8, 1.6, 1.33];
        let area = Rect::new(l.canvas.x + PAD, l.canvas.y + 6.0, l.canvas.w - 2.0 * PAD, 0.0);
        let (mut y, mut next) = (area.y, 0);
        while y < l.canvas.bottom() && self.samples.photos.len() > 1 {
            let mut row = Vec::new();
            while row.iter().sum::<f32>() * HIGH < area.w - GAP * row.len() as f32 {
                row.push(SHAPES[(next + row.len()) % SHAPES.len()]);
            }
            let free = area.w - GAP * (row.len() - 1) as f32;
            let high = free / row.iter().sum::<f32>();
            let mut x = area.x;
            for shape in row {
                let tile = Rect::new(x, y, shape * high, high);
                // The first one is much larger than it would have to be here.
                g.picture_tile(
                    &self.samples.photos[1 + next % (self.samples.photos.len() - 1)],
                    tile,
                    TILE_RADIUS,
                );
                x = tile.right() + GAP;
                next += 1;
            }
            y += high + GAP;
        }

        for (tab, symbol, name) in [
            (Tab::Photos, Symbol::Photos, s.tab_photos),
            (Tab::People, Symbol::People, s.tab_people),
            (Tab::Map, Symbol::Map, s.tab_map),
            (Tab::Alike, Symbol::Similar, s.tab_alike),
        ] {
            let Some(r) = l.rect(Id::Tab(tab)) else { continue };
            let on = tab == Tab::Photos;
            if on {
                g.fill(r, inner(PLATE_RADIUS, ui::PLATE), t.accent(0.20));
            }
            let c = if on { t.accent(1.0) } else { t.text() };
            if l.tabs_compact {
                g.symbol(symbol, SYMBOL, r, c);
                continue;
            }
            g.symbol(symbol, SYMBOL, Rect::new(r.x + 9.0, r.y, 24.0, r.h), c);
            let label = Rect::new(r.x + 39.0, r.y, r.w - 43.0, r.h);
            g.text(name, Font::Body, label, Align::Left, c);
        }
    }

    /// Just enough to recognize a window with a picture in it.
    fn simple_sample(&self, g: &Gfx, v: Rect, look: Look) {
        let t = &look.theme;
        let wide = |count: usize| count as f32 * 38.0 + 2.0;
        let icons = |x: f32, y: f32, all: &[Symbol]| {
            for (n, s) in all.iter().enumerate() {
                let at = Rect::new(x + 2.0 + n as f32 * 38.0, y, 36.0, PLATE_H);
                g.symbol(*s, SYMBOL, at, t.text());
            }
        };
        let plate = |r: Rect| {
            g.fill(r, PLATE_RADIUS, t.ink(0.05));
            g.stroke(r, PLATE_RADIUS, 1.0, t.ink(0.08));
        };
        let island = |x: f32, y: f32, all: &[Symbol]| {
            plate(Rect::new(x, y, wide(all.len()), PLATE_H));
            icons(x, y, all);
        };
        let floating = look.bars == Bars::Floating;
        const EDGE: f32 = 6.0;
        island(EDGE, EDGE, &[Symbol::Home]);
        let caption = Rect::new(v.w - EDGE - 108.0, EDGE, 108.0, PLATE_H);
        plate(caption);
        for (n, id) in [Id::Minimize, Id::Maximize, Id::Close].into_iter().enumerate() {
            let at = Rect::new(caption.x + 4.0 + n as f32 * 34.0, caption.y, 32.0, PLATE_H);
            self.caption_icon(g, id, at, false, t.text());
        }
        let mut bottom = v.h - 10.0;
        if !floating {
            island(EDGE + 48.0, EDGE, &[Symbol::Edit, Symbol::Rotate, Symbol::Delete]);
            let y = v.h - EDGE - PLATE_H;
            island(EDGE, y, &[Symbol::Filmstrip, Symbol::Slideshow]);
            let zoom = [Symbol::ZoomOut, Symbol::ZoomIn, Symbol::Fullscreen];
            island(v.w - EDGE - wide(zoom.len()), y, &zoom);
            bottom = y - 10.0;
        }
        let room = Rect::new(18.0, 52.0, v.w - 36.0, bottom - 52.0);
        let width = room.w.min(room.h * 1.5);
        let ((cx, cy), high) = (room.center(), width / 1.5);
        let photo = on_pixels(g, Rect::new(cx - width / 2.0, cy - high / 2.0, width, high));
        if self.shades {
            g.shadow(photo, SHADOW, t.shadow(0.75));
        }
        if let Some(first) = self.samples.photos.first() {
            let radius = if self.rounded { 2.0 * PHOTO_RADIUS } else { 0.0 };
            g.picture_tile(first, photo, radius);
        }
        if floating {
            let all = [Symbol::Edit, Symbol::Rotate, Symbol::Delete, Symbol::ZoomIn];
            let r = Rect::new(cx - wide(4) / 2.0, bottom - PLATE_H - 14.0, wide(4), PLATE_H);
            let v = if t.dark { 0.13 } else { 0.97 };
            g.fill(r.inset(-3.0), BAR_RADIUS, rgba(v, v, v, 0.88));
            g.stroke(r.inset(-3.0), BAR_RADIUS, 1.0, t.faint());
            icons(r.x, r.y, &all);
        }
    }
}

/// The shadow of something consists of parts, which must not have gaps between them.
fn on_pixels(g: &Gfx, r: Rect) -> Rect {
    let ((x, y), (right, bottom)) = (g.snapped((r.x, r.y)), g.snapped((r.right(), r.bottom())));
    Rect::new(x, y, right - x, bottom - y)
}

/// The middle of the whole window.
fn cx_of(l: &Layout) -> f32 {
    // The buttons of the window end as far from its edge as the first one begins.
    l.rect(Id::Close).map_or(0.0, |r| (r.right() + ui::PLATE + ui::EDGE) / 2.0)
}
