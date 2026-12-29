//! Films the pictures and clips of the README: every frame of the window as a bitmap
//! with transparency, and where the pointer is. `tools/readme.py` makes images of
//! them. Needs photos in `MITE_PICTURES`, networks in `MITE_MODELS` and an empty
//! folder `MITE_FILM`.

use std::io::Write;

use super::*;

/// Frames per second.
const RATE: f32 = 25.0;

struct Film {
    s: Scene,
    dir: PathBuf,
    list: std::fs::File,
    n: usize,
    at: (f32, f32),
    pressed: bool,
    /// Frames are thrown away.
    skips: bool,
}

/// Slow at both ends.
fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

impl Film {
    fn new(name: &str, photo: &str, size: (u32, u32), change: impl Fn(&mut Settings)) -> Self {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let photos = PathBuf::from(std::env::var_os("MITE_PICTURES").expect("no photos"));
        let mut settings = Settings {
            language: Language::English,
            icons: Some(true),
            asked_text: true,
            asked_search: true,
            find_text: Some(false),
            scan: Some(Pace::Fast),
            motion: Motion::On,
            glow: true,
            rounded: true,
            filmstrip: false,
            ..Settings::default()
        };
        change(&mut settings);
        let theme = Theme { dark: true, accent: [0.38, 0.80, 1.0], mica: true };
        let count = std::fs::read_dir(&photos).unwrap().count();
        let mut app =
            App::new(Loader::new((1920, 1080)), strings(settings.language), theme, settings);
        app.size = size;
        app.scale = 1.25;
        let kind = Kind::Hardware;
        let device = gfx::create_device(kind).unwrap();
        app.set_renderer(Gfx::new(kind, &device, crate::fonts().unwrap()).unwrap());
        app.open(photos.join(format!("{photo}.jpg")));
        let mut s = Scene { app };
        s.wait(|a| a.picture().is_some() && a.files.len() == count);
        s.settle();
        let dir = PathBuf::from(std::env::var_os("MITE_FILM").unwrap()).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let list = std::fs::File::create(dir.join("frames.txt")).unwrap();
        let at = (size.0 as f32 * 0.5, size.1 as f32 * 0.64);
        Self { s, dir, list, n: 0, at, pressed: false, skips: false }
    }

    fn frame(&mut self) {
        let begun = Instant::now();
        let app = &mut self.s.app;
        app.on_loaded();
        app.step_by(1.0 / RATE);
        let mut g = app.gfx.take().unwrap();
        g.begin(app.size, app.scale * 96.0).unwrap();
        app.paint(&g);
        let shot = g.capture();
        g.end(false).unwrap();
        app.flow.end_frame();
        app.gfx = Some(g);
        if !self.skips {
            std::fs::write(self.dir.join(format!("{:04}.bmp", self.n)), bmp(&shot)).unwrap();
            let (x, y) = (self.at.0 * 1.25, self.at.1 * 1.25);
            writeln!(self.list, "{x:.1} {y:.1} {}", u8::from(self.pressed)).unwrap();
            self.n += 1;
        }
        // What works in the background needs its own time.
        std::thread::sleep(Duration::from_secs_f32(1.0 / RATE).saturating_sub(begun.elapsed()));
    }

    fn rest(&mut self, seconds: f32) {
        (0..(seconds * RATE) as usize).for_each(|_| self.frame());
    }

    /// Shows no more than this many seconds of waiting. The README has to say so.
    fn until(&mut self, most: f32, ready: impl Fn(&App) -> bool) {
        let begun = Instant::now();
        while !ready(&self.s.app) {
            assert!(begun.elapsed() < Duration::from_secs(30), "waited too long");
            self.skips = begun.elapsed().as_secs_f32() > most;
            self.frame();
        }
        if self.skips {
            println!("waited for {:?}", begun.elapsed());
        }
        self.skips = false;
    }

    fn go(&mut self, to: (f32, f32), seconds: f32) {
        let from = self.at;
        let n = (seconds * RATE) as usize;
        for i in 1..=n {
            let t = ease(i as f32 / n as f32);
            self.at = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            self.s.app.on_mouse_move(self.at.0, self.at.1);
            self.frame();
        }
    }

    fn press(&mut self) {
        self.pressed = true;
        self.s.app.on_mouse_down(self.at.0, self.at.1);
        self.rest(0.08);
        self.release();
    }

    fn release(&mut self) {
        self.pressed = false;
        self.s.app.on_mouse_up(self.at.0, self.at.1);
    }

    fn click(&mut self, id: Id, seconds: f32) {
        let r = self.s.app.layout.rect(id).unwrap_or_else(|| panic!("no {id:?}"));
        self.go(r.center(), seconds);
        self.rest(0.12);
        self.press();
    }

    fn drag(&mut self, points: &[(f32, f32)], seconds: f32) {
        self.pressed = true;
        self.s.app.on_mouse_down(self.at.0, self.at.1);
        for p in points {
            self.go(*p, seconds / points.len() as f32);
        }
        self.release();
    }

