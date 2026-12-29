//! Reads text with networks of our own: PP-OCRv5. One finds the lines, at any
//! angle; one for each kind of writing says what is in them.

use std::path::Path;
use std::sync::{LazyLock, OnceLock};

use windows::AI::MachineLearning::LearningModelDeviceKind;
use windows::Win32::Foundation::E_FAIL;
use windows::core::Result;

use super::{Line, Slab, around, usual_height};
use crate::decode::{self, Pixels};
use crate::model::Network;

/// Longest side of the picture that is searched, and the shortest a small one is
/// enlarged to.
const LARGE: f32 = 2240.0;
const SMALL: f32 = 1100.0;
/// Height of a line, as the networks expect it.
const TALL: usize = 48;
/// The least width they are given, and the most.
const NARROW: usize = 320;
const WIDE: usize = 3200;

/// The kinds of writing, by the name of their files.
pub const WRITINGS: [&str; 3] = ["text-eslav.onnx", "text-latin.onnx", "text-asian.onnx"];
pub const FINDER: &str = "text-find.onnx";

static LETTERS: LazyLock<[Vec<&str>; 3]> = LazyLock::new(|| {
    [
        include_str!("../../assets/models/letters-eslav.txt"),
        include_str!("../../assets/models/letters-latin.txt"),
        include_str!("../../assets/models/letters-asian.txt"),
    ]
    .map(|t| t.split('\n').collect())
});

/// The longest side of pictures that are only skimmed, and of the first glance at
/// them, which tells whether there is any text at all.
pub const SKIMMED: u32 = 1600;
const GLANCE: f32 = 960.0;
/// Nobody searches for what is in the last lines of a full page of tiny text.
const SKIMMED_LINES: usize = 160;

/// The networks, opened when they are first needed. Several threads can read with
/// the same ones.
#[derive(Default)]
pub struct Reader {
    finder: OnceLock<Network>,
    writings: [OnceLock<Network>; 3],
    /// For work in the background: every thread that asks does its own work.
    gentle: bool,
}

/// What one of them has read, and how sure it is.
#[derive(Clone, Default)]
struct Guess {
    text: String,
    stops: Vec<f32>,
    sure: f32,
}

impl Guess {
    fn letters(&self) -> usize {
        self.text.chars().filter(|c| !c.is_whitespace()).count()
    }

    /// Less if it leaves out a part of the line.
    fn worth(&self, at: &Slab) -> f32 {
        let least = 0.6 * at.w.max(at.h) / at.w.min(at.h).max(1.0);
        self.sure * (self.letters() as f32 / least).min(1.0)
    }

    /// Whether it is to be taken instead of another one of the same line. One that
    /// only knows a few of the letters is sure of these, and leaves out the rest.
    fn beats(&self, other: &Self, by: f32) -> bool {
        let (ours, theirs) = (self.letters(), other.letters());
        let part = ours * 10 < theirs * 6;
        let more = theirs * 10 < ours * 6;
        ours > 0 && !part && (theirs == 0 || more && self.sure > 0.8 || self.sure > other.sure + by)
    }
}

impl Reader {
    pub fn gentle() -> Self {
        Self { gentle: true, ..Self::default() }
    }

