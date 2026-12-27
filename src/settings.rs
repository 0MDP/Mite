//! What is remembered between runs: a few `key=value` lines in
//! `%LOCALAPPDATA%`. Anything unreadable falls back to the defaults.

use std::path::PathBuf;

use crate::app::{MAX_RECENT, MAX_VOLUMES};
use crate::catalog::{Filters, Group, How, Place, Sort};
use crate::gallery::{Look, SIZE, SIZES};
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
    pub backdrop: Backdrop,
    pub language: Language,
    /// Percent, one of `SCALES` and one of `TEXT_SCALES`.
    pub ui_scale: u8,
    pub text_scale: u8,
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
    pub filters: Filters,
    /// Folders whose path was typed, the last one first.
    pub recent: Vec<PathBuf>,
    /// Folders that no gallery shows, with everything inside.
    pub excluded: Vec<PathBuf>,
}

const SORTS: [(&str, Sort); 4] = [
    ("modified", Sort::Modified),
    ("created", Sort::Created),
    ("name", Sort::Name),
    ("size", Sort::Size),
];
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
            backdrop: Backdrop::Mica,
            language: Language::Auto,
            ui_scale: 100,
            text_scale: 100,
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
            quick_draw: true,
            bars: Bars::Islands,
            filters: Filters::new(),
            recent: Vec::new(),
            excluded: Vec::new(),
        }
    }
}

fn volume(s: &str) -> Option<f32> {
    s.parse().ok().filter(|v| (0.0..=1.0).contains(v))
}

fn file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join(crate::APP_ID).join("settings.txt"))
}

impl Settings {
    /// Order and contents of the gallery at a certain place.
    pub fn how_at(&self, place: &Place) -> How {
        let formats = self.filters.get(&place.key()).cloned().unwrap_or_default();
        How { formats, ..self.how.clone() }
    }

    pub fn load() -> Self {
        let text = file().and_then(|f| std::fs::read_to_string(f).ok());
        Self::parse(&text.unwrap_or_default())
    }

    /// Losing the window position is not worth an error message.
    pub fn save(&self) {
        let Some(f) = file() else { return };
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, self.to_text());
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
                "sort" => s.how.sort = named(&SORTS, value).unwrap_or(s.how.sort),
                "descending" => s.how.descending = value == "1",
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
                "glow" => s.glow = value == "1",
                "rounded" => s.rounded = value == "1",
                "quick-draw" => s.quick_draw = value == "1",
                "bars" => {
                    let known = Bars::ALL.into_iter().find(|b| b.name() == value);
                    s.bars = known.unwrap_or(s.bars);
                }
                "wheel-leafs" => s.wheel_leafs = value == "1",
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
        out += &format!("backdrop={}\n", self.backdrop.name());
        out += &format!("language={}\n", self.language.name());
        out += &format!("scale={}\ntext-scale={}\n", self.ui_scale, self.text_scale);
        out += &format!("sort={}\n", name_of(&SORTS, self.how.sort));
        out += &format!("descending={}\n", u8::from(self.how.descending));
        out += &format!("group={}\n", name_of(&GROUPS, self.how.group));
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
        out += &format!("wheel-leafs={}\n", u8::from(self.wheel_leafs));
        // A path that is not proper Unicode is not worth the trouble.
        for dir in self.recent.iter().filter_map(|d| d.to_str()) {
            out += &format!("recent={dir}\n");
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
            let how = How { sort: Sort::Size, descending: false, group, ..How::default() };
            let look = Look { river: false, size: 333.5 };
            let s = Settings {
                window,
                maximized: true,
                filmstrip: false,
                backdrop,
                language: Language::Russian,
                ui_scale: 125,
                text_scale: 90,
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
                glow: false,
                rounded: false,
                quick_draw: false,
                bars: Bars::Floating,
                filters: [(PathBuf::new(), formats), ("D:\\a=b, c".into(), icons)].into(),
                recent: vec!["D:\\Фото = 1".into(), "C:\\b".into()],
                excluded: vec!["D:\\Личное".into()],
            };
            assert_eq!(Settings::parse(&s.to_text()), s);
        }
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
