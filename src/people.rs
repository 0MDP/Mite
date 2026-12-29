//! Whose faces are on the pictures. A network turns each face into a direction; faces
//! of one person point nearly the same way. Everything stays on this computer.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::core::Result;

use crate::alike::share;
use crate::decode::{self, Pixels};
use crate::model::{Face, Network};
use crate::ui::Rect;

pub const FILE: &str = "people.onnx";
/// What it is called where it comes from.
pub const ORIGINAL: &str = "face_recognition_sface_2021dec.onnx";

/// Numbers in the direction of a face.
const WAY: usize = 128;
/// Side of the picture of a face that the network expects.
const SIDE: usize = 112;
/// Where the eyes, the nose and the corners of the mouth have to be on it.
const MARKS: [(f32, f32); 5] = [
    (38.2946, 51.6963),
    (73.5318, 51.5014),
    (56.0252, 71.7366),
    (41.5493, 92.3655),
    (70.7299, 92.2041),
];
/// Pictures are searched for faces in this size, and faces smaller than that are left
/// out: they cannot be told apart, and mostly belong to passers-by.
pub const LOOKED_AT: u32 = 1600;
const LEAST: f32 = 40.0;
/// Large enough to find all of these.
const SEARCHED_AT: u32 = 1280;
/// How sure the network has to be that it is a face.
const SURE: f32 = 0.75;

/// How much two faces need to have in common to be of one person, and two groups of
/// them on average: many together are less likely to be mistaken.
const SAME: f32 = 0.52;
const SAME_MANY: f32 = 0.45;
/// Whoever has less in common with the rest of a group is not one of them after all.
const STAYS: f32 = 0.44;
/// What the network makes of a face is the longer the better it can be seen. All that
/// is blurred, turned away or drawn is short and looks alike: the first is needed to
/// begin a group, the second to belong to one.
const CLEAR: f32 = 9.0;
const USABLE: f32 = 7.5;
/// Only so many of the closest ones are compared with each face.
const CLOSEST: usize = 40;
/// Whoever is on fewer pictures is not worth mentioning, unless there is a name.
const OFTEN: usize = 2;
/// So many faces of somebody are enough to find them again.
const KEPT: usize = 400;

/// The key of a file, and which of the faces on it.
pub type Id = (u64, u8);

/// One that was found on a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Met {
    /// Both axes run from 0 to 1.
    pub at: Rect,
    /// How well it can be seen, about 5 to 14.
    clear: f32,
    scale: f32,
    way: [i8; WAY],
}

impl Met {
    fn new(at: Rect, way: &[f32]) -> Option<Self> {
        let length = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        if way.len() != WAY || !length.is_finite() || length <= 0.0 {
            return None;
        }
        let scale = way.iter().fold(0.0f32, |m, v| m.max(v.abs())) / length / 127.0;
        let mut out = [0i8; WAY];
        out.iter_mut().zip(way).for_each(|(o, v)| *o = (v / length / scale).round() as i8);
        Some(Self { at, clear: length, scale, way: out })
    }

    /// From -1 to 1.
    fn common(&self, other: &Self) -> f32 {
        let one = |(a, b): (&i8, &i8)| i32::from(*a) * i32::from(*b);
        self.way.iter().zip(&other.way).map(one).sum::<i32>() as f32 * self.scale * other.scale
    }
}

/// The faces on a picture that are large enough.
pub fn meet(finder: &Network, teller: &Network, p: &Pixels) -> Result<Vec<Met>> {
    let mut all = finder.faces(p, SEARCHED_AT)?;
    let size = |f: &Face| (f.at.w * p.w as f32).min(f.at.h * p.h as f32);
    all.retain(|f| f.sure > SURE && size(f) >= LEAST);
    all.truncate(usize::from(AGAIN - 1));
    let one = |f: Face| {
        let n = SIDE as i64;
        let way = teller.run(&[(&[1, 3, n, n], &upright(p, &f))])?;
        Met::new(f.at, &way).ok_or(E_FAIL.into())
    };
    all.into_iter().map(one).collect()
}