    fn network<'a>(&self, cell: &'a OnceLock<Network>, file: &Path) -> Result<&'a Network> {
        if let Some(network) = cell.get() {
            return Ok(network);
        }
        let network = match self.gentle {
            true => Network::gentle(file, 1)?,
            false => Network::open(file, LearningModelDeviceKind::Cpu)?,
        };
        // Another thread may have been quicker.
        Ok(cell.get_or_init(|| network))
    }

    /// The kinds of writing, beginning with the one these lines are most likely in.
    fn order(&self, dir: &Path, p: &Pixels, found: &[Slab], some: usize) -> Result<[usize; 3]> {
        // It can be seen from a few long lines.
        let mut long: Vec<&Slab> = found.iter().collect();
        long.sort_by(|a, b| (b.w / b.h).total_cmp(&(a.w / a.h)));
        let mut points = [0.0f32; 3];
        for at in long.into_iter().take(some) {
            for (n, points) in points.iter_mut().enumerate() {
                // Many letters are the same; then the first one is as good.
                *points += self.guess(dir, n, p, at)?.worth(at) - n as f32 * 0.004;
            }
        }
        let mut order = [0, 1, 2];
        order.sort_by(|a, b| points[*b].total_cmp(&points[*a]));
        Ok(order)
    }

    /// Only what somebody might search for: quicker, without small or upside down
    /// writing, and with some mistakes.
    pub fn skim(&self, dir: &Path, p: &Pixels) -> Result<Vec<Line>> {
        let mut found = self.find(dir, p, GLANCE, GLANCE)?;
        if found.is_empty() {
            return Ok(Vec::new());
        }
        if p.w.max(p.h) as f32 > 1.15 * GLANCE {
            found = self.find(dir, p, SKIMMED as f32, GLANCE)?;
        }
        let order = self.order(dir, p, &found, 2)?;
        found.truncate(SKIMMED_LINES);
        let mut lines = Vec::new();
        for at in found {
            let quarter = std::f32::consts::FRAC_PI_2;
            let ways = if at.h > 1.6 * at.w {
                let tall = |by| Slab { w: at.h, h: at.w, angle: at.angle + by, ..at };
                vec![tall(-quarter), tall(quarter)]
            } else {
                vec![at]
            };
            let (mut best, mut place) = (Guess::default(), at);
            'all: for n in order {
                for way in &ways {
                    let guess = self.guess(dir, n, p, way)?;
                    if guess.beats(&best, 0.05) {
                        (best, place) = (guess, *way);
                    }
                    if best.sure > 0.85 {
                        break 'all;
                    }
                }
            }
            let least = if best.letters() > 3 { 0.7 } else { 0.93 };
            if best.letters() > 1 && best.sure > least {
                let Guess { text, stops, .. } = best;
                lines.push(Line { text, at: place, stops, ..Line::default() });
            }
        }
        Ok(lines)
    }

    /// The files are in `dir`.
    pub fn read(&self, dir: &Path, p: &Pixels) -> Result<Vec<Line>> {
        let found = self.find(dir, p, LARGE, SMALL)?;
        let order = self.order(dir, p, &found, 4)?;
        let mut lines = Vec::new();
        for at in found {
            let (mut best, mut place) = (Guess::default(), at);
            let turned = |by: f32| Slab { angle: at.angle + by, ..at };
            let quarter = std::f32::consts::FRAC_PI_2;
            let mut ways = vec![at];
            if at.h > 1.4 * at.w {
                // Either a single letter, or a line that goes up or down.
                let tall = |by| Slab { w: at.h, h: at.w, ..turned(by) };
                ways.extend([tall(-quarter), tall(quarter)]);
            } else {
                ways.push(turned(2.0 * quarter));
            }
            'all: for (i, n) in order.into_iter().enumerate() {
                for way in &ways {
                    // Upside down is rare, and asked only if nothing else fits.
                    let known = i > 0 && best.sure > 0.8 && best.letters() > 2;
                    if (known || best.sure > 0.9) && *way != place {
                        continue;
                    }
                    let guess = self.guess(dir, n, p, way)?;
                    // Some letters look the same in all of them: to be right where
                    // the usual one is not, another has to be rather sure.
                    let unsure = i > 0 && best.sure > 0.6 && guess.sure < 0.93;
                    let by = match best.letters() {
                        _ if *way != place => 0.05,
                        0..8 => 0.08,
                        _ => 0.02,
                    };
                    if !unsure && guess.beats(&best, by) {
                        (best, place) = (guess, *way);
                    }
                }
                if best.worth(&place) > 0.975 {
                    break 'all;
                }
            }
            if best.sure > 0.55 && self.is_text(dir, p, &place, &best)? {
                let Guess { text, stops, .. } = best;
                lines.push(Line { text, at: place, stops, ..Line::default() });
            }
        }
        // The full stop of a line of Chinese, for example, if it was found alone.
        let least = 0.55 * usual_height(lines.iter());
        lines.retain(|l| l.letters() > 1 || l.at.h > least);
        Ok(lines)
    }

    /// Small signs of a window look like single letters: an arrow, a switch, a cross.
    /// What is a letter is one to more than one of the networks, though.
    fn is_text(&self, dir: &Path, p: &Pixels, at: &Slab, best: &Guess) -> Result<bool> {
        let text = best.text.trim();
        let count = best.letters();
        if !text.contains(|c: char| c.is_alphanumeric() || matches!(c, '?' | '!')) {
            return Ok(false);
        }
        // Pictures side by side are as long as a line, but have few letters.
        let long = at.w / at.h.max(1.0);
        if long > 6.0 && (count as f32) < 0.45 * long {
            return Ok(false);
        }
        if count > 2 || count == 2 && best.sure > 0.97 {
            return Ok(true);
        }
        let mut same = 0;
        for n in 0..WRITINGS.len() {
            let guess = self.guess(dir, n, p, at)?;
            same += usize::from(alike(&guess.text) == alike(text));
        }
        // Letters that only one of them knows have to be quite clear.
        let own = text.chars().all(|c| c.is_alphabetic() && !c.is_ascii());
        Ok(!is_dot(p, at) && (same > 1 && best.sure > 0.925 || own && best.sure > 0.97))
    }

    fn guess(&self, dir: &Path, n: usize, p: &Pixels, at: &Slab) -> Result<Guess> {
        let net = self.network(&self.writings[n], &dir.join(WRITINGS[n]))?;
        let (data, wide, all) = strip(p, at);
        let out = net.run(&[(&[1, 3, TALL as i64, all as i64], &data)])?;
        Ok(spell(&out, &LETTERS[n], all as f32 / wide as f32))
    }

    /// Where the lines are, in a picture no larger than this, and a small one enlarged
    /// to `least`.
    fn find(&self, dir: &Path, p: &Pixels, most: f32, least: f32) -> Result<Vec<Slab>> {
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const SPREAD: [f32; 3] = [0.229, 0.224, 0.225];
        let longest = p.w.max(p.h) as f32;
        let k = (most / longest).min((least / longest).clamp(1.0, 2.0));
        let side = |v: u32| ((v as f32 * k / 32.0).round() as u32).max(1) * 32;
        let (w, h) = (side(p.w), side(p.h));
        let f = decode::factory()?;
        let small = decode::resized(&f, &decode::source(&f, p)?, (w, h))?;
        let pixels = small.data.as_chunks::<4>().0;
        let one =
            |c: usize| pixels.iter().map(move |p| (f32::from(p[c]) / 255.0 - MEAN[c]) / SPREAD[c]);
        let data: Vec<f32> = (0..3).flat_map(one).collect();
        let net = self.network(&self.finder, &dir.join(FINDER))?;
        let map = net.run(&[(&[1, 3, i64::from(h), i64::from(w)], &data)])?;
        if map.len() != (w * h) as usize {
            return Err(E_FAIL.into());
        }
        let (kx, ky) = (p.w as f32 / w as f32, p.h as f32 / h as f32);
        let back = |s: Slab| {
            // Nearly the same in both directions.
            let k = (kx * ky).sqrt();
            Slab { x: s.x * kx, y: s.y * ky, w: s.w * k, h: s.h * k, ..s }
        };
        Ok(islands(&map, w as usize).into_iter().map(back).collect())
    }
}

