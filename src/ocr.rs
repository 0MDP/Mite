//! Text in pictures: what is written where, which lines belong together, and
//! what is between two letters of it. Works offline, with the engine built into
//! Windows or with networks of our own.

mod formula;
mod own;

use std::ops::Range;

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;

use crate::codes::Code;
use crate::decode::Pixels;
use crate::ui::Rect;

pub use formula::{FILES as FORMULAS, Formulas};
pub use own::{FINDER, Reader, SKIMMED, SKIMMERS, WRITINGS};

/// A rectangle that may be turned, by its middle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slab {
    pub x: f32,
    pub y: f32,
    /// Along the line of text, and across.
    pub w: f32,
    pub h: f32,
    /// Clockwise, in radians.
    pub angle: f32,
}

impl Slab {
    pub fn level(r: Rect) -> Self {
        let (x, y) = r.center();
        Self { x, y, w: r.w, h: r.h, angle: 0.0 }
    }

    /// Where a point is, seen from the left top corner of an upright one.
    pub fn inside(&self, x: f32, y: f32) -> (f32, f32) {
        let ((sin, cos), dx, dy) = (self.angle.sin_cos(), x - self.x, y - self.y);
        (dx * cos + dy * sin + self.w / 2.0, dy * cos - dx * sin + self.h / 2.0)
    }

    /// The opposite of [`Slab::inside`].
    pub fn outside(&self, x: f32, y: f32) -> (f32, f32) {
        let (sin, cos) = self.angle.sin_cos();
        let (dx, dy) = (x - self.w / 2.0, y - self.h / 2.0);
        (self.x + dx * cos - dy * sin, self.y + dx * sin + dy * cos)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (x, y) = self.inside(x, y);
        (0.0..self.w).contains(&x) && (0.0..self.h).contains(&y)
    }

    pub fn corners(&self) -> [(f32, f32); 4] {
        let (w, h) = (self.w, self.h);
        [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|(x, y)| self.outside(x, y))
    }

    pub fn bounds(&self) -> Rect {
        around(&self.corners())
    }

    pub fn grown(&self, by: f32) -> Self {
        Self { w: self.w + 2.0 * by, h: self.h + 2.0 * by, ..*self }
    }

    /// Moved and enlarged, as the picture is on the screen.
    pub fn placed(&self, (x, y): (f32, f32), k: f32) -> Self {
        Self { x: x + self.x * k, y: y + self.y * k, w: self.w * k, h: self.h * k, ..*self }
    }

    /// Where it is once the page of this size has been turned clockwise so many times.
    fn quartered(&self, turns: u8, (w, h): (f32, f32)) -> Self {
        let (x, y) = match turns % 4 {
            0 => return *self,
            1 => (h - self.y, self.x),
            2 => (w - self.x, h - self.y),
            _ => (self.y, w - self.x),
        };
        let angle = self.angle + f32::from(turns % 4) * std::f32::consts::FRAC_PI_2;
        let angle = angle - (angle / std::f32::consts::TAU).round() * std::f32::consts::TAU;
        Self { x, y, angle, ..*self }
    }

    /// The part between these two, which go from 0 to 1 along the line.
    pub fn part(&self, from: f32, to: f32) -> Self {
        let (x, y) = self.outside((from + to) / 2.0 * self.w, self.h / 2.0);
        Self { x, y, w: (to - from) * self.w, ..*self }
    }
}

fn around(points: &[(f32, f32)]) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in points {
        (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// What comes after a line of the same paragraph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Glue {
    #[default]
    Space,
    /// The word goes on: without its hyphen.
    Hyphen,
    Break,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub text: String,
    /// In pixels of the picture that was read.
    pub at: Slab,
    /// Where each letter begins and the last one ends, 0 to 1 along the line.
    pub stops: Vec<f32>,
    /// All of it is a formula.
    pub formula: bool,
    glue: Glue,
}

impl Line {
    /// Letters that are all equally wide, for want of something better.
    fn even(text: String, at: Slab, formula: bool) -> Self {
        let n = text.chars().count();
        let stops = (0..=n).map(|i| i as f32 / n.max(1) as f32).collect();
        Self { text, at, stops, formula, glue: Glue::Space }
    }

    fn letters(&self) -> usize {
        self.stops.len().saturating_sub(1)
    }

    /// The gap between two letters that is the nearest to a point.
    fn gap(&self, x: f32, y: f32) -> usize {
        let at = self.at.inside(x, y).0 / self.at.w.max(1.0);
        let near = |i: &usize| (self.stops[*i] - at).abs();
        (0..self.stops.len()).min_by(|a, b| near(a).total_cmp(&near(b))).unwrap_or(0)
    }

    fn some(&self, letters: Range<usize>) -> &str {
        let byte = |n: usize| self.text.char_indices().nth(n).map_or(self.text.len(), |(i, _)| i);
        &self.text[byte(letters.start)..byte(letters.end)]
    }
}

/// Lines that belong together.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub lines: Range<usize>,
    pub at: Slab,
    pub text: String,
    /// 1 or 2 for a heading, else 0.
    pub rank: u8,
    pub formula: bool,
}

