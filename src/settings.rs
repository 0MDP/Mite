//! What is remembered between runs: a few `key=value` lines in
//! the folder of `data`. Anything unreadable falls back to the defaults.

use std::path::PathBuf;

use crate::app::{MAX_RECENT, MAX_VOLUMES};
use crate::catalog::{Filters, Group, How, Place, SMALL_SIDES, Sort};
use crate::gallery::{Look, SIZE, SIZES};
use crate::meaning::Pace;
use crate::ui::{FILM_H, FILM_HS, PANEL_W, PANEL_WS};

/// What is behind the window's contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Backdrop {
    /// The grey of ordinary Windows applications.
    Plain,
    /// Lightly tinted by the desktop wallpaper.
    Mica,
    /// The darker variant, as in Microsoft Office.
    MicaAlt,
}

impl Backdrop {
    pub const ALL: [Self; 3] = [Self::Plain, Self::Mica, Self::MicaAlt];

    fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Mica => "mica",
            Self::MicaAlt => "mica-alt",
        }
    }
}

/// Whether the window is light or dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scheme {
    /// What Windows says.
    System,
    Light,
    Dark,
}

impl Scheme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// None if that is up to Windows.
    pub fn dark(self) -> Option<bool> {
        match self {
            Self::System => None,
            Self::Light => Some(false),
            Self::Dark => Some(true),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

/// Of the texts in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    /// That of Windows.
    Auto,
    English,
    Russian,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::Auto, Self::English, Self::Russian];

    /// Whose dates go with it, if not the user's own.
    pub fn locale(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::English => Some("en-US"),
            Self::Russian => Some("ru-RU"),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::English => "en",
            Self::Russian => "ru",
        }
    }
}

/// How large everything can be, in percent of what Windows asks for.
pub const SCALES: [u8; 6] = [80, 90, 100, 110, 125, 150];
/// The same for the texts alone, compared to everything else.
pub const TEXT_SCALES: [u8; 5] = [90, 100, 110, 120, 130];

/// Where the buttons around a picture are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bars {
    /// In groups above and below the picture.
    Islands,
    /// Together on one bar that floats on the picture.
    Floating,
}

impl Bars {
    pub const ALL: [Self; 2] = [Self::Islands, Self::Floating];

    fn name(self) -> &'static str {
        match self {
            Self::Islands => "islands",
            Self::Floating => "floating",
        }
    }
}

/// Whether things move on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Motion {
    /// What Windows says.
    System,
    On,
    Off,
}

impl Motion {
    pub const ALL: [Self; 3] = [Self::System, Self::On, Self::Off];

    fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

/// What happens when there is a newer version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Updates {
    /// A card offers it.
    Tell,
    /// It is put in the place of this one, and used from the next start on.
    Install,
    /// Nobody asks for one.
    Off,
}

impl Updates {
    pub const ALL: [Self; 3] = [Self::Tell, Self::Install, Self::Off];
}

const UPDATES: [(&str, Updates); 3] =
    [("tell", Updates::Tell), ("install", Updates::Install), ("off", Updates::Off)];

/// How many seconds a slideshow can stay at a picture.
pub const SLIDES: [u8; 4] = [3, 5, 10, 20];

/// Fonts to choose from. The first one is that of Windows; the others are there
/// unless somebody has removed them.
pub const FACES: [&str; 6] =
    ["Segoe UI", "Bahnschrift", "Calibri", "Sitka Text", "Georgia", "Cascadia Mono"];

/// What happens when a video is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    /// The same one again.
    One,
    /// The next video of the folder, and after the last one the first.
    All,
}

