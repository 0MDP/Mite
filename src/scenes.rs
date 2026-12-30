//! Drives the whole application without a window: real files, real decoding,
//! real drawing, in software and into memory.
//!
//! With `MITE_SHOTS=<folder>` every scene is also written there as a
//! picture, which is the quickest way to look at a change to the interface.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

use crate::app::parts::{FocusKey, Part, Role, What};
use crate::app::{About, Action, App, Deed, Does, Effect, ICONS_BY, MenuItem, TextScan, Timer};
use crate::cast::Device;
use crate::catalog::{Group, Hits, Only, Place, Sort};
use crate::decode::{self, Pixels};
use crate::drawing::Tool;
use crate::export::Format;
use crate::fetch::Source;
use crate::field::Edit;
use crate::gfx::{self, Gfx, Kind};
use crate::i18n::strings;
use crate::loader::Loader;
use crate::meaning::Pace;
use crate::paint::Theme;
use crate::people::Person;
use crate::search::Engine;
use crate::seeker::{Scan, Sight, Task};
use crate::settings::{Backdrop, Bars, Language, Motion, Repeat, Scheme, Settings, Updates};
use crate::ui::{Extra, Id, Page, Rect, Room, Tab, Topic};
use crate::update::{Found, News};

mod showcase;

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
        let settings = Settings {
            backdrop,
            asked_text: true,
            asked_search: true,
            find_text: Some(false),
            scan: Some(Pace::Slow),
            quick_draw: true,
            motion: Motion::On,
            ..Settings::default()
        };
        let accent = if dark { [0.38, 0.80, 1.0] } else { [0.0, 0.37, 0.72] };
        let theme = Theme { dark, accent, mica: backdrop != Backdrop::Plain };
        let mut app =
            App::new(Loader::new((1920, 1080)), strings(settings.language), theme, settings);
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
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(5) {
            // The light around a picture that is worked on goes on until then, and that
            // on what stands for a text.
            let busy = self.app.editor.as_ref().is_some_and(|e| e.busy.is_some())
                || matches!(self.app.text, crate::app::TextScan::Running);
            if !self.app.step_by(0.04) || busy {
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

    /// Clicks a row of the settings after scrolling to it.
    fn click_row(&mut self, id: Id) {
        self.app.act(Action::Topic(Topic::of(id)));
        self.settle();
        let area = self.app.layout.settings.expect("the settings are open");
        let (x, y) = area.center();
        for _ in 0..200 {
            let r = self.app.layout.rect(id).unwrap_or_else(|| panic!("no {id:?}"));
            let ticks = match r {
                r if r.y < area.y => 1.0,
                r if r.bottom() > area.bottom() => -1.0,
                _ => return self.click(id),
            };
            self.app.on_wheel(x, y, ticks, false, false);
            self.settle();
        }
        panic!("{id:?} is never reached");
    }

    /// What a screen reader finds.
    fn parts(&mut self) -> Vec<Part> {
        let mut g = self.app.gfx.take().unwrap();
        g.listen();
        g.begin(self.app.size, self.app.scale * 96.0).unwrap();
        self.app.paint(&g);
        self.app.note_words(g.heard().unwrap());
        g.discard();
        self.app.gfx = Some(g);
        self.app.parts()
    }

    fn draw(&mut self, name: &str) -> Pixels {
        let mut g = self.app.gfx.take().unwrap();
        g.begin(self.app.size, self.app.scale * 96.0).unwrap();
        // Everything is to be where it belongs.
        self.app.paint(&g);
        self.app.finish_motion();
        g.discard();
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

fn drag(s: &mut Scene, points: &[(f32, f32)]) {
    s.app.on_mouse_move(points[0].0, points[0].1);
    s.app.on_mouse_down(points[0].0, points[0].1);
    for (x, y) in points {
        s.app.on_mouse_move(*x, *y);
    }
    let (x, y) = points[points.len() - 1];
    s.app.on_mouse_up(x, y);
    s.settle();
}

#[test]
fn drawing_on_a_photo() {
    let folder = Folder::new("drawing");
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    s.draw("draw button");
    assert!(!s.app.unsaved() && s.app.layout.rect(Id::Keep).is_none());
    s.click(Id::Draw);
    assert!(s.app.board.open && s.app.layout.rect(Id::Next).is_none());

    let (cx, cy) = s.app.layout.canvas.center();
    drag(&mut s, &[(cx - 200.0, cy), (cx, cy - 1.0), (cx + 200.0, cy)]);
    assert_eq!(s.app.strokes().len(), 1);
    assert!(s.app.unsaved());
    let shot = s.draw("drawing brush");
    let [b, g, r, _] = at(&shot, (cx, cy));
    assert!(r > 200 && g < 90 && b < 90, "{r} {g} {b}");

    s.click(Id::Extra(Extra::Colors));
    s.draw("drawing colours");
    s.click(Id::Ink(5));
    s.click(Id::Tool(Tool::Marker));
    s.click(Id::Extra(Extra::Thickness));
    s.draw("drawing thickness");
    drag(&mut s, &[(cx - 150.0, cy + 80.0), (cx, cy + 60.0), (cx + 150.0, cy + 80.0)]);
    assert_eq!(s.app.strokes().len(), 2);

    // The eraser leaves two halves of the first line.
    s.click(Id::Tool(Tool::Eraser));
    drag(&mut s, &[(cx + 60.0, cy - 40.0), (cx + 60.0, cy + 30.0)]);
    assert_eq!(s.app.strokes().len(), 3);
    s.draw("drawing erased");
    for left in [2, 1, 0] {
        s.app.act(Action::Undo);
        assert_eq!(s.app.strokes().len(), left);
    }
    assert!(!s.app.unsaved());
    for left in [1, 2, 3] {
        s.app.act(Action::Redo);
        assert_eq!(s.app.strokes().len(), left);
    }
    s.settle();

    // The laser leaves nothing behind.
    s.click(Id::Tool(Tool::Laser));
    drag(&mut s, &[(cx - 100.0, cy + 150.0), (cx + 100.0, cy + 150.0)]);
    assert_eq!(s.app.strokes().len(), 3);

    // It stays on its picture, and closing asks first.
    s.app.act(Action::Go(1));
    s.wait(|a| a.picture().is_some());
    s.settle();
    assert!(s.app.strokes().is_empty() && !s.app.unsaved());
    assert!(!s.app.may_close());
    assert_eq!(s.app.current, Some(folder.file(WHITE)), "shows what it is about");
    s.wait(|a| a.picture().is_some());
    s.settle();
    s.draw("drawing question");
    s.app.act(Action::Escape);
    assert!(s.app.question.is_none());
    s.settle();
    assert!(s.app.unsaved());

    // A copy holds what was drawn, in the size of the original.
    s.app.effects.clear();
    s.app.act(Action::Keep { copy: true });
    s.wait(|a| a.effects.iter().any(|e| matches!(e, Effect::Save(_))));
    let save = s.app.effects.drain(..).find_map(|e| match e {
        Effect::Save(save) => Some(save),
        _ => None,
    });
    let save = save.unwrap();
    assert!(!save.replace && save.format == Format::Bmp);
    let copy = folder.0.join("copy.bmp");
    std::fs::write(&copy, save.data.as_slice()).unwrap();
    s.app.on_saved(folder.file(WHITE), Some(copy.clone()));
    assert!(s.app.strokes().is_empty());
    s.wait(|a| a.current.as_ref() == Some(&copy) && a.picture().is_some());
    s.settle();
    assert_eq!(s.app.picture().unwrap().size, (1400, 990));
    let shot = s.draw("drawing saved");
    let [b, g, r, _] = at(&shot, (cx - 100.0, cy));
    assert!(r > 200 && g < 110 && b < 110, "{r} {g} {b}");
    assert!(s.app.may_close());

    // In a high window, the tools unfold upwards.
    s.app.size = (900, 1300);
    s.app.relayout();
    if !s.app.board.open {
        s.app.act(Action::Draw);
    }
    s.settle();
    let bar = s.app.layout.board.unwrap();
    assert!(bar.h > bar.w);
    s.click(Id::Extra(Extra::Colors));
    s.draw("drawing upright");
    s.app.act(Action::Extra(Extra::Colors));

    // In place of the original, there is no moment without a picture.
    s.app.act(Action::Take(Tool::Brush));
    let (cx, cy) = s.app.layout.canvas.center();
    drag(&mut s, &[(cx - 50.0, cy - 60.0), (cx + 50.0, cy - 60.0)]);
    assert_eq!(s.app.strokes().len(), 1);
    s.app.effects.clear();
    s.app.act(Action::Keep { copy: false });
    s.wait(|a| a.effects.iter().any(|e| matches!(e, Effect::Save(_))));
    let save = s.app.effects.drain(..).find_map(|e| match e {
        Effect::Save(save) => Some(save),
        _ => None,
    });
    let save = save.unwrap();
    assert!(save.replace && save.path == copy);
    std::fs::write(&copy, save.data.as_slice()).unwrap();
    s.app.on_saved(copy.clone(), Some(copy.clone()));
    assert!(s.app.picture().is_some() && !s.app.unsaved());
    s.settle();
    let shot = s.draw("drawing in place");
    let [b, g, r, _] = at(&shot, (cx, cy - 60.0));
    assert!(b > 200 && r < 110, "{r} {g} {b}");
}

#[test]
fn a_drawing_is_copied_or_discarded() {
    let folder = Folder::new("discard");
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    // What opens the tools is only there while one points at the picture.
    s.hover(Id::Info);
    assert!(!s.app.draw_visible());
    let (cx, cy) = s.app.layout.canvas.center();
    s.app.on_mouse_move(cx, cy);
    s.settle();
    assert!(s.app.draw_visible());
    s.draw("draw button over");
    s.app.on_mouse_leave();
    assert!(!s.app.draw_visible());

    s.click(Id::Draw);
    let line = |s: &mut Scene| drag(s, &[(cx - 90.0, cy), (cx, cy - 1.0), (cx + 90.0, cy)]);
    line(&mut s);
    s.click(Id::Extra(Extra::Thickness));
    let track = crate::ui::thickness_track(s.app.layout.rect(Id::Thickness).unwrap());
    let y = track.center().1;
    drag(&mut s, &[(track.x + 20.0, y), (track.right() + 60.0, y)]);
    s.draw("thickness most");
    drag(&mut s, &[(track.x + 20.0, y), (track.x - 60.0, y)]);
    s.draw("thickness least");
    s.click(Id::KeepMenu);
    s.draw("keep menu");

    // Escape closes the menu, then the thickness.
    s.app.act(Action::Escape);
    s.app.act(Action::Escape);
    assert!(s.app.board.open && s.app.board.extra.is_none() && s.app.question.is_none());

    // With what was drawn on it, and never as the file, which does not have it.
    s.app.effects.clear();
    s.app.act(Action::Copy);
    s.wait(|a| a.effects.iter().any(|e| matches!(e, Effect::CopyFiles(..))));
    let copied = s.app.effects.drain(..).find_map(|e| match e {
        Effect::CopyFiles(files, pixels) => Some((files, pixels.unwrap())),
        _ => None,
    });
    let (files, pixels) = copied.unwrap();
    assert!(files.is_empty() && (pixels.w, pixels.h) == s.app.shown_size().unwrap());
    let red = pixels.data.as_chunks::<4>().0.iter().filter(|p| p[2] > 200 && p[1] < 90).count();
    assert!(red > 100, "{red}");

    // It asks first; "no" keeps everything, and so does a second Escape.
    s.app.act(Action::Escape);
    s.settle();
    s.draw("discard question");
    assert!(s.app.question.is_some() && s.app.strokes().len() == 1);
    s.app.act(Action::Answer(false));
    assert!(s.app.question.is_none() && s.app.strokes().len() == 1 && s.app.board.open);
    s.app.act(Action::Escape);
    s.app.act(Action::Escape);
    assert!(s.app.question.is_none() && s.app.strokes().len() == 1 && s.app.board.open);
    s.app.act(Action::Escape);
    s.app.act(Action::Answer(true));
    assert!(s.app.question.is_none() && s.app.strokes().is_empty() && !s.app.board.open);
    assert!(!s.app.unsaved() && s.app.may_close());
}

#[test]
fn drawings_are_not_forgotten() {
    let folder = Folder::new("unsaved");
    let mut s = Scene::new(&folder.file(1), true, Backdrop::Mica);
    let line = |s: &mut Scene| {
        let (cx, cy) = s.app.layout.canvas.center();
        drag(s, &[(cx - 90.0, cy), (cx, cy - 1.0), (cx + 90.0, cy)]);
        assert_eq!(s.app.strokes().len(), 1);
    };
    let at = |s: &Scene, n| s.app.current == Some(folder.file(n));
    s.click(Id::Draw);
    line(&mut s);

    // The cross asks, and "no" leaves the tools where they are.
    s.click(Id::Draw);
    assert!(s.app.question.is_some());
    s.app.act(Action::Answer(false));
    assert!(s.app.board.open && s.app.unsaved());

    // From another picture, it goes back to that one first.
    s.app.act(Action::Go(1));
    s.wait(|a| a.picture().is_some());
    s.settle();
    s.click(Id::Draw);
    assert!(at(&s, 1) && s.app.question.is_some());
    s.app.act(Action::Answer(true));
    assert!(!s.app.board.open && !s.app.unsaved() && s.app.question.is_none());
    s.app.act(Action::Draw);
    s.app.act(Action::Draw);
    assert!(s.app.question.is_none(), "nothing was drawn");

    // Closing asks about one after the other, also from the gallery.
    s.app.act(Action::Draw);
    s.settle();
    line(&mut s);
    s.app.act(Action::Go(2));
    s.wait(|a| a.picture().is_some());
    s.settle();
    line(&mut s);
    s.app.act(Action::Gallery);
    s.settle();
    s.app.effects.clear();
    let closing = |s: &Scene| s.app.effects.iter().any(|e| matches!(e, Effect::Close));
    assert!(!s.app.may_close());
    assert!(at(&s, 3) && !s.app.browsing && s.app.question.is_some());
    s.app.act(Action::Answer(true));
    assert!(at(&s, 1) && s.app.question.is_some() && !closing(&s));
    s.app.act(Action::Answer(true));
    assert!(closing(&s) && s.app.may_close());
}

#[test]
fn one_file_alone() {
    let folder = Folder::new("alone");
    for n in 1..PICTURES {
        std::fs::remove_file(folder.file(n)).unwrap();
    }
    let mut s = Scene::new_with(&folder.file(0), true, 1);
    s.draw("alone");
    let none = |s: &Scene| {
        [Id::Filmstrip, Id::Slideshow].iter().all(|id| s.app.layout.rect(*id).is_none())
    };
    assert!(none(&s));
    s.app.effects.clear();
    s.app.act(Action::Slideshow);
    let film = s.app.filmstrip;
    s.app.act(Action::Filmstrip);
    assert!(!s.app.slideshow && s.app.filmstrip == film);
    s.app.act(Action::MoreMenu);
    let menu = s.app.menu.take().unwrap();
    assert!(!menu.items.iter().any(|i| matches!(i.action, Action::Filmstrip | Action::Slideshow)));
}

#[test]
fn sizes_and_languages() {
    let folder = Folder::new("sizes");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    let size = s.app.size;
    s.app.act(Action::Language(Language::English));
    s.app.act(Action::Settings);
    s.settle();
    s.draw("settings english");
    assert!(s.app.s.settings == "Settings" && s.app.settings().language == Language::English);
    s.click_row(Id::Language(Language::Russian));
    assert_eq!(s.app.s.settings, "Настройки");
    s.draw("settings russian");

    s.click_row(Id::UiScale(125));
    assert_eq!((s.app.scale, s.app.width()), (1.25, 1560.0 / 1.25));
    s.click_row(Id::TextScale(130));
    s.draw("settings large");
    s.app.act(Action::Escape);
    // The panel does not cover everything there.
    s.app.act(Action::Info);
    s.settle();
    s.draw("information large");
    s.app.act(Action::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.settle();
    s.draw("gallery large");
    assert!(s.app.settings().ui_scale == 125 && s.app.settings().text_scale == 130);
    // Too large for a small window: as Windows wants it.
    s.app.resize((640, 480), 1.0);
    assert!((1.0..1.15).contains(&s.app.scale));
    s.app.resize(size, 2.0);
    assert!((2.0..=2.5).contains(&s.app.scale));
    s.app.resize(size, 1.0);

    s.app.act(Action::UiScale(80));
    s.app.act(Action::TextScale(90));
    s.settle();
    s.draw("gallery small");
    assert!((s.app.scale - 0.8).abs() < 1e-6);
}

/// Three seconds of one note, which players find out by looking inside.
fn tone(note: f32) -> Vec<u8> {
    const RATE: u32 = 44_100;
    let samples = (0..RATE * 3).flat_map(|i| {
        let v = (std::f32::consts::TAU * note * i as f32 / RATE as f32).sin();
        ((v * 12_000.0) as i16).to_le_bytes()
    });
    let samples: Vec<u8> = samples.collect();
    let mut out = b"RIFF".to_vec();
    out.extend((36 + samples.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    for v in [16, 1 | 1 << 16, RATE, RATE * 2, 2 | 16 << 16] {
        out.extend(v.to_le_bytes());
    }
    out.extend(b"data");
    out.extend((samples.len() as u32).to_le_bytes());
    out.extend(samples);
    out
}

#[test]
fn video_without_a_picture() {
    let folder = Folder::new("video-sound");
    let clip = folder.0.join("song.mp4");
    match std::env::var_os("MITE_SONG") {
        Some(song) => drop(std::fs::copy(song, &clip).unwrap()),
        None => std::fs::write(&clip, tone(1000.0)).unwrap(),
    }
    let mut s = Scene::new_with(&folder.file(0), true, PICTURES + 1);
    s.app.allow_video();
    s.app.show(clip.clone());
    s.settle();
    let player = match crate::video::Player::new(Default::default(), &clip, None, true) {
        Ok(p) => p,
        Err(e) => return eprintln!("no video here: {e}"),
    };
    s.app.set_silent();
    s.app.act(Action::Info);
    s.app.on_player(clip.clone(), Ok(player));
    let begun = Instant::now();
    while s.app.live.sound.iter().all(|v| *v < 0.4) {
        assert!(begun.elapsed() < Duration::from_secs(10), "nothing is heard");
        s.app.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(s.app.only_sound && s.app.error().is_none());
    s.app.on_timer(Timer::Controls);
    s.draw("only sound");
    let (x, y) = s.app.layout.canvas.center();
    s.app.on_mouse_move(x, y);
    let parts = [Id::VideoBar, Id::Play, Id::Seek, Id::Mute];
    assert!(parts.iter().all(|id| s.app.layout.rect(*id).is_some()));
    assert!(s.app.layout.rect(Id::Draw).is_none());
    s.draw("only sound controls");
    let (x, y) = s.app.layout.rect(Id::Play).unwrap().center();
    s.app.on_mouse_move(x, y);
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    assert!(!s.app.video.as_ref().unwrap().is_playing());
    // All silent again.
    s.settle();
    assert_eq!(s.app.live.sound.iter().sum::<f32>(), 0.0);
    for id in [Id::Slideshow, Id::Ocr, Id::ZoomLabel, Id::Fit, Id::Slider] {
        assert!(s.app.layout.rect(id).is_none(), "{id:?}");
    }
    s.app.act(Action::MoreMenu);
    let menu = s.app.menu.take().unwrap();
    assert!(!menu.items.iter().any(|i| matches!(i.action, Action::Ocr | Action::Slideshow)));
    // There is nothing others could look for.
    let offers = |s: &mut Scene| {
        let (x, y) = s.app.layout.canvas.center();
        s.app.on_right_click(x, y);
        let menu = s.app.menu.take().unwrap();
        menu.items.iter().any(|i| i.action == Action::SearchMenu)
    };
    assert!(!offers(&mut s));
    s.app.act(Action::Bars(Bars::Floating));
    s.settle();
    s.draw("only sound floating");
    assert!(s.app.layout.rect(Id::Seek).is_some());
    s.app.act(Action::Go(-1));
    assert!(!s.app.only_sound && offers(&mut s));
}

#[test]
fn damaged_pictures() {
    // SAFETY: first COM call of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let folder = Folder::new("damaged");
    let good = std::fs::read(folder.file(1)).unwrap();
    let f = decode::factory().unwrap();
    // One that begins with something else and ends too early, and one that is
    // not a picture at all.
    let broken = folder.file(3);
    let plan = crate::export::Plan {
        path: broken.clone(),
        turns: 0,
        format: Format::Png,
        quality: 0,
        size: (1200, 500),
        exif: false,
        layer: None,
    };
    let from = crate::export::encode(&f, &plan, None, 64).unwrap().data;
    let broken = broken.with_extension("png");
    let mut damaged = b"the start of it is gone".to_vec();
    damaged.extend(&from[..from.len() / 2]);
    std::fs::write(&broken, damaged).unwrap();
    let nothing = folder.0.join("nothing.jpg");
    std::fs::write(&nothing, &good[100..5000]).unwrap();

    let mut s = Scene::new_with(&folder.file(0), true, PICTURES + 2);
    s.app.show(nothing);
    s.wait(|a| a.error().is_some());
    s.settle();
    s.draw("damaged");
    s.app.act(Action::MoreMenu);
    let menu = s.app.menu.take().unwrap();
    assert!(menu.items.iter().all(|i| i.action != Action::SearchMenu));
    s.click(Id::Rescue);
    s.wait(|a| !a.is_rescuing());
    s.settle();
    assert!(s.app.picture().is_none());

    s.app.show(broken);
    s.wait(|a| a.error().is_some());
    s.settle();
    s.click(Id::Rescue);
    s.wait(|a| !a.is_rescuing());
    s.settle();
    assert!(s.app.picture().is_some() && s.app.unsaved());
    assert!(s.app.layout.rect(Id::Rescue).is_none());
    s.draw("damaged rescued");
    // Never over the original.
    s.app.effects.clear();
    s.app.act(Action::Keep { copy: false });
    s.wait(|a| a.effects.iter().any(|e| matches!(e, Effect::Save(_))));
    let replaces = |e: &Effect| matches!(e, Effect::Save(s) if s.replace);
    assert!(!s.app.effects.iter().any(replaces));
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
    assert!(s.app.prefs.is_some());
    s.settle();
    s.draw("settings");
    s.click_row(Id::Credit);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::OpenLink(u) if u == ICONS_BY)));
    // The default volume follows the pointer.
    s.app.act(Action::Topic(Topic::Video));
    s.settle();
    let row = crate::ui::volume_track(s.app.layout.rect(Id::DefaultVolume).unwrap());
    s.app.on_mouse_down(row.x + row.w * 0.25, row.center().1);
    s.app.on_mouse_up(row.x + row.w * 0.25, row.center().1);
    assert!((s.app.settings().volume - 0.25).abs() < 0.01);
    s.draw("settings below");

    for b in [Backdrop::MicaAlt, Backdrop::Plain] {
        s.app.effects.clear();
        s.click_row(Id::Backdrop(b));
        let asked = s.app.effects.iter().any(|e| matches!(e, Effect::Backdrop(x) if *x == b));
        assert!(asked, "{b:?} was not asked for");
        // What the window does with it.
        s.app.set_backdrop(b);
        let alpha = at(&s.draw(&format!("settings {b:?}")), corner)[3];
        assert_eq!(alpha, if b == Backdrop::Plain { 255 } else { 0 });
    }
    s.app.act(Action::Escape);
    assert!(s.app.prefs.is_none());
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
        s.click_row(Id::Bars(Bars::Floating));
        assert_eq!(s.app.settings().bars, Bars::Floating);
        s.draw(&name("settings"));
        s.app.act(Action::ClosePanel);
        assert!(s.app.layout.canvas.h > before && s.app.tray_visible());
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
        s.settle();
        assert_eq!(s.app.settings_scroll, s.app.layout.settings_room);
        s.draw(&name("small"));
        s.click_row(Id::Bars(Bars::Islands));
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
    s.app.act(Action::Topic(Topic::Gallery));
    s.settle();
    s.draw("excluded");
    s.app.act(Action::Escape);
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
    s.app.act(Action::Settings);
    s.click_row(Id::Include(0));
    s.app.act(Action::Escape);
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
    s.click_row(Id::Wheel);
    s.draw("wheel switch");
    s.app.act(Action::Escape);
    assert!(s.app.settings().wheel_leafs);
    // A touchpad needs several messages for one step.
    s.app.on_wheel(x, y, 0.5, false, false);
    assert_eq!(s.app.index(), Some(4));
    s.app.on_wheel(x, y, 0.6, false, false);
    assert_eq!(s.app.index(), Some(3));

    // Back to the gallery, forward to the picture again.
    s.app.on_side_button(false);
    assert!(!s.app.browsing && s.app.index() == Some(3));
    s.app.on_side_button(true);
    assert!(s.app.browsing);
    s.app.on_side_button(false);
    assert!(!s.app.browsing && s.app.index() == Some(3));
}

#[test]
fn video_that_was_cut_off() {
    let folder = Folder::new("video-cut");
    let clip = folder.0.join("clip.mp4");
    let mut data = b"\0\0\0\x18ftypmp42\0\0\0\0mp41isom\0\0\0\0mdat".to_vec();
    data.resize(100_000, 7);
    std::fs::write(&clip, data).unwrap();
    let mut s = Scene::new_with(&folder.file(3), true, PICTURES + 1);
    s.app.allow_video();
    s.app.show(clip.clone());
    let player = crate::video::Player::new(Default::default(), &clip, None, true);
    s.app.on_player(clip, player);
    let begun = Instant::now();
    while s.app.error().is_none() {
        assert!(begun.elapsed() < Duration::from_secs(10), "it is never given up");
        s.app.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.app.harm(), Some(crate::rescue::Harm::Unfinished));
    s.settle();
    s.draw("video cut off");
    s.app.act(Action::Go(1));
    assert_eq!(s.app.harm(), None);
}

/// Every tab of the gallery is found again where it was left.
#[test]
fn tabs_remember_the_place() {
    let folder = Folder::new("tabplace");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    s.app.act(Action::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.settle();
    let (x, y) = s.app.layout.canvas.center();
    s.app.on_wheel(x, y, -4.0, false, false);
    s.settle();
    let down = s.app.gallery.scroll;
    assert!(down > 100.0);
    for tab in [Only::Alike, Only::People(false)] {
        s.app.set_only(tab);
        s.wait(|a| a.gallery.loaded);
        s.settle();
        s.app.act(Action::Tab(Tab::Photos));
        s.wait(|a| a.gallery.loaded);
        s.settle();
        assert_eq!(s.app.gallery.scroll, down);
    }
    // Another folder begins at its top.
    s.app.open_gallery(Place::Tree(folder.0.clone()));
    s.app.set_only(Only::Alike);
    s.app.open_gallery(Place::Folder(std::env::temp_dir().join("mite-nothing")));
    assert!(s.app.gallery.scroll == 0.0);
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

    // What it looks and sounds like is shown while it plays.
    s.app.video.as_mut().unwrap().seek(0.3);
    s.settle();
    s.app.act(Action::PlayPause);
    s.app.act(Action::Info);
    let begun = Instant::now();
    let mut seen = Vec::new();
    while seen.len() < 3 {
        assert!(begun.elapsed() < Duration::from_secs(10), "the charts stand still");
        s.app.step();
        let now = s.app.picture().and_then(|p| p.tones);
        if now.is_some() && seen.last() != Some(&now) {
            seen.push(now);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    s.draw(&format!("video live {kind:?}"));
    // More room, more steps.
    let narrow = s.app.layout.panel.unwrap();
    s.app.on_mouse_move(narrow.x - 2.0, 400.0);
    s.app.on_mouse_down(narrow.x - 2.0, 400.0);
    s.app.on_mouse_move(narrow.x - 260.0, 400.0);
    s.app.on_mouse_up(narrow.x - 260.0, 400.0);
    assert!(s.app.layout.panel.unwrap().w > narrow.w + 200.0);
    s.draw(&format!("video live wide {kind:?}"));
    s.app.act(Action::PlayPause);
    s.app.act(Action::Info);
    s.settle();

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

    // Over and over: the same one, or the next of the folder, which is the only one.
    for repeat in [Repeat::One, Repeat::All] {
        s.app.act(Action::Repeat);
        assert_eq!(s.app.repeat, repeat);
        s.app.video.as_mut().unwrap().seek(2.6);
        s.settle();
        s.app.video.as_mut().unwrap().play(true);
        let begun = Instant::now();
        while s.app.video.as_ref().is_some_and(|v| v.is_seeking() || v.time() > 1.0) {
            assert!(begun.elapsed() < Duration::from_secs(10), "{repeat:?} does not go on");
            s.app.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        let begun = Instant::now();
        while s.app.video.as_ref().is_some_and(|v| v.is_seeking() || v.time() < 0.1) {
            assert!(begun.elapsed() < Duration::from_secs(10), "{repeat:?} stands still");
            s.app.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        s.app.video.as_mut().unwrap().play(false);
    }
    s.app.act(Action::Repeat);
    assert_eq!(s.app.repeat, Repeat::Off);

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
    // Not while one looks for a certain moment.
    let seek = s.app.layout.rect(Id::Seek).unwrap().center();
    s.app.on_mouse_move(seek.0, seek.1);
    s.app.on_mouse_down(seek.0, seek.1);
    assert!(!s.app.waits_for_start());
    s.app.on_mouse_up(seek.0, seek.1);
    assert!(s.app.waits_for_start());
    s.settle();
    s.app.on_mouse_move(x, y);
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
fn gallery_names_ranges_and_places() {
    let folder = Folder::new("ranges");
    let mut s = Scene::new(&folder.file(WHITE), true, Backdrop::Mica);
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.app.act(Action::First);
    s.settle();

    // Whoever stays on a picture learns its name.
    let (x, y) = s.app.gallery.cell(2).center();
    s.app.on_mouse_move(x, y);
    assert_eq!(s.app.named, None);
    s.app.on_timer(Timer::Name);
    assert_eq!(s.app.named, Some(2));
    s.draw("gallery name");

    // With Shift, everything in between is picked, there and back.
    s.app.shift = true;
    let place = |s: &Scene, i: usize| s.app.gallery.cell(i).center();
    let (from, far, near) = (place(&s, 2), place(&s, 9), place(&s, 6));
    s.app.on_mouse_down(from.0, from.1);
    for (at, count) in [(far, 8), (near, 5)] {
        s.app.on_mouse_move(at.0, at.1);
        assert_eq!(s.app.chosen_count(), count);
    }
    s.app.on_mouse_up(near.0, near.1);
    s.app.shift = false;
    assert!(s.app.browsing && s.app.chosen_count() == 5 && s.app.named.is_none());
    s.settle();
    s.draw("gallery range");
    s.app.act(Action::Escape);

    // Back from a picture, it is where it was.
    let canvas = s.app.layout.canvas;
    s.app.on_wheel(canvas.center().0, canvas.center().1, -2.0, false, true);
    s.settle();
    let i = s.app.gallery.visible(s.app.gallery.scroll).start + 1;
    let before = s.app.gallery.cell(i).y;
    let c = s.app.gallery.cell(i);
    let at = (c.center().0, (c.bottom() - 6.0).max(canvas.y + 4.0));
    s.app.on_mouse_move(at.0, at.1);
    s.app.on_mouse_down(at.0, at.1);
    s.app.on_mouse_up(at.0, at.1);
    s.wait(|a| !a.browsing && a.picture().is_some());
    s.settle();
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.settle();
    assert!((s.app.gallery.cell(i).y - before).abs() < 1.0);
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
    assert!(s.app.focus_key(FocusKey::Tab { back: false }));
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
    assert!(s.app.path.active && s.app.path.is_all());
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
        let folder = find(&s, &|d| matches!(d, Does::Reveal(_))).unwrap();
        let done = click(&mut s, folder);
        assert!(done.iter().any(|e| matches!(e, Effect::Reveal(p) if *p == photo)));
        s.app.effects.clear();
        s.click(Id::PanelCopy);
        let all = |e: &Effect| matches!(e, Effect::CopyText(t, _) if t.contains("EOS R5") && t.contains("f/2"));
        assert!(s.app.effects.iter().any(all));
        // The map opens where it was taken.
        let map = find(&s, &|d| matches!(d, Does::Map(..))).unwrap();
        click(&mut s, map);
        assert!(s.app.is_mapped());
        s.click(Id::Yes);
        s.wait(|a| !a.is_listing() && !a.atlas.clusters.is_empty());
        s.settle();
        let (x, y) = s.app.pin(0).center();
        let (cx, cy) = s.app.layout.canvas.center();
        assert!((x - cx).hypot(y - cy) < 2.0 && s.app.atlas.view.zoom > 14.0);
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

/// Not run with the others: scrolls fast through the own pictures and tells what
/// takes longer than a frame.
#[test]
#[ignore]
fn scrolling_fast() {
    let folder = Folder::new("fast");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    let device = gfx::create_device(Kind::Hardware).unwrap();
    let g = Gfx::new(Kind::Hardware, &device, crate::fonts().unwrap()).unwrap();
    s.app.set_renderer(g);
    s.app.open_gallery(Place::Home);
    s.wait(|a| a.gallery.loaded);
    s.app.size = (1646, 788);
    s.app.zoom_gallery(44.0, None);
    s.app.relayout();
    let files = s.app.gallery.files().len();
    let end = s.app.gallery.clamp(f32::MAX);
    println!("{files} files, {end} high");
    let mut worst: [Vec<f32>; 4] = Default::default();
    let begun = Instant::now();
    let mut n = 0;
    while begun.elapsed() < Duration::from_secs(10) {
        n += 1;
        let mut times = [0.0f32; 4];
        let mut timed = |i: usize, f: &mut dyn FnMut()| {
            let t = Instant::now();
            f();
            times[i] = t.elapsed().as_secs_f32() * 1000.0;
        };
        // Bursts of the wheel with short rests, down and up again.
        let (x, y) = s.app.layout.canvas.center();
        if n % 90 < 60 {
            let ticks = if n % 1200 < 800 { -3.0 } else { 3.0 };
            timed(0, &mut || s.app.on_wheel(x, y, ticks, false, false));
        }
        timed(1, &mut || s.app.on_loaded());
        timed(2, &mut || {
            s.app.step();
            s.app.on_timer(Timer::Moving);
        });
        timed(3, &mut || {
            let mut g = s.app.gfx.take().unwrap();
            g.begin(s.app.size, 96.0).unwrap();
            s.app.paint(&g);
            g.end(false).unwrap();
            s.app.gfx = Some(g);
        });
        if times.iter().sum::<f32>() > 25.0 {
            println!("{n} at {:.0}: {times:.1?}", s.app.gallery.scroll);
        }
        for (w, t) in worst.iter_mut().zip(times) {
            w.push(t);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    for (name, mut w) in ["wheel", "loaded", "step", "paint"].into_iter().zip(worst) {
        w.sort_by(f32::total_cmp);
        println!(
            "{name}: middle {:.1}, 99% {:.1}, most {:.1}",
            w[n / 2],
            w[n * 99 / 100],
            w[n - 1]
        );
    }
}

impl Scene {
    /// Lets the editor finish what it was asked for.
    fn edited(&mut self) {
        self.wait(|a| a.editor.as_ref().is_some_and(|e| e.is_ready()));
        self.settle();
    }

    /// The file that is to be written.
    fn saved(&mut self) -> crate::shell::Save {
        self.wait(|a| a.effects.iter().any(|e| matches!(e, Effect::Save(_))));
        let save = self.app.effects.drain(..).find_map(|e| match e {
            Effect::Save(save) => Some(save),
            _ => None,
        });
        save.unwrap()
    }
}

#[test]
fn a_photo_is_edited() {
    let folder = Folder::new("editing");
    let file = folder.file(4);
    let mut s = Scene::new(&file, true, Backdrop::Mica);
    s.app.act(Action::Edit);
    s.edited();
    assert!(s.app.layout.rect(Id::Keep).is_none(), "nothing to save yet");
    let middle = s.app.layout.canvas.center();
    let before = at(&s.draw("edit light"), middle);

    // Exposure up, by turning the scale to the left.
    let (x, y) = s.app.layout.rect(Id::Ruler).unwrap().center();
    drag(&mut s, &[(x, y), (x - 100.0, y), (x - 200.0, y)]);
    s.edited();
    let shot = s.draw("edit brighter");
    let after = at(&shot, middle);
    assert!(after[1] > before[1], "{before:?} {after:?}");
    assert!(s.app.layout.rect(Id::Keep).is_some());
    s.app.hold_original(true);
    assert!(at(&s.draw("edit held"), middle)[1].abs_diff(before[1]) < 3);
    s.app.hold_original(false);
    s.click(Id::Compare);
    let (x, y) = s.app.layout.canvas.center();
    drag(&mut s, &[(x, y), (x + 100.0, y)]);
    s.draw("edit compared");
    s.click(Id::Compare);
    s.app.act(Action::Undo);
    s.edited();
    assert!(at(&s.draw("edit undone"), middle)[1].abs_diff(before[1]) < 3);
    s.app.act(Action::Redo);

    for (room, name) in [
        (Room::Color, "edit colour"),
        (Room::Look, "edit look"),
        (Room::Erase, "edit erase offer"),
        (Room::Behind, "edit background offer"),
    ] {
        s.click(Id::Room(room));
        s.edited();
        if room == Room::Look {
            s.click(Id::Cell(5));
            s.edited();
        }
        s.draw(name);
    }

    // What is taken back by hand leaves no step.
    s.click(Id::Room(Room::Color));
    let steps = s.app.editor.as_ref().unwrap().steps.len();
    s.app.act(Action::Go(4));
    assert_eq!(s.app.editor.as_ref().unwrap().steps.len(), steps + 1);
    s.app.act(Action::Go(-4));
    assert_eq!(s.app.editor.as_ref().unwrap().steps.len(), steps);

    // Small spots need no network.
    s.click(Id::Room(Room::Erase));
    s.click(Id::Later);
    let (x, y) = s.app.layout.canvas.center();
    s.draw("edit erase");
    drag(&mut s, &[(x, y), (x + 40.0, y)]);
    std::thread::sleep(Duration::from_millis(400));
    s.draw("edit erasing");
    s.edited();
    assert_eq!(s.app.editor.as_ref().unwrap().recipe.patches.len(), 1);

    s.click(Id::Room(Room::Hide));
    drag(&mut s, &[(x - 200.0, y - 60.0), (x - 60.0, y + 60.0)]);
    s.edited();
    s.draw("edit hidden");

    s.click(Id::Room(Room::Draw));
    drag(&mut s, &[(x - 100.0, y - 100.0), (x + 100.0, y - 60.0), (x + 200.0, y - 120.0)]);
    s.edited();
    s.draw("edit drawing");

    // Half as wide.
    s.click(Id::Room(Room::Crop));
    s.edited();
    let c = s.app.crop_on_screen().unwrap();
    drag(&mut s, &[(c.right(), c.center().1), (c.center().0, c.center().1)]);
    s.edited();
    s.draw("edit crop");
    let e = s.app.editor.as_ref().unwrap();
    let (w, h) = e.recipe.geometry.result(e.size);
    assert!(w.abs_diff(450) <= 4 && h == 600, "{w} × {h}");
    s.click(Id::Room(Room::Light));
    s.edited();
    s.draw("edit cropped");

    // Nothing is lost without asking.
    s.app.act(Action::Escape);
    s.draw("edit question");
    assert!(s.app.question.is_some());
    // The second time it only leads back.
    s.app.act(Action::Escape);
    assert!(s.app.question.is_none() && s.app.editor.is_some());
    assert!(s.app.editor.is_some() && !s.app.may_close());
    s.click(Id::No);

    s.app.effects.clear();
    s.app.act(Action::Keep { copy: false });
    let save = s.saved();
    assert!(save.replace && save.format == Format::Bmp);
    std::fs::write(&file, save.data.as_slice()).unwrap();
    s.app.on_saved(file.clone(), Some(file.clone()));
    assert!(s.app.editor.is_none());
    s.wait(|a| a.picture().is_some_and(|p| p.size == (w, h)));
    s.settle();
    s.draw("edit saved");
    assert!(s.app.may_close());
}

#[test]
fn a_tall_photo_is_edited() {
    let folder = Folder::new("editing-tall");
    let mut s = Scene::new(&folder.file(5), false, Backdrop::Mica);
    // What was drawn outside goes on in the editor.
    s.click(Id::Draw);
    let (x, y) = s.app.layout.canvas.center();
    drag(&mut s, &[(x - 80.0, y), (x + 80.0, y)]);
    s.app.act(Action::Edit);
    s.edited();
    assert_eq!(s.app.editor.as_ref().unwrap().recipe.strokes.len(), 1);
    s.draw("tall light");
    for (room, name) in [
        (Room::Crop, "tall crop"),
        (Room::Color, "tall colour"),
        (Room::Look, "tall look"),
        (Room::Draw, "tall draw"),
        (Room::Erase, "tall erase"),
        (Room::Hide, "tall hide"),
    ] {
        s.click(Id::Room(room));
        s.edited();
        s.draw(name);
    }
    // Nothing new was done, so there is nothing to ask.
    s.app.act(Action::Escape);
    assert!(s.app.editor.is_none() && s.app.question.is_none());
    assert_eq!(s.app.strokes().len(), 1);

    // Turned before: it is edited as it is seen.
    s.app.act(Action::Rotate(1));
    s.settle();
    s.app.act(Action::Edit);
    s.edited();
    let e = s.app.editor.as_ref().unwrap();
    assert_eq!(e.recipe.geometry.result(e.size), (900, 600));
    s.draw("tall turned");
}

#[test]
fn edits_are_applied_to_many() {
    let folder = Folder::new("editing-many");
    let mut s = Scene::new(&folder.file(0), true, Backdrop::Mica);
    s.app.act(Action::Edit);
    s.edited();
    s.app.act(Action::Go(5));
    s.edited();
    s.app.act(Action::CopyEdits);
    s.app.effects.clear();
    s.app.apply_for_test(vec![folder.file(1), folder.file(2)]);
    for n in [1, 2] {
        let save = s.saved();
        assert_eq!(save.path, folder.file(n));
        assert!(save.replace && save.format == Format::Bmp);
        assert!(!save.data.as_slice().is_empty());
        s.draw("applying");
        s.app.on_saved(folder.file(n), Some(folder.file(n)));
    }
    assert!(s.app.notice().is_some_and(|n| n.ended == Some(true)));
    s.draw("applied");
}

#[test]
fn downloads_are_told() {
    use crate::fetch::{Brain, Progress};
    let folder = Folder::new("downloads");
    let mut s = Scene::new(&folder.file(4), true, Backdrop::Mica);
    s.app.act(Action::Edit);
    s.edited();
    s.click(Id::Room(Room::Erase));
    let going = Progress::Loading { done: 91_000_000, speed: 7.4e6 };
    s.app.fetch_for_test(Brain::Eraser, going);
    s.draw("download in the editor");
    assert!(s.app.is_getting(Brain::Eraser));
    // It goes on after leaving.
    s.app.act(Action::Escape);
    s.settle();
    s.draw("download outside");
    s.app.act(Action::Gallery);
    s.settle();
    s.draw("download gallery");
    assert!(s.app.layout.rect(Id::NoticeStop).is_some());
    s.app.fetch_for_test(Brain::Eraser, Progress::Failed);
    s.draw("download failed");
    assert!(s.app.notice().is_some_and(|n| n.ended == Some(false)));
    s.app.on_timer(Timer::News);
    assert!(s.app.notice().is_none());
}

/// Needs both networks in the folder `MITE_MODELS`.
#[test]
#[ignore]
fn the_networks_are_used() {
    let folder = Folder::new("networks");
    let mut s = Scene::new(&folder.file(4), true, Backdrop::Mica);
    s.app.act(Action::Settings);
    s.settle();
    s.draw("settings stored");
    s.app.act(Action::Escape);
    s.app.act(Action::Edit);
    s.edited();
    s.click(Id::Room(Room::Behind));
    s.click(Id::Cell(2));
    s.draw("network cutting");
    s.edited();
    assert!(s.app.editor.as_ref().unwrap().recipe.is_transparent());
    s.draw("network cut");
    s.click(Id::Cell(1));
    s.edited();
    s.draw("network blurred");
    s.click(Id::Cell(0));
    s.edited();
    s.click(Id::Room(Room::Erase));
    let r = s.app.layout.canvas;
    let (x, y) = (r.x + r.w * 0.64, r.y + r.h * 0.28);
    let spot: Vec<_> =
        (0..40).map(|i| (x + 60.0 * (i as f32 * 0.9).sin(), y - 50.0 + 2.5 * i as f32)).collect();
    drag(&mut s, &spot);
    s.draw("network erasing");
    s.edited();
    s.draw("network erased");
    s.click(Id::Room(Room::Hide));
    s.click(Id::Cell(3));
    s.edited();
    s.click(Id::Cell(4));
    s.edited();
}

/// Needs a new folder `MITE_ORIGINALS`, and leaves files in the Recycle Bin.
#[test]
#[ignore]
fn the_original_comes_back() {
    let folder = Folder::new("originals");
    let file = folder.file(0);
    let first = std::fs::read(&file).unwrap();
    let mut s = Scene::new(&file, true, Backdrop::Mica);
    let owner = windows::Win32::Foundation::HWND::default();
    for _ in 0..2 {
        s.app.act(Action::Edit);
        s.edited();
        s.app.act(Action::Go(10));
        s.edited();
        s.app.effects.clear();
        s.app.act(Action::Keep { copy: false });
        let save = s.saved();
        let to = crate::shell::save(owner, &save).unwrap();
        assert_eq!(to.as_ref(), Some(&file));
        s.app.on_saved(file.clone(), to);
        s.wait(|a| a.picture().is_some());
        s.settle();
        assert_ne!(std::fs::read(&file).unwrap(), first);
        assert!(s.app.has_original());
    }
    s.app.effects.clear();
    s.app.act(Action::Revert);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::Revert(p) if *p == file)));
    assert!(crate::shell::revert(owner, &file));
    s.app.on_reverted(&file);
    assert_eq!(std::fs::read(&file).unwrap(), first);
    assert!(!s.app.has_original());
}

/// Colours of one photo on another: `MITE_COLORS` is a list of pairs, and what
/// comes of them is put where the frames go.
#[test]
#[ignore]
fn colours_of_photos() {
    use crate::edit::{Borrowed, Recipe, palette};
    // SAFETY: first COM call of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let f = decode::factory().unwrap();
    for (n, pair) in std::env::var("MITE_COLORS").unwrap().split(';').enumerate() {
        let (a, b) = pair.split_once(',').unwrap();
        let open = |p: &str| decode::decode(&f, Path::new(p), Some((900, 900))).unwrap();
        let (a, b) = (open(a).pixels, open(b).pixels);
        let borrowed =
            Some(std::sync::Arc::new(Borrowed { palette: palette(&b), name: String::new() }));
        let r = Recipe { borrowed, ..Recipe::default() };
        let begun = Instant::now();
        let new = r.colored(&a, (a.w, a.h));
        eprintln!("{:?}", begun.elapsed());
        for (p, name) in [(&a, "a"), (&b, "b"), (&new, "c")] {
            let out = std::env::var("MITE_SHOTS").unwrap();
            let path = Path::new(&out).join(format!("colours {n}{name}.raw"));
            let mut data = [p.w.to_le_bytes(), p.h.to_le_bytes()].concat();
            data.extend(&p.data);
            std::fs::write(path, data).unwrap();
        }
    }
}

/// Needs `target/faces/selfie.jpg`, a photo with a crowd.
#[test]
#[ignore]
fn faces_are_hidden() {
    let folder = Folder::new("faces");
    let file = folder.0.join("picture 60.jpg");
    std::fs::copy("target/faces/selfie.jpg", &file).unwrap();
    let mut s = Scene::with(&file, true, Backdrop::Mica, PICTURES + 1);
    s.app.act(Action::Edit);
    s.edited();
    s.click(Id::Room(Room::Hide));
    s.click(Id::Cell(1));
    s.click(Id::Cell(3));
    s.edited();
    assert!(s.app.editor.as_ref().unwrap().recipe.hidden.len() > 100);
    s.draw("faces hidden");
}

#[test]
fn an_edited_photo_stays_where_it_is() {
    for n in [4, 5] {
        let folder = Folder::new(&format!("rooms-{n}"));
        let mut s = Scene::new(&folder.file(n), true, Backdrop::Mica);
        s.app.act(Action::Edit);
        s.edited();
        let mut places = Vec::new();
        for room in Room::ALL {
            s.click(Id::Room(room));
            s.edited();
            let e = s.app.editor.as_ref().unwrap();
            let r = e.view.image_rect(&s.app.edit_stage().unwrap());
            places.push([r.x, r.y, r.w, r.h].map(f32::round));
        }
        assert!(places.iter().all(|p| *p == places[0]), "{places:?}");
    }
}

#[test]
fn text_is_picked() {
    use crate::ocr::{Reading, Slab};
    let folder = Folder::new("text");
    let mut s = Scene::new(&folder.file(4), true, Backdrop::Mica);
    let (w, h) = s.app.shown_size().unwrap();
    let line = |y: f32, w: f32| Slab { x: 60.0 + w / 2.0, y, w, h: 30.0, angle: 0.0 };
    let turned = Slab { x: w as f32 * 0.7, y: h as f32 * 0.5, w: 330.0, h: 34.0, angle: 0.4 };
    let lines = [
        ("Sales have grown by 50 % compared", line(80.0, 560.0)),
        ("to last year.", line(120.0, 200.0)),
        ("Another paragraph", line(260.0, 290.0)),
        ("turned text", turned),
    ];
    s.app.read_for_test(Reading::made_of(&lines, (w, h)));
    s.settle();
    assert_eq!(s.app.reading().unwrap().blocks.len(), 3);
    s.draw("text read");

    let stage = s.app.stage().unwrap();
    let r = s.app.view.image_rect(&stage);
    let k = r.w / w as f32;
    let at = |x: f32, y: f32| (r.x + x * k, r.y + y * k);
    let copied = |s: &mut Scene| {
        let text = s.app.effects.drain(..).rev().find_map(|e| match e {
            Effect::CopyText(t, _) => Some(t),
            _ => None,
        });
        text.unwrap_or_default()
    };
    s.app.effects.clear();
    drag(&mut s, &[at(60.0, 80.0), at(200.0, 90.0), at(160.0, 121.0)]);
    s.draw("text picked");
    assert_eq!(copied(&mut s), "", "only picked so far");
    s.app.act(Action::Copy);
    let some = copied(&mut s);
    assert!(some.starts_with("Sales have grown by 50 % compared to la"), "{some}");
    s.app.act(Action::CopyPicked);
    assert_eq!(copied(&mut s), some);
    // A click means all of it, and shows that.
    drag(&mut s, &[at(100.0, 80.0)]);
    assert_eq!(copied(&mut s), "Sales have grown by 50 % compared to last year.");
    s.app.act(Action::CopyPicked);
    assert_eq!(copied(&mut s), "Sales have grown by 50 % compared to last year.");
    let (x, y) = at(80.0, 80.0);
    s.app.on_double_click(x, y);
    assert_eq!(copied(&mut s), "Sales");
    s.app.act(Action::PickAll);
    s.app.act(Action::Copy);
    assert!(copied(&mut s).contains("last year.\r\n\r\nAnother"));
    s.click(Id::PanelMarkdown);
    assert!(copied(&mut s).contains("last year.\n\n"));
    let (r, _) = s.app.passage_rect(1);
    s.app.on_mouse_move(r.x + 20.0, r.center().1);
    s.settle();
    s.draw("text panel");
    s.app.on_mouse_down(r.x + 20.0, r.center().1);
    s.app.on_mouse_up(r.x + 20.0, r.center().1);
    assert_eq!(copied(&mut s), "Another paragraph");
    // Beside the text, the picture is still a picture.
    drag(&mut s, &[at(w as f32 * 0.5, h as f32 * 0.9)]);
    assert!(s.app.picked_on_screen().is_empty() && copied(&mut s).is_empty());
    // Not the picture, either.
    s.app.effects.clear();
    s.app.act(Action::CopyPicked);
    assert_eq!(s.app.toast.as_deref(), Some(s.app.s.pick_first));
    assert!(!s.app.effects.iter().any(|e| matches!(e, Effect::CopyFiles(..))));
    // The wheel only zooms, whatever it does otherwise.
    let (x, y) = at(w as f32 * 0.5, h as f32 * 0.9);
    let (index, scale) = (s.app.index(), s.app.view.image_rect(&stage).w);
    s.app.on_wheel(x, y, 2.0, false, true);
    s.app.on_wheel(x, y, 1.0, true, false);
    assert!(s.app.index() == index && s.app.shows_text());
    s.settle();
    assert!(s.app.view.image_rect(&s.app.stage().unwrap()).w > scale);
}

#[test]
fn codes_lead_somewhere() {
    let folder = Folder::new("codes");
    std::fs::write(folder.file(4), bmp(&crate::codes::tests::picture(6.0, 0.2))).unwrap();
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
        s.wait(|a| !a.codes().is_empty());
        let (x, y) = s.app.view.image_rect(&s.app.stage().unwrap()).center();
        assert!(s.app.code_card().is_none());
        s.app.on_mouse_move(x, y);
        s.settle();
        let (_, card) = s.app.code_card().unwrap();
        // On the way to the card it stays.
        s.app.on_mouse_move(card.center().0, card.y - 3.0);
        s.app.on_mouse_move(card.center().0, card.center().1);
        s.settle();
        s.draw(if dark { "code dark" } else { "code light" });
        assert_eq!(s.app.hover, Some(Id::CodeCard));
        s.app.effects.clear();
        s.app.on_mouse_down(card.center().0, card.center().1);
        s.app.on_mouse_up(card.center().0, card.center().1);
        let leads = |e: &Effect| matches!(e, Effect::OpenLink(l) if l == "https://github.com/0MDP");
        assert!(s.app.effects.iter().any(leads));
        s.app.on_mouse_move(card.x - 100.0, 200.0);
        assert!(s.app.code_card().is_none());
        s.app.act(Action::Rotate(1));
        s.wait(|a| !a.codes().is_empty());
        s.app.act(Action::Go(1));
        assert!(s.app.codes().is_empty());
    }
}

#[test]
fn networks_are_offered_once() {
    let folder = Folder::new("offer");
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
        let settings = Settings { asked_text: false, ..s.app.settings() };
        assert!(s.app.settings().asked_text);
        s.app = {
            let theme = s.app.theme;
            let mut app =
                App::new(Loader::new((1920, 1080)), strings(settings.language), theme, settings);
            app.size = (1560, 820);
            app.set_renderer(s.app.gfx.take().unwrap());
            app.open(folder.file(4));
            app
        };
        s.wait(|a| a.picture().is_some());
        s.settle();
        s.app.act(Action::Ocr);
        s.settle();
        s.hover(Id::Want(1));
        s.draw(if dark { "offer dark" } else { "offer light" });
        assert_eq!(s.app.question.as_ref().unwrap().wants, [true, false]);
        s.click(Id::Want(0));
        assert_eq!(s.app.question.as_ref().unwrap().wants, [false, false]);
        s.app.effects.clear();
        s.click(Id::No);
        assert!(s.app.effects.iter().any(|e| matches!(e, Effect::SaveSettings)));
        assert!(s.app.question.is_none() && s.app.settings().asked_text);
        s.wait(|a| !matches!(a.text, TextScan::Running));
        s.app.act(Action::Ocr);
        s.app.act(Action::Ocr);
        assert!(s.app.question.is_none());
    }
}

/// Whether pictures are to be found by what they show is asked once, too.
#[test]
fn a_better_search_is_offered_once() {
    let folder = Folder::new("offer search");
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
        let settings = Settings { asked_search: false, ..s.app.settings() };
        s.app = {
            let theme = s.app.theme;
            let mut app =
                App::new(Loader::new((1920, 1080)), strings(settings.language), theme, settings);
            app.size = (1560, 820);
            app.set_renderer(s.app.gfx.take().unwrap());
            app.open(folder.file(4));
            app
        };
        s.wait(|a| a.files.len() == PICTURES);
        s.click(Id::Gallery);
        s.wait(|a| a.gallery.loaded);
        s.app.act(Action::Search);
        assert_eq!(s.app.question.as_ref().map(|q| &q.about), Some(&About::Finding));
        s.settle();
        s.draw(if dark { "offer search dark" } else { "offer search light" });
        s.app.effects.clear();
        assert_eq!(s.app.question.as_ref().unwrap().wants, [true, true]);
        s.click(Id::No);
        assert!(s.app.effects.iter().any(|e| matches!(e, Effect::SaveSettings)));
        assert!(s.app.question.is_none() && s.app.settings().asked_search);
        // One can type at once.
        s.app.type_text("picture 00");
        s.wait(|a| a.gallery.files().len() == 1);
    }
}

/// Nothing that explains something may be cut off.
#[test]
fn explanations_fit() {
    let folder = Folder::new("texts");
    let s = Scene::new(&folder.file(4), true, Backdrop::Mica);
    let g = s.app.gfx.as_ref().unwrap();
    let mut long = Vec::new();
    for language in [Language::English, Language::Russian] {
        let s = strings(language);
        let questions = [
            s.edits_lost,
            s.edits_note,
            s.apply_note,
            s.ask_networks_note,
            s.ask_search_note,
            s.ask_hide_note,
            s.ask_scan_note,
            s.ask_scan_later_note,
            s.ask_likeness_note,
            s.ask_texts_note,
            s.ask_texts_get,
            s.forget_texts_note,
            s.delete_alike_note,
            s.without_text,
            s.without_formulas,
            s.without_eraser,
            s.without_cutter,
            s.without_search,
            s.ask_no_icons_note,
            s.unsaved_note,
            s.discard_note,
            s.delete_note,
        ];
        let cards = [s.looking_for_server, s.checking_file, s.fetched_note, s.not_fetched_note];
        let settings = [
            s.wheel_zooms_note,
            s.wheel_leafs_note,
            s.shades_note,
            s.rounded_note,
            s.quick_draw_note,
            s.enlarge_note,
            s.endless_note,
            s.autoplay_note,
            s.even_note,
            s.site_icons_note,
            s.icons_shown,
            s.icons_usual,
            s.icons_missing,
            s.ask_delete_note,
            s.find_text_note,
        ];
        let options = [s.islands_note, s.floating_note];
        let abouts = [
            s.about_text,
            s.about_formulas,
            s.about_eraser,
            s.about_cutter,
            s.about_search,
            s.about_people,
        ];
        let models = [
            s.model_text,
            s.model_formulas,
            s.model_eraser,
            s.model_cutter,
            s.model_search,
            s.model_people,
        ];
        let downloads = [
            s.getting_text,
            s.getting_formulas,
            s.getting_eraser,
            s.getting_cutter,
            s.getting_search,
            s.getting_people,
        ];
        let all = [
            (&questions[..], 364.0),
            (&cards[..], 270.0),
            (&settings[..], 208.0),
            (&options[..], 170.0),
            (&abouts[..], 300.0),
        ];
        // A row in the settings, and the notice about a download.
        for (texts, room) in [(&models[..], 254.0), (&downloads[..], 236.0)] {
            let wide = |t: &&&str| g.text_width(t, gfx::Font::Strong) > room;
            long.extend(texts.iter().filter(wide).copied());
        }
        for (texts, room) in all {
            let wide = |t: &&&str| g.text_width(t, gfx::Font::Caption) > room;
            long.extend(texts.iter().filter(wide).copied());
        }
        let titles = [
            s.wheel_leafs,
            s.shades,
            s.quick_draw,
            s.site_icons,
            s.even,
            s.autoplay,
            s.ask_delete,
            s.find_text,
        ];
        let wide = |t: &&&str| g.text_width(t, gfx::Font::Strong) > 208.0;
        long.extend(titles.iter().filter(wide).copied());
    }
    assert!(long.is_empty(), "{long:#?}");
}

/// Few new pictures are looked at without a word, many are asked about.
#[test]
fn only_many_new_pictures_are_asked_about() {
    use crate::fetch::{Brain, Progress};
    let folder = Folder::new("many new");
    for dark in [true, false] {
        let name = |s: &str| format!("{s} {}", if dark { "dark" } else { "light" });
        let gallery = || {
            let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
            // Asks the same while it arrives.
            s.app.fetch_for_test(Brain::Search, Progress::Loading { done: 90_000_000, speed: 9e6 });
            s.app.scan = Some(Pace::Fast);
            s.click(Id::Gallery);
            s.wait(|a| a.gallery.loaded);
            s
        };
        let mut s = gallery();
        s.click(Id::Search);
        assert!(s.app.question.is_none() && s.app.typing());

        let mut s = gallery();
        let many = Scan { task: Task::See, left: 0, all: 0, waiting: 340 };
        s.app.seen_for_test(many);
        s.click(Id::Search);
        s.draw(&name("ask many new"));
        let about = |s: &Scene| s.app.question.as_ref().map(|q| q.about.clone());
        assert_eq!(about(&s), Some(About::Scanning(Pace::Fast)), "the same as before");
        s.app.effects.clear();
        s.click(Id::Yes);
        assert!(s.app.typing() && s.app.settings().scan_on.is_some());

        // Reading them is something to be asked about once.
        let mut s = gallery();
        s.app.find_text = None;
        s.click(Id::Search);
        s.draw(&name("ask texts"));
        assert_eq!(about(&s), Some(About::Texts));
        s.click(Id::No);
        assert!(s.app.typing() && s.app.settings().find_text == Some(false));
    }
}

/// Pictures of a few pixels can be left out, whatever their format.
/// Whoever cannot see the window is told what is in it, and can use it.
#[test]
fn a_screen_reader_knows_everything() {
    let folder = Folder::new("voice");
    let mut s = Scene::new(&folder.file(4), true, Backdrop::Mica);
    let wrong = std::cell::RefCell::new(Vec::new());
    let check = |s: &mut Scene, at: &str| {
        let mut wrong = wrong.borrow_mut();
        let mut ensure = |good: bool, what: String| {
            if !good {
                wrong.push(format!("{at}: {what}"));
            }
        };
        let all = s.parts();
        if std::env::var_os("MITE_SHOTS").is_some() {
            println!("---- {at}");
            for p in &all {
                let (on, value) = (p.on, p.at.map(|v| (v * 100.0).round()));
                println!("{:?} {:?} on {on:?} at {value:?} of {:?}", p.role, p.name, p.count);
            }
        }
        for p in &all {
            ensure(!p.name.is_empty(), format!("{:?} has no name", p.what));
            let known = p.on.is_some() || !matches!(p.role, Role::Switch | Role::Option);
            ensure(known, format!("{:?} is neither on nor off", p.what));
            ensure(p.at.is_some() || p.role != Role::Slider, format!("where is {:?}", p.what));
        }
        let mut numbers: Vec<_> = all.iter().map(|p| p.what.number()).collect();
        numbers.sort_unstable();
        numbers.dedup();
        ensure(numbers.len() == all.len(), "two parts are the same".to_owned());
        all
    };
    let all = check(&mut s, "picture");
    assert_eq!(all[0].count, Some((5, PICTURES)));
    s.app.act(Action::Info);
    s.settle();
    check(&mut s, "information");
    s.app.act(Action::Info);
    s.click(Id::More);
    let all = check(&mut s, "menu");
    assert!(all.iter().any(|p| p.role == Role::MenuItem));
    s.app.act(Action::Escape);

    // The keyboard alone: to a button, and to press it.
    let tab = |back: bool| FocusKey::Tab { back };
    for _ in 0..60 {
        assert!(s.app.focus_key(tab(false)));
        if s.app.focused() == What::Button(Id::Filmstrip) {
            break;
        }
    }
    s.settle();
    s.draw("focus");
    let film = s.app.layout.rect(Id::Film).is_some();
    assert!(s.app.focus_key(FocusKey::Press));
    s.settle();
    assert_ne!(s.app.layout.rect(Id::Film).is_some(), film);
    assert_eq!(s.app.focused(), What::Button(Id::Filmstrip), "it stays there");
    // The arrow keys still turn the pages.
    assert!(!s.app.focus_key(FocusKey::Step(1.0)));
    assert!(matches!(s.app.focused(), What::Content(_)));
    s.app.focus_on(Some(What::Button(Id::Slider)));
    let zoom = s.app.view.target_scale();
    assert!(s.app.focus_key(FocusKey::Step(1.0)));
    assert!(s.app.view.target_scale() > zoom);
    s.settle();

    s.app.act(Action::SaveAs);
    s.wait(|a| a.export.as_ref().is_some_and(|e| e.is_ready()));
    s.settle();
    check(&mut s, "saving");
    s.app.act(Action::Escape);
    s.app.act(Action::Edit);
    s.edited();
    for room in [Room::Light, Room::Color, Room::Look, Room::Crop, Room::Draw, Room::Hide] {
        s.click(Id::Room(room));
        s.edited();
        check(&mut s, &format!("editor {room:?}"));
    }
    s.app.act(Action::Escape);
    s.settle();
    s.app.act(Action::Draw);
    s.settle();
    check(&mut s, "drawing");
    s.app.act(Action::Draw);

    s.app.act(Action::Settings);
    for topic in Topic::ALL {
        s.app.act(Action::Topic(topic));
        s.settle();
        check(&mut s, &format!("settings {topic:?}"));
    }
    // What is reached can be seen.
    for _ in 0..80 {
        s.app.focus_key(tab(false));
        s.settle();
        if let (What::Button(id), Some(area)) = (s.app.focused(), s.app.layout.settings)
            && crate::ui::is_setting(id)
        {
            let r = s.app.layout.rect(id).unwrap();
            assert!(r.y >= area.y - 1.0 && r.bottom() <= area.bottom() + 1.0, "{id:?}");
        }
    }
    s.app.act(Action::Settings);
    s.settle();
    s.app.act(Action::Welcome);
    s.settle();
    for page in 0..8 {
        if s.app.welcome.is_none() {
            break;
        }
        check(&mut s, &format!("welcome {page}"));
        s.app.act(Action::Onward);
        s.settle();
    }
    s.app.welcome = None;
    s.app.question = None;
    s.app.relayout();

    s.app.act(Action::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.settle();
    let all = check(&mut s, "gallery");
    let tiles: Vec<_> = all.iter().filter(|p| p.role == Role::Tile).collect();
    assert!(tiles.len() > 5);
    let (number, name) = (tiles[2].what.number(), tiles[2].name.clone());
    s.app.focus_number(number);
    let now = s.parts();
    assert_eq!(s.app.focused_in(&now).map(|p| &p.name), Some(&name));
    s.app.press_number(number);
    s.settle();
    assert!(!s.app.browsing);
    assert_eq!(s.parts()[0].name, name);

    // After a crash.
    s.app.offer_report("https://example.com".to_owned());
    s.settle();
    s.draw("crashed");
    check(&mut s, "crashed");
    let wrong = wrong.take();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn icons_are_left_out() {
    let folder = Folder::new("icons");
    let icon = folder.0.join("icon.bmp");
    std::fs::write(&icon, bmp(&painting(1, 100, 100))).unwrap();
    std::fs::write(folder.0.join("larger.bmp"), bmp(&painting(2, 200, 200))).unwrap();
    for dark in [true, false] {
        let mut s = Scene::new_with(&folder.file(4), dark, PICTURES + 2);
        s.click(Id::Gallery);
        s.wait(|a| a.gallery.files().len() == PICTURES + 2);
        s.settle();
        s.click(Id::Formats);
        let count = |a: &App| {
            let items = &a.menu.as_ref().unwrap().items;
            items.iter().find(|i| i.action == Action::Small).unwrap().keys.clone()
        };
        s.wait(|a| count(a) == "1");
        let (x, y) = row_of(&s.app, Action::Small);
        s.app.on_mouse_move(x, y);
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_up(x, y);
        s.wait(|a| a.gallery.files().len() == PICTURES + 1);
        assert!(s.app.gallery.index_of(&icon).is_none() && s.app.menu.is_some());
        s.settle();
        s.draw(if dark { "icons dark" } else { "icons light" });

        // Files of that format go along, but can also be switched alone.
        let toggle = |s: &mut Scene, action: Action| {
            let (x, y) = row_of(&s.app, action);
            s.app.on_mouse_move(x, y);
            s.app.on_mouse_down(x, y);
            s.app.on_mouse_up(x, y);
        };
        let shows = |a: &App| [crate::catalog::SMALL, "ico"].map(|ext| a.how.shows(ext));
        toggle(&mut s, Action::Small);
        assert_eq!(shows(&s.app), [true, true]);
        s.app.act(Action::Escape);
        s.app.how.show("ico", false);
        assert_eq!(shows(&s.app), [true, false]);
        s.click(Id::Formats);
        toggle(&mut s, Action::Small);
        assert_eq!(shows(&s.app), [false, false]);

        // Up to which size is up to the user.
        s.app.act(Action::Escape);
        s.app.act(Action::Settings);
        s.settle();
        s.app.act(Action::Topic(Topic::Gallery));
        s.settle();
        let track = crate::ui::volume_track(s.app.layout.rect(Id::IconSide).unwrap());
        s.draw(if dark { "icon side dark" } else { "icon side light" });
        let y = track.center().1;
        s.app.on_mouse_down(track.center().0, y);
        s.app.on_mouse_move(track.right() - 40.0, y);
        s.app.on_mouse_up(track.right() - 40.0, y);
        assert!(s.app.how.small_side > 200, "{}", s.app.how.small_side);
        s.wait(|a| a.gallery.files().len() == PICTURES);
        let settings = s.app.settings();
        assert_eq!(settings.how.small_side, s.app.how.small_side);
        assert!(!settings.how_at(&s.app.gallery.place).shows(crate::catalog::SMALL));
    }
}

/// What was found says why, also further down, and what is typed can be selected.
#[test]
fn found_parts_and_typed_text() {
    let folder = Folder::new("found");
    let paths = |all: std::ops::Range<usize>| all.map(|n| folder.file(n)).collect::<Vec<_>>();
    let hits = Hits { written: paths(0..14), seen: paths(14..24), ..Hits::default() };
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
        s.click(Id::Gallery);
        s.wait(|a| a.gallery.loaded);
        s.app.act(Action::Search);
        s.app.type_text("два слова");
        s.wait(|a| !a.is_listing());
        s.app.alike_for_test(&hits);
        s.settle();
        assert!(s.app.gallery.stuck().is_none(), "it is still where it belongs");
        s.draw(if dark { "found dark" } else { "found light" });
        let (x, y) = s.app.layout.canvas.center();
        s.app.on_wheel(x, y, -2.0, false, false);
        s.settle();
        assert_eq!(s.app.gallery.stuck().map(|h| h.0), Some(&crate::catalog::Heading::Written));
        s.draw(if dark { "stuck dark" } else { "stuck light" });
        let band = s.app.gallery.band().unwrap();
        let there = |y: f32| s.app.gallery.picture_at(band.x + 60.0, y);
        assert!(there(band.bottom() - 2.0).is_none() && there(band.bottom() + 2.0).is_some());

        // With the mouse: a part, then a word.
        let search = s.app.layout.rect(Id::Search).unwrap();
        let y = search.center().1;
        let picked = |a: &App| a.search.text()[a.search.selected()].to_owned();
        s.app.on_mouse_down(search.right() - 30.0, y);
        s.app.on_mouse_move(search.x, y);
        s.app.on_mouse_up(search.x, y);
        assert_eq!(picked(&s.app), "два слова");
        s.app.on_mouse_down(search.x + 34.0, y);
        s.app.on_mouse_up(search.x + 34.0, y);
        assert_eq!(picked(&s.app), "");
        s.app.on_double_click(search.x + 40.0, y);
        assert_eq!(picked(&s.app), "два");
        s.draw(if dark { "selected dark" } else { "selected light" });
        s.app.effects.clear();
        assert!(s.app.copy_typed());
        assert!(s.app.effects.iter().any(|e| matches!(e, Effect::CopyText(t, _) if t == "два")));
        s.app.type_text("три");
        assert_eq!(s.app.search.text(), "три слова");
    }
}

/// Pictures of which there are several can be reduced to the best one.
#[test]
fn only_the_best_is_kept() {
    let folder = Folder::new("alike");
    let paths = |all: &[usize]| all.iter().map(|n| folder.file(*n)).collect::<Vec<_>>();
    let hits = || Hits {
        sets: vec![paths(&[4, 8, 12]), paths(&[5, 9]), paths(&[2, 6, 10, 14, 18])],
        seen: paths(&[4, 8, 12, 0, 16]),
        ..Hits::default()
    };
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
        s.click(Id::Gallery);
        s.wait(|a| a.gallery.loaded);
        s.settle();
        s.draw(if dark { "tabs dark" } else { "tabs light" });
        // Without its network there is only a question.
        s.click(Id::Tab(Tab::Alike));
        assert_eq!(s.app.question.as_ref().map(|q| &q.about), Some(&About::Likeness));
        s.click(Id::No);
        assert!(s.app.only == Only::Everything);
        s.wait(|a| a.gallery.files().len() == PICTURES);

        s.app.set_only(Only::Alike);
        s.wait(|a| !a.is_listing());
        s.app.alike_for_test(&hits());
        s.settle();
        assert!(s.app.layout.rect(Id::Sort).is_none() && s.app.gallery.files().len() == 10);
        let heading = s.app.gallery.headings().nth(1).unwrap();
        assert_eq!(heading.1, 3..5);
        let (x, y) = s.app.best_button(&heading.1, heading.2).center();
        s.app.on_mouse_move(x, y);
        s.settle();
        s.draw(if dark { "alike dark" } else { "alike light" });
        s.app.effects.clear();
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_up(x, y);
        let about = s.app.question.as_ref().map(|q| q.about.clone());
        assert_eq!(about, Some(About::DeletingAlike(paths(&[9]))), "asks even about one");
        s.click(Id::Yes);
        let deleted = |e: &Effect| matches!(e, Effect::Recycle(all) if *all == paths(&[9]));
        assert!(s.app.effects.iter().any(deleted));
        // The one that is left is like no other any more.
        s.app.on_deleted(&folder.file(9));
        assert_eq!(s.app.gallery.files().len(), 8);

        s.click(Id::Spare);
        assert_eq!(s.app.chosen_count(), 6);
        let warning = s.app.s.chosen_alike;
        assert!(has_toast(&s, warning), "nobody has looked at them");
        s.draw(if dark { "spare dark" } else { "spare light" });
        s.app.act(Action::Escape);
        s.app.act(Action::Escape);
        assert!(s.app.only == Only::Everything && s.app.browsing);

        s.wait(|a| a.gallery.files().len() == PICTURES);
        s.app.set_only(Only::Like(folder.file(4)));
        s.wait(|a| !a.is_listing());
        s.app.alike_for_test(&hits());
        s.settle();
        s.draw(if dark { "like one dark" } else { "like one light" });
        assert_eq!(s.app.gallery.files()[0].path, folder.file(4));
        s.app.act(Action::Search);
        assert!(s.app.only == Only::Everything && s.app.typing());
    }
}

/// Whoever is on several pictures is listed, and can be given a name.
#[test]
fn people_are_listed_and_named() {
    let folder = Folder::new("people");
    let person = |n: usize, name: &str, count: usize| Person {
        id: (n as u64, 0),
        name: name.to_owned(),
        hidden: false,
        cover: folder.file(n),
        at: Rect::new(0.3, 0.2, 0.3, 0.3),
        files: (n..n + count).map(|n| folder.file(n)).collect(),
        faces: vec![(n as u64, 0)],
    };
    let all = || {
        let names = ["Анна", "Пётр Иванович Длиннофамильный", "", "", "", "", "", "", ""];
        names.iter().enumerate().map(|(n, name)| person(n * 3, name, 12 - n)).collect()
    };
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
        s.click(Id::Gallery);
        s.wait(|a| a.gallery.loaded);
        // Without its network there is only a question.
        s.click(Id::Tab(Tab::People));
        assert_eq!(s.app.question.as_ref().map(|q| &q.about), Some(&About::People));
        s.draw(if dark { "ask people dark" } else { "ask people light" });
        s.click(Id::No);
        assert!(s.app.only == Only::Everything);
        s.wait(|a| a.gallery.files().len() == PICTURES);

        s.app.set_only(Only::People(false));
        s.wait(|a| !a.is_listing());
        s.app.people_for_test(all());
        assert!(s.app.layout.rect(Id::Look).is_none() && s.app.layout.rect(Id::Sort).is_none());
        s.wait(|a| a.portraits.len() == 9);
        // Only the round picture reacts, not what is around it.
        let r = s.app.gallery.folder(1);
        let (x, y) = s.app.gallery.face(1).center();
        assert_eq!(s.app.gallery.folder_at(r.x + 3.0, y), None);
        assert_eq!(s.app.gallery.folder_at(x - 50.0, y - 50.0), None);
        assert_eq!(s.app.gallery.folder_at(x - 50.0, y), Some(1));
        s.app.on_mouse_move(x, y);
        s.settle();
        assert!(s.app.lit(1) > 0.9);
        s.draw(if dark { "everybody dark" } else { "everybody light" });
        // Somebody is hidden.
        s.app.on_right_click(x, y);
        s.settle();
        s.draw(if dark { "person menu dark" } else { "person menu light" });
        let items = &s.app.menu.as_ref().unwrap().items;
        assert!(items.iter().any(|i| i.action == Action::HidePerson((3, 0), true)));
        s.app.act(Action::HidePerson((3, 0), true));
        s.app.act(Action::Escape);
        let mut some: Vec<Person> = all();
        some[1].hidden = true;
        s.app.people_for_test(some.clone());
        assert_eq!(s.app.gallery.list.people.len(), 8);
        s.settle();
        s.draw(if dark { "some hidden dark" } else { "some hidden light" });
        s.click(Id::Spare);
        assert!(s.app.only == Only::People(true));
        s.wait(|a| !a.is_listing());
        s.app.people_for_test(some);
        assert_eq!(s.app.gallery.list.people.len(), 1);
        s.settle();
        s.draw(if dark { "hidden people dark" } else { "hidden people light" });
        s.app.act(Action::HidePerson((3, 0), false));
        assert!(s.app.only == Only::People(false), "that was the last one");
        s.wait(|a| !a.is_listing());
        s.app.people_for_test(all());
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_up(x, y);
        assert_eq!(s.app.only, Only::Person((3, 0)));
        s.wait(|a| !a.is_listing());
        s.app.people_for_test(vec![person(3, "Пётр Иванович Длиннофамильный", 11)]);
        assert_eq!(s.app.gallery.files().len(), 11);
        assert!(s.app.layout.rect(Id::Sort).is_some(), "their pictures can be sorted");
        s.click(Id::PersonName);
        assert!(s.app.typing() && s.app.who.is_all());
        s.app.type_text("Отец");
        s.settle();
        s.draw(if dark { "one person dark" } else { "one person light" });
        s.app.end_name(false);
        assert!(s.app.who.text().starts_with("Пётр"), "changed one's mind");
        s.click(Id::PersonName);
        s.app.type_text(" Отец ");
        s.app.end_name(true);
        assert_eq!((s.app.who.text(), s.app.typing()), ("Отец", false));
        assert_eq!(s.app.person().map(|p| p.name.as_str()), Some("Отец"));
        s.click(Id::AllPeople);
        assert!(s.app.only == Only::People(false));
        s.app.act(Action::Escape);
        assert!(s.app.only == Only::Everything && s.app.browsing);

        // The buttons on the side of the mouse take the same steps, and back again.
        s.app.models = [true; crate::fetch::Brain::ALL.len()];
        let mut side = |back, only: Only| {
            s.app.on_side_button(back);
            s.app.question = None;
            assert!(s.app.only == only && s.app.browsing, "{:?}", s.app.only);
        };
        side(false, Only::People(false));
        side(false, Only::Person((3, 0)));
        side(true, Only::People(false));
        side(false, Only::Person((3, 0)));
        side(true, Only::People(false));
        side(true, Only::Everything);
        s.app.set_only(Only::Alike);
        s.app.on_side_button(true);
        assert!(s.app.only == Only::Everything);
        s.app.set_only(Only::People(true));
        s.app.set_only(Only::People(false));
        s.app.set_only(Only::Alike);
        s.app.set_only(Only::Everything);
        s.app.set_only(Only::Person((3, 0)));
        s.app.on_side_button(false);
        assert!(!s.app.browsing, "nothing is ahead but the picture");
        s.app.on_side_button(true);
        assert!(s.app.browsing && s.app.only == Only::Person((3, 0)));
    }
}

/// Those who are known have frames on a picture, and a card that leads to theirs.
#[test]
fn people_are_pointed_out_on_a_picture() {
    let folder = Folder::new("sights");
    let sight = |id: u64, name: &str, x: f32| Sight {
        id: (id, 0),
        at: Rect::new(x, 0.25, 0.14, 0.24),
        name: name.to_owned(),
        count: 12,
    };
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
        let who = vec![sight(1, "Анна Петрова", 0.2), sight(2, "", 0.6)];
        s.app.sights_for_test(who);
        let (x, y) = s.app.face_frame(0).unwrap().center();
        s.app.on_mouse_move(x, y);
        s.settle();
        assert_eq!(s.app.face_card().unwrap().0.name, "Анна Петрова");
        s.draw(if dark { "face name dark" } else { "face name light" });
        // It is turned with the picture.
        let before = s.app.face_frame(0).unwrap();
        s.app.act(Action::Rotate(1));
        s.settle();
        let after = s.app.face_frame(0).unwrap();
        assert!(after.y < before.y + before.h && after.center().0 > s.app.layout.canvas.center().0);
        s.app.act(Action::Rotate(3));
        s.settle();
        let (x, y) = s.app.face_frame(1).unwrap().center();
        s.app.on_mouse_move(x, y);
        s.settle();
        let (x, y) = s.app.face_card().unwrap().1.center();
        s.app.on_mouse_move(x, y);
        assert!(s.app.face_card().is_some(), "the card can be reached");
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_up(x, y);
        assert!(s.app.browsing && s.app.gallery.place == Place::Home);
        assert!(s.app.only == Only::Person((2, 0)) && s.app.sights().is_empty());
    }
}

/// If the Recycle Bin is not wanted, even a single file is asked about.
#[test]
fn files_can_be_deleted_for_good() {
    let folder = Folder::new("for good");
    let mut s = Scene::new(&folder.file(4), true, Backdrop::Mica);
    s.app.ask_delete = false;
    s.app.act(Action::ForGood);
    s.app.effects.clear();
    s.app.act(Action::Delete);
    assert!(s.app.question.is_some() && s.app.effects.is_empty());
    s.settle();
    assert!(s.app.layout.rect(Id::NotAgain).is_none());
    s.draw("delete for good");
    s.click(Id::No);
    assert!(!s.app.effects.iter().any(|e| matches!(e, Effect::Destroy(_))));
    s.app.act(Action::Delete);
    s.click(Id::Yes);
    let gone = |e: &Effect| matches!(e, Effect::Destroy(p) if *p == [folder.file(4)]);
    assert!(s.app.effects.iter().any(gone));
    assert!(!s.app.effects.iter().any(|e| matches!(e, Effect::Recycle(_))));
}

/// Finds the people on the pictures in `MITE_PICTURES` with the networks in
/// `MITE_MODELS`.
#[test]
#[ignore]
fn real_people_are_found() {
    let dir = PathBuf::from(std::env::var_os("MITE_PICTURES").unwrap());
    let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let mut s = Scene::new_with(&file, true, std::fs::read_dir(&dir).unwrap().count());
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.app.scan = Some(Pace::Fast);
    s.click(Id::Tab(Tab::People));
    assert!(s.app.question.is_none(), "there are only a few");
    s.wait(|a| a.unseen.left > 0);
    assert_eq!(s.app.unseen.task, Task::Meet);
    let begun = Instant::now();
    s.wait(|a| a.unseen.left == 0);
    println!("{:?} in {:?}", s.app.unseen, begun.elapsed());
    s.wait(|a| !a.is_listing() && !a.gallery.list.people.is_empty());
    let count = |s: &Scene| s.app.gallery.list.people.len();
    for p in &s.app.gallery.list.people {
        let names: Vec<_> = p.files.iter().map(|f| f.file_stem().unwrap()).collect();
        println!("{names:?}");
    }
    let before = count(&s);
    s.wait(|a| a.portraits.len() >= before.min(12));
    s.settle();
    s.draw("real people");
    let (x, y) = s.app.gallery.folder(0).center();
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    s.wait(|a| !a.is_listing());
    let files = s.app.gallery.files().len();
    assert!(files > 1);
    s.click(Id::PersonName);
    s.app.type_text("Анна");
    s.app.end_name(true);
    s.app.act(Action::Search);
    s.app.type_text("анна");
    s.wait(|a| !a.is_listing() && a.gallery.files().len() == files);
    s.settle();
    s.draw("real person found");
    s.click(Id::Tab(Tab::People));
    s.wait(|a| !a.is_listing() && !a.gallery.list.people.is_empty());
    assert_eq!((count(&s), &*s.app.gallery.list.people[0].name), (before, "Анна"));

    // They are pointed out on each of their pictures.
    let on = s.app.gallery.list.people[0].files.clone();
    s.app.open(on[1].clone());
    s.wait(|a| !a.sights().is_empty());
    assert!(s.app.sights().iter().any(|who| who.name == "Анна" && who.count == files));
    let i = s.app.sights().iter().position(|who| who.name == "Анна").unwrap();
    let (x, y) = s.app.face_frame(i).unwrap().center();
    s.app.on_mouse_move(x, y);
    s.settle();
    s.draw("real person pointed out");
}

/// Before pictures are looked at, one can hide folders and say when and how fast.
#[test]
fn looking_at_pictures_is_asked_for() {
    use crate::fetch::{Brain, Progress};
    let folder = Folder::new("ask scan");
    let inner = folder.0.join("Screenshots");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::copy(folder.file(1), inner.join("inside.png")).unwrap();
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
        let settings = Settings { scan: None, ..s.app.settings() };
        s.app = {
            let theme = s.app.theme;
            let mut app =
                App::new(Loader::new((1920, 1080)), strings(settings.language), theme, settings);
            app.size = (1560, 820);
            app.set_renderer(s.app.gfx.take().unwrap());
            app.open(folder.file(4));
            app
        };
        s.wait(|a| a.files.len() == PICTURES);
        s.click(Id::Gallery);
        s.wait(|a| a.gallery.loaded);
        s.click(Id::Subfolders);
        s.wait(|a| a.gallery.files().len() == PICTURES + 1);
        // As if the network was about to arrive.
        s.app.fetch_for_test(Brain::Search, Progress::Loading { done: 90_000_000, speed: 9e6 });
        assert!(s.app.is_clever());
        s.hover(Id::Sort);
        s.draw(if dark { "ai search on dark" } else { "ai search on light" });

        s.app.ask_about_scan_for_test();
        s.settle();
        let offered = |a: &App| match a.question.as_ref().map(|q| q.about.clone()) {
            Some(About::Hiding(all)) => all,
            other => panic!("{other:?}"),
        };
        assert_eq!((offered(&s.app)[0].dir.clone(), offered(&s.app)[0].count), (inner.clone(), 1));
        s.click(Id::HideOther);
        assert!(s.app.effects.iter().any(|e| matches!(e, Effect::AskFolder)));
        s.app.exclude("D:\\Own".into());
        assert!(offered(&s.app)[0].hide && s.app.excluded.is_empty(), "not answered yet");
        s.click(Id::Want(1));
        s.draw(if dark { "ask hide dark" } else { "ask hide light" });
        s.click(Id::Yes);
        assert_eq!(s.app.excluded.len(), 2);

        assert_eq!(s.app.question.as_ref().unwrap().about, About::Scanning(Pace::Slow));
        s.click(Id::Want(1));
        s.draw(if dark { "ask scan dark" } else { "ask scan light" });
        // Put off once, it is asked again; twice, the button goes off.
        s.click(Id::No);
        assert!(s.app.is_clever() && s.app.scan.is_none() && s.app.typing());
        s.app.ask_about_scan_for_test();
        assert_eq!(s.app.question.as_ref().unwrap().about, About::Scanning(Pace::Slow));
        s.click(Id::No);
        assert!(!s.app.is_clever() && !s.app.settings().clever);
        s.settle();
        s.draw(if dark { "ai search off dark" } else { "ai search off light" });

        s.app.ask_about_scan_for_test();
        s.click(Id::Want(1));
        s.click(Id::Yes);
        assert_eq!(s.app.scan, Some(Pace::Fast));
        s.click(Id::Clever);
        assert!(s.app.is_clever());
        // The download is over; now the pictures are counted.
        s.app.fetch_for_test(Brain::Search, Progress::Cancelled);
        let scan = Scan { task: Task::Read, left: 1660, all: 2000, waiting: 0 };
        s.app.seen_for_test(scan);
        assert!(s.app.notice().is_some_and(|n| n.goes_on && n.part == Some(0.17)));
        s.hover(Id::Clever);
        s.draw(if dark { "scanning dark" } else { "scanning light" });
        s.click(Id::NoticeStop);
        assert!(s.app.notice().is_none() && s.app.unseen.left > 0, "goes on unseen");
        assert!(s.app.layout.rect(Id::Busy).is_some());
        s.click(Id::Busy);
        assert!(s.app.notice().is_some_and(|n| n.goes_on));
        s.app.seen_for_test(Scan { left: 0, ..scan });
        assert!(s.app.notice().is_some_and(|n| n.ended == Some(true)));
        assert!(s.app.layout.rect(Id::Busy).is_none());
        // Many new ones are only asked about when they are needed.
        s.app.seen_for_test(Scan { left: 0, all: 0, waiting: 340, ..scan });
        assert!(s.app.question.is_none());
        s.app.act(Action::NoticeStop);
        assert!(s.app.notice().is_none());
    }
}

/// Needs the networks in `MITE_MODELS` and more than 100 pictures in `MITE_MANY`.
#[test]
#[ignore]
fn new_pictures_wait_only_if_there_are_many() {
    let dir = PathBuf::from(std::env::var_os("MITE_MANY").unwrap());
    let mut all: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    all.sort();
    let few = Folder::new("few");
    for path in &all[..30] {
        std::fs::copy(path, few.0.join(path.file_name().unwrap())).unwrap();
    }
    let mut s = Scene::new_with(&few.0.join(all[0].file_name().unwrap()), true, PICTURES + 30);
    s.app.scan = Some(Pace::Fast);
    s.click(Id::Gallery);
    s.wait(|a| a.unseen.waiting > 0);
    assert_eq!((s.app.unseen.waiting, s.app.unseen.left), (PICTURES + 30, 0), "only counted");
    s.click(Id::Search);
    s.wait(|a| a.unseen.left > 0);
    s.wait(|a| a.unseen.left == 0);
    assert!(s.app.question.is_none() && s.app.notice().is_none(), "without a word");
    assert_eq!((s.app.unseen.all, s.app.unseen.waiting), (PICTURES + 30, 0));

    let mut s = Scene::new_with(&all[0], true, all.len());
    s.app.scan = Some(Pace::Fast);
    s.click(Id::Gallery);
    s.wait(|a| a.unseen.waiting > 0);
    assert_eq!((s.app.unseen.waiting, s.app.unseen.left), (all.len(), 0));
    s.click(Id::Search);
    assert_eq!(s.app.question.as_ref().map(|q| &q.about), Some(&About::Scanning(Pace::Fast)));
    s.click(Id::Yes);
    s.wait(|a| a.unseen.left > 0);
    s.wait(|a| a.unseen.left == 0);
    assert_eq!((s.app.unseen.all, s.app.unseen.waiting), (all.len(), 0));
    assert!(s.app.settings().scan_on.is_none(), "over");
}

/// Reads the pictures in `MITE_PICTURES` with the networks in `MITE_MODELS`, and
/// prints which of them are nearly the same.
#[test]
#[ignore]
fn pictures_are_read_and_compared() {
    let dir = PathBuf::from(std::env::var_os("MITE_PICTURES").unwrap());
    let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let mut s = Scene::new_with(&file, true, std::fs::read_dir(&dir).unwrap().count());
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.app.find_text = Some(true);
    s.app.act(Action::Scan(Pace::Fast));
    s.app.act(Action::Search);
    s.app.type_text("a");
    let (begun, mut last) = (Instant::now(), None);
    while s.app.unseen.left > 0 || s.app.unseen.all == 0 {
        s.app.on_loaded();
        if last != Some(s.app.unseen.task) {
            last = Some(s.app.unseen.task);
            println!("{:?} {:?}", s.app.unseen, begun.elapsed());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("{:?} in {:?}", s.app.unseen, begun.elapsed());
    for words in std::env::var("MITE_WORDS").unwrap().split(';') {
        s.app.edit_text(Edit::SelectAll);
        s.app.type_text(words);
        s.wait(|a| !a.is_listing());
        let list = &s.app.gallery.list;
        let names: Vec<_> = list.files.iter().map(|e| e.path.file_stem().unwrap()).collect();
        println!("{words}: {:?} {:?}", list.groups, &names[..names.len().min(5)]);
    }
    s.draw("found by text");
    let begun = Instant::now();
    s.app.set_only(Only::Alike);
    s.wait(|a| !a.is_listing());
    println!("compared in {:?}", begun.elapsed());
    let mut start = 0;
    for (_, n) in &s.app.gallery.list.groups {
        let all = start..start + n;
        start += n;
        let names: Vec<_> =
            s.app.gallery.files()[all].iter().map(|e| e.path.file_name().unwrap()).collect();
        println!("  {names:?}");
    }
    s.settle();
    s.draw("found alike");
}

/// Searches the pictures in `MITE_PICTURES` with the networks in `MITE_MODELS`.
#[test]
#[ignore]
fn pictures_are_found() {
    let dir = PathBuf::from(std::env::var_os("MITE_PICTURES").unwrap());
    let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let mut s = Scene::new_with(&file, true, std::fs::read_dir(&dir).unwrap().count());
    s.click(Id::Gallery);
    s.wait(|a| a.gallery.loaded);
    let begun = Instant::now();
    if std::env::var_os("MITE_FAST").is_some() {
        s.app.act(Action::Scan(Pace::Fast));
    }
    s.app.act(Action::Search);
    s.app.type_text("закат на море");
    s.wait(|a| a.unseen.left > 0 && a.unseen.left < a.unseen.all);
    s.wait(|a| a.unseen.left == 0);
    println!("{} pictures in {:?}", s.app.unseen.all, begun.elapsed());
    for words in std::env::var("MITE_WORDS").unwrap().split(';') {
        s.app.edit_text(Edit::SelectAll);
        s.app.type_text(words);
        let begun = Instant::now();
        s.wait(|a| !a.is_listing());
        let names: Vec<_> = s.app.gallery.files().iter().map(|e| e.path.file_stem()).collect();
        println!("{words} ({:?}): {:?}", begun.elapsed(), &names[..names.len().min(6)]);
    }
    s.settle();
    s.draw("found by content");
}

#[test]
fn networks_in_the_settings() {
    let folder = Folder::new("models");
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(4), dark, Backdrop::Mica);
        s.app.act(Action::Settings);
        s.app.models_for_test([true, false, true, false, true, true], false);
        s.settle();
        s.app.act(Action::Topic(Topic::Models));
        s.settle();
        s.draw(if dark { "models dark" } else { "models light" });
    }
}

/// Reads the pictures in `MITE_PAGES` with the networks in `MITE_MODELS`.
#[test]
#[ignore]
fn pages_are_read() {
    let dir = std::env::var_os("MITE_PAGES").unwrap();
    for file in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        let files = std::fs::read_dir(file.parent().unwrap()).unwrap().count();
        let mut s = Scene::new_with(&file, true, files);
        s.app.act(Action::Ocr);
        let begun = Instant::now();
        s.wait(|a| !matches!(a.text, TextScan::Running));
        println!("text after {:?}", begun.elapsed());
        while s.app.reading().is_some_and(|r| r.unfinished) {
            assert!(begun.elapsed() < Duration::from_secs(50));
            s.app.on_loaded();
            std::thread::sleep(Duration::from_millis(20));
        }
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        println!("==== {name}, {:?}", begun.elapsed());
        s.settle();
        s.draw(&format!("page {name}"));
        let Some(r) = s.app.reading() else { panic!("nothing was read") };
        println!("{}\n---- {:?}", r.markdown(), r.codes);
        for l in &r.lines {
            println!("{:.0} {:.0}, {:.0} x {:.0}: {}", l.at.x, l.at.y, l.at.w, l.at.h, l.text);
        }
    }
}

#[test]
fn welcoming_step_by_step() {
    let folder = Folder::new("welcome");
    let mut s = Scene::new(&folder.file(4), true, Backdrop::Mica);
    s.app.start_welcome();
    s.settle();
    s.draw("welcome 1 dark");
    s.click(Id::SetUp);
    s.click(Id::Face(3));
    assert_eq!(s.app.settings().face, 3);
    s.draw("welcome 2 dark");
    s.click(Id::Face(0));
    s.click(Id::Onward);
    s.draw("welcome 3 dark");
    // The window changes at once, with what Windows draws around it.
    s.click(Id::Scheme(Scheme::Light));
    assert!(!s.app.theme.dark && s.app.settings().scheme == Scheme::Light);
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::Frame { dark: false })));
    s.draw("welcome 3 changed");
    s.click(Id::Scheme(Scheme::Dark));
    assert!(s.app.theme.dark);
    s.click(Id::Backdrop(Backdrop::MicaAlt));
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::Backdrop(Backdrop::MicaAlt))));
    s.click(Id::Onward);
    s.click(Id::Bars(Bars::Floating));
    s.draw("welcome 4 dark");
    assert_eq!(s.app.bars, Bars::Floating);
    s.click(Id::Onward);
    s.app.models_for_test([true, false, false, false, false, false], false);
    s.app.relayout();
    s.click(Id::Ahead(2));
    // This one is there already.
    s.click(Id::Ahead(0));
    assert_eq!(s.app.welcome.as_ref().unwrap().ahead, [false, false, true, false, false, false]);
    s.draw("welcome 5 dark");
    s.click(Id::Ahead(2));
    s.click(Id::Onward);
    s.draw("welcome 6 dark");

    // Without the tick it is asked once more, and nothing happens until then.
    s.click(Id::Onward);
    assert!(s.app.question.is_some() && s.app.pack.is_some() && s.app.icons.is_none());
    s.draw("welcome question");
    s.click(Id::No);
    s.click(Id::Consent);
    s.draw("welcome 6 accepted");
    s.click(Id::Onward);
    assert!(s.app.welcome.is_none() && s.app.icons == Some(true) && s.app.pack.is_some());
    assert!(!s.app.effects.iter().any(|e| matches!(e, Effect::DropIcons { .. })));

    // Later in the settings it is the same.
    s.app.act(Action::Settings);
    s.settle();
    s.click_row(Id::Consent);
    s.click(Id::Yes);
    assert!(s.app.icons == Some(false) && s.app.pack.is_none());
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::DropIcons { tell: true })));
    s.settle();
    s.draw("usual icons");
    s.click_row(Id::Scheme(Scheme::Light));
    s.draw("settings theme");
    s.click_row(Id::Model(5));
    s.app.question = None;
    s.draw("settings models");
    s.click_row(Id::Consent);
    assert!(s.app.icons == Some(true) && s.app.pack.is_some());
}

