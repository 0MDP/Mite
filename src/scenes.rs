//! Drives the whole application without a window: real files, real decoding,
//! real drawing, in software and into memory.
//!
//! With `MITE_SHOTS=<folder>` every scene is also written there as a
//! picture, which is the quickest way to look at a change to the interface.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

use crate::app::{Action, App, Deed, Effect, ICONS_BY, MenuItem, Panel, Timer};
use crate::catalog::{Group, Place, Sort};
use crate::decode::Pixels;
use crate::gfx::{self, Gfx, Kind};
use crate::loader::Loader;
use crate::paint::Theme;
use crate::settings::{Backdrop, Bars, Settings};
use crate::ui::{Id, Rect};

const PICTURES: usize = 50;
/// Index of the white picture most scenes show.
const WHITE: usize = 22;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mite-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in 0..PICTURES {
            let (w, h) = match n % 4 {
                _ if n == WHITE => (1400, 990),
                0 => (900, 600),
                1 => (600, 900),
                2 => (700, 700),
                _ => (1200, 500),
            };
            std::fs::write(dir.join(format!("picture {n:02}.bmp")), bmp(&painting(n, w, h)))
                .unwrap();
        }
        Self(dir)
    }

    fn file(&self, n: usize) -> PathBuf {
        self.0.join(format!("picture {n:02}.bmp"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Hills and a sun, in different colours; or thin lines on white.
fn painting(n: usize, w: u32, h: u32) -> Pixels {
    let hue = |shift: f32| (n as f32 * 1.7 + shift).sin() * 0.5 + 0.5;
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let [r, g, b] = if n == WHITE {
                let d = (u - 0.5).hypot((v - 0.5) * h as f32 / w as f32);
                let ring = (d * 60.0).fract() < 0.08 && d < 0.32;
                if ring { [0.35, 0.62, 0.55] } else { [1.0; 3] }
            } else {
                let hill = 0.62 + 0.12 * (u * 7.0 + n as f32).sin();
                let sun = (u - 0.7).hypot((v - 0.28) * h as f32 / w as f32) < 0.07;
                match (sun, v > hill) {
                    (true, _) => [1.0, 0.95, 0.8],
                    (_, true) => [hue(0.0) * 0.5, 0.25 + hue(1.0) * 0.3, 0.2],
                    _ => [0.35 + hue(2.0) * 0.5 * v, 0.45 + 0.3 * v, 0.55 + 0.4 * hue(3.0)],
                }
            };
            data.extend([b, g, r, 1.0].map(|c: f32| (c * 255.0) as u8));
        }
    }
    Pixels { w, h, data }
}

/// An uncompressed 32-bit bitmap file.
fn bmp(p: &Pixels) -> Vec<u8> {
    let mut out = b"BM".to_vec();
    out.extend((54 + p.data.len() as u32).to_le_bytes());
    out.extend([0; 4]);
    for v in [54, 40, p.w, (p.h as i32).wrapping_neg() as u32, 1 | 32 << 16, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend([0; 20]);
    out.extend(&p.data);
    out
}

struct Scene {
    app: App,
}

impl Scene {
    fn new(file: &Path, dark: bool, backdrop: Backdrop) -> Self {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let settings = Settings { backdrop, ..Settings::default() };
        let accent = if dark { [0.38, 0.80, 1.0] } else { [0.0, 0.37, 0.72] };
        let theme = Theme { dark, accent, mica: backdrop != Backdrop::Plain };
        let mut app = App::new(Loader::new((1920, 1080)), crate::i18n::strings(), theme, settings);
        app.size = (1560, 820);
        let device = gfx::create_device(Kind::Software).unwrap();
        app.set_renderer(Gfx::new(Kind::Software, &device, crate::fonts().unwrap()).unwrap());
        app.open(file.to_owned());
        let mut scene = Self { app };
        scene.wait(|a| a.picture().is_some() && a.files.len() == PICTURES);
        scene.settle();
        scene
    }

    fn wait(&mut self, ready: impl Fn(&App) -> bool) {
        let begun = Instant::now();
        while !ready(&self.app) {
            assert!(begun.elapsed() < Duration::from_secs(20), "waited too long");
            self.app.on_loaded();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Lets thumbnails arrive and animations end.
    fn settle(&mut self) {
        self.wait(|a| a.thumbs_ready());
        for _ in 0..600 {
            if !self.app.step() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("an animation never ends");
    }

    fn hover(&mut self, id: Id) -> Rect {
        let r = self.app.layout.rect(id).unwrap_or_else(|| panic!("no {id:?}"));
        let (x, y) = r.center();
        self.app.on_mouse_move(x, y);
        self.settle();
        r
    }

    fn click(&mut self, id: Id) {
        let (x, y) = self.hover(id).center();
        self.app.on_mouse_down(x, y);
        self.app.on_mouse_up(x, y);
        self.settle();
    }

    fn draw(&mut self, name: &str) -> Pixels {
        let mut g = self.app.gfx.take().unwrap();
        g.begin(self.app.size, self.app.scale * 96.0).unwrap();
        self.app.paint(&g);
        let shot = g.capture();
        g.end(false).unwrap();
        self.app.gfx = Some(g);
        if let Some(dir) = std::env::var_os("MITE_SHOTS") {
            let dark = self.app.theme.dark;
            let base = if self.app.backdrop == Backdrop::MicaAlt { 10.0 } else { 30.0 };
            let file = Path::new(&dir).join(format!("{name}.bmp"));
            std::fs::write(file, bmp(&on_wallpaper(&shot, dark, base))).unwrap();
        }
        shot
    }
}

/// Puts a frame on a rough imitation of what DWM paints behind the window.
fn on_wallpaper(p: &Pixels, dark: bool, base: f32) -> Pixels {
    let mut data = p.data.clone();
    for (i, px) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let u = (i as u32 % p.w) as f32 / p.w as f32;
        let back = if dark {
            [base + 10.0 - 6.0 * u, base + 4.0, base - 4.0 + 6.0 * u]
        } else {
            [246.0, 243.0, 238.0 + 5.0 * u]
        };
        let rest = 1.0 - f32::from(px[3]) / 255.0;
        for (c, b) in px.iter_mut().zip(back) {
            *c = (f32::from(*c) + b * rest).round().min(255.0) as u8;
        }
        px[3] = 255;
    }
    Pixels { data, ..*p }
}

/// Blue, green, red, alpha at a point of a frame drawn at 100 %.
fn at(p: &Pixels, (x, y): (f32, f32)) -> [u8; 4] {
    let i = (y as usize * p.w as usize + x as usize) * 4;
    p.data[i..i + 4].try_into().unwrap()
}

#[test]
fn picture_and_its_shadow() {
    let folder = Folder::new("shadow");
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    let shot = s.draw("dark mica");
    let c = s.app.layout.canvas;
    let r = s.app.view.image_rect(&s.app.stage().unwrap());
    assert_eq!(at(&shot, (r.x + 20.0, r.y + 20.0)), [255; 4], "the picture itself");

    // The shadow is densest at the picture and has gone well before the edge.
    let alpha = |x: f32| at(&shot, (x, c.center().1))[3];
    let (near, mid, far) = (alpha(r.x - 3.0), alpha(r.x - 30.0), alpha(c.x + 20.0));
    // White needs more of it than anything else.
    assert!(near > 130, "{near}");
    assert!(near > mid && mid > far && far == 0, "{near} {mid} {far}");
    // Nothing marks the edge of the area the picture is shown in.
    let edge = (alpha(c.x - 2.0), alpha(c.x), alpha(c.x + 2.0));
    assert_eq!(edge, (0, 0, 0));
}

#[test]
fn filmstrip_scrolls() {
    let folder = Folder::new("film");
    let mut s = Scene::new(&folder.file(0), true, Backdrop::Mica);
    assert_eq!(s.app.film_room().0, 0.0);
    s.draw("film at its start");

    // At the start, the left arrow is not there: a click there hits a picture.
    s.click(Id::FilmNext);
    let (before, after) = s.app.film_room();
    assert!(before > 500.0 && after > 0.0, "{before} {after}");
    assert_eq!(s.app.index(), Some(0), "scrolling does not change the picture");
    s.draw("film arrow under the pointer");
    s.click(Id::FilmPrev);
    assert_eq!(s.app.film_room().0, 0.0);

    // Drag the thumb to the far right.
    let bar = s.app.layout.film_bar.unwrap();
    s.app.on_mouse_down(bar.x + 10.0, bar.center().1);
    s.app.on_mouse_move(bar.right() + 500.0, bar.center().1);
    assert!(s.app.film_room().1 < 0.5);
    s.draw("film bar held");
    s.app.on_mouse_up(bar.right() + 500.0, bar.center().1);
    s.settle();
    assert!(s.app.film_room().1 < 0.5);

    // Where the right arrow would be there is only the strip now.
    let (x, y) = s.app.layout.rect(Id::FilmNext).unwrap().center();
    s.app.on_mouse_move(x, y);
    assert_eq!(s.app.hover, Some(Id::Film));
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    assert_eq!(s.app.index(), Some(PICTURES - 1));
}

#[test]
fn window_background_can_be_chosen() {
    let folder = Folder::new("backdrop");
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    let corner = (s.app.layout.canvas.x + 2.0, 200.0);
    assert_eq!(at(&s.draw("before settings"), corner)[3], 0, "Mica shows through");

    s.click(Id::More);
    s.draw("menu");
    s.app.act(Action::Settings);
    s.app.menu = None;
    assert_eq!(s.app.panel, Some(Panel::Settings));
    s.settle();
    s.draw("settings");
    s.click(Id::Credit);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::OpenLink(ICONS_BY))));

    for b in [Backdrop::MicaAlt, Backdrop::Plain] {
        s.app.effects.clear();
        s.click(Id::Backdrop(b));
        let asked = s.app.effects.iter().any(|e| matches!(e, Effect::Backdrop(x) if *x == b));
        assert!(asked, "{b:?} was not asked for");
        // What the window does with it.
        s.app.set_backdrop(b);
        let alpha = at(&s.draw(&format!("settings {b:?}")), corner)[3];
        assert_eq!(alpha, if b == Backdrop::Plain { 255 } else { 0 });
    }
    s.app.act(Action::Escape);
    assert_eq!(s.app.panel, None);
}

#[test]
fn caption_buttons_light_up() {
    let folder = Folder::new("caption");
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(WHITE), dark, Backdrop::Mica);
        s.app.maximized = !dark;
        for (id, name) in [(Id::Minimize, "min"), (Id::Maximize, "max"), (Id::Close, "close")] {
            let r = s.app.layout.rect(id).unwrap();
            assert!(r.y > 0.0 && r.right() < s.app.width(), "{id:?} touches the edge");
            s.app.on_caption_hover(Some(id));
            s.settle();
            let shot = s.draw(&format!("{} {name}", if dark { "dark" } else { "light" }));
            let [b, g, r, _] = at(&shot, (r.x + 5.0, r.y + 9.0)).map(i32::from);
            let lit = match id {
                Id::Minimize => r > 200 && g > 150 && b < 100,
                Id::Maximize => g > 150 && r < 100 && b < 120,
                _ => r > 200 && g < 130 && b < 130,
            };
            assert!(lit, "{id:?} is {r} {g} {b}");
        }
    }
}