impl Repeat {
    const ALL: [(&str, Self); 3] = [("off", Self::Off), ("one", Self::One), ("all", Self::All)];

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::One,
            Self::One => Self::All,
            Self::All => Self::Off,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Left, top, right, bottom in screen pixels.
    pub window: Option<[i32; 4]>,
    pub maximized: bool,
    pub filmstrip: bool,
    pub scheme: Scheme,
    pub backdrop: Backdrop,
    pub language: Language,
    /// Percent, one of `SCALES` and one of `TEXT_SCALES`.
    pub ui_scale: u8,
    pub text_scale: u8,
    /// Which of `FACES`.
    pub face: u8,
    /// Whether the icons by Icons8 may be used, once that has been answered.
    pub icons: Option<bool>,
    /// Whether a map may be downloaded, once that has been answered.
    pub map: Option<bool>,
    /// Order and contents of the gallery.
    pub how: How,
    pub look: Look,
    /// Height of the filmstrip.
    pub film_h: f32,
    /// Width of the panel with information.
    pub panel_w: f32,
    /// Deleting several files has to be confirmed.
    pub ask_delete: bool,
    /// Of videos, 0 to 1, unless one has a volume of its own.
    pub volume: f32,
    /// Videos that were made louder or quieter, the last one first.
    pub volumes: Vec<(PathBuf, f32)>,
    /// Videos start as soon as they are opened.
    pub autoplay: bool,
    pub repeat: Repeat,
    pub muted: bool,
    /// The mouse wheel leafs through the pictures and zooms with Ctrl, instead
    /// of the other way round.
    pub wheel_leafs: bool,
    /// Shadows and light behind the pictures.
    pub glow: bool,
    /// Round corners of the picture.
    pub rounded: bool,
    /// One can draw on a picture without opening the editor.
    pub quick_draw: bool,
    pub bars: Bars,
    pub motion: Motion,
    /// Seconds for each picture of a slideshow, one of `SLIDES`.
    pub slide: u8,
    /// Small pictures are enlarged until they fill the window.
    pub enlarge: bool,
    /// After the last picture of a folder comes the first one again.
    pub endless: bool,
    pub filters: Filters,
    /// Folders whose path was typed, the last one first.
    pub recent: Vec<PathBuf>,
    /// The one that was used last.
    pub printer: Option<String>,
    /// Folders that no gallery shows, with everything inside.
    pub excluded: Vec<PathBuf>,
    /// Quiet videos are played louder and loud ones quieter.
    pub even: bool,
    /// Asks the site a QR code leads to for its icon.
    pub site_icons: bool,
    /// Whether people on pictures are pointed out.
    pub face_names: bool,
    /// Whether deleted files are gone for good.
    pub for_good: bool,
    /// Whether the networks that read text are wanted has been answered.
    pub asked_text: bool,
    /// The same for those that find pictures by what they show.
    pub asked_search: bool,
    /// Pictures are also found by what they show, if there is a network for that.
    pub clever: bool,
    /// Whether they are also found by what is written on them, if that was asked.
    pub find_text: Option<bool>,
    /// How fast they are looked at for that, once it has been allowed.
    pub scan: Option<Pace>,
    /// That was put off once.
    pub put_off: bool,
    /// It was allowed for all pictures at this place, and is not over yet. See
    /// `Place::key`.
    pub scan_on: Option<PathBuf>,
    pub updates: Updates,
    /// When somebody last asked for a newer version, in seconds since 1970.
    pub updates_asked: u64,
    /// Lines only a newer version understands: they are not lost here.
    pub others: Vec<String>,
}

const SORTS: [(&str, Sort); 4] = [
    ("modified", Sort::Modified),
    ("created", Sort::Created),
    ("name", Sort::Name),
    ("size", Sort::Size),
];
const PACES: [(&str, Pace); 2] = [("slow", Pace::Slow), ("fast", Pace::Fast)];
const GROUPS: [(&str, Group); 5] = [
    ("none", Group::None),
    ("day", Group::Day),
    ("month", Group::Month),
    ("year", Group::Year),
    ("format", Group::Format),
];