#[test]
fn everything_as_usual() {
    let folder = Folder::new("usual");
    let mut s = Scene::new(&folder.file(1), false, Backdrop::Mica);
    s.app.act(Action::Bars(Bars::Floating));
    s.app.act(Action::TextScale(110));
    s.app.start_welcome();
    s.settle();
    s.draw("welcome 1 light");
    s.click(Id::Usual);
    let now = s.app.settings();
    assert_eq!(
        (now.bars, now.text_scale, now.glow, now.rounded),
        (Bars::Islands, 100, false, false)
    );
    s.draw("welcome 6 light");
    // Only this is asked, and one can go back.
    s.click(Id::Backward);
    assert_eq!(s.app.welcome.as_ref().unwrap().page, crate::ui::Page::Hello);
    // Whoever has never answered cannot leave.
    s.app.act(Action::Escape);
    assert!(s.app.welcome.is_some());
    s.click(Id::SetUp);
    s.draw("welcome 2 light");
    s.click(Id::Onward);
    s.draw("welcome 3 light");
    s.click(Id::Onward);
    s.draw("welcome 4 light");

    // In a small window it is all there, too.
    s.app.resize((600, 440), 1.0);
    s.settle();
    s.draw("welcome small");
    s.app.resize((1560, 820), 1.0);
    s.click(Id::Onward);
    s.click(Id::Onward);
    s.click(Id::Onward);
    s.click(Id::Yes);
    assert!(s.app.welcome.is_none() && s.app.icons == Some(false) && s.app.pack.is_none());
}