/// Between two letters: the line, and how many letters are before it.
pub type Spot = (usize, usize);

/// Everything that was found in a picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// Of the picture that was read.
    pub size: (f32, f32),
    /// In the order one reads them.
    pub lines: Vec<Line>,
    pub blocks: Vec<Block>,
    pub codes: Vec<Code>,
    /// Formulas are still missing.
    pub unfinished: bool,
}

impl Reading {
    pub fn new(lines: Vec<Line>, size: (u32, u32), codes: Vec<Code>) -> Self {
        let (w, h) = (size.0 as f32, size.1 as f32);
        // The dots of a code can look like letters.
        let dots: Vec<Rect> =
            codes.iter().map(|c| around(&c.corners.map(|(x, y)| (x * w, y * h)))).collect();
        let text = |l: &Line| !dots.iter().any(|r| r.contains(l.at.x, l.at.y));
        let lines: Vec<Line> = lines.into_iter().filter(text).collect();
        // As it is seen when the page lies the right way round.
        let turns = quarters(&lines);
        let level = |l: Line| Line { at: l.at.quartered(4 - turns, (w, h)), ..l };
        let (mut lines, mut blocks) = arrange(lines.into_iter().map(level).collect());
        let turned = if turns % 2 == 1 { (h, w) } else { (w, h) };
        lines.iter_mut().for_each(|l| l.at = l.at.quartered(turns, turned));
        blocks.iter_mut().for_each(|b| b.at = b.at.quartered(turns, turned));
        Self { size: (w, h), lines, blocks, codes, unfinished: false }
    }

    #[cfg(test)]
    pub fn made_of(lines: &[(&str, Slab)], size: (u32, u32)) -> Self {
        let one = |(text, at): &(&str, Slab)| Line::even((*text).to_owned(), *at, false);
        Self::new(lines.iter().map(one).collect(), size, Vec::new())
    }

    pub fn text(&self) -> String {
        let all: Vec<&str> = self.blocks.iter().map(|b| b.text.as_str()).collect();
        all.join("\r\n\r\n")
    }

    pub fn markdown(&self) -> String {
        let one = |b: &Block| {
            let formula =
                |l: &Line| if l.formula { format!("$${}$$", l.text) } else { String::new() };
            if b.formula {
                return self.lines[b.lines.clone()].iter().map(formula).collect();
            }
            let bullet = |l: &str| match l.trim_start_matches(['•', '·', '●', '▪', '–', '*'])
            {
                rest if rest.len() < l.len() && !l.starts_with("**") => {
                    format!("- {}", rest.trim_start())
                }
                _ => l.to_owned(),
            };
            match b.rank {
                0 => b.text.split("\r\n").map(bullet).collect::<Vec<_>>().join("\n"),
                n => format!("{} {}", "#".repeat(usize::from(n)), b.text.replace("\r\n", " ")),
            }
        };
        self.blocks.iter().map(one).collect::<Vec<_>>().join("\n\n")
    }

    pub fn block_at(&self, x: f32, y: f32) -> Option<usize> {
        self.blocks.iter().position(|b| b.at.contains(x, y))
    }

    /// The nearest gap between letters, if there is a line at this point.
    pub fn spot_on(&self, x: f32, y: f32) -> Option<Spot> {
        let i = self.lines.iter().position(|l| l.at.contains(x, y))?;
        Some((i, self.lines[i].gap(x, y)))
    }

