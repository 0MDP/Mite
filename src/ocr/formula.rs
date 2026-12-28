//! Finds formulas in a picture, and writes them down as LaTeX: the networks of
//! Pix2Text. They work letter by letter, so that each one takes a moment.

use std::path::Path;
use std::sync::LazyLock;

use windows::AI::MachineLearning::LearningModelDeviceKind;
use windows::Win32::Foundation::E_FAIL;
use windows::core::Result;

use super::{Line, Slab, quarters, usual_height};
use crate::decode::{self, Orientation, Pixels};
use crate::model::Network;
use crate::ui::Rect;

pub const FILES: [&str; 3] = ["formula-find.onnx", "formula-look.onnx", "formula-write.onnx"];

/// The picture is searched at about this size, or so that its lines are as high as
/// this; each formula is looked at at that one.
const FIELD: f32 = 768.0;
const LETTERS: f32 = 21.0;
const LOOK: u32 = 384;
/// The most formulas, and the most parts of one.
const MOST: usize = 40;
const LONG: usize = 256;
/// Begins a formula and ends it.
const EDGE: i64 = 2;

static WORDS: LazyLock<Vec<&str>> =
    LazyLock::new(|| include_str!("../../assets/models/formula-words.txt").split('\n').collect());

#[derive(Default)]
pub struct Formulas(Option<[Network; 3]>);

/// A formula, and whether it is in the middle of a line of text.
struct Found {
    at: Rect,
    inline: bool,
    sure: f32,
}

impl Formulas {
    /// Puts formulas in place of what was made of them as text. Stops if `still`
    /// says that nobody waits for them any more.
    pub fn read(
        &mut self,
        dir: &Path,
        p: Pixels,
        lines: &mut Vec<Line>,
        still: &dyn Fn() -> bool,
    ) -> Result<()> {
        if self.0.is_none() {
            let open = |f: &str| Network::open(&dir.join(f), LearningModelDeviceKind::Cpu);
            self.0 = Some([open(FILES[0])?, open(FILES[1])?, open(FILES[2])?]);
        }
        let [finder, eye, hand] = self.0.as_ref().ok_or(E_FAIL)?;
        // They were taught with pages that lie the right way round, black on white.
        let turns = quarters(lines);
        let size = (p.w as f32, p.h as f32);
        let mut p = p.oriented(Orientation::default().rotated(4 - turns));
        if is_dark(&p) {
            p.data.as_chunks_mut::<4>().0.iter_mut().for_each(|c| (0..3).for_each(|n| c[n] ^= 255));
        }
        lines.iter_mut().for_each(|l| l.at = l.at.quartered(4 - turns, size));
        let mut put = || {
            for f in find(finder, &p, lines)? {
                if !still() {
                    break;
                }
                if is_prose(lines, &f) {
                    continue;
                }
                let (words, sure) = write(eye, hand, &p, f.at)?;
                if let Some((text, rest)) = tidy(&words, sure, f.inline) {
                    insert(lines, &f, text, rest);
                }
            }
            Ok(())
        };
        let done = put();
        let turned = (p.w as f32, p.h as f32);
        lines.iter_mut().for_each(|l| l.at = l.at.quartered(turns, turned));
        done
    }
}

/// Whether most of a page is dark.
fn is_dark(p: &Pixels) -> bool {
    let (mut dark, mut all) = (0, 0);
    for c in p.data.as_chunks::<4>().0.iter().step_by(37) {
        dark += usize::from(u32::from(c[0]) + u32::from(c[1]) * 2 + u32::from(c[2]) < 440);
        all += 1;
    }
    dark * 2 > all
}

/// Whether there are words where a formula was found.
fn is_prose(lines: &[Line], f: &Found) -> bool {
    lines.iter().filter(|l| !l.formula).any(|l| {
        let r = l.at.bounds().meet(f.at);
        if r.h < 0.35 * l.at.h || r.w <= 0.0 {
            return false;
        }
        let hit = l.stops.windows(2).zip(l.text.chars());
        let mut long = 0;
        hit.into_iter().any(|(s, c)| {
            let x = l.at.outside((s[0] + s[1]) / 2.0 * l.at.w, l.at.h / 2.0).0;
            let there = (f.at.x..f.at.right()).contains(&x);
            let cyrillic = ('а'..='я').contains(&c) || ('А'..='Я').contains(&c) || c == 'ё';
            long = if there && cyrillic { long + 1 } else { 0 };
            long > 3
        })
    })
}