#[test]
fn corners_are_round_unless_switched_off() {
    let folder = Folder::new("corners");
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    let r = s.app.view.image_rect(&s.app.stage().unwrap());
    let corner = (r.x + 1.0, r.y + 1.0);
    let white = |p: &Pixels| at(p, corner) == [255; 4];
    assert!(!white(&s.draw("round corners")));
    assert_eq!(at(&s.draw("round corners"), (r.x + 1.0, r.center().1)), [255; 4], "only these");
    s.app.act(Action::Settings);
    s.app.act(Action::Rounded);
    s.app.act(Action::ClosePanel);
    s.settle();
    assert!(white(&s.draw("square corners")));
    assert!(!s.app.settings().rounded);
}

#[test]
fn buttons_float_on_the_picture() {
    let folder = Folder::new("floating");
    for dark in [true, false] {
        let name = |what: &str| format!("floating {what}{}", if dark { "" } else { " light" });
        let mut s = Scene::new(&folder.file(3), dark, Backdrop::Mica);
        let before = s.app.layout.canvas.h;
        s.app.act(Action::Settings);
        s.settle();
        s.click(Id::Bars(Bars::Floating));
        assert_eq!(s.app.settings().bars, Bars::Floating);
        assert!(s.app.layout.canvas.h > before && s.app.tray_visible());
        s.draw(&name("settings"));
        s.app.act(Action::ClosePanel);
        s.draw(&name("bar"));

        // It goes when the pointer rests on the picture, but not on the bar.
        let (x, y) = s.app.layout.canvas.center();
        s.app.on_mouse_move(x, y);
        s.app.on_timer(Timer::Controls);
        assert!(!s.app.tray_visible());
        s.app.on_mouse_move(x + 1.0, y);
        assert!(s.app.tray_visible());
        s.hover(Id::Rotate);
        s.app.on_timer(Timer::Controls);
        assert!(s.app.tray_visible());

        // What has no button is in the menu, which works from there.
        s.click(Id::More);
        s.draw(&name("menu"));
        let menu = s.app.menu.as_ref().unwrap();
        let has = |a: Action| menu.items.iter().any(|i| i.action == a);
        assert!(has(Action::Info) && has(Action::Ocr) && has(Action::Print));
        assert!(has(Action::OpenWithMenu) && has(Action::Slideshow) && has(Action::Filmstrip));
        s.app.show_handlers(crate::shell::handlers(Path::new("x.png")));
        assert_eq!(s.app.menu.as_ref().unwrap().owner, Id::More);
        s.app.act(Action::Escape);

        // A slider of its own, below which the menu stays.
        s.click(Id::ZoomLabel);
        let r = s.app.slider().unwrap();
        s.app.on_mouse_down(r.x + r.w * 0.7, r.center().1);
        s.app.on_mouse_move(r.x + r.w * 0.8, r.center().1);
        s.app.on_mouse_up(r.x + r.w * 0.8, r.center().1);
        s.settle();
        assert!(s.app.menu.is_some() && !s.app.view.fit);
        s.draw(&name("zoom"));
        s.app.act(Action::Escape);
        s.app.act(Action::Fit);

        s.click(Id::TrayToggle);
        let (x, y) = s.app.layout.canvas.center();
        s.app.on_mouse_move(x, y);
        s.settle();
        assert!(s.app.tray_hidden && s.app.layout.rect(Id::Rotate).is_none());
        s.draw(&name("away"));
        s.click(Id::TrayToggle);
        assert!(!s.app.tray_hidden && s.app.layout.rect(Id::Rotate).is_some());

        s.app.size = (600, 440);
        s.app.relayout();
        s.app.act(Action::Settings);
        s.settle();
        s.app.on_wheel(500.0, 200.0, -50.0, false, false);
        assert_eq!(s.app.settings_scroll, s.app.layout.settings_room);
        s.draw(&name("small"));
        s.click(Id::Bars(Bars::Islands));
        s.app.act(Action::ClosePanel);
        s.draw(&name("small islands"));
    }
}