fn named<T: Copy>(all: &[(&str, T)], name: &str) -> Option<T> {
    all.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

fn name_of<T: PartialEq>(all: &[(&'static str, T)], value: T) -> &'static str {
    all.iter().find(|(_, v)| *v == value).map_or("", |(n, _)| n)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            window: None,
            maximized: false,
            filmstrip: true,
            scheme: Scheme::System,
            backdrop: Backdrop::Mica,
            language: Language::Auto,
            ui_scale: 100,
            text_scale: 100,
            face: 0,
            icons: None,
            map: None,
            how: How::default(),
            look: Look { river: true, size: SIZE },
            film_h: FILM_H,
            panel_w: PANEL_W,
            ask_delete: true,
            volume: 0.8,
            volumes: Vec::new(),
            autoplay: true,
            repeat: Repeat::Off,
            muted: false,
            wheel_leafs: false,
            glow: true,
            rounded: true,
            quick_draw: false,
            bars: Bars::Islands,
            motion: Motion::System,
            updates: Updates::Tell,
            updates_asked: 0,
            slide: 5,
            enlarge: true,
            endless: false,
            filters: Filters::new(),
            recent: Vec::new(),
            printer: None,
            excluded: Vec::new(),
            even: true,
            site_icons: false,
            face_names: true,
            for_good: false,
            asked_text: false,
            asked_search: false,
            clever: true,
            find_text: None,
            scan: None,
            put_off: false,
            scan_on: None,
            others: Vec::new(),
        }
    }
}

/// Removes from the list what was removed between `before` and `now`, and puts
/// what is new in front.
fn merge<T: Clone + PartialEq>(
    all: &mut Vec<T>,
    before: &[T],
    now: &[T],
    same: fn(&T, &T) -> bool,
) {
    all.retain(|a| now.iter().any(|n| same(n, a)) || !before.iter().any(|b| same(b, a)));
    let new: Vec<T> = now.iter().filter(|n| !before.contains(n)).cloned().collect();
    all.retain(|a| !new.iter().any(|n| same(n, a)));
    all.splice(0..0, new);
}

fn volume(s: &str) -> Option<f32> {
    s.parse().ok().filter(|v| (0.0..=1.0).contains(v))
}

fn file() -> Option<PathBuf> {
    crate::data::folder().map(|dir| dir.join("settings.txt"))
}

impl Settings {
    /// Order and contents of the gallery at a certain place.
    pub fn how_at(&self, place: &Place) -> How {
        let formats = self.filters.get(&place.key()).cloned().unwrap_or_default();
        How { formats, ..self.how.clone() }
    }

    pub fn load() -> Self {
        Self::read().unwrap_or_default()
    }

    /// None if there is no file, or it cannot be read just now.
    pub fn read() -> Option<Self> {
        file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Self::parse(&t))
    }

    /// Losing the window position is not worth an error message. Of what another
    /// window has saved in the meantime, everything stays that is as it was in
    /// this one: `before` is what this window began with, or saved last.
    pub fn save(&self, before: &Self) {
        let Some(f) = file() else { return };
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let all = match Self::read() {
            Some(there) => self.merged(before, there),
            None => self.clone(),
        };
        // Another window must never find half of a file.
        let new = f.with_extension(format!("{}.new", std::process::id()));
        if std::fs::write(&new, all.to_text()).is_ok() && std::fs::rename(&new, f).is_err() {
            let _ = std::fs::remove_file(new);
        }
    }

    /// What has changed here since `before`, put into what is `there` by now.
    fn merged(&self, before: &Self, there: Self) -> Self {
        let mut all = there;
        macro_rules! take {
            ($($name:ident),*) => {$(
                if self.$name != before.$name {
                    all.$name = self.$name.clone();
                }
            )*};
        }
        take!(filmstrip, backdrop, language, ui_scale, text_scale, face, icons, map, how, look);
        take!(scheme, film_h, panel_w);
        take!(ask_delete, volume, autoplay, repeat, muted, wheel_leafs, glow, rounded);
        take!(quick_draw, bars, even, site_icons, face_names, for_good, asked_text, asked_search);
        take!(updates, updates_asked, motion, slide, enlarge, endless);
        take!(clever, find_text, scan, put_off, scan_on, printer);
        // The window that is closed last decides where the next one opens.
        (all.window, all.maximized) = (self.window, self.maximized);

        merge(&mut all.excluded, &before.excluded, &self.excluded, |a, b| a == b);
        merge(&mut all.recent, &before.recent, &self.recent, |a, b| a == b);
        merge(&mut all.volumes, &before.volumes, &self.volumes, |a, b| a.0 == b.0);
        all.recent.truncate(MAX_RECENT);
        all.volumes.truncate(MAX_VOLUMES);
        all.filters.retain(|place, _| {
            self.filters.contains_key(place) || !before.filters.contains_key(place)
        });
        for (place, formats) in &self.filters {
            if before.filters.get(place) != Some(formats) {
                all.filters.insert(place.clone(), formats.clone());
            }
        }
        all
    }

    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "window" => {
                    let v: Vec<i32> = value.split(',').filter_map(|n| n.parse().ok()).collect();
                    s.window = v.try_into().ok().filter(|[l, t, r, b]: &[i32; 4]| r > l && b > t);
                }
                "maximized" => s.maximized = value == "1",
                "filmstrip" => s.filmstrip = value == "1",
                "theme" => {
                    let known = Scheme::ALL.into_iter().find(|t| t.name() == value);
                    s.scheme = known.unwrap_or(s.scheme);
                }
                "backdrop" => {
                    let known = Backdrop::ALL.into_iter().find(|b| b.name() == value);
                    s.backdrop = known.unwrap_or(s.backdrop);
                }
                "language" => {
                    let known = Language::ALL.into_iter().find(|l| l.name() == value);
                    s.language = known.unwrap_or(s.language);
                }
                "scale" => {
                    let known = value.parse().ok().filter(|v| SCALES.contains(v));
                    s.ui_scale = known.unwrap_or(s.ui_scale);
                }
                "text-scale" => {
                    let known = value.parse().ok().filter(|v| TEXT_SCALES.contains(v));
                    s.text_scale = known.unwrap_or(s.text_scale);
                }
                "font" => {
                    let known = FACES.iter().position(|f| *f == value);
                    s.face = known.map_or(s.face, |n| n as u8);
                }
                "icons" => s.icons = Some(value == "1"),
                "map" => s.map = Some(value == "1"),
                "sort" => s.how.sort = named(&SORTS, value).unwrap_or(s.how.sort),
                "descending" => s.how.descending = value == "1",
                "icon-side" => {
                    let side = value.parse().ok().filter(|v| SMALL_SIDES.contains(v));
                    s.how.small_side = side.unwrap_or(s.how.small_side);
                }
                "group" => s.how.group = named(&GROUPS, value).unwrap_or(s.how.group),
                // Once there was one choice for all places.
                "formats" => s.filter(value, ""),
                "filter" => {
                    if let Some((formats, place)) = value.split_once('|') {
                        s.filter(formats, place);
                    }
                }
                "river" => s.look.river = value == "1",
                "size" => {
                    let size = value.parse().ok().filter(|v| SIZES.contains(v));
                    s.look.size = size.unwrap_or(s.look.size);
                }
                "film-size" => {
                    let h = value.parse().ok().filter(|v| FILM_HS.contains(v));
                    s.film_h = h.unwrap_or(s.film_h);
                }
                "panel-size" => {
                    let w = value.parse().ok().filter(|v| PANEL_WS.contains(v));
                    s.panel_w = w.unwrap_or(s.panel_w);
                }
                "ask-delete" => s.ask_delete = value == "1",
                "volume" => {
                    s.volume = volume(value).unwrap_or(s.volume);
                }
                "volume-of" if s.volumes.len() < MAX_VOLUMES => {
                    let own = value.split_once('|');
                    s.volumes.extend(own.and_then(|(v, path)| Some((path.into(), volume(v)?))));
                }
                "autoplay" => s.autoplay = value == "1",
                "repeat" => s.repeat = named(&Repeat::ALL, value).unwrap_or(s.repeat),
                "muted" => s.muted = value == "1",
                "exclude" if !value.is_empty() => s.excluded.push(value.into()),
                "recent" if s.recent.len() < MAX_RECENT => s.recent.push(value.into()),
                "printer" if !value.is_empty() => s.printer = Some(value.to_owned()),
                "glow" => s.glow = value == "1",
                "even-volume" => s.even = value == "1",
                "site-icons" => s.site_icons = value == "1",
                "face-names" => s.face_names = value == "1",
                "delete-for-good" => s.for_good = value == "1",
                "asked-text" => s.asked_text = value == "1",
                "asked-search" => s.asked_search = value == "1",
                "ai-search" => s.clever = value == "1",
                "find-text" => s.find_text = Some(value == "1"),
                "scan" => s.scan = named(&PACES, value),
                "scan-goes-on" => s.scan_on = Some(value.into()),
                "scan-put-off" => s.put_off = value == "1",
                "rounded" => s.rounded = value == "1",
                "quick-draw" => s.quick_draw = value == "1",
                "bars" => {
                    let known = Bars::ALL.into_iter().find(|b| b.name() == value);
                    s.bars = known.unwrap_or(s.bars);
                }
                "animations" => {
                    let known = Motion::ALL.into_iter().find(|m| m.name() == value);
                    s.motion = known.unwrap_or(s.motion);
                }
                "slideshow" => {
                    let known = value.parse().ok().filter(|v| SLIDES.contains(v));
                    s.slide = known.unwrap_or(s.slide);
                }
                "updates" => s.updates = named(&UPDATES, value).unwrap_or(s.updates),
                "updates-asked" => s.updates_asked = value.parse().unwrap_or(0),
                "enlarge" => s.enlarge = value == "1",
                "endless" => s.endless = value == "1",
                "wheel-leafs" => s.wheel_leafs = value == "1",
                "printer" => {}
                "exclude" | "recent" | "volume-of" => {}
                _ if !key.is_empty() => s.others.push(format!("{key}={value}")),
                _ => {}
            }
        }
        s
    }

    /// "+mp4,-gif": what was switched on or off at a place.
    fn filter(&mut self, formats: &str, place: &str) {
        let mut how = How::default();
        for f in formats.split(',') {
            if let Some(ext) = f.strip_prefix('+') {
                how.show(ext, true);
            } else if let Some(ext) = f.strip_prefix('-') {
                how.show(ext, false);
            }
        }
        if !how.formats.is_empty() {
            self.filters.insert(place.into(), how.formats);
        }
    }

    fn to_text(&self) -> String {
        let mut out = String::new();
        if let Some([l, t, r, b]) = self.window {
            out += &format!("window={l},{t},{r},{b}\n");
        }
        out += &format!("maximized={}\n", u8::from(self.maximized));
        out += &format!("filmstrip={}\n", u8::from(self.filmstrip));
        out += &format!("theme={}\n", self.scheme.name());
        out += &format!("backdrop={}\n", self.backdrop.name());
        out += &format!("language={}\n", self.language.name());
        out += &format!("scale={}\ntext-scale={}\n", self.ui_scale, self.text_scale);
        out += &format!("font={}\n", FACES[usize::from(self.face)]);
        if let Some(on) = self.icons {
            out += &format!("icons={}\n", u8::from(on));
        }
        if let Some(on) = self.map {
            out += &format!("map={}\n", u8::from(on));
        }
        out += &format!("sort={}\n", name_of(&SORTS, self.how.sort));
        out += &format!("descending={}\n", u8::from(self.how.descending));
        out += &format!("group={}\n", name_of(&GROUPS, self.how.group));
        out += &format!("icon-side={}\n", self.how.small_side);
        let sign = |on: bool| if on { '+' } else { '-' };
        for (place, formats) in &self.filters {
            let formats = formats.iter().map(|(e, on)| format!("{}{e}", sign(*on)));
            let formats = formats.collect::<Vec<_>>().join(",");
            if let Some(place) = place.to_str() {
                out += &format!("filter={formats}|{place}\n");
            }
        }
        out += &format!("river={}\n", u8::from(self.look.river));
        out += &format!("size={}\n", self.look.size);
        out += &format!("film-size={}\n", self.film_h);
        out += &format!("panel-size={}\n", self.panel_w);
        out += &format!("ask-delete={}\n", u8::from(self.ask_delete));
        out += &format!("volume={}\nmuted={}\n", self.volume, u8::from(self.muted));
        out += &format!("autoplay={}\n", u8::from(self.autoplay));
        out += &format!("repeat={}\n", name_of(&Repeat::ALL, self.repeat));
        out += &format!("glow={}\n", u8::from(self.glow));
        out += &format!("rounded={}\n", u8::from(self.rounded));
        out += &format!("quick-draw={}\n", u8::from(self.quick_draw));
        out += &format!("bars={}\n", self.bars.name());
        out += &format!("animations={}\n", self.motion.name());
        out += &format!("slideshow={}\n", self.slide);
        out += &format!("updates={}\n", name_of(&UPDATES, self.updates));
        out += &format!("updates-asked={}\n", self.updates_asked);
        out += &format!("enlarge={}\n", u8::from(self.enlarge));
        out += &format!("endless={}\n", u8::from(self.endless));
        out += &format!("wheel-leafs={}\n", u8::from(self.wheel_leafs));
        out += &format!("even-volume={}\n", u8::from(self.even));
        out += &format!("site-icons={}\n", u8::from(self.site_icons));
        out += &format!("face-names={}\n", u8::from(self.face_names));
        out += &format!("delete-for-good={}\n", u8::from(self.for_good));
        out += &format!("asked-text={}\n", u8::from(self.asked_text));
        out += &format!("asked-search={}\n", u8::from(self.asked_search));
        out += &format!("ai-search={}\n", u8::from(self.clever));
        if let Some(on) = self.find_text {
            out += &format!("find-text={}\n", u8::from(on));
        }
        out += &format!("scan={}\n", self.scan.map_or("ask", |p| name_of(&PACES, p)));
        out += &format!("scan-put-off={}\n", u8::from(self.put_off));
        // A path that is not proper Unicode is not worth the trouble.
        if let Some(printer) = &self.printer {
            out += &format!("printer={printer}\n");
        }
        for dir in self.recent.iter().filter_map(|d| d.to_str()) {
            out += &format!("recent={dir}\n");
        }
        if let Some(dir) = self.scan_on.as_ref().and_then(|d| d.to_str()) {
            out += &format!("scan-goes-on={dir}\n");
        }
        for line in &self.others {
            out += &format!("{line}\n");
        }
        for dir in self.excluded.iter().filter_map(|d| d.to_str()) {
            out += &format!("exclude={dir}\n");
        }
        for (path, volume) in &self.volumes {
            if let Some(path) = path.to_str() {
                out += &format!("volume-of={volume}|{path}\n");
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for backdrop in Backdrop::ALL {
            let window = Some([-1920, 40, -300, 900]);
            let formats = [("mp4".to_owned(), true), ("gif".to_owned(), false)].into();
            let icons = [("ico".to_owned(), true)].into();
            let group = Group::Year;
            let how = How {
                sort: Sort::Size,
                descending: false,
                group,
                small_side: 96,
                ..How::default()
            };
            let look = Look { river: false, size: 333.5 };
            let s = Settings {
                window,
                maximized: true,
                filmstrip: false,
                scheme: Scheme::Dark,
                backdrop,
                language: Language::Russian,
                ui_scale: 125,
                text_scale: 90,
                face: 3,
                icons: Some(false),
                map: Some(true),
                how,
                look,
                film_h: 123.5,
                panel_w: 456.5,
                ask_delete: false,
                volume: 0.25,
                volumes: vec![("D:\\a|b=c.mp4".into(), 0.5), ("D:\\d.mkv".into(), 0.0)],
                autoplay: false,
                repeat: Repeat::All,
                muted: true,
                wheel_leafs: true,
                motion: Motion::Off,
                updates: Updates::Install,
                updates_asked: 1_800_000_000,
                slide: 10,
                enlarge: false,
                endless: true,
                glow: false,
                rounded: false,
                quick_draw: true,
                bars: Bars::Floating,
                filters: [(PathBuf::new(), formats), ("D:\\a=b, c".into(), icons)].into(),
                printer: Some("Canon = 1".to_owned()),
                recent: vec!["D:\\Фото = 1".into(), "C:\\b".into()],
                excluded: vec!["D:\\Личное".into()],
                even: false,
                site_icons: true,
                face_names: false,
                for_good: true,
                asked_text: true,
                asked_search: true,
                clever: false,
                find_text: Some(false),
                scan: Some(Pace::Fast),
                put_off: true,
                scan_on: Some("D:\\Фото".into()),
                others: vec!["something-new=1".into()],
            };
            assert_eq!(Settings::parse(&s.to_text()), s);
        }
    }

    /// Two windows are open at once, and the older one is closed last.
    #[test]
    fn windows_do_not_undo_each_other() {
        let began = Settings {
            excluded: vec!["D:\\old".into(), "D:\\shown again".into()],
            recent: vec!["D:\\a".into()],
            ..Settings::default()
        };
        // The second one hides a folder, shows another one, and is closed.
        let mut second = began.clone();
        second.excluded = vec!["D:\\old".into(), "D:\\own".into()];
        second.volumes = vec![("D:\\v.mp4".into(), 0.3)];
        second.glow = false;
        let there = second.merged(&began, began.clone());
        assert_eq!(there.excluded.len(), 2);
        // The first one knows nothing of it.
        let mut first = began.clone();
        first.recent.insert(0, "D:\\b".into());
        first.volume = 0.1;
        let all = first.merged(&began, there);
        assert!(all.excluded.contains(&"D:\\own".into()) && all.excluded.len() == 2);
        assert!(!all.excluded.contains(&"D:\\shown again".into()));
        assert_eq!(all.recent, [PathBuf::from("D:\\b"), "D:\\a".into()]);
        assert_eq!(all.volumes, second.volumes);
        assert!(!all.glow && all.volume == 0.1);
    }

    #[test]
    fn formats_of_older_versions() {
        let s = Settings::parse("formats=+mp4,-ico\n");
        assert!(s.how_at(&Place::Home).shows("mp4") && !s.how_at(&Place::Home).shows("ico"));
        assert!(!s.how_at(&Place::Folder("C:\\a".into())).shows("mp4"));
        assert_eq!(s.filters.len(), 1);
    }

    #[test]
    fn damaged_files_are_harmless() {
        let text = "window=1,2,x\nwindow=9,9,1,1\nbackdrop=glass\nnonsense\nlanguage=xx\nscale=101\ntext-scale=999\n=\nsize=NaN\nfilm-size=9\npanel-size=9\nsort=x\nvolume=7\nvolume-of=x|a\nvolume-of=1\nexclude=\nformats=,+,x\n";
        assert_eq!(Settings::parse(text), Settings::default());
    }
}
