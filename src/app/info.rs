//! What the panel with information about a file says, and what clicking on it
//! does. `paint` draws it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::{App, Effect, Panel};
use crate::decode::Exif;
use crate::gfx::{Font, Gfx, Icon, Symbol};
use crate::shell;
use crate::sound::BANDS;
use crate::ui::Rect;

/// What a click does.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    Copy(String),
    Reveal(PathBuf),
    /// Shows this latitude and longitude on a map, in the browser.
    Map(f64, f64),
}

pub struct Fact {
    pub icon: Icon,
    pub label: &'static str,
    pub value: String,
    /// On the right.
    pub aside: String,
    /// Smaller, on a line of its own.
    pub below: String,
    pub does: Does,
}

pub enum Block {
    /// Name and kind of the file.
    Name(String, String),
    /// How much of the picture is dark, and how much bright.
    Tones,
    /// How loud which notes are at the moment, from low to high.
    Sound,
    Fact(Fact),
    /// The camera's settings, each with what it is, in so many columns.
    Settings(Vec<(String, &'static str)>, usize),
    Folder(Folder),
    Note(String),
}

pub struct Folder {
    pub icon: Symbol,
    pub name: String,
    /// Where it is, the parts divided by "\\".
    pub inside: String,
    dir: PathBuf,
    file: PathBuf,
}

#[derive(Default)]
pub struct Info {
    /// Below blocks that belong together.
    pub plates: Vec<Rect>,
    pub blocks: Vec<(Block, Rect)>,
    pub height: f32,
}

/// All in one row if they have room there, otherwise in two columns.
fn columns_for(g: Option<&Gfx>, all: &[(String, &'static str)], w: f32) -> usize {
    let Some(g) = g else { return 2 };
    let one = |(value, label): &(String, &'static str)| {
        g.text_width(value, Font::Strong).max(g.text_width(label, Font::Caption))
    };
    let widest = all.iter().map(one).fold(0.0, f32::max);
    if w / all.len() as f32 >= widest + 26.0 { all.len() } else { 2.min(all.len()) }
}

/// The landscape in the window that welcomes people, if somebody had taken it.
const SAMPLE_TAKEN: [u16; 5] = [2026, 8, 14, 20, 47];
pub const SAMPLE_SIZE: (u32, u32) = (6000, 4000);
pub const SAMPLE_BYTES: u64 = 9_830_000;

/// How often a video is looked at for its colours, and the longer side of what
/// is looked at.
const LOOK: Duration = Duration::from_millis(90);
const LOOKED_AT: u32 = 256;

/// Where the blocks begin, below the heading of the panel.
pub const INFO_TOP: f32 = 48.0;
const APART: f32 = 8.0;

impl Block {
    fn height(&self) -> f32 {
        match self {
            Self::Name(..) => 46.0,
            Self::Tones | Self::Sound => 132.0,
            Self::Fact(f) if f.below.is_empty() => 52.0,
            Self::Fact(_) => 68.0,
            Self::Settings(all, columns) => 50.0 * all.len().div_ceil(*columns) as f32,
            Self::Folder(_) => 62.0,
            Self::Note(_) => 28.0,
        }
    }
}

/// "3:2", or nothing if the numbers would say little.
fn proportions(w: u32, h: u32) -> Option<String> {
    let (long, short) = (f64::from(w.max(h)), f64::from(w.min(h).max(1)));
    let known = [(1, 1), (5, 4), (4, 3), (3, 2), (16, 10), (16, 9), (2, 1), (21, 9)];
    let near = |(a, b): &(u32, u32)| (long / short - f64::from(*a) / f64::from(*b)).abs() < 0.012;
    let (a, b) = known.into_iter().find(near)?;
    Some(if w >= h { format!("{a}:{b}") } else { format!("{b}:{a}") })
}

impl App {
    /// What could be said about the landscape in the window that welcomes people.
    pub fn sample_info(&self) -> Vec<Vec<Block>> {
        let s = self.s;
        let fact = |icon: Symbol, label, value: String, aside: String| {
            let does = Does::Copy(String::new());
            Block::Fact(Fact { icon: icon.into(), label, value, aside, below: String::new(), does })
        };
        let (day, time) = shell::format_date(SAMPLE_TAKEN, &self.locale);
        let (w, h) = SAMPLE_SIZE;
        let exif = Exif {
            aperture: Some(8.0),
            exposure: Some(1.0 / 250.0),
            iso: Some(100),
            focal: Some(35.0),
            ..Exif::default()
        };
        let mp = s.number(f64::from(w) * f64::from(h) / 1e6, 0);
        let first = vec![
            Block::Name(s.sample_name.to_owned(), format!("JPEG · {}", s.size(SAMPLE_BYTES))),
            Block::Tones,
        ];
        let about = vec![
            fact(Symbol::Taken, s.taken, day, time),
            fact(
                Symbol::Dimensions,
                s.dimensions,
                format!("{w} × {h}"),
                format!("{mp} {} · 3:2", s.megapixels),
            ),
        ];
        vec![first, about, self.camera_blocks(&exif)]
    }

    /// Everything there is to say about the current file, in groups.
    fn info_groups(&self) -> Vec<Vec<Block>> {
        let s = self.s;
        let Some(path) = &self.current else { return Vec::new() };
        let (format, bytes, modified) = match (self.picture(), &self.basics) {
            (Some(p), _) => (p.format.to_owned(), p.bytes, p.modified),
            (None, Some((of, bytes, modified))) if of == path => {
                let ext = path.extension().unwrap_or_default().to_string_lossy().to_uppercase();
                (ext, *bytes, *modified)
            }
            _ => return Vec::new(),
        };
        let fact = |icon: Icon, label, value: String, aside: String| Fact {
            icon,
            label,
            does: Does::Copy(value.clone()),
            value,
            aside,
            below: String::new(),
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let kind = format!("{format} · {}", s.size(bytes));
        let mut first = vec![Block::Name(name, kind)];
        if self.picture().is_some_and(|p| p.tones.is_some()) {
            first.push(Block::Tones);
        }
        if self.video.as_ref().is_some_and(|v| v.has_sound()) {
            first.push(Block::Sound);
        }

        let exif = self.exif.as_ref().filter(|(of, _)| of == path).map(|(_, e)| e.clone());
        let exif = exif.unwrap_or_default();
        let mut about = Vec::new();
        let modified = modified.and_then(shell::local_time);
        for (icon, label, date) in
            [(Symbol::Taken, s.taken, exif.taken), (Symbol::Modified, s.modified, modified)]
        {
            if let Some(date) = date {
                let (day, time) = shell::format_date(date, &self.locale);
                let does = Does::Copy(format!("{day} {time}"));
                about.push(Fact { does, ..fact(icon.into(), label, day, time) });
            }
        }
        let video = self.is_video();
        if let Some((w, h)) = self.shown_size() {
            let mut size = Vec::new();
            if !video {
                let mp = f64::from(w) * f64::from(h) / 1e6;
                let digits = if mp < 10.0 { 1 } else { 0 };
                size.push(format!("{} {}", s.number(mp, digits), s.megapixels));
            }
            size.extend(proportions(w, h));
            let (icon, value) = (Symbol::Dimensions.into(), format!("{w} × {h}"));
            about.push(fact(icon, s.dimensions, value, size.join(" · ")));
        }
        if let Some(v) = &self.video {
            let length = crate::paint::clock(v.duration());
            about.push(fact(Symbol::Play.into(), s.length, length, String::new()));
        }

        let mut groups = vec![first, about.into_iter().map(Block::Fact).collect()];
        groups.push(self.camera_blocks(&exif));
        if let Some((lat, lon)) = exif.place {
            let side = |v: f64, [plus, minus]: [&str; 2]| {
                format!("{}° {}", s.number(v.abs(), 5), if v < 0.0 { minus } else { plus })
            };
            let value = format!("{}, {}", side(lat, s.north_south), side(lon, s.east_west));
            let place = fact(Symbol::Map.into(), s.place, value, String::new());
            let below = s.show_on_map.to_owned();
            groups.push(vec![Block::Fact(Fact { does: Does::Map(lat, lon), below, ..place })]);
        }
        if let Some(dir) = path.parent() {
            let (name, icon) = self.folder_label(dir);
            let inside = dir.parent().map(|p| p.display().to_string()).unwrap_or_default();
            let (dir, file) = (dir.to_owned(), path.clone());
            groups.push(vec![Block::Folder(Folder { icon, name, inside, dir, file })]);
        }
        groups.retain(|g| !g.is_empty());
        groups
    }

    /// Keeps up with the video while the panel is open; returns whether something
    /// is still changing.
    pub(super) fn step_live(&mut self, dt: f32) -> bool {
        let open = self.panel == Some(Panel::Info) && !self.browsing && !self.minimized;
        let (Some(v), Some(g)) = (&mut self.video, &self.gfx) else { return false };
        v.listen(open);
        if !open {
            return false;
        }
        let live = &mut self.live;
        let mut moving = false;
        let heard = if v.is_playing() { v.heard() } else { [0.0; BANDS] };
        for (now, to) in live.sound.iter_mut().zip(heard) {
            // Up at once, and down like a needle.
            let k = 1.0 - (-dt * if to > *now { 40.0 } else { 9.0 }).exp();
            *now += (to - *now) * k;
            if (to - *now).abs() < 0.004 {
                *now = to;
            }
            moving |= *now != to;
        }
        let picture = self.current.as_ref().and_then(|p| self.pictures.get_mut(p));
        let Some(p) = picture.filter(|_| v.has_frame()) else { return moving };
        if v.frames != live.frame || live.tones.is_none() {
            if live.looked.is_none_or(|t| t.elapsed() > LOOK) {
                (live.frame, live.looked) = (v.frames, Some(Instant::now()));
                let seen = g.sampled(&p.texture.bitmap, LOOKED_AT);
                live.tones = seen.ok().and_then(|s| s.tones()).or(live.tones);
            }
            moving = true;
        }
        if let Some(to) = live.tones {
            let k = 1.0 - (-dt * 14.0).exp();
            let now = p.tones.get_or_insert(to);
            for (now, to) in now.iter_mut().flatten().zip(to.iter().flatten()) {
                *now += (to - *now) * k;
                if (to - *now).abs() < 0.004 {
                    *now = *to;
                }
                moving |= now != to;
            }
        }
        self.dirty |= moving;
        moving
    }

    fn camera_blocks(&self, exif: &Exif) -> Vec<Block> {
        let s = self.s;
        let mut out = Vec::new();
        if let Some(camera) = &exif.camera {
            out.push(Block::Fact(Fact {
                icon: Symbol::Camera.into(),
                label: s.camera,
                value: camera.clone(),
                aside: String::new(),
                below: exif.lens.clone().unwrap_or_default(),
                does: Does::Copy(camera.clone()),
            }));
        }
        let time = |v: f64| match v < 0.4 {
            true => format!("1/{:.0} {}", 1.0 / v, s.seconds),
            false => format!("{} {}", s.number(v, 1), s.seconds),
        };
        let settings: Vec<_> = [
            (exif.aperture.map(|v| format!("f/{}", s.number(v, 1))), s.aperture),
            (exif.exposure.map(time), s.exposure),
            (exif.iso.map(|v| v.to_string()), "ISO"),
            (exif.focal.map(|v| format!("{} {}", s.number(v, 1), s.millimetres)), s.focal),
        ]
        .into_iter()
        .filter_map(|(value, label)| Some((value?, label)))
        .collect();
        if !settings.is_empty() {
            out.push(Block::Settings(settings, 1));
        }
        let mut more = Vec::new();
        let full = exif.focal_35.filter(|f| exif.focal.is_none_or(|own| (own - f).abs() > 1.0));
        more.extend(full.map(|f| format!("{f:.0} {} {}", s.millimetres, s.in_35mm)));
        more.extend(
            exif.bias
                .filter(|v| v.abs() > 0.04)
                .map(|v| format!("{}{} EV", if v > 0.0 { "+" } else { "−" }, s.number(v.abs(), 1))),
        );
        more.extend(exif.flash.map(|on| (if on { s.with_flash } else { s.no_flash }).to_owned()));
        if !more.is_empty() {
            out.push(Block::Note(more.join("  ·  ")));
        }
        out
    }

    /// The same with the place of everything in the panel.
    /// While painting, the renderer is not in its place, so it has to be given.
    pub fn info(&self, g: Option<&Gfx>) -> Info {
        let panel = self.layout.panel.filter(|_| self.panel == Some(Panel::Info));
        let arrange = |p| Self::arrange_info(g, self.info_groups(), p, self.text_scroll);
        panel.map(arrange).unwrap_or_default()
    }

    /// Puts the groups below each other into the panel `p`.
    pub fn arrange_info(
        g: Option<&Gfx>,
        mut groups: Vec<Vec<Block>>,
        p: Rect,
        scroll: f32,
    ) -> Info {
        let mut out = Info::default();
        let w = p.w - 28.0;
        for block in groups.iter_mut().flatten() {
            if let Block::Settings(all, columns) = block {
                *columns = columns_for(g, all, w);
            }
        }
        let all = |g: &Vec<Block>| g.iter().map(Block::height).sum::<f32>() + APART;
        out.height = INFO_TOP + groups.iter().map(all).sum::<f32>() + 6.0;
        let scroll = scroll.clamp(0.0, (out.height - p.h).max(0.0));
        let mut y = p.y + INFO_TOP - scroll;
        for group in groups {
            let from = y;
            for block in group {
                let h = block.height();
                out.blocks.push((block, Rect::new(p.x + 14.0, y, w, h)));
                y += h;
            }
            out.plates.push(Rect::new(p.x + 14.0, from, w, y - from));
            y += APART;
        }
        out
    }

    /// What a click at this point does.
    pub fn fact_at(&self, x: f32, y: f32) -> Option<Does> {
        if self.layout.panel?.y + INFO_TOP > y {
            return None;
        }
        let there = |(_, r): &(Block, Rect)| r.contains(x, y);
        match self.info(self.gfx.as_ref()).blocks.into_iter().find(there)?.0 {
            Block::Name(name, _) => Some(Does::Copy(name)),
            Block::Fact(f) => Some(f.does),
            Block::Folder(f) => Some(Does::Reveal(f.file)),
            _ => None,
        }
    }

    pub(super) fn follow_fact(&mut self, does: Does) {
        self.effects.push(match does {
            Does::Copy(text) => Effect::CopyText(text, self.s.copied),
            Does::Reveal(path) => Effect::Reveal(path),
            Does::Map(lat, lon) => return self.show_on_map(lat, lon),
        });
    }

    /// All of it as text.
    pub(super) fn info_text(&self) -> String {
        let mut lines = Vec::new();
        for block in self.info_groups().into_iter().flatten() {
            match block {
                Block::Name(name, kind) => lines.extend([name, kind]),
                Block::Fact(f) => {
                    let more = if matches!(f.does, Does::Map(..)) { "" } else { &f.below };
                    let values = [f.value.as_str(), &f.aside, more];
                    let values: Vec<_> = values.into_iter().filter(|v| !v.is_empty()).collect();
                    lines.push(format!("{}: {}", f.label, values.join(", ")));
                }
                Block::Folder(f) => {
                    lines.push(format!("{}: {}", self.s.folder, f.dir.display()));
                }
                Block::Settings(all, _) => {
                    lines.extend(all.into_iter().map(|(value, label)| format!("{label}: {value}")));
                }
                Block::Note(text) => lines.push(text),
                Block::Tones | Block::Sound => {}
            }
        }
        lines.join("\r\n")
    }
}

#[cfg(test)]
mod tests {
    use super::proportions;

    #[test]
    fn usual_proportions() {
        assert_eq!(proportions(6000, 4000).as_deref(), Some("3:2"));
        assert_eq!(proportions(3024, 4032).as_deref(), Some("3:4"));
        assert_eq!(proportions(1366, 768).as_deref(), Some("16:9"));
        assert_eq!(proportions(1000, 100), None);
    }
}
