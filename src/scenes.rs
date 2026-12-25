//! Drives the whole application without a window: real files, real decoding,
//! real drawing, in software and into memory.
//!
//! With `MITE_SHOTS=<folder>` every scene is also written there as a
//! picture, which is the quickest way to look at a change to the interface.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

use crate::app::{Action, App, Deed, Does, Effect, ICONS_BY, MenuItem, Panel, TextScan, Timer};
use crate::cast::Device;
use crate::catalog::{Group, Place, Sort};
use crate::decode::{self, Pixels};
use crate::export::Format;
use crate::field::Edit;
use crate::gfx::{self, Gfx, Kind};
use crate::loader::Loader;
use crate::paint::Theme;
use crate::search::Engine;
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
        Self::with(file, dark, backdrop, PICTURES)
    }

    fn new_with(file: &Path, dark: bool, files: usize) -> Self {
        Self::with(file, dark, Backdrop::Mica, files)
    }

    fn with(file: &Path, dark: bool, backdrop: Backdrop, files: usize) -> Self {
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
        scene.wait(|a| a.picture().is_some() && a.files.len() == files);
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
    s.app.on_wheel(s.app.layout.settings.unwrap().center().0, 300.0, -99.0, false, false);
    s.click(Id::Credit);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::OpenLink(u) if u == ICONS_BY)));
    // The default volume follows the pointer.
    let row = crate::ui::volume_track(s.app.layout.rect(Id::DefaultVolume).unwrap());
    s.app.on_mouse_down(row.x + row.w * 0.25, row.center().1);
    s.app.on_mouse_up(row.x + row.w * 0.25, row.center().1);
    assert!((s.app.settings().volume - 0.25).abs() < 0.01);
    s.draw("settings below");
    s.app.on_wheel(row.x, 300.0, 99.0, false, false);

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
fn folders_can_be_excluded() {
    let folder = Folder::new("excluded");
    let (own, trip) = (folder.0.join("Own"), folder.0.join("Trip"));
    for (n, dir) in [&own, &trip].into_iter().enumerate() {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::copy(folder.file(n), dir.join("inside.bmp")).unwrap();
    }
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.app.act(Action::First);
    s.settle();
    // They are sorted like the pictures: the one that was made last comes first.
    assert_eq!(s.app.gallery.folders(), [trip.clone(), own.clone()]);
    s.app.act(Action::SortBy(Sort::Name));
    s.wait(|a| a.gallery.folders()[0] == own);
    s.settle();

    let (x, y) = s.app.gallery.folder(0).center();
    s.app.on_right_click(x, y);
    s.draw("right folder");
    let menu = s.app.menu.as_ref().unwrap();
    let hide = menu.items.iter().position(|i| i.action == Action::On(Deed::Hide)).unwrap();
    let (x, y) = menu.row(hide).center();
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::SaveSettings)));
    s.wait(|a| a.gallery.folders() == std::slice::from_ref(&trip));
    s.app.toast = None;
    s.app.act(Action::Settings);
    s.settle();
    s.app.settings_scroll = 9999.0;
    s.app.relayout();
    s.draw("excluded");
    assert_eq!(s.app.gallery.list.hidden, 1);
    // Neither further down, nor in what is remembered of it.
    s.app.open_gallery(Place::Tree(folder.0.clone()));
    s.wait(|a| a.gallery.loaded);
    assert_eq!(s.app.counts, (PICTURES + 1, 0, 1));
    assert_eq!(s.app.settings().excluded, std::slice::from_ref(&own));

    // Going there still shows it, and one may change one's mind.
    s.app.open_gallery(Place::Folder(own.clone()));
    s.wait(|a| a.gallery.loaded);
    assert_eq!(s.app.gallery.files().len(), 1);
    s.app.open_gallery(Place::Folder(folder.0.clone()));
    s.wait(|a| a.gallery.loaded);
    s.click(Id::Include(0));
    s.wait(|a| a.gallery.folders().len() == 2);
    assert!(s.app.excluded.is_empty());
}