    /// The same for wherever the mouse has gone since.
    pub fn spot_near(&self, x: f32, y: f32) -> Option<Spot> {
        let far = |l: &Line| {
            let (x, y) = l.at.inside(x, y);
            let out = |v: f32, most: f32| (v - most).max(-v).max(0.0);
            // Beside a line one still means that line.
            out(x, l.at.w) * 0.35 + out(y, l.at.h)
        };
        let all = 0..self.lines.len();
        let i = all.min_by(|a, b| far(&self.lines[*a]).total_cmp(&far(&self.lines[*b])))?;
        Some((i, self.lines[i].gap(x, y)))
    }

    /// The whole word at a point.
    pub fn word_at(&self, x: f32, y: f32) -> Option<(Spot, Spot)> {
        let (i, _) = self.spot_on(x, y)?;
        let l = &self.lines[i];
        if l.formula {
            return Some(((i, 0), (i, l.letters())));
        }
        let at = l.at.inside(x, y).0 / l.at.w.max(1.0);
        let on = l.stops.windows(2).position(|s| (s[0]..s[1]).contains(&at))?;
        let letters: Vec<char> = l.text.chars().collect();
        let one = |c: &char| c.is_alphanumeric() || matches!(c, '_' | '-' | '\'' | '’');
        if !letters.get(on).is_some_and(one) {
            return Some(((i, on), (i, on + 1)));
        }
        let from = letters[..on].iter().rposition(|c| !one(c)).map_or(0, |n| n + 1);
        let to = letters[on..].iter().position(|c| !one(c)).map_or(letters.len(), |n| on + n);
        Some(((i, from), (i, to)))
    }

    pub fn whole(&self) -> Option<(Spot, Spot)> {
        self.all_of(0..self.lines.len())
    }

    pub fn all_of(&self, lines: Range<usize>) -> Option<(Spot, Spot)> {
        let last = lines.clone().next_back()?;
        Some(((lines.start, 0), (last, self.lines.get(last)?.letters())))
    }

    /// The parts of the lines between two spots, whichever comes first.
    fn chosen(&self, a: Spot, b: Spot) -> impl Iterator<Item = (usize, Range<usize>)> + '_ {
        let (from, to) = (a.min(b), a.max(b));
        (from.0..=to.0).filter_map(move |i| {
            let all = self.lines.get(i)?.letters();
            let start = if i == from.0 { from.1.min(all) } else { 0 };
            let end = if i == to.0 { to.1.min(all) } else { all };
            (start < end).then_some((i, start..end))
        })
    }

    pub fn marks(&self, a: Spot, b: Spot) -> Vec<Slab> {
        let one = |(i, r): (usize, Range<usize>)| {
            let l = &self.lines[i];
            l.at.part(l.stops[r.start], l.stops[r.end])
        };
        self.chosen(a, b).map(one).collect()
    }

    pub fn between(&self, a: Spot, b: Spot) -> String {
        let mut out = String::new();
        let mut last: Option<usize> = None;
        for (i, letters) in self.chosen(a, b) {
            if let Some(last) = last {
                let same =
                    self.blocks.iter().any(|b| b.lines.contains(&last) && b.lines.contains(&i));
                if same { stick(&mut out, self.lines[last].glue) } else { out += "\r\n\r\n" }
            }
            out += self.lines[i].some(letters);
            last = Some(i);
        }
        out
    }
}

fn stick(out: &mut String, glue: Glue) {
    match glue {
        Glue::Space => out.push(' '),
        Glue::Hyphen => {
            out.pop();
        }
        Glue::Break => *out += "\r\n",
    }
}

// ---- Which lines belong together ----

/// Whether line `b` goes on where `a` ends, below it or beside it.
fn goes_on(a: &Line, b: &Line) -> bool {
    if a.formula || b.formula {
        return false;
    }
    let turn = (a.at.angle - b.at.angle).abs();
    let turn = turn.min((std::f32::consts::TAU - turn).abs());
    let (small, large) = (a.at.h.min(b.at.h), a.at.h.max(b.at.h));
    if turn > 0.1 || large > 1.4 * small {
        return false;
    }
    let (x, y) = a.at.inside(b.at.x, b.at.y);
    let (left, right) = (x - b.at.w / 2.0, x + b.at.w / 2.0);
    let shared = right.min(a.at.w) - left.max(0.0);
    let down = (y - a.at.h / 2.0).abs();
    if down < 0.4 * small {
        return -shared < 1.2 * small;
    }
    down > 0.6 * small
        && down - (a.at.h + b.at.h) / 2.0 < 0.75 * small
        && shared > 0.3 * a.at.w.min(b.at.w)
}