#[test]
fn glass_over_pictures() {
    let folder = Folder::new("glass");
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(3), dark, Backdrop::Mica);
        let r = s.hover(Id::Next);
        let shot = s.draw(if dark { "glass dark" } else { "glass light" });
        // Beside the arrow: the button belongs to the theme, not to the picture.
        let [_, green, ..] = at(&shot, (r.x + 8.0, r.center().1));
        assert_eq!(green < 128, dark, "{green}");
        s.click(Id::Next);
        assert_eq!(s.app.index(), Some(4));
        // The hardest case for an arrow that has to stay readable.
        s.app.open(folder.file(WHITE));
        s.wait(|a| a.picture().is_some() && a.files.len() == PICTURES);
        s.app.act(Action::ZoomTo(2.0));
        s.hover(Id::Prev);
        s.draw(if dark { "glass dark on white" } else { "glass light on white" });
    }
}

#[test]
fn gallery_and_back() {
    let folder = Folder::new("gallery");
    std::fs::create_dir_all(folder.0.join("More pictures")).unwrap();
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    let place = Place::Folder(folder.0.clone());
    let loaded = |a: &App| a.gallery.loaded;

    s.click(Id::Gallery);
    s.wait(loaded);
    s.settle();
    assert!(s.app.browsing && s.app.gallery.place == place);
    assert_eq!((s.app.gallery.files().len(), s.app.gallery.folders().len()), (PICTURES, 1));
    let from = s.app.gallery.index_of(&folder.file(WHITE));
    assert!(from.is_some() && s.app.gallery.selected == from, "where one came from");
    s.draw("gallery");

    // Keys that would change the hidden picture do nothing here.
    s.app.effects.clear();
    s.app.act(Action::Delete);
    assert!(s.app.effects.is_empty());
    s.app.act(Action::Escape);
    assert!(!s.app.browsing && s.app.index() == Some(WHITE));

    s.app.act(Action::Gallery);
    s.app.act(Action::First);
    s.app.act(Action::Row(1));
    s.settle();
    let below = s.app.gallery.selected.unwrap();
    assert!(below > 1);
    let (x, y) = s.app.gallery.cell(below).center();
    s.app.on_mouse_move(x, y);
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    assert!(!s.app.browsing && s.app.index() == Some(below));
    // The other half of a double click does not zoom.
    s.app.on_double_click(x, y);
    assert!(s.app.view.fit);

    // Down into the folder inside, which is empty, and up again by the path.
    s.app.act(Action::Gallery);
    s.app.act(Action::First);
    s.settle();
    let (x, y) = s.app.gallery.folder(0).center();
    s.app.on_mouse_move(x, y);
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    s.wait(loaded);
    assert!(s.app.gallery.is_empty());
    assert!(s.app.layout.rect(Id::OpenFile).is_some());
    s.settle();
    s.draw("gallery empty");
    let above = s.app.crumbs.len() - 2;
    s.click(Id::Crumb(above as u8));
    s.wait(loaded);
    assert!(s.app.gallery.place == place);
}

