//! Pictures that are nearly the same: several shots of one moment, or copies in
//! other sizes. What they show tells which of them could be; comparing them point by
//! point tells which of them are. Two screenshots of the same program show the
//! same, but are not to be mistaken for copies.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

use crate::decode::{self, Pixels};
use crate::folder::Entry;
use crate::loader::THUMBS;
use crate::meaning::{Shelf, WAY};
use crate::{shell, sizes};

/// How much two pictures have to have in common to be compared at all, from 0 to 1,
/// and to be nearly the same.
const SHOWN: f32 = 0.86;
const SAME: f32 = 0.90;
/// Two of which it is this clear that they show the same need not match as well: the
/// camera may have come a little closer.
const SURE: f32 = 0.945;
const SAME_SURE: f32 = 0.80;
/// With what is as clear as a drawing or a screenshot, small differences count.
const SAME_DRAWN: f32 = 0.996;
/// Nowhere may these differ by more, of 255: a line of text may be all there is.
const MOST_DRAWN: f32 = 5.0;
/// Side of what is compared, and how far one may be moved against the other.
const SIDE: usize = 32;
const MOVED: i32 = 2;
/// More pairs than these take too long; then only pictures of about the same time
/// are compared.
const PAIRS: usize = 600_000_000;

/// What is left of a picture to compare it with others.
pub struct Print {
    grey: Vec<f32>,
    aspect: f32,
    /// How clear its finest lines are.
    sharp: f32,
    /// Large areas of exactly one colour.
    drawn: bool,
    pixels: u64,
}

/// By the keys of the files. None for those that cannot be seen.
pub type Prints = HashMap<u64, Option<Print>>;

/// Lets several threads do `work` with the numbers up to `count`, each at one of
/// them. `begin` makes what a thread needs.
pub fn share<B, T: Send>(
    count: usize,
    begin: impl Fn() -> B + Sync,
    work: impl Fn(&B, usize) -> Option<T> + Sync,
) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(count).max(1);
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let one = |_| {
            scope.spawn(|| {
                // SAFETY: only changes this thread.
                let _ =
                    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
                let (mine, mut out) = (begin(), Vec::new());
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count {
                        return out;
                    }
                    out.extend(work(&mine, i));
                }
            })
        };
        let all: Vec<_> = (0..threads).map(one).collect();
        all.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
    })
}

fn common(a: (f32, &[u8; WAY]), b: (f32, &[u8; WAY])) -> f32 {
    let one = |(a, b): (&u8, &u8)| i32::from(*a as i8) * i32::from(*b as i8);
    a.1.iter().zip(b.1).map(one).sum::<i32>() as f32 * a.0 * b.0
}

impl Print {
    pub fn new(wic: &IWICImagingFactory, p: &Pixels, pixels: u64) -> Option<Self> {
        let side = SIDE as u32;
        let small = decode::resized(wic, &decode::source(wic, p).ok()?, (side, side)).ok()?;
        let one = |c: &[u8; 4]| {
            0.114 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.299 * f32::from(c[2])
        };
        let grey: Vec<f32> = small.data.as_chunks::<4>().0.iter().map(one).collect();
        let all: Vec<f32> = p.data.as_chunks::<4>().0.iter().map(one).collect();
        let (w, h) = (p.w as usize, p.h as usize);
        // Where a point differs from those around it.
        let (mut sum, mut flat, mut count) = (0.0, 0, 0);
        for y in 1..h.max(2) - 1 {
            for x in 1..w.max(2) - 1 {
                let i = y * w + x;
                let around = all[i - 1] + all[i + 1] + all[i - w] + all[i + w];
                let d = 4.0 * all[i] - around;
                sum += d * d;
                flat += usize::from(d == 0.0 && all[i] == all[i + 1]);
                count += 1;
            }
        }
        (count > 0).then(|| Self {
            grey,
            aspect: p.w as f32 / p.h as f32,
            sharp: sum / count as f32,
            drawn: flat * 5 > count,
            pixels,
        })
    }

