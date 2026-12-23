//! What is remembered between runs: a few `key=value` lines in
//! `%LOCALAPPDATA%`. Anything unreadable falls back to the defaults.

use std::path::PathBuf;

use crate::catalog::{Group, How, Sort};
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
        }
    }
}

fn file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join(crate::APP_ID).join("settings.txt"))
}

impl Settings {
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
                "formats" => {
                    // "+mp4,-ico": what was switched on or off.
                    for f in value.split(',') {
                        if let Some(ext) = f.strip_prefix('+') {
                            s.how.show(ext, true);
                        } else if let Some(ext) = f.strip_prefix('-') {
                            s.how.show(ext, false);
                        }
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
                "wheel-leafs" => s.wheel_leafs = value == "1",
                _ => {}
            }
        }
        s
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
        let formats = self.how.formats.iter().map(|(e, on)| format!("{}{e}", sign(*on)));
        out += &format!("formats={}\n", formats.collect::<Vec<_>>().join(","));
        out += &format!("river={}\n", u8::from(self.look.river));
        out += &format!("size={}\n", self.look.size);
        out += &format!("volume={}\nmuted={}\n", self.volume, u8::from(self.muted));
        out += &format!("wheel-leafs={}\n", u8::from(self.wheel_leafs));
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
            let formats = [("mp4".to_owned(), true), ("ico".to_owned(), false)].into();
            let group = Group::Year;
            let how = How { sort: Sort::Size, descending: false, group, formats, ..How::default() };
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
            };
            assert_eq!(Settings::parse(&s.to_text()), s);
        }
    }

    #[test]
    fn damaged_files_are_harmless() {
        let text = "window=1,2,x\nwindow=9,9,1,1\nbackdrop=glass\nnonsense\n=\nsize=NaN\nsort=x\nvolume=7\nformats=,+,x\n";
        assert_eq!(Settings::parse(text), Settings::default());
    }
}