#[test]
fn filmstrip_shows_whole_pictures() {
    let folder = Folder::new("film-river");
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    let film = s.app.layout.film.unwrap();
    let ratio = |s: &Scene, i| {
        let r = s.app.strip.cell(film, 0.0, i);
        r.w / r.h
    };
    // 900 x 600, 600 x 900, and one that is cut off.
    assert!((ratio(&s, 0) - 1.5).abs() < 0.01 && (ratio(&s, 1) - 2.0 / 3.0).abs() < 0.01);
    assert!((ratio(&s, 3) - 2.0).abs() < 0.01);
    s.wait(|a| a.files.len() == PICTURES);
    let cell = s.app.strip.cell(film, s.app.film_scroll, WHITE);
    assert!((cell.center().0 - film.center().0).abs() < 1.0);
    s.draw("film river");
    // As the gallery does it.
    s.app.look.river = false;
    s.app.relayout();
    assert_eq!(ratio(&s, 0), ratio(&s, 1));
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
    let (x, y) = s.app.strip.cell(film, s.app.film_scroll, 5).center();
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
    assert!(done.iter().any(|e| matches!(e, Effect::Recycle(p) if *p == [other.clone()])));
    // The picture on screen is another one, and stays.
    s.app.on_deleted(&other);
    assert_eq!((s.app.files.len(), s.app.current.clone()), (PICTURES - 1, Some(folder.file(3))));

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

    // The frame that is handed to text recognition is the one on screen.
    let v = s.app.video.as_ref().unwrap();
    let copy = v.frame().unwrap();
    assert!(copy.data.len() == (copy.w * copy.h * 4) as usize && copy.w > 0);
    // Not in the middle, where a sign may lie on it.
    let middle = at(&b, (rect.x + rect.w / 4.0, rect.y + rect.h / 4.0));
    let i = ((copy.h / 4 * copy.w + copy.w / 4) * 4) as usize;
    for c in 0..3 {
        assert!(copy.data[i + c].abs_diff(middle[c]) < 24, "{:?} {middle:?}", &copy.data[i..i + 4]);
    }
    s.app.act(Action::PlayPause);
    s.app.act(Action::Ocr);
    assert!(!s.app.video.as_ref().unwrap().is_playing(), "reading pauses");
    s.wait(|a| !matches!(a.text, TextScan::Running));
    s.settle();
    s.draw(&format!("video text {kind:?}"));
    s.app.act(Action::Skip(1.0));
    assert!(matches!(s.app.text, TextScan::None) && s.app.panel.is_none());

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

    // Its volume is its own from now on, another video begins with the usual one.
    s.app.volume = s.app.default_volume;
    s.app.act(Action::Louder(-0.3));
    let own = s.app.volume;
    s.app.set_silent();
    assert_eq!(s.app.settings().volumes, [(clip.clone(), own)]);
    assert_eq!(s.app.settings().volume, Settings::default().volume);
    s.app.volume = 0.9;

    // Back from its neighbour, it is there with the very next frame.
    let shown = |a: &App| a.picture().is_some() && a.blend() == 1.0;
    s.app.act(Action::Go(1));
    assert!(s.app.video.is_none());
    s.app.act(Action::Go(-1));
    assert!(s.app.video.as_ref().is_some_and(|v| v.is_playing()));
    assert_eq!(s.app.volume, own);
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
    let made = crate::video::Player::new(Default::default(), &clip, device.clone(), true);
    s.app.on_player(clip.clone(), made);

    // If videos do not start at once, the first frame is there and waits.
    s.app.act(Action::Autoplay);
    s.app.act(Action::Go(1));
    s.app.forget_prepared();
    s.app.act(Action::Go(-1));
    let made = crate::video::Player::new(Default::default(), &clip, device, false);
    s.app.on_player(clip.clone(), made);
    let begun = Instant::now();
    while !shown(&s.app) {
        assert!(begun.elapsed() < Duration::from_secs(5), "no first frame");
        s.app.step();
    }
    s.settle();
    assert!(s.app.waits_for_start());
    let (x, y) = s.app.layout.canvas.center();
    s.app.on_mouse_move(x, y);
    s.draw(&format!("video waits {kind:?}"));
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    assert!(s.app.video.as_ref().unwrap().is_playing() && !s.app.waits_for_start());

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

/// Picking files with Ctrl, and dragging them to other programs.
#[test]
fn several_files() {
    let folder = Folder::new("several");
    with_dates(&folder);
    let mut s = Scene::new_with(&folder.file(3), true, PICTURES + 1);
    let drag_from = |s: &mut Scene, (x, y): (f32, f32)| {
        s.app.effects.clear();
        s.app.on_mouse_move(x, y);
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_move(x + 3.0, y);
        assert!(!s.app.effects.iter().any(|e| matches!(e, Effect::DragOut(_))), "too soon");
        s.app.on_mouse_move(x + 30.0, y);
        s.app.on_mouse_up(x + 30.0, y);
        std::mem::take(&mut s.app.effects).into_iter().find_map(|e| match e {
            Effect::DragOut(files) => Some(files),
            _ => None,
        })
    };
    // From the picture, but not from what is beside it, nor when it can be moved.
    let shown = s.app.view.image_rect(&s.app.stage().unwrap());
    assert_eq!(drag_from(&mut s, shown.center()), Some(vec![folder.file(3)]));
    assert_eq!(drag_from(&mut s, (shown.x - 12.0, shown.center().1)), None);
    s.app.open(folder.file(3));
    s.wait(|a| a.picture().is_some() && a.files.len() == PICTURES + 1);
    s.settle();
    s.app.act(Action::ZoomTo(4.0));
    s.settle();
    assert_eq!(drag_from(&mut s, shown.center()), None);
    s.app.act(Action::Fit);
    s.settle();
    let film = s.app.layout.film.unwrap();
    let cell = s.app.strip.cell(film, s.app.film_scroll, 5).center();
    let other = s.app.files[5].path.clone();
    assert_eq!(drag_from(&mut s, cell), Some(vec![other]));
    assert_eq!(s.app.current, Some(folder.file(3)), "dragging does not open");
    s.app.on_mouse_move(cell.0, cell.1);
    s.settle();
    assert!(s.app.lit(5) > 0.9);
    s.draw("film lit");

    s.app.act(Action::Gallery);
    s.wait(|a| !a.gallery.files().is_empty());
    s.settle();
    let canvas = s.app.layout.canvas;
    let seen: Vec<usize> = s.app.gallery.visible(s.app.gallery.scroll).collect();
    let place = |s: &Scene, i: usize| s.app.gallery.cell(i).center();
    let seen: Vec<usize> =
        seen.into_iter().filter(|i| canvas.contains(place(&s, *i).0, place(&s, *i).1)).collect();
    let path = |s: &Scene, i: usize| s.app.gallery.files()[i].path.clone();
    let pick = |s: &mut Scene, i: usize| {
        let (x, y) = place(s, i);
        s.app.on_mouse_move(x, y);
        s.app.ctrl = true;
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_up(x, y);
        s.app.ctrl = false;
    };
    for i in [seen[3], seen[0], seen[1], seen[3]] {
        pick(&mut s, i);
    }
    s.settle();
    s.draw("several chosen");
    let two = vec![path(&s, seen[0]), path(&s, seen[1])];
    assert!(s.app.browsing && s.app.chosen_count() == 2);
    // One of them brings the others along; one that is not picked goes alone.
    let at = place(&s, seen[1]);
    assert_eq!(drag_from(&mut s, at), Some(two.clone()));
    let at = place(&s, seen[2]);
    assert_eq!(drag_from(&mut s, at), Some(vec![path(&s, seen[2])]));
    s.app.act(Action::Copy);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::CopyFiles(f, None) if *f == two)));
    let (x, y) = place(&s, seen[0]);
    s.app.on_right_click(x, y);
    s.settle();
    s.draw("several menu");
    s.app.act(Action::Escape);
    s.app.effects.clear();
    let recycles = |s: &Scene, files: &[PathBuf]| {
        s.app.effects.iter().any(|e| matches!(e, Effect::Recycle(f) if f == files))
    };
    // Several are asked about, until one does not want that any more.
    s.app.act(Action::Delete);
    assert!(s.app.question.is_some() && !recycles(&s, &two));
    s.hover(Id::NotAgain);
    s.draw("question");
    s.app.on_mouse_move(5.0, 300.0);
    s.app.on_mouse_down(5.0, 300.0);
    s.app.on_mouse_up(5.0, 300.0);
    assert!(s.app.question.is_none() && !recycles(&s, &two) && s.app.chosen_count() == 2);
    s.app.act(Action::Delete);
    s.click(Id::NotAgain);
    s.draw("question ticked");
    s.click(Id::Yes);
    assert!(s.app.question.is_none() && recycles(&s, &two) && !s.app.ask_delete);
    s.app.effects.clear();
    s.app.act(Action::Delete);
    assert!(recycles(&s, &two));
    s.app.act(Action::AskDelete);

    // Undoing goes back step by step.
    s.app.act(Action::Undo);
    assert!(has_toast(&s, s.app.s.nothing_deleted));
    let gone = |n: usize| crate::shell::Recycled { from: two[n].clone(), now: "x".into() };
    s.app.on_recycled(vec![gone(0)]);
    s.app.on_recycled(vec![gone(1)]);
    s.app.act(Action::Undo);
    let restores = |e: &Effect| matches!(e, Effect::Restore(f) if *f == [gone(1)]);
    assert!(s.app.effects.iter().any(restores));
    s.app.on_restored(&two[1..]);
    assert!(has_toast(&s, s.app.s.restored));
    s.app.toast = None;
    s.app.on_deleted(&two[0]);
    assert_eq!(s.app.chosen_count(), 1);
    s.app.act(Action::Escape);
    assert!(s.app.chosen_count() == 0 && s.app.browsing);

    // The timeline follows the pointer while a menu is open, too.
    s.app.act(Action::SortMenu);
    s.settle();
    assert!(s.app.menu.is_some());
    {
        let line = s.app.layout.rect(Id::Timeline).unwrap();
        for y in [line.y + 60.0, line.y + 160.0] {
            s.app.on_mouse_move(line.center().0, y);
            assert!(s.app.dirty && s.app.hover == Some(Id::Timeline));
            s.settle();
            s.app.dirty = false;
        }
    }
}