/// The same for letters that look the same in several alphabets.
fn alike(text: &str) -> String {
    let one = |c: char| match c {
        'а' | 'А' | 'A' => 'a',
        'В' | 'B' | 'в' => 'b',
        'с' | 'С' | 'C' => 'c',
        'е' | 'Е' | 'E' => 'e',
        'Н' | 'H' | 'н' => 'h',
        'К' | 'K' | 'к' => 'k',
        'М' | 'M' | 'м' => 'm',
        'о' | 'О' | 'O' | '0' => 'o',
        'р' | 'Р' | 'P' => 'p',
        'Т' | 'T' | 'т' => 't',
        'х' | 'Х' | 'X' | '×' => 'x',
        'у' | 'У' | 'Y' => 'y',
        'З' | 'з' => '3',
        'I' | 'l' | '|' | 'І' | 'і' => 'i',
        c => c,
    };
    text.chars().filter(|c| !c.is_whitespace()).map(one).collect()
}

/// Whether it is a full circle, such as the one on a switch. A letter that is round
/// is empty in the middle.
fn is_dot(p: &Pixels, at: &Slab) -> bool {
    let (data, wide, all) = strip(p, at);
    let far = |a: usize, b: usize| {
        (0..3).map(|c| (data[c * TALL * all + a] - data[c * TALL * all + b]).abs()).sum::<f32>()
    };
    let middle = TALL / 2 * all + wide / 2;
    // From the middle to the left, how much of it has the same colour?
    let same = (0..wide / 2).take_while(|x| far(middle, middle - x) < 0.35).count();
    let edge = far(middle, TALL / 2 * all + 1);
    edge > 0.35 && same as f32 > 0.17 * TALL as f32
}