/// A face, turned and scaled so that the eyes and the mouth are where they belong.
fn upright(p: &Pixels, f: &Face) -> Vec<f32> {
    let marks = f.marks.map(|(x, y)| (x * p.w as f32, y * p.h as f32));
    // The best fit for x = a u - b v + c, y = b u + a v + d, from there to here.
    let mean = |all: &[(f32, f32); 5]| {
        let sum = all.iter().fold((0.0, 0.0), |s, m| (s.0 + m.0, s.1 + m.1));
        (sum.0 / 5.0, sum.1 / 5.0)
    };
    let (here, there) = (mean(&marks), mean(&MARKS));
    let (mut a, mut b, mut all) = (0.0, 0.0, 0.0);
    for (m, n) in marks.iter().zip(&MARKS) {
        let (x, y) = (m.0 - here.0, m.1 - here.1);
        let (u, v) = (n.0 - there.0, n.1 - there.1);
        a += x * u + y * v;
        b += y * u - x * v;
        all += u * u + v * v;
    }
    (a, b) = (a / all, b / all);
    // Several points of the picture for each of the small one, if it is larger.
    let n = (a.hypot(b).ceil() as usize).clamp(1, 4);
    let mut out = vec![0.0f32; 3 * SIDE * SIDE];
    for i in 0..SIDE * SIDE {
        let mut sum = [0.0f32; 3];
        for k in 0..n * n {
            let part = |k: usize| (k as f32 + 0.5) / n as f32 - 0.5;
            let u = (i % SIDE) as f32 + part(k % n) - there.0;
            let v = (i / SIDE) as f32 + part(k / n) - there.1;
            let c = point(p, here.0 + a * u - b * v, here.1 + b * u + a * v);
            (0..3).for_each(|n| sum[n] += c[n]);
        }
        // Red comes first.
        (0..3).for_each(|c| out[(2 - c) * SIDE * SIDE + i] = sum[c] / (n * n) as f32);
    }
    out
}

/// The colour between four pixels, black outside.
fn point(p: &Pixels, x: f32, y: f32) -> [f32; 3] {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let mut out = [0.0; 3];
    for (dx, dy, part) in [
        (0.0, 0.0, (1.0 - fx) * (1.0 - fy)),
        (1.0, 0.0, fx * (1.0 - fy)),
        (0.0, 1.0, (1.0 - fx) * fy),
        (1.0, 1.0, fx * fy),
    ] {
        let (x, y) = (x0 + dx, y0 + dy);
        if x >= 0.0 && y >= 0.0 && x < p.w as f32 && y < p.h as f32 {
            let i = (y as usize * p.w as usize + x as usize) * 4;
            (0..3).for_each(|n| out[n] += f32::from(p.data[i + n]) * part);
        }
    }
    out
}

// ---- What is kept ----

const HEAD: usize = 8 + 1;
const RECORD: usize = 6 * 4 + WAY;
/// Before it was kept how well a face can be seen.
const OLD_RECORD: usize = RECORD - 4;
/// Instead of the number of faces: the picture has to be looked at once more.
const AGAIN: u8 = u8::MAX;
const MAX_BYTES: u64 = 250 << 20;

/// A square around a face, not quite `side` pixels large, for the list of people.
/// `at` is as in [`corner`].
pub fn portrait(wic: &IWICImagingFactory, path: &Path, at: [i32; 4], side: u32) -> Option<Pixels> {
    let [x, y, w, h] = at.map(|v| v as f32 / WHOLE);
    // Some of the hair and the neck belong to it.
    const ROOM: f32 = 1.55;
    let whole = side as f32 / (w.max(h) * ROOM).max(0.01);
    let p = decode::without_lock(wic, path, whole.clamp(side as f32, 3000.0) as u32).ok()?;
    let (pw, ph) = (p.w as f32, p.h as f32);
    let size = ((w * pw).max(h * ph) * ROOM).min(pw).min(ph).floor().max(1.0);
    let left = ((x + w / 2.0) * pw - size / 2.0).clamp(0.0, pw - size) as usize;
    let top = ((y + h * 0.46) * ph - size / 2.0).clamp(0.0, ph - size) as usize;
    let size = size as usize;
    let line = |row: usize| {
        let from = ((top + row) * p.w as usize + left) * 4;
        &p.data[from..from + size * 4]
    };
    let data = (0..size).flat_map(line).copied().collect();
    Some(Pixels { w: size as u32, h: size as u32, data })
}

const WHOLE: f32 = 65_536.0;

/// Where a face is, in numbers that can be compared.
pub fn corner(at: Rect) -> [i32; 4] {
    [at.x, at.y, at.w, at.h].map(|v| (v * WHOLE) as i32)
}

/// The faces of every picture that has been looked at, by the key of its file.
#[derive(Default)]
pub struct Faces {
    all: HashMap<u64, Vec<Met>>,
    /// Pictures that were looked at by an earlier version, and had faces.
    again: HashSet<u64>,
    file: Option<File>,
    changes: u32,
}