#[test]
fn filmstrip_can_be_zoomed() {
    let folder = Folder::new("film-zoom");
    let mut s = Scene::new(&folder.file(25), true, Backdrop::Mica);
    let film = s.app.layout.film.unwrap();
    let place = |s: &Scene, i| s.app.strip.cell(s.app.layout.film.unwrap(), s.app.film_scroll, i);
    let i = s.app.strip.visible(film, s.app.film_scroll).start + 3;
    let (x, y) = place(&s, i).center();
    let mut last = film.h;
    for _ in 0..3 {
        s.app.on_wheel(x, y, 1.0, false, true);
        let h = s.app.layout.film.unwrap().h;
        assert!(h > last + 5.0 && (place(&s, i).center().0 - x).abs() < 1.0);
        last = h;
    }
    s.settle();
    s.draw("film zoomed");
    assert_eq!(s.app.current, Some(folder.file(25)));
    let kept = s.app.settings().film_h;
    for (ticks, share) in [(50.0, 0.32), (-50.0, 0.1)] {
        s.app.on_wheel(x, s.app.layout.film.unwrap().center().1, ticks, false, true);
        assert!(s.app.layout.film.unwrap().h < 820.0 * share);
    }
    assert!(kept > 100.0 && s.app.settings().film_h == 52.0);
    // Without the key, the wheel scrolls as before.
    let before = s.app.film_room().0;
    s.app.on_wheel(x, s.app.layout.film.unwrap().center().1, -2.0, false, false);
    s.settle();
    assert!(s.app.film_room().0 > before + 100.0);
}