/// The window that installs Mite, without anything being installed.
#[test]
fn mite_is_installed_and_removed() {
    let folder = Folder::new("setup");
    let effects = |s: &mut Scene| std::mem::take(&mut s.app.effects);
    let mut s = Scene::new(&folder.file(1), true, Backdrop::Mica);
    s.app.start_setup(crate::setup::Task::Install, true);
    s.settle();
    s.draw("setup 1 install");
    s.app.act(Action::Mark);
    effects(&mut s);
    s.app.act(Action::Onward);
    let done = effects(&mut s);
    assert!(matches!(done[..], [Effect::Install { on_desktop: false }]));
    s.app.on_installed(None);
    assert_eq!(s.app.welcome.as_ref().unwrap().page, Page::Install);
    s.app.on_installed(Some("mite.exe".into()));
    s.settle();
    s.draw("setup 2 installed");
    effects(&mut s);
    s.app.act(Action::Onward);
    assert!(matches!(effects(&mut s)[..], [Effect::Launch(_), Effect::Close]));

    s.app.start_setup(crate::setup::Task::Remove, true);
    s.settle();
    s.draw("setup 3 remove");
    effects(&mut s);
    s.app.act(Action::Onward);
    // What is remembered only goes if somebody says so.
    assert!(matches!(effects(&mut s)[..], [Effect::Uninstall { forget: false }]));
    s.app.on_removed(true);
    s.settle();
    s.draw("setup 4 removed");
    effects(&mut s);
    s.app.act(Action::Escape);
    assert!(matches!(effects(&mut s)[..], [Effect::Close]));

    // From the settings one can go back.
    s.app.start_setup(crate::setup::Task::Install, false);
    s.app.act(Action::Escape);
    assert!(s.app.welcome.is_none());
}