fn find(net: &Network, p: &Pixels, lines: &[Line]) -> Result<Vec<Found>> {
    let wic = decode::factory()?;
    // Letters have to be about as large as those it was taught with.
    let longest = p.w.max(p.h) as f32;
    let field = match lines {
        [] => FIELD,
        _ => (LETTERS / usual_height(lines.iter()) * longest).clamp(FIELD * 0.8, FIELD * 2.0),
    };
    let k = field / longest;
    let side = |v: u32| ((v as f32 * k).round() as u32).max(1);
    let (w, h) = (side(p.w), side(p.h));
    let small = decode::resized(&wic, &decode::source(&wic, p)?, (w, h))?;
    let (across, down) = (w.next_multiple_of(32) as usize, h.next_multiple_of(32) as usize);
    let mut data = vec![114.0 / 255.0; 3 * across * down];
    for (i, c) in small.data.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i % w as usize, i / w as usize);
        (0..3).for_each(|m| data[(m * down + y) * across + x] = f32::from(c[2 - m]) / 255.0);
    }
    let out = net.run(&[(&[1, 3, down as i64, across as i64], &data)])?;
    let count = out.len() / 6;
    let v = |row: usize, i: usize| out[row * count + i];
    let mut all: Vec<Found> = (0..count)
        .filter_map(|i| {
            let (inline, alone) = (v(4, i), v(5, i));
            let sure = inline.max(alone);
            let (w, h) = (v(2, i) / k, v(3, i) / k);
            let at = Rect::new(v(0, i) / k - w / 2.0, v(1, i) / k - h / 2.0, w, h);
            let whole = Rect::new(0.0, 0.0, p.w as f32, p.h as f32);
            (sure > 0.45).then(|| Found { at: at.meet(whole), inline: inline > alone, sure })
        })
        .collect();
    all.sort_by(|a, b| b.sure.total_cmp(&a.sure));
    let mut kept: Vec<Found> = Vec::new();
    for f in all {
        let same = |k: &Found| {
            let both = k.at.meet(f.at);
            both.w * both.h > 0.45 * (k.at.w * k.at.h).min(f.at.w * f.at.h)
        };
        if f.at.w > 4.0 && f.at.h > 4.0 && !kept.iter().any(same) {
            kept.push(f);
        }
    }
    kept.truncate(MOST);
    Ok(kept)
}

/// The words of a formula, and how sure each of them is on average, 0 to 1.
fn write(eye: &Network, hand: &Network, p: &Pixels, at: Rect) -> Result<(String, f32)> {
    let at = at.inset(-2.0).meet(Rect::new(0.0, 0.0, p.w as f32, p.h as f32));
    let (x, y) = (at.x.floor() as usize, at.y.floor() as usize);
    let w = (at.right().ceil() as usize).min(p.w as usize) - x;
    let h = (at.bottom().ceil() as usize).min(p.h as usize) - y;
    let row = |n: usize| &p.data[((y + n) * p.w as usize + x) * 4..][..w * 4];
    let piece = Pixels { w: w as u32, h: h as u32, data: (0..h).flat_map(row).copied().collect() };
    let wic = decode::factory()?;
    let small = decode::resized(&wic, &decode::source(&wic, &piece)?, (LOOK, LOOK))?;
    let pixels = small.data.as_chunks::<4>().0;
    let one = |c: usize| pixels.iter().map(move |p| f32::from(p[2 - c]) / 127.5 - 1.0);
    let data: Vec<f32> = (0..3).flat_map(one).collect();
    let n = i64::from(LOOK);
    let seen = eye.run(&[(&[1, 3, n, n], &data)])?;
    let shape = [1, seen.len() as i64 / 384, 384];
    let (mut parts, mut sure) = (vec![EDGE], 0.0);
    while parts.len() < LONG {
        let out = hand.next(&parts, &shape, &seen)?;
        let last = out.len().checked_sub(WORDS.len()).ok_or(E_FAIL)?;
        let best = (last..out.len()).max_by(|a, b| out[*a].total_cmp(&out[*b])).unwrap_or(last);
        let part = (best - last) as i64;
        sure -= out[last..].iter().map(|v| (v - out[best]).exp()).sum::<f32>().ln();
        if part == EDGE {
            break;
        }
        parts.push(part);
        if goes_round(&parts) {
            break;
        }
    }
    Ok((join(&parts[1..]), (sure / parts.len() as f32).exp()))
}

/// It says the same again and again, as such networks sometimes do.
fn goes_round(parts: &[i64]) -> bool {
    (1..=8).any(|n| {
        let all = 6 * n;
        parts.len() > all && {
            let end = &parts[parts.len() - all..];
            end[n..] == end[..all - n]
        }
    })
}

fn join(parts: &[i64]) -> String {
    let words = parts.iter().filter(|p| **p > 4).filter_map(|p| WORDS.get(*p as usize));
    words.copied().collect::<String>().replace('Ġ', " ")
}