    /// Whether both are the same but for size, light, or a small movement.
    fn is_like(&self, other: &Self, shown: f32) -> bool {
        if (self.aspect / other.aspect - 1.0).abs() > 0.08 {
            return false;
        }
        let first = self.match_at(other, 0, 0);
        if self.drawn || other.drawn {
            let far = self.grey.iter().zip(&other.grey).map(|(a, b)| (a - b).abs());
            return first >= SAME_DRAWN && far.fold(0.0, f32::max) <= MOST_DRAWN;
        }
        let least = if shown >= SURE { SAME_SURE } else { SAME };
        if first >= least {
            return true;
        }
        // Cannot become right by moving it.
        if first < 0.55 {
            return false;
        }
        let some = || (-MOVED..=MOVED).flat_map(|y| (-MOVED..=MOVED).map(move |x| (x, y)));
        some().any(|(x, y)| self.match_at(other, x, y) >= least)
    }

    /// From -1 to 1, however light or dark they are.
    fn match_at(&self, other: &Self, dx: i32, dy: i32) -> f32 {
        let n = SIDE as i32;
        let (mut a, mut b, mut aa, mut bb, mut ab, mut count) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0f32);
        for y in dy.max(0)..n + dy.min(0) {
            let (from, to) = (dx.max(0), n + dx.min(0));
            let row = |y: i32, x: i32, p: &'_ Self| ((y * n + x) as usize, p.grey.len());
            let (i, _) = row(y, from, self);
            let (j, _) = row(y - dy, from - dx, other);
            let wide = (to - from) as usize;
            for (u, v) in self.grey[i..i + wide].iter().zip(&other.grey[j..j + wide]) {
                a += u;
                b += v;
                aa += u * u;
                bb += v * v;
                ab += u * v;
            }
            count += wide as f32;
        }
        let spread = ((aa - a * a / count) * (bb - b * b / count)).sqrt();
        // Two that are of one colour are only alike if it is the same one.
        if spread < 2.0 * count {
            let far = ((a - b) / count).abs();
            return if far < 6.0 && (aa - a * a / count).max(bb - b * b / count) < 4.0 * count {
                1.0
            } else {
                0.0
            };
        }
        (ab - a * b / count) / spread
    }

    /// Whether one would rather keep this one.
    fn beats(&self, other: &Self, more_bytes: bool) -> bool {
        let clearly = |a: f64, b: f64, by: f64| a > b * by;
        let (a, b) = (self.pixels as f64, other.pixels as f64);
        if clearly(a, b, 1.1) || clearly(b, a, 1.1) {
            return a > b;
        }
        let (a, b) = (f64::from(self.sharp), f64::from(other.sharp));
        if clearly(a, b, 1.12) || clearly(b, a, 1.12) {
            return a > b;
        }
        more_bytes
    }
}

