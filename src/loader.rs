//! Background work. The UI thread never touches the disk or decodes anything:
//! it queues jobs here and gets a window message when results are ready.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::catalog::{self, Known, Listing, Query};
use crate::decode::{self, Decoded, Exif, Frame, Pixels};
use crate::folder::{self, Entry};
use crate::ocr;
use crate::shell;
use crate::sizes::{self, Sizes};

/// Posted to the window when `take` has something to return.
pub const WM_LOADED: u32 = WM_APP + 1;

/// Longer sides of thumbnails. Windows keeps the smallest one ready.
pub const THUMBS: [i32; 3] = [256, 512, 1024];
/// GIFs that are decoded for the gallery at the same time.
pub const MOVING_THREADS: usize = 2;
/// Files whose proportions are found out before a gallery appears.
const MEASURED_FIRST: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Job {
    /// Decode for display, no larger than the screen.
    Preview(PathBuf),
    /// Decode at full resolution.
    Full(PathBuf),
    /// Decode for the clipboard, with this many extra quarter turns.
    Copy(PathBuf, u8),
    Exif(PathBuf),
    Ocr(PathBuf, u8),
    /// List the folder this file is in.
    Folder(PathBuf),
    /// List the folders inside this one.
    Inside(PathBuf),
    /// List what a gallery shows.
    Gallery(Query),
    /// Find out the proportions of these files, for the list with this number.
    Sizes(u64, Vec<(usize, Entry)>),
    /// With the length of its longer side.
    Thumb(PathBuf, i32),
    /// The frames of a GIF, no longer than this.
    Moving(PathBuf, i32),
}

pub enum Done {
    Image {
        path: PathBuf,
        full: bool,
        result: Result<Decoded, String>,
    },
    Copy(PathBuf, u8, Option<Pixels>),
    Exif(PathBuf, Exif),
    Ocr(PathBuf, u8, Result<Vec<ocr::Line>, String>),
    Folder(PathBuf, Vec<Entry>),
    Inside(PathBuf, Vec<PathBuf>),
    Gallery {
        query: Query,
        known: Known,
        list: Listing,
        aspects: Vec<f32>,
    },
    Sizes(u64, Vec<(usize, f32)>),
    /// Videos come with their length in seconds.
    Thumb {
        path: PathBuf,
        side: i32,
        pixels: Option<Pixels>,
        length: Option<f64>,
    },
    /// None if it does not move.
    Moving(PathBuf, i32, Vec<Frame>),
}

#[derive(Default)]
struct Queue {
    jobs: Mutex<VecDeque<Job>>,
    ready: Condvar,
}

impl Queue {
    fn next(&self) -> Job {
        let mut jobs = self.jobs.lock().unwrap();
        loop {
            match jobs.pop_front() {
                Some(j) => return j,
                None => jobs = self.ready.wait(jobs).unwrap(),
            }
        }
    }
}

struct Shared {
    work: Queue,
    thumbs: Queue,
    moving: Queue,
    /// Work nobody is waiting for.
    slow: Queue,
    sizes: Mutex<Option<Sizes>>,
    done: Mutex<Vec<Done>>,
    hwnd: AtomicIsize,
    screen: (u32, u32),
}

impl Shared {
    fn queue(&self, job: &Job) -> &Queue {
        match job {
            Job::Thumb(..) => &self.thumbs,
            Job::Moving(..) => &self.moving,
            Job::Sizes(..) => &self.slow,
            _ => &self.work,
        }
    }

    fn finish(&self, done: Done) {
        self.done.lock().unwrap().push(done);
        let hwnd = self.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            // SAFETY: posting to a window that is gone fails harmlessly.
            let _ = unsafe { PostMessageW(Some(HWND(hwnd as _)), WM_LOADED, WPARAM(0), LPARAM(0)) };
        }
    }
}

#[derive(Clone)]
pub struct Loader(Arc<Shared>);

impl Loader {
    /// `screen` is the size previews are decoded for.
    pub fn new(screen: (u32, u32)) -> Self {
        let s = Arc::new(Shared {
            work: Queue::default(),
            thumbs: Queue::default(),
            moving: Queue::default(),
            slow: Queue::default(),
            sizes: Mutex::default(),
            done: Mutex::default(),
            hwnd: AtomicIsize::new(0),
            screen,
        });
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        for _ in 0..(cores / 2).clamp(2, 4) {
            let s = s.clone();
            std::thread::spawn(move || {
                // SAFETY: the thread keeps COM for its whole life.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let Ok(wic) = decode::factory() else { return };
                loop {
                    let done = run(&wic, s.work.next(), &s);
                    s.finish(done);
                }
            });
        }
        for _ in 0..(cores / 2).clamp(1, 3) {
            let s = s.clone();
            std::thread::spawn(move || {
                // Shell thumbnail providers expect a single-threaded apartment.
                // SAFETY: as above.
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                loop {
                    if let Job::Thumb(path, side) = s.thumbs.next() {
                        let pixels = shell::thumbnail(&path, side);
                        // Only asked for once.
                        let first = side == THUMBS[0] && folder::is_video(&path);
                        let length = if first { shell::duration(&path) } else { None };
                        s.finish(Done::Thumb { path, side, pixels, length });
                    }
                }
            });
        }
        for _ in 0..MOVING_THREADS {
            let s = s.clone();
            std::thread::spawn(move || {
                // SAFETY: as above.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let Ok(wic) = decode::factory() else { return };
                loop {
                    let done = run(&wic, s.moving.next(), &s);
                    s.finish(done);
                }
            });
        }
        let t = s.clone();
        std::thread::spawn(move || {
            loop {
                if let Job::Sizes(list, files) = t.slow.next() {
                    let found = measure(&t, &files);
                    t.finish(Done::Sizes(list, found));
                }
            }
        });
        Self(s)
    }