/// Spreads the files over two years, and adds a video.
fn with_dates(folder: &Folder) {
    let day = Duration::from_secs(86_400);
    let start = std::time::SystemTime::UNIX_EPOCH + 20_000 * day;
    for n in 0..PICTURES {
        let f = std::fs::File::options().write(true).open(folder.file(n)).unwrap();
        f.set_modified(start + day * (n * n / 4) as u32).unwrap();
    }
    std::fs::copy("testdata/clip.mp4", folder.0.join("clip.mp4")).unwrap();
}

#[test]
fn gallery_choices() {
    let folder = Folder::new("choices");
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    with_dates(&folder);
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.settle();
    assert_eq!(s.app.counts, (PICTURES, 0, 1), "the video is there, but hidden");
    assert!(s.app.gallery.list.marks.len() > 10);
    s.app.act(Action::First);
    s.settle();
    s.draw("river");

    // The menu stays open while formats are switched.
    s.click(Id::Formats);
    let find = |a: &App, of: Action| {
        let is_it = |i: &MenuItem| i.action == of;
        let menu = a.menu.as_ref().unwrap();
        menu.row(menu.items.iter().position(is_it).unwrap()).center()
    };
    let (x, y) = find(&s.app, Action::Kind { videos: true });
    s.app.on_mouse_move(x, y);
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    s.wait(|a| a.counts == (PICTURES, 1, 0));
    s.settle();
    assert!(s.app.menu.is_some());
    s.draw("formats");
    s.app.act(Action::Escape);

    // Another place has a choice of its own, and this one keeps it.
    s.app.open_gallery(Place::Folder(folder.0.join("..")));
    assert!(!s.app.how.shows("mp4"));
    s.app.open_gallery(Place::Tree(folder.0.clone()));
    assert!(s.app.how.shows("mp4") && !s.app.how.shows("ico"));
    s.app.open_gallery(Place::Folder(folder.0.clone()));
    s.wait(|a| a.gallery.loaded);
    s.settle();
    assert_eq!(s.app.settings().filters.len(), 1);

    s.click(Id::Sort);
    s.draw("sort menu");
    let (x, y) = find(&s.app, Action::SortBy(Sort::Name));
    s.app.on_mouse_down(x, y);
    s.wait(|a| a.gallery.files()[0].path.ends_with("clip.mp4"));
    s.app.act(Action::GroupBy(Group::None));
    s.wait(|a| a.gallery.list.groups.is_empty());
    assert!(s.app.layout.timeline.is_none(), "names are not in order of time");
    s.app.act(Action::River(false));
    s.settle();
    s.draw("squares");

    // Zooming holds what is under the pointer.
    s.app.act(Action::GroupBy(Group::Month));
    s.app.act(Action::SortBy(Sort::Modified));
    s.wait(|a| a.layout.timeline.is_some());
    s.app.act(Action::River(true));
    s.app.gallery.reveal(25, true);
    s.settle();
    let (x, y) = s.app.gallery.cell(25).center();
    let before = s.app.gallery.cell(25).h;
    s.app.on_wheel(x, y, 2.0, false, true);
    s.settle();
    assert!((s.app.gallery.cell(25).center().1 - y).abs() < 1.0);
    assert!(s.app.gallery.cell(25).h > before);

    // The timeline leads to the oldest pictures, at the end.
    let rail = s.app.rail().unwrap();
    s.app.on_mouse_move(40.0, rail.y + rail.h * 0.6);
    s.app.on_mouse_down(40.0, rail.y + rail.h * 0.6);
    s.settle();
    s.draw("timeline");
    s.app.on_mouse_move(40.0, rail.bottom() + 50.0);
    s.app.on_mouse_up(40.0, rail.bottom() + 50.0);
    s.settle();
    let last = s.app.gallery.files().len() - 1;
    assert!(s.app.gallery.visible(s.app.gallery.scroll).contains(&last));
}