/// A line cut out of the picture, level and as high as it has to be. Returns how
/// wide it is as well, and with what was added to its right.
fn strip(p: &Pixels, at: &Slab) -> (Vec<f32>, usize, usize) {
    let wide = ((TALL as f32 * at.w / at.h.max(1.0)).round() as usize).clamp(8, WIDE);
    let all = wide.max(NARROW).next_multiple_of(8);
    let mut data = vec![0.0f32; 3 * TALL * all];
    let (sx, sy) = (at.w / wide as f32, at.h / TALL as f32);
    // So many points for each pixel that nothing in between is missed.
    let n = |s: f32| (s.ceil() as usize).clamp(1, 4);
    let (nx, ny) = (n(sx), n(sy));
    let (sin, cos) = at.angle.sin_cos();
    let zero = at.outside(0.0, 0.0);
    for y in 0..TALL {
        for x in 0..wide {
            let mut sum = [0.0f32; 3];
            for j in 0..ny {
                for i in 0..nx {
                    let u = (x as f32 + (i as f32 + 0.5) / nx as f32) * sx;
                    let v = (y as f32 + (j as f32 + 0.5) / ny as f32) * sy;
                    let c = sample(p, zero.0 + u * cos - v * sin, zero.1 + u * sin + v * cos);
                    (0..3).for_each(|n| sum[n] += c[n]);
                }
            }
            for (c, sum) in sum.iter().enumerate() {
                data[(c * TALL + y) * all + x] = sum / (nx * ny) as f32 / 127.5 - 1.0;
            }
        }
    }
    (data, wide, all)
}