fn arrange(lines: Vec<Line>) -> (Vec<Line>, Vec<Block>) {
    let mut group: Vec<usize> = (0..lines.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for a in 0..lines.len() {
        for b in a + 1..lines.len() {
            if goes_on(&lines[a], &lines[b]) {
                let (a, b) = (root(&mut group, a), root(&mut group, b));
                group[b] = a;
            }
        }
    }
    let mut groups: Vec<Vec<Line>> = vec![Vec::new(); lines.len()];
    for (i, l) in lines.into_iter().enumerate() {
        groups[root(&mut group, i)].push(l);
    }
    groups.retain(|g| !g.is_empty());
    let bounds = |g: &Vec<Line>| around(&g.iter().flat_map(|l| l.at.corners()).collect::<Vec<_>>());
    let groups: Vec<(Rect, Vec<Line>)> = groups.into_iter().map(|g| (bounds(&g), g)).collect();
    let usual = usual_height(groups.iter().flat_map(|g| &g.1));
    let mut order: Vec<usize> = (0..groups.len()).collect();
    in_order(&mut order, &groups);

    let mut groups: Vec<_> = groups.into_iter().map(|g| Some(g.1)).collect();
    let (mut out, mut blocks) = (Vec::new(), Vec::new());
    for i in order {
        let (at, group) = paragraph(groups[i].take().unwrap_or_default());
        let mut text = String::new();
        for (n, l) in group.iter().enumerate() {
            text += &l.text;
            if n + 1 < group.len() {
                stick(&mut text, l.glue);
            }
        }
        let tall = group.iter().map(|l| l.at.h).sum::<f32>() / group.len().max(1) as f32;
        let formula = group.iter().any(|l| l.formula);
        let rank = match tall / usual {
            _ if formula || group.len() > 3 || text.chars().count() < 3 => 0,
            k if k >= 1.75 => 1,
            k if k >= 1.35 => 2,
            _ => 0,
        };
        let lines = out.len()..out.len() + group.len();
        out.extend(group);
        blocks.push(Block { lines, at, text, rank, formula });
    }
    (out, blocks)
}

/// How many times the page has been turned clockwise, judging by most of its letters.
fn quarters(lines: &[Line]) -> u8 {
    let mut count = [0; 4];
    for l in lines.iter().filter(|l| !l.formula) {
        let turns = (l.at.angle / std::f32::consts::FRAC_PI_2).round() as i32;
        count[turns.rem_euclid(4) as usize] += l.letters();
    }
    let most = count.iter().max();
    // The usual way, if there is any doubt.
    (0..4).find(|n| Some(&count[usize::from(*n)]) == most).unwrap_or(0)
}

/// The height most letters have.
fn usual_height<'a>(lines: impl Iterator<Item = &'a Line>) -> f32 {
    let mut all: Vec<(f32, usize)> =
        lines.filter(|l| !l.formula).map(|l| (l.at.h, l.letters())).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = all.iter().map(|l| l.1).sum::<usize>() / 2;
    let mut before = 0;
    for (h, n) in all {
        before += n;
        if before > half {
            return h.max(1.0);
        }
    }
    1.0
}