#[test]
fn searching_and_subfolders() {
    let folder = Folder::new("search");
    let inner = folder.0.join("Trip 7");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::copy(folder.file(7), inner.join("inside 7.bmp")).unwrap();
    let deep = inner.join("Day 1");
    std::fs::create_dir_all(deep.join("Raw")).unwrap();
    std::fs::copy(folder.file(8), deep.join("deep.bmp")).unwrap();
    std::fs::copy(folder.file(9), deep.join("Raw").join("deeper.bmp")).unwrap();
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);

    // First one level down, with the folders that are left below it.
    assert_eq!(s.app.gallery.folders(), std::slice::from_ref(&inner));
    s.settle();
    s.draw("subfolders off");
    s.click(Id::Subfolders);
    s.wait(|a| a.gallery.loaded);
    assert_eq!(s.app.gallery.place, Place::Near(folder.0.clone()));
    assert_eq!(s.app.gallery.files().len(), PICTURES + 1);
    assert_eq!(s.app.gallery.folders(), std::slice::from_ref(&deep));
    s.app.gallery.target = 0.0;
    s.app.gallery.scroll = 0.0;
    s.settle();
    s.draw("subfolders");
    // Then all the way down: nothing is left to go into.
    s.click(Id::Subfolders);
    s.wait(|a| a.gallery.loaded);
    assert_eq!(s.app.gallery.place, Place::Tree(folder.0.clone()));
    assert_eq!(s.app.gallery.files().len(), PICTURES + 3);
    assert!(s.app.gallery.folders().is_empty());
    s.settle();
    s.draw("subfolders all");
    s.click(Id::Subfolders);
    s.wait(|a| a.gallery.loaded);
    assert_eq!(s.app.gallery.place, Place::Folder(folder.0.clone()));
    assert_eq!(s.app.gallery.files().len(), PICTURES);
    s.click(Id::Subfolders);
    s.wait(|a| a.gallery.loaded);
    s.settle();

    // "picture 07", 17, 27, 37, 47 and the one inside.
    s.click(Id::Search);
    s.app.type_text("7");
    s.wait(|a| a.gallery.files().len() == 6 && a.gallery.folders().is_empty());
    s.app.type_text(" pic");
    s.wait(|a| a.gallery.files().len() == 5);
    s.settle();
    s.draw("search");
    // The strip has what was found, and the way back leads there.
    s.app.act(Action::First);
    s.app.act(Action::Open);
    assert_eq!(s.app.files.len(), 5);
    s.app.act(Action::Gallery);
    assert_eq!((s.app.gallery.files().len(), s.app.search.text()), (5, "7 pic"));
    s.click(Id::SearchClear);
    s.wait(|a| a.gallery.files().len() == PICTURES + 1);
    s.app.type_text("nothing like that");
    s.wait(|a| a.gallery.is_empty());
    s.settle();
    s.draw("search without result");

    // Another folder starts without a search, but with as many subfolders.
    s.click(Id::SearchClear);
    s.wait(|a| !a.gallery.is_empty());
    s.app.act(Action::First);
    s.settle();
    let (x, y) = s.app.gallery.folder(0).center();
    s.app.type_text("7");
    s.app.on_mouse_move(x, y);
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    s.wait(|a| a.gallery.loaded);
    assert_eq!(s.app.gallery.place, Place::Near(deep));
    assert_eq!((s.app.gallery.files().len(), s.app.search.text()), (2, ""));
    s.app.type_text("7");
    assert_eq!(s.app.search.text(), "", "nothing is typed any more");
}