#[test]
fn picture_has_a_menu() {
    let folder = Folder::new("picture-menu");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    let center = s.app.layout.canvas.center();
    s.app.on_right_click(center.0, center.1);
    let menu = s.app.menu.as_ref().unwrap();
    let top: Vec<Action> = menu.items[..menu.buttons].iter().map(|i| i.action).collect();
    assert_eq!(top, [Action::Edit, Action::Copy, Action::CopyPath, Action::Delete]);
    let rows: Vec<Rect> = (0..menu.items.len()).map(|i| menu.row(i)).collect();
    assert!(rows[..4].iter().all(|r| r.y == rows[0].y) && rows[4].y >= rows[0].bottom());
    assert!(rows.iter().all(|r| r.meet(menu.rect) == *r));
    let (x, y) = rows[2].center();
    s.app.on_mouse_move(x, y);
    s.app.on_timer(Timer::Tip);
    s.draw("picture menu");
    s.app.effects.clear();
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    assert!(s.app.menu.is_none());
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::CopyText(..))));

    // The programs are listed beside the menu, not at the button.
    s.app.on_right_click(center.0, center.1);
    let menu = s.app.menu.as_ref().unwrap();
    let edge = menu.rect.right();
    let i = menu.items.iter().position(|i| i.action == Action::OpenWithMenu).unwrap();
    let (x, y) = menu.row(i).center();
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    s.app.show_handlers(Vec::new());
    let menu = s.app.menu.as_ref().unwrap();
    assert!((menu.rect.x - edge).abs() < 10.0 && menu.parent.is_some());
}