impl Faces {
    /// Tests have none of their own unless they say where.
    pub fn place() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA").filter(|_| !cfg!(test))?;
        Some(PathBuf::from(base).join(crate::APP_ID).join("people.bin"))
    }

    /// Where an earlier version kept them.
    pub fn old_place(path: &Path) -> PathBuf {
        path.with_file_name("faces.bin")
    }

    pub fn open(path: Option<&Path>) -> Self {
        let Some(path) = path else { return Self::default() };
        let _ = path.parent().map(std::fs::create_dir_all);
        let old = Self::old_place(path);
        if !path.exists()
            && let Ok(data) = std::fs::read(&old)
            && std::fs::write(path, renewed(&data)).is_ok()
        {
            let _ = std::fs::remove_file(old);
        }
        let large = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES);
        let data = if large { Vec::new() } else { std::fs::read(path).unwrap_or_default() };
        let (mut all, mut again, mut rest) = (HashMap::new(), HashSet::new(), &data[..]);
        while let Some((key, faces, after)) = record(rest) {
            match faces {
                Some(faces) => {
                    again.remove(&key);
                    all.insert(key, faces);
                }
                None => drop(again.insert(key)),
            }
            rest = after;
        }
        // The last one may not have been written to its end.
        if large || !rest.is_empty() {
            let kept = (data.len() - rest.len()) as u64;
            let _ = File::options().write(true).open(path).and_then(|f| f.set_len(kept));
        }
        let file = File::options().append(true).create(true).open(path).ok();
        Self { all, again, file, changes: 0 }
    }

    pub fn has(&self, key: u64) -> bool {
        self.all.contains_key(&key)
    }

    /// Whether somebody has agreed to look at it before.
    pub fn was_there(&self, key: u64) -> bool {
        self.again.contains(&key)
    }

    /// Another number whenever something was added.
    pub fn changes(&self) -> u32 {
        self.changes
    }

    /// Where they are on this picture, each with its number.
    pub fn on(&self, key: u64) -> impl Iterator<Item = (Id, Rect)> {
        let all = self.all.get(&key).into_iter().flatten().enumerate();
        all.map(move |(n, f)| ((key, n as u8), f.at))
    }

    /// Everybody on all pictures that were ever looked at, without their files.
    pub fn everybody(&self, names: &Names) -> Vec<Person> {
        let mut keys: Vec<u64> = self.all.keys().copied().collect();
        keys.sort_unstable();
        let files: Vec<_> = keys.into_iter().map(|key| (key, Path::new(""))).collect();
        everybody(&files, self, names)
    }

    /// Empty if there is nobody.
    pub fn add(&mut self, key: u64, faces: Vec<Met>) {
        let mut out = Vec::with_capacity(HEAD + faces.len() * RECORD);
        out.extend(key.to_le_bytes());
        out.push(faces.len() as u8);
        for f in &faces {
            let numbers = [f.at.x, f.at.y, f.at.w, f.at.h, f.clear, f.scale];
            out.extend(numbers.iter().flat_map(|v| v.to_le_bytes()));
            out.extend(f.way.iter().map(|v| *v as u8));
        }
        // Losing it only costs looking again.
        if let Some(f) = &mut self.file {
            let _ = f.write_all(&out);
        }
        self.changes += 1;
        self.again.remove(&key);
        self.all.insert(key, faces);
    }
}

/// The first one, and what comes after it. Without faces if it is to be looked at
/// again. None if it is cut off.
#[allow(clippy::type_complexity)]
fn record(data: &[u8]) -> Option<(u64, Option<Vec<Met>>, &[u8])> {
    let (key, rest) = data.split_first_chunk()?;
    let key = u64::from_le_bytes(*key);
    let (count, rest) = rest.split_first()?;
    if *count == AGAIN {
        return Some((key, None, rest));
    }
    let (faces, rest) = rest.split_at_checked(usize::from(*count) * RECORD)?;
    let one = |r: &[u8; RECORD]| {
        let mut n = r.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b));
        let mut next = || n.next().unwrap_or_default();
        let at = Rect::new(next(), next(), next(), next());
        let (clear, scale) = (next(), next());
        let mut way = [0; WAY];
        way.iter_mut().zip(&r[RECORD - WAY..]).for_each(|(o, v)| *o = *v as i8);
        Met { at, clear, scale, way }
    };
    Some((key, Some(faces.as_chunks().0.iter().map(one).collect()), rest))
}

/// What an earlier version has written, as it is written now: pictures without
/// anybody need not be looked at again.
fn renewed(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some((head, rest)) = data.split_at_checked(HEAD) {
        let count = usize::from(head[HEAD - 1]);
        let Some((_, rest)) = rest.split_at_checked(count * OLD_RECORD) else { break };
        out.extend(&head[..HEAD - 1]);
        out.push(if count == 0 { 0 } else { AGAIN });
        data = rest;
    }
    out
}