/// Pictures of a few journeys, and how many of them there are.
fn journeys(folder: &Folder) -> usize {
    const PLACES: [(f64, f64, usize); 9] = [
        (55.7539, 37.6208, 5),
        (55.7298, 37.6010, 3),
        (55.8263, 37.6377, 2),
        (59.9398, 30.3146, 4),
        (56.3287, 44.0020, 1),
        (43.5855, 39.7231, 3),
        (41.0082, 28.9784, 2),
        (48.8584, 2.2945, 3),
        (40.6892, -74.0445, 1),
    ];
    // SAFETY: first COM call of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let f = decode::factory().unwrap();
    let mut n = 0;
    for (lat, lon, count) in PLACES {
        for i in 0..count {
            let jpeg = crate::export::jpeg(&f, painting(n, 300, 220), None, 80).unwrap();
            let off = i as f64 * 0.0007;
            let mut data = jpeg[..2].to_vec();
            data.extend(crate::places::tests::segment(lat + off, lon - off));
            data.extend(&jpeg[2..]);
            std::fs::write(folder.0.join(format!("journey {n:02}.jpg")), data).unwrap();
            n += 1;
        }
    }
    n
}

#[test]
fn pictures_are_on_a_map() {
    let folder = Folder::new("map");
    let there = journeys(&folder);
    for dark in [true, false] {
        let name = |what: &str| format!("map {what} {}", if dark { "dark" } else { "light" });
        let mut s = Scene::new_with(&folder.file(4), dark, PICTURES + there);
        s.click(Id::Gallery);
        s.wait(|a| a.gallery.loaded);
        // Nothing comes from the internet before that was allowed.
        s.click(Id::Tab(Tab::Map));
        assert_eq!(s.app.question.as_ref().map(|q| &q.about), Some(&About::Map));
        s.draw(&name("question"));
        s.click(Id::No);
        assert!(s.app.only == Only::Everything && s.app.settings().map.is_none());
        s.click(Id::Tab(Tab::Map));
        s.click(Id::Yes);
        assert_eq!(s.app.settings().map, Some(true));
        s.wait(|a| !a.atlas.clusters.is_empty());
        s.settle();
        assert_eq!(s.app.gallery.list.spots.len(), there);
        assert_eq!(s.app.gallery.list.placeless, PICTURES);
        assert!(s.app.layout.rect(Id::Look).is_none() && s.app.layout.timeline.is_none());
        let piles = s.app.atlas.clusters.len();
        assert!((3..9).contains(&piles), "{piles}");
        let area = s.app.layout.canvas;
        for n in 0..piles {
            let (x, y) = s.app.pin(n).center();
            assert!(area.contains(x, y), "{n} is not to be seen");
        }
        look(&mut s, &name("everything"));

        // The pile under the pointer stays there when coming closer.
        let most = |s: &Scene| {
            let c = &s.app.atlas.clusters;
            (0..c.len()).max_by_key(|n| c[*n].files.len()).unwrap()
        };
        let (x, y) = s.app.pin(most(&s)).center();
        s.app.on_mouse_move(x, y);
        s.settle();
        assert!(s.app.lit_at().is_some());
        s.draw(&name("pointed at"));
        for _ in 0..12 {
            s.app.on_wheel(x, y, 1.0, false, false);
        }
        s.settle();
        assert!(s.app.atlas.clusters.len() > piles);
        look(&mut s, &name("city"));
        for _ in 0..11 {
            s.app.on_wheel(x, y, 1.0, false, false);
        }
        s.settle();
        look(&mut s, &name("streets"));

        // It follows the pointer.
        let before = s.app.atlas.view;
        let (cx, cy) = (area.x + 30.0, area.y + 40.0);
        drag(&mut s, &[(cx, cy), (cx + 40.0, cy), (cx + 120.0, cy + 10.0)]);
        assert!(s.app.atlas.view.x < before.x && s.app.browsing);

        s.click(Id::MapAll);
        assert_eq!(s.app.atlas.clusters.len(), piles);
        s.app.act(Action::ZoomStep(2.0));
        s.settle();
        s.app.act(Action::Go(1));
        s.settle();
        s.app.act(Action::Fit);
        s.settle();

        // A pile opens as a gallery of its own, a side button leads back.
        let n = most(&s);
        let many = s.app.atlas.clusters[n].files.len();
        let (x, y) = s.app.pin(n).center();
        s.app.on_mouse_move(x, y);
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_up(x, y);
        s.wait(|a| a.gallery.loaded && a.gallery.files().len() == many);
        s.settle();
        assert!(s.app.layout.rect(Id::Sort).is_some());
        look(&mut s, &name("pile"));
        s.app.on_side_button(true);
        s.wait(|a| !a.is_listing() && a.gallery.files().len() == there);
        s.settle();
        assert!(s.app.is_mapped());
        s.app.on_side_button(false);
        s.wait(|a| !a.is_listing() && a.gallery.files().len() == many);
        s.app.act(Action::AllPeople);
        s.wait(|a| !a.is_listing() && a.gallery.files().len() == there);
        s.settle();

        // One picture alone opens at once, and the panel leads back to its place.
        let one = s.app.atlas.clusters.iter().position(|c| c.files.len() == 1).unwrap();
        let (x, y) = s.app.pin(one).center();
        s.app.on_mouse_move(x, y);
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_up(x, y);
        s.wait(|a| !a.browsing && a.picture().is_some());
        s.app.on_side_button(true);
        s.wait(|a| !a.is_listing());
        s.settle();
        assert!(s.app.is_mapped());

        s.app.act(Action::MapOn);
        s.wait(|a| !a.is_listing());
        assert!(s.app.only == Only::Everything && s.app.settings().map == Some(false));
    }
}