#[test]
fn gifs_move_in_the_gallery() {
    let folder = Folder::new("gif");
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    std::fs::copy("testdata/blink.gif", folder.0.join("a.gif")).unwrap();
    s.app.act(Action::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.app.act(Action::SortBy(Sort::Name));
    s.app.act(Action::Descending(false));
    s.wait(|a| a.gallery.files()[0].path.ends_with("a.gif"));
    s.app.act(Action::First);
    s.settle();
    let point = s.app.gallery.cell(0);
    let point = (point.right() - 8.0, point.y + 8.0);
    let mut seen = std::collections::HashSet::new();
    let begun = Instant::now();
    while seen.len() < 3 {
        assert!(begun.elapsed() < Duration::from_secs(10), "only {seen:?}");
        s.app.on_loaded();
        s.app.on_timer(crate::app::Timer::Moving);
        let [b, g, r, _] = at(&s.draw("gif"), point);
        // Which of the three colours is the strongest.
        seen.insert((r > g && r > b, g > r && g > b));
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn wheel_and_side_buttons() {
    let folder = Folder::new("wheel");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    let (x, y) = s.app.layout.canvas.center();
    s.app.on_wheel(x, y, -1.0, false, true);
    assert_eq!(s.app.index(), Some(4), "Ctrl leafs");
    s.wait(|a| a.picture().is_some());
    s.app.on_wheel(x, y, 1.0, false, false);
    assert!(s.app.index() == Some(4) && !s.app.view.fit, "without, it zooms");

    s.app.act(Action::Settings);
    s.settle();
    s.click(Id::Wheel);
    s.draw("wheel switch");
    assert!(s.app.settings().wheel_leafs);
    // A touchpad needs several messages for one step.
    s.app.on_wheel(x, y, 0.5, false, false);
    assert_eq!(s.app.index(), Some(4));
    s.app.on_wheel(x, y, 0.6, false, false);
    assert_eq!(s.app.index(), Some(3));
}

#[test]
fn video_plays() {
    play_video(Kind::Software);
}

#[test]
fn video_plays_on_the_graphics_card() {
    play_video(Kind::Hardware);
}

/// The menu of a thumbnail: which one it belongs to, and what it does.
#[test]
fn thumbnails_have_a_menu() {
    let folder = Folder::new("right");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    let choose = |s: &mut Scene, deed: Deed| {
        let menu = s.app.menu.as_ref().expect("no menu");
        let i = menu.items.iter().position(|i| i.action == Action::On(deed)).unwrap();
        let (x, y) = menu.row(i).center();
        s.app.effects.clear();
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_up(x, y);
        std::mem::take(&mut s.app.effects)
    };
    let film = s.app.layout.film.unwrap();
    let (x, y) = crate::ui::film_cell(film, s.app.film_scroll, 5).center();
    let other = s.app.files[5].path.clone();
    s.app.on_right_click(x, y);
    s.settle();
    assert_eq!(s.app.film_target(), Some(5));
    s.draw("right film");
    let done = choose(&mut s, Deed::Reveal);
    assert!(done.iter().any(|e| matches!(e, Effect::Reveal(p) if *p == other)));
    s.app.on_right_click(x, y);
    let done = choose(&mut s, Deed::CopyPath);
    let quoted = format!("\"{}\"", other.display());
    assert!(done.iter().any(|e| matches!(e, Effect::CopyText(t, _) if *t == quoted)));
    s.app.on_right_click(x, y);
    let done = choose(&mut s, Deed::Delete);
    assert!(done.iter().any(|e| matches!(e, Effect::Recycle(p) if *p == other)));
    // The picture on screen is another one, and stays.
    s.app.on_deleted(&other);
    assert_eq!((s.app.files.len(), s.app.current.clone()), (PICTURES - 1, Some(folder.file(3))));
    let (x, y) = s.app.layout.canvas.center();
    s.app.on_right_click(x, y);
    assert!(s.app.menu.is_none());

    s.app.act(Action::Gallery);
    s.wait(|a| !a.gallery.files().is_empty());
    s.settle();
    let n = s.app.gallery.files().len();
    let canvas = s.app.layout.canvas;
    let inside = |i: &usize| {
        let c = s.app.gallery.cell(*i).center();
        canvas.contains(c.0, c.1)
    };
    let i = s.app.gallery.visible(s.app.gallery.scroll).find(inside).unwrap();
    let (x, y) = s.app.gallery.cell(i).center();
    let path = s.app.gallery.files()[i].path.clone();
    s.app.on_right_click(x, y);
    s.draw("right gallery");
    choose(&mut s, Deed::Delete);
    s.app.on_deleted(&path);
    assert_eq!(s.app.gallery.files().len(), n - 1);
    s.settle();
    s.draw("notice gallery");
}

fn play_video(kind: Kind) {
    let folder = Folder::new(&format!("video-{kind:?}"));
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    let clip = folder.0.join("clip.mp4");
    let source = std::env::var_os("MITE_CLIP").unwrap_or("testdata/clip.mp4".into());
    std::fs::copy(source, &clip).unwrap();
    let mut device = None;
    if kind == Kind::Hardware {
        let Ok(d) = gfx::create_device(kind) else { return eprintln!("no graphics card here") };
        s.app.set_renderer(Gfx::new(kind, &d, crate::fonts().unwrap()).unwrap());
        device = Some(d);
    }
    s.app.allow_video();
    s.app.open(clip.clone());
    s.wait(|a| a.files.len() == PICTURES + 1);
    s.settle();
    s.draw("video poster");
    let player = match crate::video::Player::new(Default::default(), &clip, device.clone(), true) {
        Ok(p) => p,
        // Some editions of Windows, and servers, come without media functions.
        Err(e) => return eprintln!("no video here: {e}"),
    };
    s.app.set_silent();
    s.app.on_player(clip.clone(), Ok(player));
    let begun = Instant::now();
    while s.app.video.as_ref().is_some_and(|v| v.time() < 0.4) {
        assert!(begun.elapsed() < Duration::from_secs(10), "does not play");
        s.app.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.app.error(), None);
    assert!(s.app.picture().is_some() && s.app.layout.rect(Id::VideoBar).is_some());
    let v = s.app.video.as_ref().unwrap();
    assert!(v.is_playing() && (2.5..3.5).contains(&v.duration()));

    s.app.act(Action::PlayPause);
    let frame = |s: &mut Scene, t: f64| {
        s.app.video.as_mut().unwrap().seek(t);
        s.settle();
        s.draw(&format!("video {kind:?} at {t}"))
    };
    // The icon of the sound goes with how loud it is.
    for (n, volume) in [0.2, 0.5, 0.9].into_iter().enumerate() {
        (s.app.volume, s.app.muted) = (volume, false);
        s.draw(&format!("video volume {n}"));
    }
    s.app.set_silent();
    let (a, b) = (frame(&mut s, 0.5), frame(&mut s, 2.0));
    assert!(a.data != b.data, "seeking shows another frame");
    let rect = s.app.view.image_rect(&s.app.stage().unwrap());
    assert_eq!(at(&b, (rect.x + 40.0, rect.y + 40.0))[3], 255);

    // The controls go when the pointer rests, even on them, or leaves the video.
    for bars in [Bars::Islands, Bars::Floating] {
        s.app.act(Action::Bars(bars));
        s.settle();
        let away = |s: &mut Scene| s.app.on_timer(Timer::Controls);
        let rect = s.app.view.image_rect(&s.app.stage().unwrap());
        let (x, y) = rect.center();
        s.app.on_mouse_move(x, y);
        assert!(s.app.video_controls());
        s.app.notify("C:\\clip.mp4");
        s.draw(&format!("controls {bars:?}"));
        s.app.toast = None;
        away(&mut s);
        assert!(!s.app.video_controls() && !s.app.tray_visible());
        s.hover(Id::Mute);
        assert!(s.app.video_controls());
        away(&mut s);
        assert!(!s.app.video_controls());
        // The first click only brings them back.
        let (mx, my) = s.app.layout.rect(Id::Mute).unwrap().center();
        let muted = s.app.muted;
        s.app.on_mouse_down(mx, my);
        s.app.on_mouse_up(mx, my);
        assert!(s.app.muted == muted && s.app.video_controls());
        s.app.effects.clear();
        s.app.on_mouse_move(rect.x - 60.0, y);
        let soon =
            |e: &Effect| matches!(e, Effect::SetTimer(Timer::Controls, d) if d.as_millis() < 500);
        assert!(s.app.effects.iter().any(soon));
        away(&mut s);
        s.app.on_mouse_move(rect.x - 61.0, y);
        assert!(!s.app.video_controls());
    }
    s.app.on_mouse_move(rect.x + 90.0, rect.y + 90.0);
    s.app.act(Action::TrayToggle);
    s.settle();
    assert!(s.app.layout.rect(Id::VideoBar).is_none() && s.app.tray_visible());
    s.draw("controls away");
    s.app.act(Action::TrayToggle);
    s.app.act(Action::Bars(Bars::Islands));

    // Back from its neighbour, it is there with the very next frame.
    let shown = |a: &App| a.picture().is_some() && a.blend() == 1.0;
    s.app.act(Action::Go(1));
    assert!(s.app.video.is_none());
    s.app.act(Action::Go(-1));
    assert!(s.app.video.as_ref().is_some_and(|v| v.is_playing()));
    let begun = Instant::now();
    while !shown(&s.app) {
        assert!(begun.elapsed() < Duration::from_secs(5), "does not come back");
        s.app.step();
    }
    eprintln!("back after {:?}", begun.elapsed());

    // The same for one that is only prepared while something else is shown.
    s.app.act(Action::Go(1));
    s.app.forget_prepared();
    s.app.effects.clear();
    s.app.on_timer(Timer::Prepare);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::Prepare(p) if *p == clip)));
    let made = crate::video::Player::new(Default::default(), &clip, device.clone(), false);
    s.app.on_prepared(clip.clone(), made);
    // Time to look at the picture beside it.
    std::thread::sleep(Duration::from_millis(500));
    s.app.act(Action::Go(-1));
    s.app.step();
    assert!(shown(&s.app), "there was a gap");
    assert!(s.app.video.as_ref().unwrap().time() < 0.2);

    // Losing the player it waits for, it asks for another.
    s.app.act(Action::Go(1));
    s.app.forget_prepared();
    s.app.on_timer(Timer::Prepare);
    s.app.act(Action::Go(-1));
    s.app.effects.clear();
    s.app.on_timer(Timer::Play);
    assert!(!s.app.effects.iter().any(|e| matches!(e, Effect::Play(_))));
    s.app.forget_prepared();
    s.app.on_timer(Timer::Play);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::Play(p) if *p == clip)));
    let made = crate::video::Player::new(Default::default(), &clip, device, true);
    s.app.on_player(clip.clone(), made);

    // Letting go of the file, so that it can be deleted.
    s.app.effects.clear();
    s.app.act(Action::Delete);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::Recycle(_))));
    let begun = Instant::now();
    while std::fs::remove_file(&clip).is_err() {
        assert!(begun.elapsed() < Duration::from_secs(5), "the file stays open");
        std::thread::sleep(Duration::from_millis(5));
    }
    eprintln!("released after {:?}", begun.elapsed());
}

