//! Turns a tile of the map from OpenFreeMap into a picture. Such a tile holds
//! shapes, not pixels: they are drawn here in the colours of the app, as sharp as
//! the screen needs them. The names come along on their own, to be written above.

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::core::{Interface, Result};
use windows_numerics::Vector2;

use super::Tile;
use crate::decode::{self, Pixels};

/// Deeper down there is no more to be had: these are enlarged.
pub const DEEPEST: u8 = 14;
/// What a tile is wide on screen.
const SIDE: f32 = 512.0;

/// How a map is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    pub dark: bool,
    pub russian: bool,
    /// Side of a tile in pixels.
    pub side: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Country,
    City,
    Town,
    Water,
    Village,
    /// Of a town.
    Part,
    Street,
}

/// A name on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub kind: Kind,
    /// The lower, the more important among its kind.
    pub rank: u8,
    pub text: String,
    pub at: (f64, f64),
    /// Streets are written along: how far they are turned, and how long they run
    /// straight, as a part of the world.
    pub turn: f32,
    pub room: f64,
}

pub struct Drawn {
    pub pixels: Pixels,
    pub labels: Vec<Label>,
}

// ---- Reading ----

/// Reads the format such files are written in: numbered fields, one after another.
#[derive(Clone, Copy)]
struct Reader<'a>(&'a [u8]);

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Four([u8; 4]),
    Eight([u8; 8]),
}

impl<'a> Reader<'a> {
    fn number(&mut self) -> Option<u64> {
        let mut out = 0;
        for shift in (0..64).step_by(7) {
            let (first, rest) = self.0.split_first()?;
            self.0 = rest;
            out |= u64::from(first & 0x7f) << shift;
            if first & 0x80 == 0 {
                return Some(out);
            }
        }
        None
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (these, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(these)
    }

    fn field(&mut self) -> Option<(u64, Field<'a>)> {
        let tag = self.number()?;
        let value = match tag & 7 {
            0 => Field::Number(self.number()?),
            1 => Field::Eight(self.take(8)?.try_into().ok()?),
            2 => {
                let n = usize::try_from(self.number()?).ok()?;
                Field::Bytes(self.take(n)?)
            }
            5 => Field::Four(self.take(4)?.try_into().ok()?),
            _ => return None,
        };
        Some((tag >> 3, value))
    }

    fn fields(mut self) -> impl Iterator<Item = (u64, Field<'a>)> {
        std::iter::from_fn(move || self.field())
    }

    fn numbers(mut self) -> impl Iterator<Item = u64> {
        std::iter::from_fn(move || self.number())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Value<'a> {
    Text(&'a str),
    Number(f64),
}

fn value(data: &[u8]) -> Value<'_> {
    let signed = |v: u64| (v >> 1) as i64 ^ -((v & 1) as i64);
    let one = Reader(data).fields().find_map(|(n, v)| {
        Some(match (n, v) {
            (1, Field::Bytes(s)) => Value::Text(str::from_utf8(s).ok()?),
            (2, Field::Four(v)) => Value::Number(f32::from_le_bytes(v).into()),
            (3, Field::Eight(v)) => Value::Number(f64::from_le_bytes(v)),
            (4, Field::Number(v)) => Value::Number(v as i64 as f64),
            (6, Field::Number(v)) => Value::Number(signed(v) as f64),
            (_, Field::Number(v)) => Value::Number(v as f64),
            _ => return None,
        })
    });
    one.unwrap_or(Value::Number(0.0))
}

struct Layer<'a> {
    name: &'a str,
    keys: Vec<&'a str>,
    values: Vec<Value<'a>>,
    features: Vec<&'a [u8]>,
    extent: f32,
}

fn layers(data: &[u8]) -> impl Iterator<Item = Layer<'_>> {
    Reader(data).fields().filter_map(|(n, layer)| {
        let (3, Field::Bytes(layer)) = (n, layer) else { return None };
        let mut out = Layer {
            name: "",
            keys: Vec::new(),
            values: Vec::new(),
            features: Vec::new(),
            extent: 4096.0,
        };
        for (n, v) in Reader(layer).fields() {
            match (n, v) {
                (1, Field::Bytes(s)) => out.name = str::from_utf8(s).unwrap_or_default(),
                (2, Field::Bytes(f)) => out.features.push(f),
                (3, Field::Bytes(s)) => out.keys.push(str::from_utf8(s).unwrap_or_default()),
                (4, Field::Bytes(v)) => out.values.push(value(v)),
                (5, Field::Number(v)) if v > 0 => out.extent = v as f32,
                _ => {}
            }
        }
        Some(out)
    })
}

