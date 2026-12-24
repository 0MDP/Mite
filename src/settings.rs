//! What is remembered between runs: a few `key=value` lines in
//! `%LOCALAPPDATA%`. Anything unreadable falls back to the defaults.

use std::path::PathBuf;

use crate::app::MAX_RECENT;
use crate::catalog::{Filters, Group, How, Place, Sort};
use crate::gallery::{Look, SIZE, SIZES};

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

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Left, top, right, bottom in screen pixels.
    pub window: Option<[i32; 4]>,
    pub maximized: bool,
    pub filmstrip: bool,
    pub backdrop: Backdrop,
    /// Order and contents of the gallery.
    pub how: How,
    pub look: Look,
    /// Of videos, 0 to 1.
    pub volume: f32,
    pub muted: bool,
    /// The mouse wheel leafs through the pictures and zooms with Ctrl, instead
    /// of the other way round.
    pub wheel_leafs: bool,
    /// Shadows and light behind the pictures.
    pub glow: bool,
    /// Round corners of the picture.
    pub rounded: bool,
    pub bars: Bars,
    pub filters: Filters,
    /// Folders whose path was typed, the last one first.
    pub recent: Vec<PathBuf>,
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
            how: How::default(),
            look: Look { river: true, size: SIZE },
            volume: 0.8,
            muted: false,
            wheel_leafs: false,
            glow: true,
            rounded: true,
            bars: Bars::Islands,
            filters: Filters::new(),
            recent: Vec::new(),
        }
    }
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
                "volume" => {
                    let volume = value.parse().ok().filter(|v| (0.0..=1.0).contains(v));
                    s.volume = volume.unwrap_or(s.volume);
                }
                "muted" => s.muted = value == "1",
                "recent" if s.recent.len() < MAX_RECENT => s.recent.push(value.into()),
                "glow" => s.glow = value == "1",
                "rounded" => s.rounded = value == "1",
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
        out += &format!("volume={}\nmuted={}\n", self.volume, u8::from(self.muted));
        out += &format!("glow={}\n", u8::from(self.glow));
        out += &format!("rounded={}\n", u8::from(self.rounded));
        out += &format!("bars={}\n", self.bars.name());
        out += &format!("wheel-leafs={}\n", u8::from(self.wheel_leafs));
        // A path that is not proper Unicode is not worth the trouble.
        for dir in self.recent.iter().filter_map(|d| d.to_str()) {
            out += &format!("recent={dir}\n");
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
                how,
                look,
                volume: 0.25,
                muted: true,
                wheel_leafs: true,
                glow: false,
                rounded: false,
                bars: Bars::Floating,
                filters: [(PathBuf::new(), formats), ("D:\\a=b, c".into(), icons)].into(),
                recent: vec!["D:\\Фото = 1".into(), "C:\\b".into()],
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
        let text = "window=1,2,x\nwindow=9,9,1,1\nbackdrop=glass\nnonsense\n=\nsize=NaN\nsort=x\nvolume=7\nformats=,+,x\n";
        assert_eq!(Settings::parse(text), Settings::default());
    }
}