/// Lets the map arrive if there is one, see `MITE_MAP`.
fn look(s: &mut Scene, name: &str) {
    if std::env::var_os("MITE_MAP").is_some() {
        let (mut last, mut had) = (Instant::now(), 0);
        while last.elapsed() < Duration::from_millis(900) {
            s.app.on_loaded();
            s.app.step();
            if s.app.atlas.pieces.len() != had {
                (last, had) = (Instant::now(), s.app.atlas.pieces.len());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    s.draw(name);
}

#[test]
fn settings_take_up_the_window() {
    let folder = Folder::new("prefs");
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(3), dark, Backdrop::Mica);
        s.app.models_for_test([true, false, true, false, true, true], false);
        s.app.excluded = vec![folder.0.clone()];
        s.app.scan = Some(Pace::Slow);
        s.app.act(Action::Settings);
        for topic in Topic::ALL {
            s.app.act(Action::Topic(topic));
            s.settle();
            s.draw(&format!("prefs {topic:?}{}", if dark { "" } else { " light" }));
        }
        // The arrows lead from one to the next.
        s.app.act(Action::Go(-1));
        assert_eq!(s.app.prefs.as_ref().unwrap().topic, Topic::Models);
        for id in [Id::Enlarge, Id::Endless, Id::Slide(20), Id::Motion(Motion::Off)] {
            s.click_row(id);
        }
        let now = s.app.settings();
        assert!(!now.enlarge && now.endless && now.slide == 20 && now.motion == Motion::Off);
        s.click_row(Id::Reset);
        s.draw(if dark { "prefs reset" } else { "prefs reset light" });
        s.click(Id::Yes);
        let now = s.app.settings();
        assert!(now.enlarge && !now.endless && now.slide == 5 && now.motion == Motion::System);
        assert_eq!(now.excluded, std::slice::from_ref(&folder.0), "hidden folders stay");
        s.app.size = (700, 460);
        s.app.relayout();
        s.app.act(Action::Topic(Topic::Viewing));
        s.settle();
        s.draw(if dark { "prefs small" } else { "prefs small light" });
        // Back to where one was.
        s.app.on_side_button(true);
        assert!(s.app.prefs.is_none() && s.app.stage().is_some());
    }
}

#[test]
fn a_newer_version_is_offered() {
    use crate::fetch::Progress;
    let folder = Folder::new("update");
    let source = Source {
        name: "Mite-0.2.0-x64-setup.exe".to_owned(),
        bytes: 5_600_000,
        sha256: String::new(),
        mirrors: Vec::new(),
    };
    let found = || Some(Found { version: "0.2.0".to_owned(), file: source.clone() });
    let some = Progress::Loading { done: 2_100_000, speed: 3.4e6 };
    for dark in [true, false] {
        let mut s = Scene::new(&folder.file(3), dark, Backdrop::Mica);
        let shot = |name: &str| format!("update {name}{}", if dark { "" } else { " light" });
        // A window that has just been opened asks, but not again right away.
        s.app.on_timer(Timer::Update);
        assert!(s.app.settings().updates_asked > 0);
        s.app.on_update(News::Asked(Ok(None)));
        assert!(s.app.notice().is_none(), "nobody has asked");
        s.app.on_update(News::Asked(Ok(found())));
        s.settle();
        s.hover(Id::Renew);
        s.draw(&shot("offered"));
        // Later.
        s.click(Id::NoticeStop);
        assert!(s.app.notice().is_none());

        s.app.on_update(News::Asked(Ok(found())));
        s.click(Id::Renew);
        s.app.on_update(News::Loading(some));
        assert!(s.app.notice().is_some_and(|n| n.part == Some(0.375) && n.button.is_none()));
        s.settle();
        s.draw(&shot("loading"));
        s.app.on_update(News::Replaced(true));
        s.settle();
        s.draw(&shot("here"));
        s.click(Id::Renew);
        assert!(s.app.updater.restart);

        // By itself: only the end of it is told.
        let mut s = Scene::new(&folder.file(3), dark, Backdrop::Mica);
        s.app.act(Action::Settings);
        s.app.act(Action::Topic(Topic::About));
        s.settle();
        s.click_row(Id::Updates(Updates::Install));
        assert_eq!(s.app.settings().updates, Updates::Install);
        s.app.on_update(News::Asked(Ok(found())));
        s.app.on_update(News::Loading(some));
        assert!(s.app.notice().is_none());
        s.app.on_update(News::Replaced(true));
        assert!(s.app.notice().is_some_and(|n| n.button.is_some()));
        s.settle();
        s.draw(&shot("settings"));
        s.click(Id::NoticeStop);
        assert!(s.app.notice().is_none());
        // It is told again to whoever asks.
        s.click_row(Id::CheckNow);
        assert!(s.app.notice().is_some_and(|n| n.button.is_some()));

        let mut s = Scene::new(&folder.file(3), dark, Backdrop::Mica);
        s.app.act(Action::Updates(Updates::Off));
        s.app.on_timer(Timer::Update);
        assert_eq!(s.app.settings().updates_asked, 0);
        s.app.act(Action::CheckNow);
        s.app.on_update(News::Asked(Err(())));
        assert!(s.app.notice().is_some_and(|n| n.ended == Some(false)));
    }
}

const SIX: [f32; 6] = [0.016, 0.034, 0.05, 0.05, 0.05, 0.08];

/// Draws what comes next, after each of these times.
fn watch(s: &mut Scene, name: &str, steps: &[f32]) {
    for (n, dt) in steps.iter().enumerate() {
        s.app.on_loaded();
        s.app.step_by(*dt);
        let mut g = s.app.gfx.take().unwrap();
        g.begin(s.app.size, 96.0).unwrap();
        s.app.paint(&g);
        let shot = g.capture();
        g.end(false).unwrap();
        s.app.flow.end_frame();
        s.app.gfx = Some(g);
        if let Some(dir) = std::env::var_os("MITE_SHOTS") {
            let file = Path::new(&dir).join(format!("way {name} {n}.bmp"));
            std::fs::write(file, bmp(&on_wallpaper(&shot, true, 30.0))).unwrap();
        }
    }
    s.settle();
}

/// The same in the editor.
#[test]
#[ignore]
fn on_the_way_in_the_editor() {
    let folder = Folder::new("wayedit");
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    let ready = |s: &mut Scene| s.wait(|a| a.editor.as_ref().is_some_and(|e| e.is_ready()));
    s.app.start_reading_for_test();
    watch(&mut s, "reading", &[0.016, 0.3, 0.5, 0.5]);
    s.click(Id::PanelClose);
    s.settle();
    s.app.act(Action::Edit);
    watch(&mut s, "edit", &SIX);
    ready(&mut s);
    s.app.act(Action::Room(Room::Crop));
    watch(&mut s, "edit crop", &SIX);
    let turn = s.app.controls().iter().position(|c| *c == crate::app::Control::Turn).unwrap() as u8;
    s.app.act(Action::Cell(turn));
    watch(&mut s, "edit turn", &SIX);
    s.app.act(Action::Cell(turn + 1));
    watch(&mut s, "edit flip", &SIX);
    s.app.act(Action::Room(Room::Look));
    watch(&mut s, "edit room", &SIX);
    ready(&mut s);
    s.app.act(Action::Cell(2));
    ready(&mut s);
    watch(&mut s, "edit look", &SIX);
    s.app.act(Action::Room(Room::Light));
    watch(&mut s, "edit light", &SIX);
    s.app.act(Action::Compare);
    watch(&mut s, "edit compare", &SIX);
    s.app.act(Action::Compare);
    watch(&mut s, "edit compared", &SIX);
    s.app.act(Action::EditPanel);
    watch(&mut s, "edit panel", &SIX);
    s.app.leave_editor_for_test();
    watch(&mut s, "edit gone", &SIX);
}

/// What things look like while they are on their way, for whoever wants to see it.
#[test]
#[ignore]
fn on_the_way() {
    let folder = Folder::new("way");
    // Taken over many months, so that there is a timeline.
    for (n, file) in std::fs::read_dir(&folder.0).unwrap().flatten().enumerate() {
        let file = std::fs::File::options().write(true).open(file.path());
        let when = std::time::SystemTime::now() - Duration::from_secs(20 * 86_400 * n as u64);
        file.and_then(|f| f.set_modified(when)).ok();
    }
    let mut s = Scene::new(&folder.file(3), true, Backdrop::Mica);
    watch(&mut s, "still", &[0.016]);
    s.app.act(Action::MoreMenu);
    watch(&mut s, "menu", &SIX);
    s.app.act(Action::Escape);
    watch(&mut s, "menu gone", &SIX);
    s.app.notify("Путь скопирован");
    watch(&mut s, "toast", &SIX);
    s.app.act(Action::Info);
    watch(&mut s, "info", &SIX);
    s.app.act(Action::Info);
    watch(&mut s, "info gone", &SIX);
    s.app.act(Action::Draw);
    watch(&mut s, "draw", &SIX);
    s.app.act(Action::Draw);
    watch(&mut s, "draw gone", &SIX);
    s.app.act(Action::Settings);
    watch(&mut s, "settings", &SIX);
    s.app.act(Action::Topic(Topic::Gallery));
    watch(&mut s, "topic", &SIX);
    s.app.act(Action::Scheme(Scheme::Light));
    watch(&mut s, "theme", &SIX);
    s.app.act(Action::Scheme(Scheme::Dark));
    s.app.act(Action::Escape);
    watch(&mut s, "settings gone", &SIX);
    s.app.leap((180.0, 90.0));
    s.app.fullscreen = true;
    let size = s.app.size;
    s.app.resize((size.0 + 500, size.1 + 260), 1.0);
    watch(&mut s, "full", &SIX);
    s.app.leap((-180.0, -90.0));
    s.app.fullscreen = false;
    s.app.resize(size, 1.0);
    watch(&mut s, "full gone", &SIX);
    s.app.act(Action::Gallery);
    s.wait(|a| a.gallery.loaded && a.thumbs_ready());
    watch(&mut s, "gallery", &SIX);
    s.app.act(Action::Tab(Tab::Alike));
    s.app.question = None;
    s.app.relayout();
    s.wait(|a| !a.is_listing());
    watch(&mut s, "tab", &SIX);
    s.app.act(Action::Tab(Tab::Photos));
    s.wait(|a| !a.is_listing() && a.thumbs_ready());
    watch(&mut s, "tab back", &SIX);
    let (x, y) = s.app.layout.canvas.center();
    s.app.on_wheel(x, y, 3.0, false, true);
    watch(&mut s, "zoom", &SIX);
    s.app.on_wheel(x, y, -9.0, false, false);
    s.settle();
    // At home it would show the pictures of whoever runs this.
    s.app.travel_to(0.0);
    watch(&mut s, "way up", &SIX);
    let (x, y) = s.app.gallery.cell(1).center();
    s.app.on_mouse_move(x, y);
    s.app.on_mouse_down(x, y);
    s.app.on_mouse_up(x, y);
    s.wait(|a| a.picture().is_some());
    watch(&mut s, "open", &SIX);
    s.app.act(Action::Gallery);
    watch(&mut s, "close", &SIX);
}

/// Nothing is printed here, and no printer is asked.
#[test]
fn printing_window() {
    use crate::printing::{Abilities, Paper, Quality, Size};
    use crate::ui::Press;
    let folder = Folder::new("printing");
    let mut s = Scene::new(&folder.file(4), true, Backdrop::Mica);
    let paper = |id, name: &str, w, h| Paper { id, name: name.to_owned(), size: (w, h) };
    let able = Abilities {
        papers: vec![paper(9, "A4", 210.0, 297.0), paper(13, "B5", 182.0, 257.0)],
        media: vec![(1, "Обычная бумага".to_owned()), (2, "Глянцевая фотобумага".to_owned())],
        color: true,
        edges: [3.4, 3.0, 3.4, 5.0],
        quality: Quality::High,
        borderless: true,
        ..Default::default()
    };
    let press = |p| Id::Printing(p);
    let names = ["Canon iP7200 series", "Microsoft Print to PDF"];
    let show = |s: &mut Scene, able: Option<Abilities>, names: &[&str]| {
        s.app.print_for_test(names, able);
        s.wait(|a| a.printing.as_ref().is_some_and(|p| p.proof().is_some()));
        s.settle();
    };
    show(&mut s, None, &names);
    s.draw("print asked");
    assert!(!s.app.printing.as_ref().unwrap().is_ready());
    s.click(press(Press::Go));
    assert!(s.app.printing.is_some(), "it is not known yet how to print");
    s.app.act(Action::Escape);
    assert!(s.app.printing.is_none());

    show(&mut s, Some(able.clone()), &names);
    s.draw("print page");
    let p = s.app.printing.as_ref().unwrap();
    assert!(p.is_ready() && p.page() == (297.0, 210.0), "a wide photo on wide paper");
    s.app.act(Action::Go(1));
    assert_eq!(s.app.current, Some(folder.file(4)), "nothing else reacts");
    s.click(press(Press::Printer));
    assert_eq!(s.app.menu.as_ref().unwrap().items.len(), 2);
    s.draw("print menu");
    s.app.act(Action::Escape);
    assert!(s.app.menu.is_none() && s.app.printing.is_some());
    let p = s.app.printing.as_ref().unwrap();
    assert_eq!((p.quality, p.borderless()), (Quality::High, Some(false)), "as the printer is set");
    s.click(press(Press::Quality(0)));
    s.click(press(Press::Margin(0)));
    let p = s.app.printing.as_ref().unwrap();
    assert_eq!((p.quality, p.borderless()), (Quality::Draft, Some(true)));
    assert_eq!(p.edges(), [0.0; 4]);
    s.draw("print edge");
    s.click(press(Press::Margin(2)));
    s.click(press(Press::Lie(false)));
    s.click(press(Press::Size(2)));
    s.click(press(Press::Fill(true)));
    let (x, y) = s.app.layout.rect(press(Press::Copies)).unwrap().center();
    s.app.on_wheel(x, y, 1.0, false, false);
    s.click(press(Press::More));
    let p = s.app.printing.as_ref().unwrap();
    assert_eq!((p.size, p.copies, p.wide, p.fill), (Size::Cm(10, 15), 3, false, true));
    s.draw("print small");

    // What was chosen stays for the next photo.
    s.click(press(Press::Cancel));
    s.app.size = (crate::ui::MIN_W as u32, crate::ui::MIN_H as u32);
    show(&mut s, Some(able), &names);
    let p = s.app.printing.as_ref().unwrap();
    assert_eq!((p.size, p.copies, p.fill), (Size::Cm(10, 15), 1, true));
    s.draw("print narrow");
    s.app.act(Action::Escape);
    s.app.size = (1560, 820);
    show(&mut s, None, &[]);
    s.draw("print none");
    s.click(press(Press::Add));
    assert!(s.app.effects.iter().any(|e| matches!(e, Effect::PrinterSettings)));
}

/// Whoever opens a folder from somewhere else gets back there, not to the one above.
#[test]
fn side_buttons_return_to_where_one_was() {
    let folder = Folder::new("sides");
    let deep = folder.0.join("Trips").join("Sea");
    std::fs::create_dir_all(&deep).unwrap();
    let mut s = Scene::new(&folder.file(1), true, Backdrop::Mica);
    let (from, to) = (Place::Tree(folder.0.clone()), Place::Folder(deep.clone()));
    s.app.open_gallery(from.clone());
    s.app.open_gallery(to.clone());
    s.app.on_side_button(true);
    assert!(s.app.gallery.place == from, "{:?}", s.app.gallery.place);
    s.app.on_side_button(false);
    assert!(s.app.gallery.place == to, "{:?}", s.app.gallery.place);
    s.app.on_side_button(true);
    assert!(s.app.gallery.place == from && s.app.browsing);

    // A tab one has looked into before a photo is not ahead of it any more.
    s.app.set_only(Only::Alike);
    s.app.on_side_button(true);
    s.app.question = None;
    s.wait(|a| a.gallery.loaded && !a.gallery.files().is_empty());
    s.settle();
    s.app.act(Action::Open);
    let opened = s.app.current.clone();
    assert!(!s.app.browsing);
    s.app.on_side_button(true);
    assert!(s.app.browsing && s.app.only == Only::Everything);
    s.app.on_side_button(false);
    assert!(!s.app.browsing && s.app.current == opened, "{:?}", s.app.only);
}

/// Reads the pictures in `MITE_PICTURES` again and again, as in the background, and
/// tells how much memory that takes.
#[test]
#[ignore]
fn reading_keeps_no_memory() {
    let private = || crate::trace::memory() >> 20;
    // SAFETY: first COM call of this thread. While it is here, nothing is unloaded.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = PathBuf::from(std::env::var_os("MITE_PICTURES").unwrap());
    let files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    let models = crate::fetch::folder().unwrap();
    let reader = crate::ocr::Reader::gentle();
    let count: usize = std::env::var("MITE_THREADS").map_or(8, |n| n.parse().unwrap());
    println!("{} MB at first", private());
    for round in 0..4 {
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..count {
                s.spawn(|| {
                    // SAFETY: first COM call of this thread.
                    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                    let wic = decode::factory().unwrap();
                    loop {
                        let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(file) = files.get(n) else { return };
                        let Ok(p) = decode::without_lock(&wic, file, 1600) else { continue };
                        let _ = reader.skim(&models, &p);
                    }
                });
            }
        });
        println!("{} MB after round {round}", private());
    }
    drop(reader);
    println!("{} MB without the networks", private());
}