#[test]
fn saving_in_another_format() {
    let folder = Folder::new("saving");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    s.app.act(Action::Rotate(1));
    s.app.act(Action::SaveAs);
    let done = |a: &App| a.export.as_ref().is_some_and(|e| e.is_ready());
    s.wait(done);
    s.settle();
    s.draw("save bmp");
    let e = s.app.export.as_ref().unwrap();
    assert_eq!((e.from, e.format, e.replaces()), ((500, 1200), Format::Bmp, true));
    s.click(Id::Format(Format::Jpeg));
    s.wait(done);
    let size = |s: &Scene| s.app.export.as_ref().unwrap().made.as_ref().unwrap().bytes();
    let good = size(&s);
    s.settle();
    s.draw("save jpeg");
    let bar = s.app.layout.rect(Id::Quality).unwrap();
    s.app.on_mouse_down(bar.center().0, bar.center().1);
    s.app.on_mouse_move(bar.x + 20.0, bar.center().1);
    s.app.on_mouse_up(bar.x + 20.0, bar.center().1);
    s.wait(done);
    assert!(size(&s) < good, "{} {good}", size(&s));
    assert!(!s.app.export.as_ref().unwrap().replaces());

    // Typing one side changes the other; nonsense is ignored.
    s.click(Id::Side(0));
    for c in ["2", "x", "5", "0"] {
        s.app.type_text(c);
    }
    let e = s.app.export.as_ref().unwrap();
    assert_eq!((e.size, e.sides[1].text()), ((250, 600), "600"));
    s.draw("save typing");
    s.app.next_side();
    s.app.edit_text(Edit::Delete);
    s.app.act(Action::Go(1));
    assert_eq!(s.app.current, Some(folder.file(3)), "nothing else reacts");
    s.click(Id::Percent(75));
    let e = s.app.export.as_ref().unwrap();
    assert_eq!((e.size, e.typing()), ((375, 900), false));
    assert_eq!((e.sides[0].text(), e.sides[1].text()), ("375", "900"));

    // Saving waits until everything is finished.
    let save = |s: &mut Scene| {
        for _ in 0..5000 {
            s.app.on_loaded();
            let found = s.app.effects.iter().position(|e| matches!(e, Effect::Save(_)));
            if let Some(i) = found {
                let Effect::Save(save) = s.app.effects.remove(i) else { unreachable!() };
                return save;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("nothing to save");
    };
    s.click(Id::Save);
    let first = save(&mut s);
    assert!(!first.replace);
    let to = crate::shell::save(Default::default(), &first).unwrap().unwrap();
    assert_eq!(to, folder.0.join("picture 03.jpg"));
    s.app.on_saved(first.path, Some(to.clone()));
    assert!(s.app.export.is_none() && s.app.toast.is_some());
    s.wait(|a| a.files.len() == PICTURES + 1);
    assert_eq!(s.app.current, Some(folder.file(3)));

    // The same format again, as a copy, under a name that is free.
    s.app.open(to.clone());
    s.wait(|a| a.picture().is_some() && a.files.len() == PICTURES + 1);
    s.settle();
    assert_eq!(s.app.shown_size(), Some((375, 900)));
    s.app.act(Action::Resize);
    assert!(s.app.typing());
    s.wait(done);
    s.click(Id::SaveMenu);
    s.draw("save menu");
    let (x, y) = s.app.menu.as_ref().unwrap().row(0).center();
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    let second = save(&mut s);
    assert!(!second.replace);
    let copy = crate::shell::save(Default::default(), &second).unwrap().unwrap();
    assert_eq!(copy, folder.0.join("picture 03 (2).jpg"));
    s.app.on_saved(second.path, Some(copy));
    // And in place of the original.
    s.app.act(Action::Rotate(1));
    s.app.act(Action::Resize);
    s.click(Id::Save);
    let third = save(&mut s);
    assert!(third.replace);
    s.app.on_saved(third.path.clone(), None);
    assert!(s.app.export.is_some(), "still there if it did not work");
    std::fs::write(&third.path, &*third.data).unwrap();
    s.app.on_saved(third.path.clone(), Some(third.path));
    s.wait(|a| a.picture().is_some());
    assert_eq!(s.app.shown_size(), Some((900, 375)), "not turned twice");

    s.app.size = (580, 420);
    s.app.theme.dark = false;
    s.app.relayout();
    s.app.act(Action::SaveAs);
    s.wait(done);
    s.settle();
    s.draw("save small light");
    // A click beside the window closes it.
    s.app.on_mouse_down(8.0, 200.0);
    s.app.on_mouse_up(8.0, 200.0);
    assert!(s.app.export.is_none());
}

/// Not run with the others: shows what is on this computer.
#[test]
#[ignore]
fn own_folders() {
    let folder = Folder::new("own");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    let own = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
    for (name, place) in [("own home", Place::Home), ("own folder", Place::Folder(own))] {
        s.app.open_gallery(place);
        s.wait(|a| a.gallery.loaded);
        s.settle();
        s.draw(name);
    }
    assert!(s.app.gallery.folder_headings().count() == 2);
}

/// Not run with the others: leaves a file in the Recycle Bin.
#[test]
#[ignore]
fn saving_replaces_the_original() {
    let folder = Folder::new("replacing");
    let path = folder.file(3);
    // SAFETY: first COM call of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let created = std::fs::metadata(&path).unwrap().created().unwrap();
    let save = crate::shell::Save {
        data: std::sync::Arc::new(vec![1, 2, 3]),
        path: path.clone(),
        format: Format::Bmp,
        replace: true,
    };
    let to = crate::shell::save(Default::default(), &save).unwrap();
    assert_eq!(to, Some(path.clone()));
    assert_eq!(std::fs::read(&path).unwrap(), [1, 2, 3]);
    assert_eq!(std::fs::metadata(&path).unwrap().created().unwrap(), created);
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), PICTURES);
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
    // It may lie between two pixels.
    let from_outside: Vec<u8> = (0..6).map(|d| at(&shot, (r.x - 5.0 + d as f32, y))[3]).collect();
    let ring = from_outside.iter().position(|a| *a > 180).expect("no ring");
    assert!(from_outside[ring..].iter().any(|a| *a < 150), "no gap: {from_outside:?}");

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

fn row_of(app: &App, action: Action) -> (f32, f32) {
    let menu = app.menu.as_ref().expect("no menu");
    menu.row(menu.items.iter().position(|i| i.action == action).unwrap()).center()
}

fn has_toast(s: &Scene, text: &str) -> bool {
    s.app.toast.as_deref().is_some_and(|t| t.contains(text))
}

#[test]
fn searching_the_web() {
    let folder = Folder::new("web");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    let center = s.app.layout.canvas.center();
    s.app.on_right_click(center.0, center.1);
    // Resting on the item is enough.
    let (x, y) = row_of(&s.app, Action::SearchMenu);
    s.app.on_mouse_move(x, y);
    s.app.on_timer(Timer::Tip);
    let menu = s.app.menu.as_ref().unwrap();
    assert_eq!(menu.items.len(), 3);
    assert!(menu.parent.is_some() && menu.rect.x > center.0 && menu.rect.contains(menu.rect.x, y));
    s.draw("menu search");

    // Resting on another one brings the first menu back, and so does Escape.
    let parent = s.app.menu.as_ref().unwrap().parent.as_ref().unwrap();
    let other = parent.row(parent.items.len() - 1).center();
    let lit = |s: &Scene| s.app.menu.as_ref().unwrap().parent.as_ref().unwrap().selected;
    let before = lit(&s);
    s.app.effects.clear();
    s.app.on_mouse_move(other.0, other.1);
    // The item is lit at once; the menu waits a moment, but only for this one.
    assert!(lit(&s) != before && lit(&s).is_some());
    s.draw("menu search other");
    s.app.on_mouse_move(other.0 + 3.0, other.1);
    let waits = |s: &Scene| {
        let waits = |e: &&Effect| matches!(e, Effect::SetTimer(Timer::Menu, _));
        s.app.effects.iter().filter(waits).count()
    };
    assert_eq!(waits(&s), 1);
    s.app.on_timer(Timer::Menu);
    let menu = s.app.menu.as_ref().unwrap();
    assert!(menu.parent.is_none() && menu.selected == Some(menu.items.len() - 1));

    // The same if the pointer leaves the menus, even the window. On the way over
    // other items nothing closes.
    for away in [Some((5.0, 400.0)), None] {
        s.app.on_mouse_move(x, y);
        s.app.on_timer(Timer::Tip);
        let inside = s.app.menu.as_ref().unwrap().rect.center();
        s.app.on_mouse_move(other.0, other.1);
        s.app.on_mouse_move(inside.0, inside.1);
        s.app.on_timer(Timer::Menu);
        assert!(s.app.menu.as_ref().unwrap().parent.is_some());
        match away {
            Some((x, y)) => s.app.on_mouse_move(x, y),
            None => s.app.on_mouse_leave(),
        }
        s.app.on_timer(Timer::Menu);
        let menu = s.app.menu.as_ref().unwrap();
        assert!(menu.parent.is_none() && menu.selected.is_none());
    }
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    s.app.act(Action::Escape);
    assert!(s.app.menu.as_ref().unwrap().parent.is_none());

    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    let (x, y) = row_of(&s.app, Action::FindWith(Engine::Bing));
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    assert!(s.app.menu.is_none());
    s.wait(|a| a.effects.iter().any(|e| matches!(e, Effect::OpenLink(_))));
    let local = |e: &Effect| matches!(e, Effect::OpenLink(u) if u.starts_with("http://127.0.0.1:"));
    assert!(s.app.effects.iter().any(local));
}

#[test]
fn showing_on_a_tv() {
    let folder = Folder::new("tv");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    s.app.effects.clear();
    s.click(Id::Cast);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::LookForDevices)));
    s.draw("menu cast looking");
    for name in ["Гостиная", "Kitchen TV"] {
        s.app.on_device(Device::nowhere(name));
        s.app.on_device(Device::nowhere(name));
    }
    let menu = s.app.menu.as_ref().unwrap();
    assert_eq!(menu.items.len(), 3);
    assert!(menu.rect.bottom() < s.app.layout.rect(Id::Cast).unwrap().y);
    let (x, y) = row_of(&s.app, Action::CastTo(1));
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    assert!(s.app.tv.is_on() && has_toast(&s, "Kitchen TV"));
    s.click(Id::Cast);
    s.draw("menu cast");
    s.app.act(Action::Escape);
    // There is nobody.
    s.wait(|a| !a.tv.is_on());
    assert!(has_toast(&s, s.app.s.no_connection));
}