/// Somebody about whom something was said.
#[derive(Debug, Default, PartialEq)]
struct Told {
    /// Empty if only that they are to be hidden.
    name: String,
    /// Some of their faces.
    faces: Vec<Id>,
    hidden: bool,
}

/// What was said about people.
#[derive(Default)]
pub struct Names {
    all: Vec<Told>,
    path: Option<PathBuf>,
    changes: u32,
}

impl Names {
    pub fn place() -> Option<PathBuf> {
        Faces::place().map(|p| p.with_file_name("people.txt"))
    }

    /// A line for each of them: the name, the faces, and whether they are hidden, with
    /// tabs between these.
    pub fn open(path: Option<PathBuf>) -> Self {
        let text = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let id = |s: &str| {
            let (key, n) = s.split_once('.')?;
            Some((u64::from_str_radix(key, 16).ok()?, n.parse().ok()?))
        };
        let one = |line: &str| {
            let mut parts = line.split('\t');
            let name = parts.next()?.to_owned();
            let faces = parts.next()?.split(' ').filter_map(id).collect();
            Some(Told { name, faces, hidden: parts.next() == Some("hidden") })
        };
        Self { all: text.lines().filter_map(one).collect(), path, changes: 0 }
    }

    /// Whether somebody has a name with all these words.
    pub fn has(&self, words: &str) -> bool {
        self.all.iter().any(|t| !t.hidden && is_called(&t.name, words))
    }

    /// Another number whenever something was said.
    pub fn changes(&self) -> u32 {
        self.changes
    }

    fn save(&mut self) {
        self.all.retain(|t| !t.faces.is_empty() && (t.hidden || !t.name.is_empty()));
        self.changes += 1;
        let Some(path) = &self.path else { return };
        let mut out = String::new();
        for t in &self.all {
            let faces: Vec<_> = t.faces.iter().map(|(key, n)| format!("{key:x}.{n}")).collect();
            let hidden = if t.hidden { "\thidden" } else { "" };
            out += &format!("{}\t{}{hidden}\n", t.name, faces.join(" "));
        }
        // Names cannot be found out again: never leaves half a file.
        let new = path.with_extension("new");
        if std::fs::write(&new, out).is_ok() {
            let _ = std::fs::rename(new, path);
        }
    }

    /// These are the faces of somebody with this name, or nobody in particular if it
    /// is empty. A name that is there already gets them in addition.
    pub fn give(&mut self, faces: &[Id], name: &str) {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let hidden = self.take(faces);
        let same = |t: &Told| !name.is_empty() && t.name.to_lowercase() == name.to_lowercase();
        let i = self.all.iter().position(same).unwrap_or_else(|| {
            self.all.push(Told { name, faces: Vec::new(), hidden });
            self.all.len() - 1
        });
        let all = &mut self.all[i].faces;
        // Some of both, if they are too many.
        all.truncate(KEPT.max(faces.len().min(KEPT)) - faces.len().min(KEPT / 2));
        all.extend(faces.iter().take(KEPT - all.len().min(KEPT)));
        self.save();
    }

    /// Somebody with these faces, and maybe a name, is not to be shown, or again.
    pub fn hide(&mut self, faces: &[Id], name: &str, hidden: bool) {
        self.take(faces);
        // Under this name there may be some from other places.
        let same = |t: &&mut Told| !name.is_empty() && t.name == name;
        match self.all.iter_mut().find(same) {
            Some(t) => {
                t.hidden = hidden;
                t.faces.extend(faces.iter().take(KEPT - t.faces.len().min(KEPT)));
            }
            None => {
                let faces = faces.iter().take(KEPT).copied().collect();
                self.all.push(Told { name: name.to_owned(), faces, hidden });
            }
        }
        self.save();
    }

    /// Forgets whose faces these are. Returns whether they were hidden.
    fn take(&mut self, faces: &[Id]) -> bool {
        let new: HashSet<&Id> = faces.iter().collect();
        let mut hidden = false;
        for t in &mut self.all {
            let before = t.faces.len();
            t.faces.retain(|id| !new.contains(id));
            hidden |= t.hidden && t.faces.len() < before;
        }
        hidden
    }
}

// ---- Who is who ----

/// Whether every word is the beginning of one in the name.
pub fn is_called(name: &str, words: &str) -> bool {
    let (name, words) = (name.to_lowercase(), words.to_lowercase());
    let starts = |w: &str| name.split_whitespace().any(|n| n.starts_with(w));
    !name.is_empty() && !words.trim().is_empty() && words.split_whitespace().all(starts)
}