/// The colour between four pixels; the edge goes on outside.
fn sample(p: &Pixels, x: f32, y: f32) -> [f32; 3] {
    let x = (x - 0.5).clamp(0.0, (p.w - 1) as f32);
    let y = (y - 0.5).clamp(0.0, (p.h - 1) as f32);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(p.w as usize - 1), (y0 + 1).min(p.h as usize - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |x: usize, y: usize| &p.data[(y * p.w as usize + x) * 4..][..3];
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    [0, 1, 2].map(|n| {
        let mix = |a: u8, b: u8| f32::from(a) * (1.0 - fx) + f32::from(b) * fx;
        mix(a[n], b[n]) * (1.0 - fy) + mix(c[n], d[n]) * fy
    })
}

/// Turns what the network says about each step of the line into letters. All of
/// it is `more` times as wide as the line.
fn spell(out: &[f32], letters: &[&str], more: f32) -> Guess {
    // The first stands for nothing, the last for a space.
    let kinds = letters.len() + 2;
    let steps = out.len() / kinds;
    let (mut text, mut centers, mut sure) = (String::new(), Vec::new(), 0.0);
    let (mut last, mut count) = (0, 0);
    for (t, step) in out.chunks_exact(kinds).enumerate() {
        let (kind, p) = step
            .iter()
            .enumerate()
            .fold((0, 0.0f32), |best, (i, p)| if *p > best.1 { (i, *p) } else { best });
        let center = (t as f32 + 0.5) / steps as f32 * more;
        if kind != 0 && kind == last {
            // Still the same letter: its middle moves on.
            let n = letters.get(kind - 1).map_or(1, |l| l.chars().count());
            let len = centers.len();
            centers[len - n..].iter_mut().for_each(|c: &mut f32| *c += 0.5 / steps as f32 * more);
        } else if kind != 0 {
            let letter = letters.get(kind - 1).copied().unwrap_or(" ");
            text += letter;
            centers.extend(letter.chars().map(|_| center));
            sure += p;
            count += 1;
        }
        last = kind;
    }
    let mut stops = vec![0.0];
    stops.extend(centers.windows(2).map(|c| ((c[0] + c[1]) / 2.0).clamp(0.0, 1.0)));
    if !centers.is_empty() {
        stops.push(1.0);
    }
    Guess { text, stops, sure: if count > 0 { sure / count as f32 } else { 0.0 } }
}

/// The places in a map of where text may be that are certain enough.
fn islands(map: &[f32], w: usize) -> Vec<Slab> {
    const THERE: f32 = 0.3;
    const SURE: f32 = 0.6;
    let h = map.len() / w;
    let mut seen = vec![false; map.len()];
    let (mut found, mut stack) = (Vec::new(), Vec::new());
    for start in 0..map.len() {
        if seen[start] || map[start] <= THERE {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut sum, mut count) = (0.0, 0);
        // The first and last pixel of each row are enough for its outline.
        let mut rows: Vec<(usize, usize, usize)> = Vec::new();
        let top = start / w;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            sum += map[i];
            count += 1;
            if rows.len() <= y - top {
                rows.resize(y - top + 1, (usize::MAX, 0, 0));
            }
            let row = &mut rows[y - top];
            *row = (row.0.min(x), row.1.max(x), y);
            for ny in y.saturating_sub(1).max(top)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    let n = ny * w + nx;
                    if !seen[n] && map[n] > THERE {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
        }
        if count < 12 || sum / (count as f32) < SURE {
            continue;
        }
        let mut points = Vec::new();
        for (left, right, y) in rows.into_iter().filter(|r| r.0 != usize::MAX) {
            let (l, r, y) = (left as f32, right as f32 + 1.0, y as f32);
            points.extend([(l, y), (r, y), (l, y + 1.0), (r, y + 1.0)]);
        }
        let s = tightest(points);
        if s.w.min(s.h) < 3.0 {
            continue;
        }
        // It was taught to mark only the inner part of a line.
        found.push(s.grown(s.w * s.h * 1.5 / (2.0 * (s.w + s.h))));
    }
    found
}

/// The smallest rectangle around some points, turned by less than an eighth.
fn tightest(points: Vec<(f32, f32)>) -> Slab {
    let hull = hull(points);
    let mut best = Slab { w: f32::MAX, h: f32::MAX, ..Slab::default() };
    for i in 0..hull.len() {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let quarter = std::f32::consts::FRAC_PI_2;
        let angle = (b.1 - a.1).atan2(b.0 - a.0);
        let angle = angle - (angle / quarter).round() * quarter;
        let frame = Slab { angle, ..Slab::default() };
        let turned: Vec<_> = hull.iter().map(|p| frame.inside(p.0, p.1)).collect();
        let r = around(&turned);
        if r.w * r.h < best.w * best.h {
            let (cx, cy) = r.center();
            let (x, y) = frame.outside(cx, cy);
            best = Slab { x, y, w: r.w, h: r.h, angle };
        }
    }
    best
}

fn hull(mut p: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    p.dedup();
    let half = |back: bool| {
        let mut out: Vec<(f32, f32)> = Vec::new();
        for i in 0..p.len() {
            let c = p[if back { p.len() - 1 - i } else { i }];
            while let [.., a, b] = out[..] {
                if (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(c);
        }
        out.pop();
        out
    };
    let mut all = half(false);
    all.extend(half(true));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_has_a_name() {
        assert_eq!(LETTERS.each_ref().map(Vec::len), [517, 836, 18_383]);
        assert!(LETTERS.iter().all(|l| l.contains(&"%")));
    }

    #[test]
    fn a_slanted_line_is_found() {
        let (w, h) = (200usize, 120usize);
        let line = Slab { x: 100.0, y: 60.0, w: 120.0, h: 16.0, angle: 0.3 };
        let one = |i: usize| {
            let there = line.contains((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            if there { 0.9 } else { 0.05 }
        };
        let map: Vec<f32> = (0..w * h).map(one).collect();
        let found = islands(&map, w);
        assert_eq!(found.len(), 1);
        let f = found[0];
        assert!((f.angle - 0.3).abs() < 0.05 && (f.x - 100.0).abs() < 1.5, "{f:?}");
        assert!(f.w > 120.0 && f.w < 150.0 && f.h > 16.0 && f.h < 45.0, "{f:?}");
    }

    #[test]
    fn switches_are_no_letters() {
        let circle = |inner: f32| {
            let one = |i: usize| {
                let (x, y) = ((i % 40) as f32 - 19.5, (i / 40) as f32 - 19.5);
                let ink = (inner..10.0).contains(&x.hypot(y));
                if ink { [20, 20, 20, 255] } else { [240, 240, 240, 255] }
            };
            Pixels { w: 40, h: 40, data: (0..1600).flat_map(one).collect() }
        };
        let at = Slab { x: 20.0, y: 20.0, w: 28.0, h: 28.0, angle: 0.0 };
        assert!(is_dot(&circle(0.0), &at));
        assert!(!is_dot(&circle(6.0), &at), "a letter");
        assert_eq!(alike("О"), alike("0"));
        assert_ne!(alike("ж"), alike("x"));
    }

    #[test]
    fn letters_are_spelled() {
        // Nothing, "a" twice, nothing, "a", a space, "b".
        let kinds = [0usize, 1, 1, 0, 1, 3, 2, 0];
        let mut out = vec![0.0; kinds.len() * 4];
        kinds.iter().enumerate().for_each(|(t, k)| out[t * 4 + k] = 0.8);
        let g = spell(&out, &["a", "b"], 1.0);
        assert_eq!(g.text, "aa b");
        assert!((g.sure - 0.8).abs() < 1e-3 && g.stops.len() == 5);
        assert!(g.stops.is_sorted());
    }
}