/// Functions that have a name of their own in LaTeX.
const NAMED: [&str; 26] = [
    "sin", "cos", "tan", "cot", "sec", "csc", "sinh", "cosh", "tanh", "coth", "arcsin", "arccos",
    "arctan", "ln", "log", "lg", "exp", "lim", "max", "min", "sup", "inf", "det", "arg", "dim",
    "gcd",
];
/// How large something is, or how far apart: LaTeX knows better.
const NEEDLESS: [&str; 7] = [
    "\\!",
    "\\textstyle",
    "\\scriptstyle",
    "\\scriptscriptstyle",
    "\\displaystyle",
    "\\limits",
    "\\nolimits",
];
const LOOKS: [&str; 7] = [
    "\\boldsymbol",
    "\\mathfrak",
    "\\mathsf",
    "\\mathtt",
    "\\mathrm",
    "\\operatorname",
    "\\operatorname*",
];

/// Makes a formula out of the words of the network that is as short as if someone
/// had typed it, and what comes after it. There is none if it was no formula.
fn tidy(words: &str, sure: f32, inline: bool) -> Option<(String, String)> {
    let mut words: Vec<&str> = words.split_whitespace().filter(|w| !NEEDLESS.contains(w)).collect();
    let mut rest = String::new();
    while let Some(last) = words.last().filter(|w| matches!(**w, "," | "." | ";" | "\\," | "~")) {
        if last.len() == 1 && *last != "~" {
            rest.insert_str(0, last);
        }
        words.pop();
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        // What is in braces after a command for a kind of letters.
        let end = (words.get(i + 1) == Some(&"{") && LOOKS.contains(&w))
            .then(|| words[i + 2..].iter().position(|w| *w == "}"))
            .flatten();
        if let Some(n) = end {
            let inner = words[i + 2..i + 2 + n].concat();
            let letters = inner.chars().filter(|c| c.is_alphabetic()).count();
            if NAMED.contains(&inner.as_str()) {
                out.push(format!("\\{inner}"));
                i += n + 3;
                continue;
            }
            if letters > 3 && !inner.contains('\\') {
                // Words, and most likely not even of this alphabet.
                return None;
            }
            if letters == 0 {
                out.push(inner);
                i += n + 3;
                continue;
            }
        }
        // A space only matters before "dx".
        if w != "\\," || words.get(i + 1) == Some(&"d") {
            out.push(w.to_owned());
        }
        i += 1;
    }
    ungroup(&mut out);

    let has = |all: &[&str]| out.iter().any(|w| all.contains(&w.as_str()));
    let command = |w: &String| w.len() > 1 && w.starts_with('\\');
    let something = has(&["=", "<", ">", "+", "/", "^", "_"]) || out.iter().any(command);
    let begins = !matches!(out.first()?.as_str(), "^" | "_");
    // One letter alone is read as well as text.
    let something = something && (out.len() > 1 || !inline);
    // A single row of signs is no matrix.
    let row = has(&["\\begin"]) && !has(&["\\\\"]);
    if !something || !begins || row || sure < if inline { 0.75 } else { 0.84 } {
        return None;
    }
    let mut text = String::new();
    let mut last = "";
    for word in &out {
        let name = last.starts_with('\\') && last.ends_with(|c: char| c.is_ascii_alphabetic());
        if name && word.starts_with(|c: char| c.is_ascii_alphabetic()) {
            text.push(' ');
        }
        text += word;
        last = word;
    }
    Some((text, rest))
}

/// Removes braces that hold nothing together.
fn ungroup(words: &mut Vec<String>) {
    let mut from = 0;
    while let Some(i) = words[from..].iter().position(|w| w == "{").map(|n| from + n) {
        from = i + 1;
        let mut depth = 0;
        let end = words[i..].iter().position(|w| {
            depth += i32::from(w == "{") - i32::from(w == "}");
            depth == 0
        });
        let Some(end) = end.map(|n| i + n) else { return };
        // It belongs to what is before it, or may do so.
        let bound = i > 0 && {
            let w = words[i - 1].as_str();
            matches!(w, "^" | "_" | "}" | "]") || w.len() > 1 && w.starts_with('\\')
        };
        const KEEP: [&str; 9] =
            ["\\bf", "\\rm", "\\it", "\\cal", "\\over", "\\choose", "\\atop", "&", "\\\\"];
        // Without them, an index would only have its last letter.
        let after = words.get(end + 1).is_some_and(|w| matches!(w.as_str(), "^" | "_"));
        if !bound && !after && !words[i..end].iter().any(|w| KEEP.contains(&w.as_str())) {
            words.remove(end);
            words.remove(i);
            from = i;
        }
    }
}