#[test]
fn programs_menu() {
    let folder = Folder::new("programs");
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(3), dark, Backdrop::Mica);
        s.app.act(Action::ZoomTo(4.0));
        s.app.show_handlers(crate::shell::handlers(Path::new("x.png")));
        s.settle();
        s.draw(if dark { "programs dark" } else { "programs light" });
    }
}

#[test]
fn dark_pictures_stand_out() {
    let folder = Folder::new("night");
    // Screenshots of dark programs, among others.
    for n in (0..PICTURES).filter(|n| n % 10 < 7) {
        let grey = [0x1c, 0x1c, 0x1c, 0xff];
        let p = Pixels { w: 900, h: 500, data: grey.repeat(900 * 500) };
        std::fs::write(folder.file(n), bmp(&p)).unwrap();
    }
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.app.act(Action::SortBy(Sort::Name));
    s.app.act(Action::Descending(false));
    s.wait(|a| a.gallery.files()[0].path.ends_with("picture 00.bmp"));
    s.app.act(Action::First);
    s.settle();
    // The pointer on a bright one, and a small group with nothing around it.
    let (x, y) = s.app.gallery.cell(7).center();
    s.app.on_mouse_move(x, y);
    s.settle();
    let shot = s.draw("dark pictures");
    // Lighter than the window between the dark ones, darker beside the others.
    let beside = |i: usize| {
        let r = s.app.gallery.cell(i);
        at(&shot, (r.right() + 4.0, r.center().1))
    };
    let [dark, bright] = [beside(0), beside(7)];
    assert!(dark[0] > 15 && dark[0] + 8 > dark[3], "{dark:?} is not light");
    assert!(bright[3] > 40 && bright[0] < bright[3] / 2, "{bright:?} is not dark");
    // Around the one under the pointer there is a ring, with a gap.
    let r = s.app.gallery.cell(7);
    assert!(at(&shot, (r.x - 3.0, y))[3] > 180 && at(&shot, (r.x - 1.0, y))[3] < 150);

    s.app.act(Action::Shades);
    let (x, y) = (r.right() + 4.0, r.center().1);
    s.app.on_mouse_move(5.0, 5.0);
    s.settle();
    assert_eq!(at(&s.draw("without shades"), (x, y))[3], 0);
    s.app.act(Action::Shades);
    s.app.act(Action::Search);
    s.app.type_text("picture 00");
    s.wait(|a| a.gallery.files().len() == 1);
    s.app.act(Action::SortBy(Sort::Modified));
    s.settle();
    s.draw("a lonely dark one");
}