struct Feature<'a> {
    layer: &'a Layer<'a>,
    tags: Vec<usize>,
    /// Points, lines, or areas.
    form: u64,
    shape: &'a [u8],
}

type Line = Vec<(f32, f32)>;

impl<'a> Feature<'a> {
    fn new(layer: &'a Layer<'a>, data: &'a [u8]) -> Self {
        let mut out = Self { layer, tags: Vec::new(), form: 0, shape: &[] };
        for (n, v) in Reader(data).fields() {
            match (n, v) {
                (2, Field::Bytes(v)) => {
                    out.tags = Reader(v).numbers().map(|n| n as usize).collect();
                }
                (3, Field::Number(v)) => out.form = v,
                (4, Field::Bytes(v)) => out.shape = v,
                _ => {}
            }
        }
        out
    }

    fn get(&self, name: &str) -> Option<Value<'a>> {
        let key = self.layer.keys.iter().position(|k| *k == name)?;
        let pair = self.tags.as_chunks::<2>().0.iter().find(|[k, _]| *k == key)?;
        self.layer.values.get(pair[1]).copied()
    }

    fn text(&self, name: &str) -> &'a str {
        match self.get(name) {
            Some(Value::Text(s)) => s,
            _ => "",
        }
    }

    fn number(&self, name: &str) -> f64 {
        match self.get(name) {
            Some(Value::Number(v)) => v,
            _ => 0.0,
        }
    }

    /// Its points, in parts of the tile from 0 to 1.
    fn lines(&self) -> Vec<Line> {
        let mut numbers = Reader(self.shape).numbers();
        let mut signed = || numbers.next().map(|v| ((v >> 1) as i32) ^ -((v & 1) as i32));
        let (mut x, mut y) = (0i32, 0i32);
        let mut out: Vec<Line> = Vec::new();
        // A command comes as such a number as well, but without a sign.
        while let Some(command) = signed() {
            let command = ((command << 1) ^ (command >> 31)) as u32;
            let (what, count) = (command & 7, command >> 3);
            if what == 7 {
                continue;
            }
            for _ in 0..count {
                let (Some(dx), Some(dy)) = (signed(), signed()) else { return out };
                (x, y) = (x.wrapping_add(dx), y.wrapping_add(dy));
                let at = (x as f32 / self.layer.extent, y as f32 / self.layer.extent);
                match out.last_mut().filter(|_| what == 2) {
                    Some(line) => line.push(at),
                    None => out.push(vec![at]),
                }
            }
        }
        out
    }
}

// ---- What it looks like ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Area {
    Sand,
    Town,
    Grass,
    Wood,
    Ice,
    Water,
    Paved,
    Building,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    River,
    Path,
    Rail,
    Small,
    Street,
    Main,
    Motorway,
    Region,
    Border,
}

fn color(hex: u32) -> D2D1_COLOR_F {
    let part = |shift: u32| ((hex >> shift) & 0xff) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: 1.0 }
}

pub fn land(dark: bool) -> u32 {
    if dark { 0x23282d } else { 0xf3f3f0 }
}

pub fn water(dark: bool) -> u32 {
    if dark { 0x14202b } else { 0xc2d9e8 }
}

impl Area {
    const ALL: [Self; 8] = [
        Self::Sand,
        Self::Town,
        Self::Grass,
        Self::Wood,
        Self::Ice,
        Self::Water,
        Self::Paved,
        Self::Building,
    ];

    fn color(self, dark: bool) -> u32 {
        let (night, day) = match self {
            Self::Sand => (0x2c2b28, 0xf1ead7),
            Self::Town => (0x282d33, 0xebebe7),
            Self::Grass => (0x242d2b, 0xe3ecd9),
            Self::Wood => (0x222e2a, 0xd8e6d1),
            Self::Ice => (0x2e353c, 0xfbfdfe),
            Self::Water => (water(true), water(false)),
            Self::Paved => (0x2f353c, 0xe6e6e3),
            Self::Building => (0x30363e, 0xe0deda),
        };
        if dark { night } else { day }
    }