    fn write(&mut self, text: &str) {
        for c in text.chars() {
            self.s.app.type_text(&c.to_string());
            self.rest(0.07);
        }
    }

    /// The last frame is how it is at rest.
    fn still(&mut self) {
        self.s.settle();
        self.rest(1.2);
    }

    /// Where a point of the picture is; both axes run from 0 to 1.
    fn on_picture(&self, x: f32, y: f32) -> (f32, f32) {
        let r = self.s.app.view.image_rect(&self.s.app.stage().unwrap());
        (r.x + r.w * x, r.y + r.h * y)
    }

    fn gallery(&mut self) {
        self.s.app.act(Action::Gallery);
        self.s.wait(|a| a.gallery.loaded && a.thumbs_ready());
        self.s.settle();
    }
}

/// In pixels of the screen, at 125 %.
const LARGE: (u32, u32) = (1600, 950);
const SMALL: (u32, u32) = (1200, 750);

#[test]
#[ignore]
fn film_stills() {
    let mut f = Film::new("viewer", "Juan Griego", LARGE, |s| s.filmstrip = true);
    let (x, y) = f.on_picture(0.62, 0.22);
    f.s.app.on_right_click(x, y);
    f.still();

    let mut f = Film::new("gallery", "Chania", LARGE, |_| {});
    f.gallery();
    f.s.app.on_wheel(700.0, 500.0, 50.0, false, false);
    f.s.app.on_mouse_move(-1.0, -1.0);
    f.still();
}

#[test]
#[ignore]
fn film_text() {
    let mut f = Film::new("text", "Impasse Berger", SMALL, |_| {});
    f.rest(0.6);
    f.click(Id::Ocr, 0.7);
    f.until(1.6, |a| a.reading().is_some_and(|r| !r.unfinished));
    f.rest(0.6);
    let from = f.on_picture(0.18, 0.26);
    f.go(from, 0.7);
    let to = f.on_picture(0.846, 0.52);
    f.drag(&[to], 1.0);
    f.rest(0.4);
    f.s.app.act(Action::CopyPicked);
    f.rest(1.8);
}

#[test]
#[ignore]
fn film_search() {
    let mut f = Film::new("search", "Chania", SMALL, |_| {});
    f.gallery();
    // They are looked at once, before.
    f.s.app.act(Action::Scan(Pace::Fast));
    f.s.app.act(Action::Search);
    f.s.app.type_text("sea");
    f.s.wait(|a| a.unseen.all > 0 && a.unseen.left == 0 && !a.is_listing());
    f.s.app.act(Action::ClearSearch);
    f.s.wait(|a| !a.is_listing());
    f.s.settle();
    std::thread::sleep(Duration::from_secs(1));
    f.rest(0.5);
    f.click(Id::Search, 0.7);
    f.rest(0.3);
    f.write("lighthouse");
    f.s.wait(|a| !a.is_listing());
    f.rest(2.0);
    for words in ["a cat outside", "city at night"] {
        f.s.app.edit_text(Edit::SelectAll);
        f.rest(0.2);
        f.write(words);
        f.rest(2.0);
    }
}

#[test]
#[ignore]
fn film_erase() {
    let mut f = Film::new("erase", "Jeju Island", SMALL, |_| {});
    f.rest(0.5);
    f.click(Id::Edit, 0.7);
    f.until(1.6, |a| a.editor.as_ref().is_some_and(|e| e.is_ready()));
    f.rest(0.5);
    f.click(Id::Room(Room::Erase), 0.7);
    f.rest(0.4);
    let points = |f: &Film, all: &[(f32, f32)]| -> Vec<_> {
        all.iter().map(|p| f.on_picture(p.0, p.1)).collect()
    };
    let way =
        points(&f, &[(0.502, 0.33), (0.502, 0.49), (0.522, 0.49), (0.522, 0.33), (0.512, 0.31)]);
    f.go(way[0], 0.6);
    f.drag(&way[1..], 1.6);
    f.until(1.6, |a| a.editor.as_ref().is_some_and(|e| e.is_ready()));
    f.rest(1.8);
}

#[test]
#[ignore]
fn film_gallery() {
    let mut f = Film::new("browse", "Chania", SMALL, |_| {});
    f.gallery();
    f.at = (560.0, 380.0);
    f.rest(0.5);
    for _ in 0..3 {
        f.s.app.on_wheel(f.at.0, f.at.1, 1.0, false, true);
        f.rest(0.3);
    }
    f.rest(0.6);
    for _ in 0..5 {
        f.s.app.on_wheel(f.at.0, f.at.1, -1.0, false, true);
        f.rest(0.25);
    }
    f.rest(0.6);
    for _ in 0..3 {
        f.s.app.on_wheel(f.at.0, f.at.1, 1.0, false, true);
        f.rest(0.2);
    }
    for _ in 0..4 {
        f.s.app.on_wheel(f.at.0, f.at.1, -1.0, false, false);
        f.rest(0.2);
    }
    f.rest(0.5);
    f.press();
    f.rest(1.4);
    f.s.app.act(Action::Gallery);
    f.rest(1.2);
}