/// A picture that is partly below the heading of the gallery is opened, and a video whose
/// controls are there at once.
#[test]
#[ignore]
fn on_the_way_to_a_video() {
    let folder = Folder::new("wayvideo");
    let clip = folder.0.join("clip.mp4");
    std::fs::copy("testdata/clip.mp4", &clip).unwrap();
    let mut s = Scene::new_with(&folder.file(3), true, PICTURES + 1);
    s.app.allow_video();
    s.app.act(Action::Gallery);
    s.wait(|a| a.gallery.loaded);
    s.app.act(Action::Kind { videos: true });
    s.wait(|a| a.counts == (PICTURES, 1, 0));
    s.settle();
    for (name, path) in [("picture", folder.file(9)), ("video", clip.clone())] {
        let i = s.app.gallery.index_of(&path).unwrap();
        let r = s.app.gallery.cell(i);
        let down = s.app.gallery.target + r.y - s.app.layout.canvas.y + r.h * 0.6;
        s.app.gallery.target = s.app.gallery.clamp(down);
        s.app.gallery.scroll = s.app.gallery.target;
        s.settle();
        s.draw(&format!("way to {name}"));
        let r = s.app.gallery.cell(i);
        let area = s.app.layout.canvas;
        let (x, y) = r.meet(area).center();
        s.app.on_mouse_move(x, y);
        s.app.on_mouse_down(x, y);
        s.app.on_mouse_up(x, y);
        assert!(!s.app.browsing);
        s.app.on_mouse_move(x - 90.0, y - 10.0);
        if path == clip {
            let made = crate::video::Player::new(Default::default(), &clip, None, true);
            let Ok(player) = made else { return eprintln!("no video here") };
            s.app.set_silent();
            s.app.on_player(clip.clone(), Ok(player));
            let begun = Instant::now();
            while s.app.video.as_ref().is_some_and(|v| !v.has_frame()) {
                assert!(begun.elapsed() < Duration::from_secs(10));
                s.app.step_by(0.0);
                std::thread::sleep(Duration::from_millis(5));
            }
            let (x, y) = s.app.layout.canvas.center();
            s.app.on_mouse_move(x, y);
            assert!(s.app.video_controls());
        }
        watch(
            &mut s,
            &format!("to {name}"),
            &[0.016, 0.03, 0.03, 0.04, 0.05, 0.06, 0.08, 0.08, 0.05, 0.05],
        );
        if path == clip {
            s.app.on_timer(Timer::Controls);
            watch(&mut s, "without controls", &[0.3, 0.3]);
            s.app.on_mouse_move(x - 200.0, y - 200.0);
            let (x, y) = s.app.layout.canvas.center();
            s.app.on_mouse_move(x, y);
            watch(&mut s, "to the controls", &SIX);
        }
        s.app.act(Action::Gallery);
        s.wait(|a| a.gallery.loaded);
        watch(&mut s, &format!("from {name}"), &SIX);
    }
}