    fn of(f: &Feature, level: u8) -> Option<Self> {
        let class = f.text("class");
        Some(match (f.layer.name, class) {
            ("water", _) if f.text("brunnel") != "tunnel" => Self::Water,
            ("landcover", "wood") => Self::Wood,
            ("landcover", "grass" | "wetland") => Self::Grass,
            ("landcover", "sand") => Self::Sand,
            ("landcover", "ice") => Self::Ice,
            ("park", _) if level < 10 => Self::Grass,
            ("landuse", "cemetery" | "pitch" | "zoo") => Self::Grass,
            ("landuse", "residential" | "commercial" | "industrial" | "retail" | "suburb") => {
                Self::Town
            }
            ("aeroway", _) | ("transportation", _) => Self::Paved,
            ("building", _) if level >= 14 => Self::Building,
            _ => return None,
        })
    }
}

impl Way {
    const ALL: [Self; 9] = [
        Self::River,
        Self::Path,
        Self::Rail,
        Self::Small,
        Self::Street,
        Self::Main,
        Self::Motorway,
        Self::Region,
        Self::Border,
    ];

    fn of(f: &Feature, level: u8) -> Option<Self> {
        let class = f.text("class");
        Some(match (f.layer.name, class) {
            ("waterway", _) if f.text("brunnel") == "tunnel" => return None,
            ("waterway", "river" | "canal") => Self::River,
            ("waterway", _) if level >= 13 => Self::River,
            ("aeroway", _) => Self::Small,
            ("transportation", "motorway" | "trunk") => Self::Motorway,
            ("transportation", "primary" | "secondary") => Self::Main,
            ("transportation", "tertiary") => Self::Street,
            ("transportation", "minor") if level >= 12 => Self::Street,
            ("transportation", "service") if level >= 14 => Self::Small,
            ("transportation", "path" | "track") if level >= 14 => Self::Path,
            ("transportation", "rail" | "transit") if level >= 10 => Self::Rail,
            ("boundary", _) if f.number("maritime") > 0.0 => return None,
            ("boundary", _) => match f.number("admin_level") {
                ..=2.0 => Self::Border,
                ..=4.0 if level >= 4 => Self::Region,
                _ => return None,
            },
            _ => return None,
        })
    }

    fn color(self, dark: bool) -> u32 {
        let (night, day) = match self {
            Self::River => (water(true), water(false)),
            Self::Path => (0x363d45, 0xdcdad4),
            Self::Rail => (0x3a4149, 0xcfcdc9),
            Self::Small => (0x343b43, 0xffffff),
            Self::Street => (0x3a424b, 0xffffff),
            Self::Main => (0x47505a, 0xffffff),
            Self::Motorway => (0x5d5748, 0xfbdca4),
            Self::Region => (0x3f4852, 0xcfcbd6),
            Self::Border => (0x66717d, 0xa49fb2),
        };
        if dark { night } else { day }
    }

    /// What a light road has along its edges, to be seen on light ground.
    fn edge(self, dark: bool) -> Option<u32> {
        match self {
            _ if dark => None,
            Self::Street | Self::Main => Some(0xdad9d4),
            Self::Motorway => Some(0xe9c481),
            _ => None,
        }
    }

    /// In pixels on screen: roads grow while one comes closer, but not as fast as
    /// everything else.
    fn width(self, level: u8) -> f32 {
        let grown = |at_14: f32, least: f32| {
            (at_14 * 1.45f32.powi(i32::from(level) - i32::from(DEEPEST))).max(least)
        };
        match self {
            Self::River => grown(3.5, 0.8),
            Self::Path => grown(1.1, 0.8),
            Self::Rail => grown(1.4, 0.8),
            Self::Small => grown(2.0, 0.8),
            Self::Street => grown(4.2, 0.8),
            Self::Main => grown(6.0, 0.7),
            Self::Motorway => grown(7.5, 0.9),
            Self::Region => 0.8,
            Self::Border => 1.3,
        }
    }
}

// ---- Names ----

fn name<'a>(f: &Feature<'a>, russian: bool) -> &'a str {
    let own = if russian { "name:ru" } else { "name:en" };
    let all = [f.text(own), f.text("name:latin"), f.text("name")];
    all.into_iter().find(|s| !s.is_empty()).unwrap_or_default()
}