/// Sorts the lines of one group and decides what is between them.
fn paragraph(mut g: Vec<Line>) -> (Slab, Vec<Line>) {
    let Some(first) = g.first().map(|l| l.at) else { return Default::default() };
    // As seen when the lines are level.
    let frame = Slab { x: 0.0, y: 0.0, w: 0.0, h: 0.0, angle: first.angle };
    let place = |l: &Line| {
        let (x, y) = frame.inside(l.at.x, l.at.y);
        Rect::new(x - l.at.w / 2.0, y - l.at.h / 2.0, l.at.w, l.at.h)
    };
    g.sort_by(|a, b| place(a).center().1.total_cmp(&place(b).center().1));
    // Those side by side, from left to right.
    let mut from = 0;
    for i in 1..=g.len() {
        let row = place(&g[from]);
        if i == g.len() || place(&g[i]).center().1 - row.center().1 > 0.5 * row.h {
            g[from..i].sort_by(|a, b| place(a).x.total_cmp(&place(b).x));
            from = i;
        }
    }
    let places: Vec<Rect> = g.iter().map(place).collect();
    let all = around(
        &places.iter().flat_map(|r| [(r.x, r.y), (r.right(), r.bottom())]).collect::<Vec<_>>(),
    );
    // Three beginnings are no coincidence.
    let list = g.len() > 2
        && g.iter()
            .all(|l| l.text.trim_start_matches(['•', '·', ' ']).starts_with(char::is_uppercase));
    for i in 1..g.len() {
        let (before, now) = (places[i - 1], places[i]);
        let below = now.center().1 - before.center().1 > 0.5 * before.h;
        let next = g[i].text.trim_start();
        let begins = next.starts_with(['•', '·', '●', '▪', '–', '—']) || numbered(next);
        // The first word below would have had room.
        let word = next.split(' ').next().unwrap_or_default().chars().count() as f32;
        let letter = now.w / g[i].letters().max(1) as f32;
        let short = all.right() - before.right() > (word + 1.0) * letter + 1.5 * now.h;
        let text = &g[i - 1].text;
        let cut = text.ends_with(['-', '‐'])
            && text.chars().rev().nth(1).is_some_and(char::is_alphabetic)
            && next.starts_with(char::is_lowercase);
        g[i - 1].glue = match below {
            false => Glue::Space,
            _ if begins || short || list => Glue::Break,
            _ if cut => Glue::Hyphen,
            _ => Glue::Space,
        };
    }
    let (cx, cy) = all.center();
    let (x, y) = frame.outside(cx, cy);
    (Slab { x, y, w: all.w, h: all.h, angle: first.angle }, g)
}

/// "1." or "2)" at the start of a line.
fn numbered(line: &str) -> bool {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = line.len() - rest.len();
    (1..=2).contains(&digits) && (rest.starts_with(". ") || rest.starts_with(") "))
}

/// Puts groups in the order one reads them: columns one after the other, as long
/// as there are any, and else from top to bottom.
fn in_order(order: &mut [usize], groups: &[(Rect, Vec<Line>)]) {
    if order.len() < 2 {
        return;
    }
    let text = order.iter().any(|i| groups[*i].1.len() > 2);
    for across in [text, !text] {
        let span = |i: &usize| {
            let r = groups[*i].0;
            if across { (r.x, r.right()) } else { (r.y, r.bottom()) }
        };
        order.sort_by(|a, b| span(a).0.total_cmp(&span(b).0));
        let mut end = span(&order[0]).1;
        for n in 1..order.len() {
            let (from, to) = span(&order[n]);
            if from >= end {
                let (a, b) = order.split_at_mut(n);
                in_order(a, groups);
                return in_order(b, groups);
            }
            end = end.max(to);
        }
    }
    order.sort_by(|a, b| {
        let (a, b) = (groups[*a].0, groups[*b].0);
        (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap_or(std::cmp::Ordering::Equal)
    });
}

// ---- The engine of Windows ----

pub fn max_side() -> u32 {
    OcrEngine::MaxImageDimension().unwrap_or(2600)
}

pub fn read(p: &Pixels) -> Result<Vec<Line>, String> {
    read_inner(p).map_err(|e| e.message())
}

fn read_inner(p: &Pixels) -> windows::core::Result<Vec<Line>> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let buffer = CryptographicBuffer::CreateFromByteArray(&p.data)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        p.w as i32,
        p.h as i32,
    )?;
    let mut lines = Vec::new();
    for line in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            words.push((word.Text()?.to_string_lossy(), Rect::new(r.X, r.Y, r.Width, r.Height)));
        }
        lines.extend(from_words(&line.Text()?.to_string_lossy(), &words));
    }
    Ok(lines)
}