#[test]
fn filmstrip_has_a_handle() {
    let folder = Folder::new("grip");
    let mut s = Scene::new(&folder.file(25), true, Backdrop::Mica);
    let before = s.app.layout.film.unwrap();
    let (x, y) = s.hover(Id::FilmGrip).center();
    assert!(y < before.y && x > before.center().0);
    s.draw("grip");
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_move(x, y - 60.0);
    s.app.on_mouse_up(x, y - 60.0);
    let film = s.app.layout.film.unwrap();
    assert!((film.h - before.h - 60.0).abs() < 1.0, "{} {}", film.h, before.h);
    assert_eq!(film.bottom(), before.bottom());
    s.settle();
    s.draw("grip up");
    // A click brings back the usual height, another one the largest.
    s.click(Id::FilmGrip);
    assert_eq!(s.app.layout.film.unwrap().h, before.h);
    s.click(Id::FilmGrip);
    assert!(s.app.layout.film.unwrap().h > film.h);
    assert_eq!(s.app.current, Some(folder.file(25)));
}

#[test]
fn information_about_a_photo() {
    let folder = Folder::new("info");
    let photo = folder.0.join("picture 03 photo.jpg");
    // SAFETY: first COM call of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let wic = decode::factory().unwrap();
    std::fs::write(&photo, decode::tests::photo(&wic, painting(5, 1500, 1000))).unwrap();
    for dark in [true, false] {
        let mut s = Scene::new_with(&photo, dark, PICTURES + 1);
        s.app.act(Action::Info);
        s.wait(|a| a.exif.is_some());
        s.settle();
        let panel = s.app.layout.panel.unwrap();
        let find = |s: &Scene, wanted: &dyn Fn(&Does) -> bool| {
            let x = panel.x + 60.0;
            let ys = (0..panel.h as i32).map(|y| panel.y + y as f32);
            let there = |y: &f32| s.app.fact_at(x, *y).is_some_and(|d| wanted(&d));
            let y = ys.clone().find(there)?;
            Some((x, y + 5.0))
        };
        let click = |s: &mut Scene, (x, y): (f32, f32)| {
            s.app.effects.clear();
            s.app.on_mouse_move(x, y);
            assert!(s.app.points_at_fact());
            s.app.on_mouse_down(x, y);
            s.app.on_mouse_up(x, y);
            std::mem::take(&mut s.app.effects)
        };
        let name = find(&s, &|d| matches!(d, Does::Copy(_))).unwrap();
        let done = click(&mut s, name);
        let copied =
            |e: &Effect| matches!(e, Effect::CopyText(t, _) if t == "picture 03 photo.jpg");
        assert!(done.iter().any(copied));
        s.app.toast = None;
        s.draw(if dark { "info dark" } else { "info light" });
        // Wider, everything about the camera fits into one row.
        let height = s.app.info(s.app.gfx.as_ref()).height;
        let (x, y) = s.hover(Id::PanelEdge).center();
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_move(x - 150.0, y);
        s.app.on_mouse_up(x - 150.0, y);
        assert!((s.app.layout.panel.unwrap().w - panel.w - 150.0).abs() < 0.1);
        assert!(s.app.info(s.app.gfx.as_ref()).height < height - 40.0);
        s.settle();
        s.draw(if dark { "info wide" } else { "info wide light" });
        s.app.on_mouse_move(x - 150.0, y);
        s.app.on_mouse_down(x - 150.0, y);
        s.app.on_mouse_move(x, y);
        s.app.on_mouse_up(x, y);
        s.app.on_wheel(panel.x + 60.0, panel.center().1, -50.0, false, false);
        s.draw(if dark { "info dark end" } else { "info light end" });
        let map = find(&s, &|d| matches!(d, Does::Map(..))).unwrap();
        let done = click(&mut s, map);
        let link = |e: &Effect| matches!(e, Effect::OpenLink(u) if u.contains("mlat=55.755000"));
        assert!(done.iter().any(link));
        let folder = find(&s, &|d| matches!(d, Does::Reveal(_))).unwrap();
        let done = click(&mut s, folder);
        assert!(done.iter().any(|e| matches!(e, Effect::Reveal(p) if *p == photo)));
        s.app.effects.clear();
        s.click(Id::PanelCopy);
        let all = |e: &Effect| matches!(e, Effect::CopyText(t, _) if t.contains("EOS R5") && t.contains("f/2"));
        assert!(s.app.effects.iter().any(all));
    }
}