/// All pictures of which there are several that are nearly the same: the best one
/// of each first, then the others, the newest first.
pub fn sets(files: &[&Entry], shelf: &Shelf, prints: &mut Prints) -> Vec<Vec<usize>> {
    let mut files: Vec<(usize, &Entry, u64)> =
        files.iter().enumerate().map(|(i, e)| (i, *e, sizes::key(e))).collect();
    files.sort_by_key(|(_, e, _)| std::cmp::Reverse(e.modified));
    let known: Vec<_> = files.iter().filter_map(|f| Some((*f, shelf.numbers(f.2)?))).collect();
    let far = (PAIRS / known.len().max(1)).max(1);
    let near = share(
        known.len(),
        || (),
        |(), i| {
            let end = known.len().min(i + 1 + far);
            let like = |j: &usize| common(known[i].1, known[*j].1) >= SHOWN;
            let others: Vec<usize> = (i + 1..end).filter(like).collect();
            (!others.is_empty()).then_some((i, others))
        },
    );

    let mut wanted: Vec<usize> =
        near.iter().flat_map(|(i, o)| o.iter().chain([i])).copied().collect();
    wanted.sort_unstable();
    wanted.dedup();
    wanted.retain(|i| !prints.contains_key(&known[*i].0.2));
    let begin = || {
        // SAFETY: the thread keeps COM for its whole life. Thumbnails need this
        // kind of it.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        decode::factory().ok()
    };
    prints.extend(share(wanted.len(), begin, |wic, i| {
        let (_, e, key) = known[wanted[i]].0;
        let seen = shell::thumbnail(&e.path, THUMBS[0]);
        let print = seen.and_then(|p| Print::new(wic.as_ref()?, &p, sizes::pixels(e)));
        Some((key, print))
    }));

    let print = |i: usize| prints.get(&known[i].0.2)?.as_ref();
    let mut like: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, others) in share(
        near.len(),
        || (),
        |(), n| {
            let (i, others) = &near[n];
            let a = print(*i)?;
            let same = |j: &&usize| {
                let shown = common(known[*i].1, known[**j].1);
                print(**j).is_some_and(|b| a.is_like(b, shown))
            };
            let others: Vec<usize> = others.iter().filter(same).copied().collect();
            (!others.is_empty()).then_some((*i, others))
        },
    ) {
        for j in others {
            like.entry(i).or_default().push(j);
            like.entry(j).or_default().push(i);
        }
    }

    // Everything around the one with the most others, so that no chain of small
    // differences leads from one picture to a quite different one.
    let mut order: Vec<usize> = like.keys().copied().collect();
    order.sort_by_key(|i| (std::cmp::Reverse(like[i].len()), *i));
    let mut free = vec![true; known.len()];
    let mut sets: Vec<Vec<usize>> = Vec::new();
    for i in order {
        if !free[i] {
            continue;
        }
        let mut set: Vec<usize> = like[&i].iter().copied().filter(|j| free[*j]).collect();
        if set.is_empty() {
            continue;
        }
        set.push(i);
        set.iter().for_each(|j| free[*j] = false);
        set.sort_unstable();
        let best = set.iter().copied().reduce(|a, b| {
            let more = known[b].0.1.bytes > known[a].0.1.bytes;
            let better = print(b).zip(print(a)).is_some_and(|(b, a)| b.beats(a, more));
            if better { b } else { a }
        });
        set.sort_by_key(|j| (Some(*j) != best, *j));
        sets.push(set);
    }
    // The newest first, like everything else.
    sets.sort_by_key(|s| s.iter().min().copied());
    sets.into_iter().map(|s| s.into_iter().map(|i| known[i].0.0).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::COINIT_MULTITHREADED;

    fn hills(w: u32, h: u32, moved: f32, light: f32, seed: f32) -> Pixels {
        let one = |i: u32| {
            let (x, y) = ((i % w) as f32 / w as f32 + moved, (i / w) as f32 / h as f32);
            let hill = 0.5 + 0.2 * (x * 9.0 * seed).sin() + 0.08 * (x * 31.0 + seed).cos();
            let v = if y > hill { 60.0 + 50.0 * (x * 80.0).sin() } else { 160.0 + 60.0 * y };
            // The grain of a photo.
            let v = (v * light) as u8 + (i % 7 * (i % 3)) as u8;
            [v, v, v, 255]
        };
        Pixels { w, h, data: (0..w * h).flat_map(one).collect() }
    }

    #[test]
    fn copies_are_told_from_others() {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let wic = decode::factory().unwrap();
        let print = |p: Pixels, pixels| Print::new(&wic, &p, pixels).unwrap();
        let first = print(hills(256, 170, 0.0, 1.0, 1.0), 12_000_000);
        for (n, other) in [
            hills(256, 170, 0.03, 1.0, 1.0),
            hills(200, 133, 0.0, 1.0, 1.0),
            hills(256, 170, 0.0, 0.7, 1.0),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(first.is_like(&print(other, 1), 0.9), "{n}");
        }
        assert!(!first.is_like(&print(hills(256, 170, 0.0, 1.0, 1.9), 1), 0.99));
        assert!(!first.is_like(&print(hills(170, 256, 0.0, 1.0, 1.0), 1), 0.99), "upright");
        // More pixels, then the clearer one, then the larger file.
        let small = print(hills(256, 170, 0.0, 1.0, 1.0), 1_000_000);
        assert!(first.beats(&small, false) && !small.beats(&first, true));
        let dull = print(hills(256, 170, 0.0, 0.7, 1.0), 12_000_000);
        assert!(first.beats(&dull, false) && !dull.beats(&first, true));
        assert!(first.beats(&first, true) && !first.beats(&first, false));
    }
}