#[test]
fn paths_are_typed() {
    let folder = Folder::new("path");
    let inner = folder.0.join("Trip 7");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::create_dir_all(folder.0.join("Other")).unwrap();
    std::fs::copy(folder.file(7), inner.join("inside.bmp")).unwrap();
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);

    // A click on the folder one is in opens the field and offers the usual ones.
    s.click(Id::Crumb(s.app.crumbs.len() as u8 - 1));
    assert!(s.app.path.active && s.app.path.all);
    assert_eq!(s.app.path.text(), folder.0.display().to_string());
    assert!(s.app.menu.as_ref().is_some_and(|m| m.items.len() > 1));
    s.draw("path offers");

    // Typing goes on inside, and Tab completes.
    let labels = |a: &App| -> Vec<String> {
        a.menu.iter().flat_map(|m| m.items.iter().map(|i| i.label.clone())).collect()
    };
    s.app.type_text(&format!("{}\\", folder.0.display()));
    s.wait(|a| labels(a) == ["Other", "Trip 7"]);
    s.app.type_text("tr");
    assert_eq!(labels(&s.app), ["Trip 7"]);
    s.settle();
    s.draw("path typed");
    s.app.complete_path();
    assert_eq!(s.app.path.text(), format!("{}\\", inner.display()));
    s.app.type_text("nothing");
    s.app.enter_path();
    assert!(s.app.path.active && s.app.toast.is_some(), "stays for another try");

    // As copied in File Explorer.
    s.app.edit_text(crate::field::Edit::SelectAll);
    s.app.type_text(&format!("\"{}\"", inner.display()));
    s.app.enter_path();
    assert!(!s.app.path.active && s.app.menu.is_none());
    s.wait(|a| a.gallery.loaded);
    assert_eq!(s.app.gallery.place, Place::Folder(inner.clone()));
    assert_eq!(s.app.settings().recent, std::slice::from_ref(&inner));

    // Now it is the first one offered; a click elsewhere puts the path back.
    s.app.act(Action::EditPath);
    assert_eq!(labels(&s.app)[0], "Trip 7");
    let (x, y) = s.app.layout.canvas.center();
    s.app.on_mouse_down(x, y + 250.0);
    s.app.on_mouse_up(x, y + 250.0);
    assert!(!s.app.path.active && s.app.menu.is_none());
    assert!(s.app.layout.rect(Id::Crumb(0)).is_some());

    // The folders everybody has go by the names people know.
    let pictures = &crate::shell::usual_folders()[0];
    let label = pictures.as_ref().map(|dir| s.app.folder_label(dir).0);
    assert!(label.is_none_or(|l| l == s.app.s.pictures));
}