/// What to write, and how important it is.
fn kind(f: &Feature, level: u8) -> Option<(Kind, u8)> {
    let rank = f.number("rank").clamp(0.0, 200.0) as u8;
    let kind = match (f.layer.name, f.text("class")) {
        ("place", "country") if level <= 7 => Kind::Country,
        ("place", "city") => Kind::City,
        ("place", "town") => Kind::Town,
        ("place", "village") => Kind::Village,
        ("place", "hamlet") if level >= 13 => Kind::Village,
        ("place", "suburb" | "quarter") if level >= 12 => Kind::Part,
        ("place", "neighbourhood") if level >= 14 => Kind::Part,
        ("water_name", _) => Kind::Water,
        ("transportation_name", class) if level >= 14 => {
            let rank = match class {
                "motorway" | "trunk" | "primary" => 1,
                "secondary" | "tertiary" => 2,
                "minor" => 3,
                _ => return None,
            };
            return Some((Kind::Street, rank));
        }
        _ => return None,
    };
    Some((kind, rank))
}

type Dot = (f32, f32);

/// The longest part of a line that is nearly straight: its middle, how it is
/// turned, and how long it is.
fn straight(line: &[Dot]) -> Option<(Dot, f32, f32)> {
    const BEND: f32 = 0.14;
    let direction = |a: (f32, f32), b: (f32, f32)| (b.1 - a.1).atan2(b.0 - a.0);
    let bend = |a: f32, b: f32| (a - b).sin().abs() > BEND || (a - b).cos() < 0.0;
    let mut best: Option<(Dot, Dot, f32)> = None;
    let mut start = 0;
    for end in 1..line.len() {
        let step = direction(line[end - 1], line[end]);
        while start + 1 < end && bend(direction(line[start], line[end - 1]), step) {
            start += 1;
        }
        let (a, b) = (line[start], line[end]);
        let long = (b.0 - a.0).hypot(b.1 - a.1);
        if best.is_none_or(|(.., most)| long > most) {
            best = Some((a, b, long));
        }
    }
    let (a, b, long) = best?;
    let mut turn = direction(a, b);
    // Never upside down.
    if turn.abs() > std::f32::consts::FRAC_PI_2 {
        turn -= std::f32::consts::PI.copysign(turn);
    }
    Some((((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), turn, long))
}

// ---- Drawing ----

/// Draws tiles. Every thread needs one of its own.
pub struct Painter {
    d2d: ID2D1Factory,
    wic: IWICImagingFactory,
    round: ID2D1StrokeStyle,
}

impl Painter {
    pub fn new() -> Result<Self> {
        // SAFETY: plain COM calls; the factory stays on this thread.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let round = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 1.0,
                ..Default::default()
            };
            let round = d2d.CreateStrokeStyle(&round, None)?;
            Ok(Self { d2d, wic: decode::factory()?, round })
        }
    }

    /// Draws a tile from the data of itself, or of the one it is a part of.
    pub fn draw(&self, tile: Tile, data: &[u8], look: Look) -> Result<Drawn> {
        let above = tile.level.saturating_sub(DEEPEST);
        let parts = (1u32 << above) as f32;
        let (left, top) = ((tile.x % (1 << above)) as f32, (tile.y % (1 << above)) as f32);
        // From the tile the data is for to this one.
        let place = |(x, y): (f32, f32)| (x * parts - left, y * parts - top);
        let mut areas: Vec<(Area, Vec<Line>)> = Area::ALL.map(|a| (a, Vec::new())).into();
        let mut ways: Vec<(Way, Vec<Line>)> = Way::ALL.map(|w| (w, Vec::new())).into();
        let mut labels = Vec::new();
        let count = f64::from(1u32 << tile.level);
        let on_map = |(x, y): (f32, f32)| {
            ((f64::from(tile.x) + f64::from(x)) / count, (f64::from(tile.y) + f64::from(y)) / count)
        };
        for layer in layers(data) {
            for data in &layer.features {
                let f = Feature::new(&layer, data);
                if let Some((kind, rank)) = kind(&f, tile.level) {
                    let text = name(&f, look.russian);
                    let lines = f.lines().into_iter();
                    let mut lines: Vec<Line> =
                        lines.map(|l| l.into_iter().map(place).collect()).collect();
                    lines.sort_by_key(|l| std::cmp::Reverse(l.len()));
                    let Some(line) = lines.first().filter(|_| !text.is_empty()) else { continue };
                    let spot = match kind {
                        Kind::Street => straight(line),
                        _ => Some((line[line.len() / 2], 0.0, 0.0)),
                    };
                    let Some((at, turn, long)) = spot else { continue };
                    // What lies beside this tile comes with the next one.
                    if (0.0..1.0).contains(&at.0) && (0.0..1.0).contains(&at.1) {
                        let (at, room) = (on_map(at), f64::from(long) / count);
                        labels.push(Label { kind, rank, text: text.to_owned(), at, turn, room });
                    }
                    continue;
                }
                let area = Area::of(&f, tile.level).filter(|_| f.form == 3);
                let way = Way::of(&f, tile.level).filter(|_| f.form == 2);
                let into = match (area, way) {
                    (Some(area), _) => &mut areas[area as usize].1,
                    (_, Some(way)) => &mut ways[way as usize].1,
                    _ => continue,
                };
                for line in f.lines() {
                    let line: Line = line.into_iter().map(place).collect();
                    if can_be_seen(&line) {
                        into.push(line);
                    }
                }
            }
        }
        labels.sort_by_key(|l| (l.kind, l.rank));
        Ok(Drawn { pixels: self.paint(tile.level, &areas, &ways, look)?, labels })
    }

    fn paint(
        &self,
        level: u8,
        areas: &[(Area, Vec<Line>)],
        ways: &[(Way, Vec<Line>)],
        look: Look,
    ) -> Result<Pixels> {
        let side = look.side.max(1);
        let k = side as f32 / SIDE;
        // SAFETY: plain COM calls on live objects; the buffer is as large as the call
        // is told.
        unsafe {
            let bitmap = self.wic.CreateBitmap(
                side,
                side,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let to = self.d2d.CreateWicBitmapRenderTarget(&bitmap, &props)?;
            let brush = to.CreateSolidColorBrush(&color(land(look.dark)), None)?;
            to.BeginDraw();
            to.Clear(Some(&color(land(look.dark))));
            for (area, shapes) in areas.iter().filter(|a| !a.1.is_empty()) {
                let shape = self.shape(shapes, side as f32, true)?;
                brush.SetColor(&color(area.color(look.dark)));
                to.FillGeometry(&shape, &brush, None);
            }
            let ways: Vec<_> = ways
                .iter()
                .filter(|w| !w.1.is_empty())
                .map(|(way, lines)| Ok((*way, self.shape(lines, side as f32, false)?)))
                .collect::<Result<_>>()?;
            // All edges first, so that crossings are open.
            for (way, shape) in &ways {
                if let Some(edge) = way.edge(look.dark).filter(|_| level >= 9) {
                    brush.SetColor(&color(edge));
                    let width = (way.width(level) + 1.6) * k;
                    to.DrawGeometry(shape, &brush, width, &self.round);
                }
            }
            for (way, shape) in &ways {
                brush.SetColor(&color(way.color(look.dark)));
                to.DrawGeometry(shape, &brush, way.width(level) * k, &self.round);
            }
            to.EndDraw(None, None)?;
            let mut data = vec![0u8; side as usize * side as usize * 4];
            let source: IWICBitmapSource = bitmap.cast()?;
            source.CopyPixels(std::ptr::null(), side * 4, &mut data)?;
            Ok(Pixels { w: side, h: side, data })
        }
    }

    fn shape(&self, lines: &[Line], side: f32, filled: bool) -> Result<ID2D1PathGeometry> {
        let (begin, end) = if filled {
            (D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED)
        } else {
            (D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN)
        };
        // SAFETY: plain COM calls on live objects; every figure is ended.
        unsafe {
            let shape = self.d2d.CreatePathGeometry()?;
            let sink = shape.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            for line in lines {
                let points: Vec<Vector2> =
                    line.iter().map(|(x, y)| Vector2 { x: x * side, y: y * side }).collect();
                sink.BeginFigure(points[0], begin);
                sink.AddLines(&points[1..]);
                sink.EndFigure(end);
            }
            sink.Close()?;
            Ok(shape)
        }
    }
}