/// Windows only tells where words are.
fn from_words(text: &str, words: &[(String, Rect)]) -> Option<Line> {
    let corners = words.iter().flat_map(|(_, r)| [(r.x, r.y), (r.right(), r.bottom())]);
    let all = around(&corners.collect::<Vec<_>>());
    if words.is_empty() || all.w <= 0.0 || all.h <= 0.0 {
        return None;
    }
    let (mut stops, mut rest) = (Vec::new(), text);
    for (word, r) in words {
        let (from, to) = ((r.x - all.x) / all.w, (r.right() - all.x) / all.w);
        let before = rest.find(word.as_str())?;
        let last = stops.last().copied().unwrap_or(0.0);
        stops.extend(rest[..before].chars().map(|_| last));
        let n = word.chars().count();
        stops.extend((0..n).map(|i| from + (to - from) * i as f32 / n as f32));
        rest = &rest[before + word.len()..];
        if rest.starts_with(' ') {
            stops.push(to);
            rest = &rest[1..];
        }
    }
    stops.extend(rest.chars().map(|_| 1.0));
    stops.push(1.0);
    let n = text.chars().count();
    if stops.len() != n + 1 {
        return Some(Line::even(text.to_owned(), Slab::level(all), false));
    }
    Some(Line { text: text.to_owned(), at: Slab::level(all), stops, ..Line::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x: f32, y: f32, h: f32) -> Line {
        let w = text.chars().count() as f32 * h * 0.5;
        Line::even(text.to_owned(), Slab::level(Rect::new(x, y, w, h)), false)
    }

    #[test]
    fn slabs_can_be_turned() {
        let s = Slab { x: 100.0, y: 50.0, w: 40.0, h: 10.0, angle: 0.5 };
        let (x, y) = s.outside(7.0, 3.0);
        let (x, y) = s.inside(x, y);
        assert!((x - 7.0).abs() < 1e-3 && (y - 3.0).abs() < 1e-3);
        assert!(s.contains(100.0, 50.0) && !s.contains(100.0, 64.0));
        let half = s.part(0.5, 1.0);
        assert!((half.w - 20.0).abs() < 1e-3 && half.x > 100.0 && half.y > 50.0);
    }

    #[test]
    fn paragraphs_and_columns() {
        let lines = vec![
            line("right one goes on", 400.0, 125.0, 20.0),
            line("A heading of the page", 0.0, 0.0, 40.0),
            line("The first line is quite long", 0.0, 100.0, 20.0),
            line("and it con-", 0.0, 125.0, 20.0),
            line("The right one is here", 400.0, 100.0, 20.0),
            line("1. A point of a list, long too", 0.0, 200.0, 20.0),
            line("2. Another", 0.0, 225.0, 20.0),
            line("for quite some time", 400.0, 150.0, 20.0),
        ];
        let r = Reading::new(lines, (800, 400), Vec::new());
        let all: Vec<&str> = r.blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(all.len(), 4, "{all:?}");
        assert_eq!(all[0], "A heading of the page");
        assert_eq!(all[1], "The first line is quite long and it con-");
        assert_eq!(all[2], "1. A point of a list, long too\r\n2. Another");
        assert_eq!(all[3], "The right one is here right one goes on for quite some time");
        assert_eq!(r.blocks.iter().map(|b| b.rank).collect::<Vec<_>>(), [1, 0, 0, 0]);
        assert!(r.markdown().starts_with("# A heading of the page\n\nThe first"));
        assert_eq!(r.text().matches("\r\n\r\n").count(), 3);
    }

    #[test]
    fn words_go_on_in_the_next_line() {
        let lines = vec![
            line("This is an exam-", 0.0, 0.0, 20.0),
            line("ple of it, right", 0.0, 24.0, 20.0),
        ];
        let r = Reading::new(lines, (800, 400), Vec::new());
        assert_eq!(r.blocks[0].text, "This is an example of it, right");
        // From "exam" to "ple".
        assert_eq!(r.between((1, 3), (0, 11)), "example");
        assert_eq!(r.marks((0, 11), (1, 3)).len(), 2);
        let (a, b) = r.word_at(115.0, 10.0).unwrap();
        assert_eq!(r.between(a, b), "exam-");
        let (a, b) = r.whole().unwrap();
        assert_eq!(r.between(a, b), r.blocks[0].text);
        assert_eq!(r.spot_near(-50.0, 30.0), Some((1, 0)));
    }

    #[test]
    fn letters_of_words() {
        let words = [
            ("two".to_owned(), Rect::new(10.0, 0.0, 30.0, 10.0)),
            ("words".to_owned(), Rect::new(60.0, 0.0, 50.0, 12.0)),
        ];
        let l = from_words("two words", &words).unwrap();
        assert_eq!(l.stops.len(), 10);
        assert!((l.stops[4] - 0.5).abs() < 1e-3 && l.stops[9] == 1.0);
        assert_eq!(l.some(4..9), "words");
    }
}