/// Somebody who is on several pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// One of the faces, by which they can be found again.
    pub id: Id,
    /// Empty if nobody has said it.
    pub name: String,
    /// Not to be shown with the others.
    pub hidden: bool,
    /// The best picture of them, and where on it.
    pub cover: PathBuf,
    pub at: Rect,
    pub files: Vec<PathBuf>,
    pub faces: Vec<Id>,
}

/// Everybody on these pictures: first those with a name, then those who are on the
/// most of them.
pub fn everybody(files: &[(u64, &Path)], faces: &Faces, names: &Names) -> Vec<Person> {
    let mut all: Vec<(Id, usize, &Met)> = Vec::new();
    let mut seen = HashSet::new();
    for (i, (key, _)) in files.iter().enumerate() {
        // Of copies with the same key, one is enough.
        if seen.insert(*key) {
            let some = faces.all.get(key).into_iter().flatten().enumerate();
            all.extend(some.map(|(n, f)| ((*key, n as u8), i, f)));
        }
    }
    let known: HashMap<Id, usize> = names
        .all
        .iter()
        .enumerate()
        .flat_map(|(n, t)| t.faces.iter().map(move |id| (*id, n)))
        .collect();
    let known: Vec<Option<usize>> = all.iter().map(|(id, ..)| known.get(id).copied()).collect();
    let some: Vec<(usize, &Met)> = all.iter().map(|(_, i, f)| (*i, *f)).collect();

    let mut people: Vec<Person> = Vec::new();
    for group in groups(&some, &known) {
        let told = group.iter().find_map(|i| known[*i]).map(|n| &names.all[n]);
        let mut on: Vec<usize> = group.iter().map(|i| all[*i].1).collect();
        on.dedup();
        if told.is_none() && on.len() < OFTEN {
            continue;
        }
        // The face that is the most like all the others, rather a large and clear one.
        let sum = sum_of(group.iter().map(|i| all[*i].2));
        let good = |i: &usize| {
            let f = all[*i].2;
            with_sum(f, &sum) / group.len() as f32
                + 0.6 * f.at.w.min(f.at.h).min(0.3)
                + 0.03 * f.clear.min(12.0)
        };
        let Some(best) = group.iter().copied().max_by(|a, b| good(a).total_cmp(&good(b))) else {
            continue;
        };
        people.push(Person {
            id: all[best].0,
            name: told.map(|t| t.name.clone()).unwrap_or_default(),
            hidden: told.is_some_and(|t| t.hidden),
            cover: files[all[best].1].1.to_owned(),
            at: all[best].2.at,
            files: on.into_iter().map(|i| files[i].1.to_owned()).collect(),
            faces: group.iter().map(|i| all[*i].0).collect(),
        });
    }
    people.sort_by(|a, b| {
        let (first, second) = (a.name.is_empty(), b.name.is_empty());
        first.cmp(&second).then(b.files.len().cmp(&a.files.len())).then(a.id.cmp(&b.id))
    });
    people
}

fn sum_of<'a>(faces: impl Iterator<Item = &'a Met>) -> [f32; WAY] {
    let mut sum = [0.0; WAY];
    for f in faces {
        sum.iter_mut().zip(&f.way).for_each(|(s, v)| *s += f32::from(*v) * f.scale);
    }
    sum
}

fn with_sum(f: &Met, sum: &[f32; WAY]) -> f32 {
    f.way.iter().zip(sum).map(|(v, s)| f32::from(*v) * s).sum::<f32>() * f.scale
}