fn insert(lines: &mut Vec<Line>, f: &Found, formula: String, rest: String) {
    let (cx, cy) = f.at.center();
    let on = |l: &Line| !l.formula && l.at.angle.abs() < 0.2 && l.at.contains(cx, cy);
    let host = lines.iter().position(on).filter(|_| f.inline);
    for (n, l) in lines.iter_mut().enumerate().filter(|(_, l)| !l.formula) {
        let r = l.at.bounds().meet(f.at);
        if r.h < 0.35 * l.at.h || r.w <= 0.0 {
            continue;
        }
        // The letters whose middle is inside of it.
        let inside = |s: &[f32]| {
            let x = l.at.outside((s[0] + s[1]) / 2.0 * l.at.w, l.at.h / 2.0).0;
            (f.at.x..f.at.right()).contains(&x)
        };
        let hit: Vec<bool> = l.stops.windows(2).map(inside).collect();
        let from = hit.iter().position(|h| *h);
        let to = hit.iter().rposition(|h| *h).map(|n| n + 1);
        let (Some(from), Some(to)) = (from, to) else { continue };
        let letters: Vec<char> = l.text.chars().collect();
        // What comes after it may have been read as text as well.
        let after = letters[to..].iter().find(|c| !c.is_whitespace());
        let rest = if after.is_some_and(|c| rest.starts_with(*c)) { "" } else { &rest };
        let mut new = if host == Some(n) { format!("${formula}${rest}") } else { String::new() };
        if !new.is_empty() {
            let open = |c: &char| c.is_whitespace() || matches!(c, '(' | '[' | '«' | '"');
            if letters[..from].last().is_some_and(|c| !open(c)) {
                new.insert(0, ' ');
            }
            if letters.get(to).is_some_and(|c| c.is_alphanumeric() || matches!(c, '—' | '–')) {
                new.push(' ');
            }
        }
        let mut text: String = letters[..from].iter().collect();
        text += &new;
        text.extend(&letters[to..]);
        let count = new.chars().count();
        let (a, b) = (l.stops[from], l.stops[to]);
        let mut stops = l.stops[..from].to_vec();
        stops.extend((0..count).map(|i| a + (b - a) * i as f32 / count as f32));
        stops.extend(&l.stops[to..]);
        // What is left of an index or a root is of no use.
        if !text.contains(char::is_alphanumeric) {
            text.clear();
        }
        (l.text, l.stops) = (text, stops);
    }
    lines.retain(|l| !l.text.trim().is_empty());
    if host.is_none() {
        lines.push(Line::even(formula, Slab::level(f.at), true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_replace_letters() {
        let at = Slab::level(Rect::new(0.0, 0.0, 100.0, 10.0));
        let mut lines = vec![Line::even("where xz is".to_owned(), at, false)];
        let f = |x, y, inline| Found { at: Rect::new(x, y, 18.5, 10.0), inline, sure: 1.0 };
        insert(&mut lines, &f(54.0, 0.0, true), "x^2".to_owned(), String::new());
        assert_eq!(lines[0].text, "where $x^2$ is");
        assert_eq!(lines[0].stops.len(), 15);
        assert!(lines[0].stops.is_sorted());
        insert(&mut lines, &f(0.0, 40.0, false), "a+b".to_owned(), String::new());
        assert!(lines.len() == 2 && lines[1].formula);
        let mut lines = vec![Line::even("if ab, then".to_owned(), at, false)];
        insert(&mut lines, &f(27.0, 0.0, true), "a=b".to_owned(), ",".to_owned());
        assert_eq!(lines[0].text, "if $a=b$, then");
    }

    #[test]
    fn words_are_joined() {
        assert_eq!(WORDS.len(), 1200);
        let of = |w: &str| WORDS.iter().position(|x| *x == w).unwrap() as i64;
        assert_eq!(join(&[of("\\"), of("simeq"), of("Ġ'"), of("a")]), "\\simeq 'a");
        let tidied = |w: &str| tidy(w, 1.0, true);
        let some = |t: &str, rest: &str| Some((t.to_owned(), rest.to_owned()));
        assert_eq!(
            tidied(
                "\\operatorname* { l i m } _ { x \\to 0 } { \\frac { \\operatorname { s i n } x } { x } } = 1 ,"
            ),
            some("\\lim_{x\\to0}{\\frac{\\sin x}{x}}=1", ",")
        );
        assert_eq!(tidied("3 a ^ { \\, 2 } \\, d x"), some("3a^{2}\\,dx", ""));
        assert_eq!(tidied("P { \\mathfrak { = } } U I"), some("P=UI", ""));
        assert_eq!(tidied("{ \\cal L } = { a b } ^ { 2 }"), some("{\\cal L}={ab}^{2}", ""));
        for none in
            ["m", "^ { + 7 }", "\\mathsf { T e o p e m a } a = b", "\\begin { array } a = b"]
        {
            assert_eq!(tidied(none), None);
        }
        assert!(goes_round(&[7; 9]) && !goes_round(&[1, 2, 3, 4, 5, 6, 7, 8, 9]));
    }
}