    /// From now on results are announced to this window.
    pub fn attach(&self, hwnd: HWND) {
        self.0.hwnd.store(hwnd.0 as isize, Ordering::Release);
    }

    pub fn take(&self) -> Vec<Done> {
        std::mem::take(&mut *self.0.done.lock().unwrap())
    }

    /// Runs before everything that is waiting.
    pub fn urgent(&self, job: Job) {
        self.push(job, true);
    }

    /// Runs when nothing more important is left.
    pub fn later(&self, job: Job) {
        self.push(job, false);
    }

    fn push(&self, job: Job, front: bool) {
        let q = self.0.queue(&job);
        let mut jobs = q.jobs.lock().unwrap();
        // Asking again for a waiting job only changes its place in the queue.
        if let Some(i) = jobs.iter().position(|j| *j == job) {
            if !front {
                return;
            }
            jobs.remove(i);
        }
        if front {
            jobs.push_front(job)
        } else {
            jobs.push_back(job)
        }
        q.ready.notify_one();
    }

    pub fn is_waiting(&self, job: &Job) -> bool {
        self.0.queue(job).jobs.lock().unwrap().contains(job)
    }

    /// Drops waiting picture and thumbnail jobs nobody needs any more; returns them.
    pub fn cancel(&self, keep: impl Fn(&Path) -> bool) -> Vec<Job> {
        let mut dropped = Vec::new();
        for q in [&self.0.work, &self.0.thumbs, &self.0.moving] {
            q.jobs.lock().unwrap().retain(|j| {
                let stay = match j {
                    Job::Preview(p)
                    | Job::Full(p)
                    | Job::Thumb(p, _)
                    | Job::Moving(p, _)
                    | Job::Exif(p) => keep(p),
                    Job::Sizes(..)
                    | Job::Copy(..)
                    | Job::Ocr(..)
                    | Job::Folder(_)
                    | Job::Inside(_)
                    | Job::Gallery(_) => true,
                };
                if !stay {
                    dropped.push(j.clone());
                }
                stay
            });
        }
        dropped
    }

    /// Drops all waiting questions for proportions.
    pub fn forget_sizes(&self) {
        self.0.slow.jobs.lock().unwrap().clear();
    }
}

fn run(wic: &IWICImagingFactory, job: Job, shared: &Shared) -> Done {
    match job {
        Job::Preview(path) => {
            let result = decode::decode(wic, &path, Some(shared.screen));
            Done::Image { path, full: false, result }
        }
        Job::Full(path) => {
            let result = decode::decode(wic, &path, None);
            Done::Image { path, full: true, result }
        }
        Job::Copy(path, turns) => {
            let pixels = upright(wic, &path, turns, None).ok();
            Done::Copy(path, turns, pixels)
        }
        Job::Exif(path) => {
            let exif = decode::exif(wic, &path);
            Done::Exif(path, exif)
        }
        Job::Ocr(path, turns) => {
            let limit = ocr::max_side();
            let lines =
                upright(wic, &path, turns, Some((limit, limit))).and_then(|p| ocr::read(&p));
            Done::Ocr(path, turns, lines)
        }
        Job::Folder(file) => {
            let list = file.parent().map(folder::list).unwrap_or_default();
            Done::Folder(file, list)
        }
        Job::Inside(dir) => {
            let folders = folder::subfolders(&dir);
            Done::Inside(dir, folders)
        }
        Job::Gallery(query) => {
            let known = match &query.known {
                Some(k) => k.clone(),
                None => Known(Arc::new(catalog::find(&query.place))),
            };
            let list = catalog::arrange(&known.0, &query.how);
            let mut sizes = shared.sizes.lock().unwrap();
            let sizes = sizes.get_or_insert_with(Sizes::load);
            let mut aspects: Vec<f32> = list.files.iter().map(|e| sizes.get(e)).collect();
            let mut new = Vec::new();
            for (e, a) in list.files.iter().zip(&mut aspects).take(MEASURED_FIRST) {
                if *a == sizes::UNKNOWN {
                    *a = sizes::aspect(e);
                    new.push((e, *a));
                }
            }
            sizes.add(&new);
            Done::Gallery { query, known, list, aspects }
        }
        Job::Moving(path, side) => {
            // Not worth a download.
            let frames = (!Entry::new(path.clone()).is_in_cloud())
                .then(|| decode::small_animation(wic, &path, side as u32))
                .flatten();
            Done::Moving(path, side, frames.unwrap_or_default())
        }
        // These have threads of their own.
        Job::Sizes(list, files) => Done::Sizes(list, measure(shared, &files)),
        Job::Thumb(path, side) => Done::Thumb { path, side, pixels: None, length: None },
    }
}

fn measure(shared: &Shared, files: &[(usize, Entry)]) -> Vec<(usize, f32)> {
    let found: Vec<_> = files.iter().map(|(i, e)| (*i, sizes::aspect(e))).collect();
    let new: Vec<_> = files.iter().map(|(_, e)| e).zip(found.iter().map(|f| f.1)).collect();
    shared.sizes.lock().unwrap().get_or_insert_with(Sizes::load).add(&new);
    found
}

fn upright(
    wic: &IWICImagingFactory,
    path: &Path,
    turns: u8,
    bound: Option<(u32, u32)>,
) -> Result<Pixels, String> {
    let mut d = decode::decode(wic, path, bound)?;
    let pixels = if d.frames.is_empty() { d.pixels } else { d.frames.swap_remove(0).pixels };
    Ok(pixels.oriented(d.orientation.rotated(turns)))
}