/// Puts faces together that are of one person, in the order they are in. Each comes
/// with the number of its picture; nobody is on one twice, unless that was said.
/// `known` has the number of a name for some: these belong together, and never to
/// another name.
fn groups(faces: &[(usize, &Met)], known: &[Option<usize>]) -> Vec<Vec<usize>> {
    let near = |_: &(), i: usize| {
        let (on, face) = faces[i];
        if face.clear < USABLE {
            return Some(Vec::new());
        }
        let mut near: Vec<(f32, usize, usize)> = faces[i + 1..]
            .iter()
            .enumerate()
            .filter(|(_, (other, f))| {
                *other != on && f.clear >= USABLE && f.clear.max(face.clear) >= CLEAR
            })
            .map(|(k, (_, other))| (face.common(other), i, i + 1 + k))
            .filter(|(v, ..)| *v > SAME_MANY)
            .collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0));
        near.truncate(CLOSEST);
        Some(near)
    };
    let mut pairs: Vec<_> = share(faces.len(), || (), near).into_iter().flatten().collect();
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));

    struct Group {
        faces: Vec<usize>,
        sum: [f32; WAY],
        name: Option<usize>,
        /// The pictures they are on.
        on: HashSet<usize>,
        /// One of them can be seen well, or somebody has said who it is.
        clear: bool,
    }
    let one = |i: usize| Group {
        faces: vec![i],
        sum: sum_of(std::iter::once(faces[i].1)),
        name: known[i],
        on: HashSet::from([faces[i].0]),
        clear: known[i].is_some() || faces[i].1.clear >= CLEAR,
    };
    let mut all: Vec<Group> = (0..faces.len()).map(one).collect();
    let mut of: Vec<usize> = (0..faces.len()).collect();
    let join = |all: &mut Vec<Group>, of: &mut Vec<usize>, a: usize, b: usize| {
        let (into, from) = if all[a].faces.len() >= all[b].faces.len() { (a, b) } else { (b, a) };
        let moved = std::mem::take(&mut all[from].faces);
        moved.iter().for_each(|i| of[*i] = into);
        let sum = all[from].sum;
        let on = std::mem::take(&mut all[from].on);
        let clear = all[from].clear;
        let g = &mut all[into];
        g.name = g.name.or(known[moved[0]]).or(moved.iter().find_map(|i| known[*i]));
        g.faces.extend(moved);
        g.on.extend(on);
        g.clear |= clear;
        g.sum.iter_mut().zip(sum).for_each(|(s, v)| *s += v);
    };
    // What somebody has said is right.
    let mut first: HashMap<usize, usize> = HashMap::new();
    for (i, n) in known.iter().enumerate().filter_map(|(i, n)| Some((i, (*n)?))) {
        match first.get(&n) {
            Some(k) => {
                let into = of[*k];
                join(&mut all, &mut of, into, i);
            }
            None => drop(first.insert(n, i)),
        }
    }
    // The closest ones first. Groups that have grown may fit after all.
    for _ in 0..2 {
        for (_, i, k) in &pairs {
            let (a, b) = (of[*i], of[*k]);
            let names = (all[a].name, all[b].name);
            if a == b || matches!(names, (Some(a), Some(b)) if a != b) {
                continue;
            }
            if !all[a].on.is_disjoint(&all[b].on) {
                continue;
            }
            let count = (all[a].faces.len() * all[b].faces.len()) as f32;
            let common = all[a].sum.iter().zip(&all[b].sum).map(|(a, b)| a * b).sum::<f32>();
            let many = if all[a].clear && all[b].clear { (count - 1.0) / 8.0 } else { 0.0 };
            let least = SAME - (SAME - SAME_MANY) * many.min(1.0);
            if common / count >= least {
                join(&mut all, &mut of, a, b);
            }
        }
    }
    let mut all: Vec<Vec<usize>> = all.into_iter().map(|g| g.faces).collect();
    all.iter_mut().for_each(|g| {
        send_away(g, faces, known);
        g.sort_unstable();
    });
    all.retain(|g| !g.is_empty());
    all
}