/// Whether any of it could be on the tile. Most of what is enlarged is not.
fn can_be_seen(line: &[(f32, f32)]) -> bool {
    let beyond = |f: fn(&(f32, f32)) -> bool| line.iter().all(f);
    line.len() > 1
        && !beyond(|p| p.0 < -0.05)
        && !beyond(|p| p.0 > 1.05)
        && !beyond(|p| p.1 < -0.05)
        && !beyond(|p| p.1 > 1.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes such files, only for tests.
    #[derive(Default)]
    pub struct Writer(Vec<u8>);

    impl Writer {
        fn number(&mut self, mut v: u64) {
            while v > 0x7f {
                self.0.push(v as u8 | 0x80);
                v >>= 7;
            }
            self.0.push(v as u8);
        }

        fn bytes(mut self, field: u64, data: &[u8]) -> Self {
            self.number(field << 3 | 2);
            self.number(data.len() as u64);
            self.0.extend(data);
            self
        }

        fn value(mut self, field: u64, v: u64) -> Self {
            self.number(field << 3);
            self.number(v);
            self
        }

        fn list(self, field: u64, all: &[u64]) -> Self {
            let mut inner = Self::default();
            all.iter().for_each(|v| inner.number(*v));
            self.bytes(field, &inner.0)
        }
    }

    fn zigzag(v: i64) -> u64 {
        ((v << 1) ^ (v >> 63)) as u64
    }

    /// One layer with one shape of some class.
    fn layer(name: &str, class: &str, form: u64, points: &[(i64, i64)]) -> Vec<u8> {
        let mut shape = vec![9, zigzag(points[0].0), zigzag(points[0].1)];
        if points.len() > 1 {
            shape.push((points.len() as u64 - 1) << 3 | 2);
            for p in points.windows(2) {
                shape.extend([zigzag(p[1].0 - p[0].0), zigzag(p[1].1 - p[0].1)]);
            }
        }
        if form == 3 {
            shape.push(15);
        }
        let feature = Writer::default().list(2, &[0, 0, 1, 1]).value(3, form).list(4, &shape);
        let text = |s: &str| Writer::default().bytes(1, s.as_bytes()).0;
        let layer = Writer::default()
            .bytes(1, name.as_bytes())
            .bytes(2, &feature.0)
            .bytes(3, b"class")
            .bytes(3, b"name:ru")
            .bytes(4, &text(class))
            .bytes(4, &text("Казань"))
            .value(5, 4096);
        Writer::default().bytes(3, &layer.0).0
    }

    const LOOK: Look = Look { dark: true, russian: true, side: 64 };

    fn at(d: &Drawn, x: usize, y: usize) -> u32 {
        let i = (y * 64 + x) * 4;
        let [b, g, r, _] = [0, 1, 2, 3].map(|n| u32::from(d.pixels.data[i + n]));
        r << 16 | g << 8 | b
    }

    #[test]
    fn water_is_where_it_should_be() {
        // SAFETY: only for this thread.
        let _ = unsafe {
            use windows::Win32::System::Com::*;
            CoInitializeEx(None, COINIT_MULTITHREADED)
        };
        let half = [(0, 0), (2048, 0), (2048, 4096), (0, 4096)];
        let data = layer("water", "ocean", 3, &half);
        let painter = Painter::new().unwrap();
        let tile = Tile { level: 14, x: 8, y: 8 };
        let d = painter.draw(tile, &data, LOOK).unwrap();
        assert_eq!((at(&d, 5, 30), at(&d, 60, 30)), (water(true), land(true)));
        // The same enlarged: its right half has none.
        let right = Tile { level: 15, x: 17, y: 16 };
        let d = painter.draw(right, &data, LOOK).unwrap();
        assert_eq!((at(&d, 5, 30), at(&d, 60, 30)), (land(true), land(true)));
        // Whatever comes, there is a picture.
        for n in 0..data.len() {
            assert_eq!(painter.draw(tile, &data[..n], LOOK).unwrap().pixels.w, 64);
        }
    }

    #[test]
    fn names_know_where_they_are() {
        // SAFETY: only for this thread.
        let _ = unsafe {
            use windows::Win32::System::Com::*;
            CoInitializeEx(None, COINIT_MULTITHREADED)
        };
        let painter = Painter::new().unwrap();
        let tile = Tile { level: 1, x: 1, y: 0 };
        let labels = |data: &[u8]| painter.draw(tile, data, LOOK).unwrap().labels;
        let all = labels(&layer("place", "city", 1, &[(1024, 2048)]));
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].text.as_str(), all[0].kind), ("Казань", Kind::City));
        assert_eq!(all[0].at, (0.625, 0.25));
        // Belongs to the next tile.
        assert_eq!(labels(&layer("place", "city", 1, &[(4100, 2048)])), []);
    }

    #[test]
    fn streets_are_written_along_their_straight_part() {
        let line = [(0.0, 0.0), (0.0, 0.1), (0.3, 0.1), (0.6, 0.11), (0.6, 0.3)];
        let ((x, y), turn, long) = straight(&line).unwrap();
        assert!((x - 0.3).abs() < 0.01 && (y - 0.105).abs() < 0.01);
        assert!(turn.abs() < 0.03 && (long - 0.6).abs() < 0.01);
        // Not upside down, whichever way it was drawn.
        let back: Vec<_> = line.iter().rev().copied().collect();
        assert!(straight(&back).unwrap().1.abs() < 0.03);
        assert_eq!(straight(&line[..1]), None);
    }
}