#[test]
fn tiny_pictures_in_the_gallery() {
    let folder = Folder::new("tiny");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    s.app.act(Action::Gallery);
    s.wait(|a| a.gallery.files().len() == PICTURES);
    let (x, y) = s.app.layout.canvas.center();
    s.app.on_wheel(x, y, -30.0, false, true);
    s.settle();
    assert_eq!(s.app.look.size, 44.0);
    s.draw("gallery tiny");
    s.click(Id::Bug);
    assert!(
        s.app
            .effects
            .iter()
            .any(|e| matches!(e, Effect::OpenLink(u) if u.ends_with("/Mite/issues")))
    );
}

#[test]
fn preview_can_be_enlarged() {
    let folder = Folder::new("preview");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    s.app.act(Action::SaveAs);
    s.wait(|a| a.export.as_ref().is_some_and(|e| e.is_ready()));
    let whole = s.app.preview_place().unwrap();
    let (x, y) = s.app.layout.dialog.unwrap().preview.center();
    let zoomed = |s: &Scene| s.app.preview_place().unwrap().w / whole.w;
    // With Ctrl it would leaf, and there is nothing to leaf through.
    s.app.on_wheel(x, y, 5.0, false, true);
    assert_eq!(zoomed(&s), 1.0);
    s.app.wheel_leafs = true;
    s.app.on_wheel(x, y, 5.0, false, true);
    s.settle();
    assert!(zoomed(&s) > 2.9);
    s.app.on_mouse_move(x, y);
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_move(x + 40.0, y);
    s.app.on_mouse_up(x + 40.0, y);
    assert!((s.app.preview_place().unwrap().center().0 - whole.center().0 - 40.0).abs() < 0.1);
    s.draw("save enlarged");
    // Another size shows the same part.
    let before = s.app.preview_place().unwrap();
    s.click(Id::Percent(50));
    s.wait(|a| a.export.as_ref().is_some_and(|e| e.is_ready()));
    assert_eq!(s.app.preview_place().unwrap(), before);
    s.click(Id::PreviewFit);
    assert!(s.app.preview_place().unwrap().w <= whole.w);
    assert!(s.app.export.as_ref().unwrap().view.fit);
}

#[test]
fn gifs_move_in_the_filmstrip() {
    let folder = Folder::new("film gif");
    // SAFETY: first COM call of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    // Two frames of one pixel.
    let frame = |color: u8| {
        let (time, image) = ([0x21, 0xf9, 4, 0, 5, 0, 0, 0], [0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        let data = [2, 2, if color == 0 { 0x44 } else { 0x4c }, 1, 0];
        [&time[..], &image, &data].concat()
    };
    let head = [&b"GIF89a"[..], &[1, 0, 1, 0, 0x80, 0, 0, 255, 0, 0, 0, 0, 255]].concat();
    let gif = folder.0.join("picture 03 moving.gif");
    std::fs::write(&gif, [head, frame(0), frame(1), vec![0x3b]].concat()).unwrap();
    let mut s = Scene::new_with(&folder.file(3), true, PICTURES + 1);
    s.wait(|a| a.is_moving(&gif));
    s.draw("film gif");
    s.app.effects.clear();
    s.app.act(Action::Autoplay);
    let waits =
        |s: &Scene| s.app.effects.iter().any(|e| matches!(e, Effect::SetTimer(Timer::Moving, _)));
    assert!(!waits(&s));
    s.app.act(Action::Autoplay);
    assert!(waits(&s));
}