/// Leaves out those who hardly fit in, one after the other. They came first, and the
/// others have changed what the group looks like.
fn send_away(group: &mut Vec<usize>, faces: &[(usize, &Met)], known: &[Option<usize>]) {
    let mut sum = sum_of(group.iter().map(|i| faces[*i].1));
    while group.len() > 1 {
        let others = group.len() as f32 - 1.0;
        let fits = |i: usize| (with_sum(faces[i].1, &sum) - 1.0) / others;
        let some = group.iter().enumerate().filter(|(_, i)| known[**i].is_none());
        let worst = some.map(|(n, i)| (fits(*i), n)).min_by(|a, b| a.0.total_cmp(&b.0));
        // With only a few of them, chance has more to say.
        let least = if group.len() > 4 { STAYS } else { 1.1 * STAYS };
        let Some((_, n)) = worst.filter(|w| w.0 < least) else { return };
        let gone = sum_of(std::iter::once(faces[group.swap_remove(n)].1));
        sum.iter_mut().zip(gone).for_each(|(s, v)| *s -= v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A direction of its own for each `who`, changed a little by `how`.
    fn face(who: u32, how: u32, by: f32) -> Met {
        let noise = |seed: u32, i: u32| {
            let v =
                (seed.wrapping_mul(7_919) ^ i.wrapping_mul(104_729)).wrapping_mul(2_654_435_761);
            (v >> 16) as f32 / 32_768.0 - 1.0
        };
        let way: Vec<f32> = (0..WAY as u32)
            .map(|i| 2.0 * (noise(who + 1, i) + by * noise(1000 + how, i)))
            .collect();
        Met::new(Rect::new(0.1, 0.1, 0.2, 0.2), &way).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mite-people-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn faces_of_one_person_come_together() {
        assert!(face(1, 1, 0.5).common(&face(1, 2, 0.5)) > 0.6);
        assert!(face(1, 1, 0.5).common(&face(2, 2, 0.5)) < 0.35);
        let mut faces = Faces::default();
        // The first is on six pictures, the second on three, the third on one.
        for n in 0..6u32 {
            let mut on = vec![face(1, n, 0.5)];
            on.extend((n < 3).then(|| face(2, 20 + n, 0.5)));
            on.extend((n == 5).then(|| face(3, 30, 0.5)));
            faces.add(n.into(), on);
        }
        let paths: Vec<PathBuf> = (0..6).map(|n| format!("{n}.jpg").into()).collect();
        let files: Vec<_> = paths.iter().enumerate().map(|(n, p)| (n as u64, &**p)).collect();
        let mut names = Names::default();
        let all = everybody(&files, &faces, &names);
        assert_eq!(all.iter().map(|p| p.files.len()).collect::<Vec<_>>(), [6, 3]);

        // Whoever has a name comes first, even with a single picture.
        names.give(&all[1].faces, "  Anna   B ");
        names.give(&[(5, 1)], "Carl");
        let all = everybody(&files, &faces, &names);
        let seen: Vec<_> = all.iter().map(|p| (&*p.name, p.files.len())).collect();
        assert_eq!(seen, [("Anna B", 3), ("Carl", 1), ("", 6)]);
        assert!(names.has("ann") && names.has("b anna") && !names.has("nna") && !names.has(" "));

        // The same name for others makes one person of them.
        names.give(&all[1].faces, "anna b");
        let all = everybody(&files, &faces, &names);
        let seen: Vec<_> = all.iter().map(|p| (&*p.name, p.files.len())).collect();
        assert_eq!(seen, [("Anna B", 4), ("", 6)]);
        names.give(&all[0].faces, "");
        assert!(names.all.is_empty());

        // Hidden ones stay together and keep their name, until they are shown again.
        names.give(&all[1].faces, "Dora");
        let all = everybody(&files, &faces, &names);
        names.hide(&all[0].faces, "Dora", true);
        let all = everybody(&files, &faces, &names);
        assert!(all[0].hidden && all[0].name == "Dora" && !names.has("dora"));
        names.hide(&all[0].faces, "Dora", false);
        assert!(names.has("dora") && !everybody(&files, &faces, &names)[0].hidden);
        names.give(&all[0].faces, "");
        // Without a name there is nothing else to remember.
        names.hide(&all[0].faces, "", true);
        assert!(names.all.len() == 1 && names.all[0].hidden);
        names.hide(&all[0].faces, "", false);
        assert!(names.all.is_empty());
        assert_eq!(faces.everybody(&names).len(), 2);
    }

    /// What cannot be seen well is like everything else that cannot.
    #[test]
    fn unclear_faces_are_left_out() {
        let unclear = |n: u32, clear: f32| Met { clear, ..face(4, n, 0.5) };
        let people = |all: &[f32]| {
            let mut faces = Faces::default();
            for (n, clear) in all.iter().enumerate() {
                faces.add(n as u64, vec![unclear(n as u32, *clear)]);
            }
            let all = faces.everybody(&Names::default());
            all.iter().map(|p| p.files.len()).collect::<Vec<_>>()
        };
        assert!(face(4, 1, 0.5).clear > CLEAR);
        assert!(people(&[7.0; 5]).is_empty(), "nothing can be told of these");
        assert!(people(&[8.0; 5]).is_empty(), "none of them is good enough to begin with");
        assert_eq!(people(&[10.0, 8.0, 8.0, 7.0]), [3]);
    }

    /// Somebody who has got into a group by chance does not stay there.
    #[test]
    fn strangers_are_sent_away() {
        let all: Vec<Met> = (0..6).map(|n| face(1, n, 0.4)).chain([face(2, 9, 0.4)]).collect();
        let faces: Vec<_> = all.iter().enumerate().collect();
        let mut group: Vec<usize> = (0..7).collect();
        send_away(&mut group, &faces, &[None; 7]);
        group.sort_unstable();
        assert_eq!(group, [0, 1, 2, 3, 4, 5]);
        let mut said = [None; 7];
        said[6] = Some(0);
        let mut group: Vec<usize> = (0..7).collect();
        send_away(&mut group, &faces, &said);
        assert_eq!(group.len(), 7, "somebody has said so");
    }

    #[test]
    fn faces_of_an_earlier_version_are_looked_at_again() {
        let dir = folder("old");
        let path = dir.join("people.bin");
        let record = |key: u64, count: u8| {
            let faces = vec![1; usize::from(count) * OLD_RECORD];
            [&key.to_le_bytes()[..], &[count], &faces].concat()
        };
        let old = [record(1, 0), record(2, 2), record(3, 1), record(4, 0), vec![9; 5]].concat();
        std::fs::write(Faces::old_place(&path), old).unwrap();
        let mut faces = Faces::open(Some(&path));
        assert!(!Faces::old_place(&path).exists());
        assert!(faces.has(1) && faces.has(4) && !faces.has(2) && !faces.has(3));
        assert!(faces.was_there(2) && faces.was_there(3) && !faces.was_there(1));
        faces.add(2, vec![face(1, 1, 0.2)]);
        assert!(!faces.was_there(2));
        drop(faces);
        let faces = Faces::open(Some(&path));
        assert!(faces.has(2) && !faces.was_there(2) && faces.was_there(3));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Needs `target/clip/lfw/pics`, `target/faces` and `target/clip/all-models`.
    #[test]
    #[ignore]
    fn real_people() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let wic = crate::decode::factory().unwrap();
        let finder = Network::finder().unwrap();
        let teller = Network::gentle(&Path::new("target/clip/all-models").join(FILE), 1).unwrap();
        let dir = std::fs::read_dir("target/clip/lfw/pics").unwrap();
        let mut paths: Vec<PathBuf> = dir.map(|e| e.unwrap().path()).collect();
        paths.sort();
        paths.push("target/faces/selfie.jpg".into());
        let (mut faces, begun) = (Faces::default(), std::time::Instant::now());
        for (n, path) in paths.iter().enumerate() {
            let p = crate::decode::without_lock(&wic, path, LOOKED_AT).unwrap();
            let met = meet(&finder, &teller, &p).unwrap();
            if n > 199 {
                println!("{} with {} faces", path.display(), met.len());
            }
            faces.add(n as u64, met);
        }
        println!("{:?} for {} pictures", begun.elapsed(), paths.len());
        let find = |part: &'static str| {
            let on = move |p: &&PathBuf| p.to_string_lossy().contains(part);
            paths.iter().enumerate().filter(move |(_, p)| on(p)).map(|(n, _)| n as u64)
        };
        for name in ["Colin_Powell", "Serena_Williams"] {
            let all: Vec<_> = find(name).map(|n| &faces.all[&n][0]).collect();
            println!("{name}: {:.2}", all[0].common(all[1]));
        }
        let files: Vec<_> = paths.iter().enumerate().map(|(n, p)| (n as u64, &**p)).collect();
        let begun = std::time::Instant::now();
        let all = everybody(&files, &faces, &Names::default());
        println!("{} people in {:?}", all.len(), begun.elapsed());
        for p in &all {
            let names: Vec<_> =
                p.files.iter().map(|f| f.file_stem().unwrap().to_string_lossy()).collect();
            println!("{}", names.join(" "));
        }
    }

    #[test]
    fn faces_and_names_are_kept() {
        let dir = folder("kept");
        let path = dir.join("people.bin");
        let mut faces = Faces::open(Some(&path));
        faces.add(7, vec![face(1, 1, 0.2), face(2, 1, 0.2)]);
        faces.add(8, Vec::new());
        drop(faces);
        // As if the program had been closed while writing.
        let mut data = std::fs::read(&path).unwrap();
        let whole = data.len();
        data.extend([1; 40]);
        std::fs::write(&path, data).unwrap();
        let faces = Faces::open(Some(&path));
        assert_eq!(faces.all[&7], [face(1, 1, 0.2), face(2, 1, 0.2)]);
        assert!(faces.has(8) && faces.all.len() == 2);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), whole as u64);

        let path = dir.join("people.txt");
        Names::open(Some(path.clone())).give(&[(7, 0), (0xabc, 1)], "Анна");
        let anna =
            Told { name: "Анна".to_owned(), faces: vec![(7, 0), (0xabc, 1)], hidden: false };
        assert_eq!(Names::open(Some(path.clone())).all, [anna]);
        Names::open(Some(path.clone())).hide(&[(9, 0)], "", true);
        let names = Names::open(Some(path));
        assert!(names.all.len() == 2 && !names.all[0].hidden && names.all[1].hidden);
        let _ = std::fs::remove_dir_all(dir);
    }
}
