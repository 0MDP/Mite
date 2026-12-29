//! Background work. The UI thread never touches the disk or decodes anything:
//! it queues jobs here and gets a window message when results are ready.

use std::collections::{HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::cast::{self, Caster, Device, News};
use crate::catalog::{self, Found, Hits, Known, Listing, Only, Place, Query, SMALL};
use crate::codes::{self, Code};
use crate::decode::{self, Decoded, Exif, Frame, Orientation, Pixels};
use crate::export::{self, Plan, Ready, Sample};
use crate::fetch::{self, Brain, Progress};
use crate::folder::{self, Entry};
use crate::loudness;
use crate::map::source::{Got, Tiles};
use crate::meaning::Pace;
use crate::people;
use crate::places::Places;
use crate::printing;
use crate::remembered;
use crate::rescue::{self, Rescued};
use crate::search::{self, Engine};
use crate::seeker::{self, Scan, Seeker, Senses, Sight};
use crate::shell;
use crate::sizes::{self, Sizes};
use crate::studio::{Made, Studio};
use crate::update;

/// Posted to the window when `take` has something to return.
pub const WM_LOADED: u32 = WM_APP + 1;

/// Longer side of thumbnails in a gallery of tiny pictures, which are many.
pub const TINY: i32 = 96;
/// Longer sides of all others. Windows keeps the smallest one ready.
pub const THUMBS: [i32; 3] = [256, 512, 1024];
/// GIFs that are decoded for the gallery at the same time.
pub const MOVING_THREADS: usize = 2;
/// Files whose proportions are found out before a gallery appears.
const MEASURED_FIRST: usize = 120;
/// The same on either side of a file that is opened, for the filmstrip.
const MEASURED_BESIDE: usize = 25;

/// Longer side of a picture that is searched for codes.
const CODES_SIDE: u32 = 2000;
/// Side of a face in the list of people.
const PORTRAIT: u32 = 190;

/// A frame of a video, taken at this moment. The number tells it from others.
#[derive(Clone)]
pub struct Shot(pub u64, pub Arc<Pixels>);

impl PartialEq for Shot {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl Eq for Shot {}
impl std::hash::Hash for Shot {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}
impl std::fmt::Debug for Shot {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Shot({})", self.0)
    }
}

/// Something to be searched for on the web.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    File(PathBuf),
    Frame(Shot),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Job {
    /// Decode for display, no larger than the screen.
    Preview(PathBuf),
    /// Decode at full resolution.
    Full(PathBuf),
    /// Decode for the clipboard, with this many extra quarter turns.
    Copy(PathBuf, u8),
    /// The same with what was drawn on it.
    CopyDrawn(Plan),
    Exif(PathBuf),
    /// Write a picture into memory, from pixels that may be there already.
    /// The last one is the longer side of what is to be shown.
    Encode(Plan, Option<Ready>, u32),
    /// Get what is left out of a damaged picture.
    Rescue(PathBuf),
    Codes(PathBuf, u8),
    /// Of a site a code leads to.
    SiteIcon(String),
    /// How loud a video is.
    Loudness(PathBuf),
    /// A face, and where on a picture it is; see [`people::corner`].
    Portrait(people::Id, PathBuf, [i32; 4]),
    /// These faces are of somebody with this name.
    Name(Vec<people::Id>, String),
    /// These faces, and maybe their name, are to be hidden, or shown again.
    HidePerson(Vec<people::Id>, String, bool),
    /// Who is on a picture.
    Who(PathBuf),
    /// Get a search for this picture ready, turned this often.
    Find(Engine, Subject, u8),
    /// List the folder this file is in.
    Folder(PathBuf),
    /// List the folders inside this one.
    Inside(PathBuf),
    /// How many of the pictures are icons.
    Small(Query),
    /// List what a gallery shows.
    Gallery(Query),
    /// The same from what was found the last time, if that is known.
    Remembered(Query),
    /// Keep what was found for the next time.
    Remember(Known),
    /// Find out what can be seen and read on all pictures of a gallery.
    /// Not if there are this many new ones.
    Look(Query, Pace, usize),
    /// Do not go on with that.
    StopLooking,
    /// Get ready to find pictures by that.
    WarmWords(Senses),
    /// Delete what was found out with a network, and maybe the network itself.
    ForgetLooks(Brain, bool),
    /// Find out the proportions of these files, for the list with this number.
    Sizes(u64, Vec<(usize, Entry)>),
    /// With the length of its longer side.
    Thumb(PathBuf, i32),
    /// The frames of a GIF, no longer than this.
    Moving(PathBuf, i32),
    /// Get ready for thumbnails.
    WarmUp,
}

pub enum Done {
    Image {
        path: PathBuf,
        full: bool,
        result: Result<Decoded, String>,
    },
    Copy(PathBuf, u8, Option<Pixels>),
    CopyDrawn(Plan, Option<Pixels>),
    Exif(PathBuf, Exif),
    Encode(Plan, Result<Sample, String>),
    Rescue(PathBuf, Option<Rescued>),
    Codes(PathBuf, u8, Vec<Code>),
    SiteIcon(String, Option<Pixels>),
    /// In LUFS.
    Loudness(PathBuf, f32),
    Portrait(Box<Job>, Option<Pixels>),
    Named,
    /// Without an answer if somebody else is wanted by now.
    Who(PathBuf, Option<Vec<Sight>>),
    /// With the address of the page that begins the search.
    Find(Box<Job>, Result<String, String>),
    /// Something files can be shown on, and that there will be no more.
    Device(Device),
    Looked,
    /// From the connection with this number.
    Cast(u64, News),
    Printing(printing::News),
    /// With the proportions of the files.
    Folder(PathBuf, Vec<Entry>, Vec<f32>),
    Inside(PathBuf, Vec<PathBuf>),
    Small(Query, usize),
    Gallery {
        query: Query,
        known: Known,
        list: Box<Listing>,
        aspects: Vec<f32>,
        /// This is what was found the last time.
        old: bool,
    },
    Sizes(u64, Vec<(usize, f32)>),
    /// How many pictures have not been looked at yet, and how many there are.
    Seen(Scan),
    /// Videos come with their length in seconds.
    Thumb {
        path: PathBuf,
        side: i32,
        pixels: Option<Pixels>,
        /// How bright it is along its edges, 0 to 1.
        edge: f32,
        length: Option<f64>,
    },
    /// None if it does not move.
    Moving(PathBuf, i32, Vec<Frame>),
    /// For the editor.
    Studio(Made),
    /// A piece of the map.
    Tile(Got),
    Fetch(Brain, Progress),
    Update(update::News),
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

    /// The next one, if it comes in time.
    fn within(&self, time: Duration) -> Option<Job> {
        let jobs = self.jobs.lock().unwrap();
        let (mut jobs, _) =
            self.ready.wait_timeout_while(jobs, time, |jobs| jobs.is_empty()).unwrap();
        jobs.pop_front()
    }

    fn is_empty(&self) -> bool {
        self.jobs.lock().unwrap().is_empty()
    }
}

struct Shared {
    work: Queue,
    thumbs: Queue,
    moving: Queue,
    /// Work nobody is waiting for.
    slow: Queue,
    sound: Queue,
    /// What has to do with what pictures show.
    looks: Queue,
    sizes: Mutex<Option<Sizes>>,
    /// The longer sides of pictures, in pixels.
    sides: Mutex<Option<Sizes>>,
    places: Mutex<Option<Places>>,
    /// Started when a picture is edited for the first time.
    studio: OnceLock<Studio>,
    done: Mutex<Vec<Done>>,
    hwnd: AtomicIsize,
    /// The window has been told about what is in `done`.
    told: AtomicBool,
    screen: (u32, u32),
}

impl Shared {
    fn queue(&self, job: &Job) -> &Queue {
        match job {
            Job::Thumb(..) | Job::WarmUp => &self.thumbs,
            Job::Moving(..) => &self.moving,
            Job::Sizes(..) | Job::Remember(_) => &self.slow,
            Job::Loudness(_) => &self.sound,
            Job::Gallery(query) => match query.only {
                Only::Everything if !query.by.any() => &self.work,
                Only::Map | Only::Around(_) => &self.work,
                _ => &self.looks,
            },
            Job::Look(..)
            | Job::StopLooking
            | Job::Name(..)
            | Job::HidePerson(..)
            | Job::Who(_) => &self.looks,
            Job::WarmWords(_) | Job::ForgetLooks(..) => &self.looks,
            _ => &self.work,
        }
    }

    fn push(&self, job: Job, front: bool) {
        let q = self.queue(&job);
        let mut jobs = q.jobs.lock().unwrap();
        // Asking again for a waiting job only changes its place in the queue.
        // Thumbnails come by the thousand, and never twice.
        let single = matches!(job, Job::Thumb(..)) && !front;
        let waiting = if single { None } else { jobs.iter().position(|j| *j == job) };
        if let Some(i) = waiting {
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

    fn finish(&self, done: Done) {
        self.done.lock().unwrap().push(done);
        let hwnd = self.hwnd.load(Ordering::Acquire);
        // One message is enough for all there is. Windows delivers these before
        // everything else, so that many would hold up the mouse and drawing.
        if hwnd != 0 && !self.told.swap(true, Ordering::AcqRel) {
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
            sound: Queue::default(),
            looks: Queue::default(),
            sizes: Mutex::default(),
            sides: Mutex::default(),
            places: Mutex::default(),
            studio: OnceLock::new(),
            done: Mutex::default(),
            hwnd: AtomicIsize::new(0),
            told: AtomicBool::new(false),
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
                    if let Some(done) = run(&wic, s.work.next(), &s) {
                        s.finish(done);
                    }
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
                    let job = s.thumbs.next();
                    if let Job::WarmUp = job {
                        shell::prepare_thumbnails();
                    } else if let Job::Thumb(path, side) = job {
                        let pixels = shell::thumbnail(&path, side);
                        // Only asked for once.
                        let first = side <= THUMBS[0] && folder::is_video(&path);
                        let length = if first { shell::duration(&path) } else { None };
                        let edge = pixels.as_ref().map_or(0.0, |p| p.edge_brightness());
                        s.finish(Done::Thumb { path, side, pixels, edge, length });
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
                    if let Some(done) = run(&wic, s.moving.next(), &s) {
                        s.finish(done);
                    }
                }
            });
        }
        let t = s.clone();
        std::thread::spawn(move || {
            loop {
                match t.slow.next() {
                    Job::Sizes(list, files) => {
                        let found = measure(&t, &files);
                        t.finish(Done::Sizes(list, found));
                    }
                    Job::Remember(known) => remembered::save(&known.0),
                    _ => {}
                }
            }
        });
        let t = s.clone();
        std::thread::spawn(move || {
            // SAFETY: as above.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let mut known = None;
            loop {
                if let Job::Loudness(path) = t.sound.next() {
                    let known = known.get_or_insert_with(|| Sizes::open("loudness.bin"));
                    let entry = Entry::read(path.clone());
                    let mut loud = known.get(&entry);
                    if loud == sizes::UNKNOWN {
                        loud = loudness::measure(&path).unwrap_or(loudness::SILENT);
                        known.add(&[(&entry, loud)]);
                    }
                    t.finish(Done::Loudness(path, loud));
                }
            }
        });
        let t = s.clone();
        std::thread::spawn(move || seek(&t));
        Self(s)
    }

    /// Loads what thumbnails need before the first one is asked for.
    pub fn warm_up(&self) {
        self.urgent(Job::WarmUp);
    }

    /// From now on results are announced to this window.
    pub fn attach(&self, hwnd: HWND) {
        self.0.hwnd.store(hwnd.0 as isize, Ordering::Release);
    }

    pub fn take(&self) -> Vec<Done> {
        self.0.told.store(false, Ordering::Release);
        std::mem::take(&mut *self.0.done.lock().unwrap())
    }

    /// Runs before everything that is waiting.
    pub fn urgent(&self, job: Job) {
        self.0.push(job, true);
    }

    /// Runs when nothing more important is left.
    pub fn later(&self, job: Job) {
        self.0.push(job, false);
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
                    | Job::Codes(p, _)
                    | Job::Exif(p) => keep(p),
                    Job::Sizes(..)
                    | Job::Copy(..)
                    | Job::CopyDrawn(_)
                    | Job::Encode(..)
                    | Job::Rescue(_)
                    | Job::SiteIcon(_)
                    | Job::Portrait(..)
                    | Job::Name(..)
                    | Job::HidePerson(..)
                    | Job::Who(_)
                    | Job::Loudness(_)
                    | Job::Find(..)
                    | Job::Folder(_)
                    | Job::Inside(_)
                    | Job::Small(_)
                    | Job::Gallery(_)
                    | Job::Remembered(_)
                    | Job::Remember(_)
                    | Job::Look(..)
                    | Job::StopLooking
                    | Job::WarmWords(_)
                    | Job::ForgetLooks(..)
                    | Job::WarmUp => true,
                };
                if !stay {
                    dropped.push(j.clone());
                }
                stay
            });
        }
        dropped
    }

    /// Looks for devices files can be shown on, for a few seconds.
    pub fn look_for_devices(&self) {
        let s = self.0.clone();
        std::thread::spawn(move || {
            // SAFETY: the thread keeps COM for its whole life.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            cast::look(|device| s.finish(Done::Device(device)));
            s.finish(Done::Looked);
        });
    }

    /// Asks the printers something, or prints. Some of them take their time.
    pub fn printing(&self, task: printing::Task) {
        let s = self.0.clone();
        std::thread::spawn(move || {
            // SAFETY: the thread keeps COM for its whole life.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            s.finish(Done::Printing(printing::run(task)));
        });
    }

    /// Connects to one of them. Its news come with this number.
    pub fn caster(&self, device: Device, number: u64) -> Caster {
        let s = self.0.clone();
        Caster::new(device, move |news| s.finish(Done::Cast(number, news)))
    }

    /// Where pictures are edited.
    pub fn studio(&self) -> Studio {
        let start = || {
            // Not the other way round as well: that would keep both for ever.
            let s = Arc::downgrade(&self.0);
            Studio::new(move |made| {
                if let Some(s) = s.upgrade() {
                    s.finish(Done::Studio(made));
                }
            })
        };
        self.0.studio.get_or_init(start).clone()
    }

    /// Where the map comes from.
    pub fn tiles(&self) -> Tiles {
        let s = Arc::downgrade(&self.0);
        Tiles::new(move |got| {
            if let Some(s) = s.upgrade() {
                s.finish(Done::Tile(got));
            }
        })
    }

    /// Only what was read with this number is still of interest.
    pub fn want_reading(&self, number: u64) {
        if let Some(studio) = self.0.studio.get() {
            studio.want(number);
        }
    }

    /// Downloads a network, unless it is told to stop.
    pub fn fetch(&self, brain: Brain, stop: Arc<AtomicBool>) {
        let s = self.0.clone();
        std::thread::spawn(move || {
            let tell = |progress| s.finish(Done::Fetch(brain, progress));
            match fetch::folder() {
                Some(dir) => drop(fetch::fetch(&brain.sources(), &dir, &stop, &tell)),
                None => tell(Progress::Failed),
            }
        });
    }

    /// Asks GitHub for a newer version of this program.
    pub fn ask_for_update(&self) {
        if cfg!(test) {
            return;
        }
        let s = self.0.clone();
        std::thread::spawn(move || {
            crate::setup::tidy();
            s.finish(Done::Update(update::News::Asked(update::ask())));
        });
    }

    /// Puts it in the place of this one.
    pub fn update(&self, found: update::Found, icons: bool, stop: Arc<AtomicBool>) {
        if cfg!(test) {
            return;
        }
        let s = self.0.clone();
        std::thread::spawn(move || {
            update::replace(&found, icons, &stop, &|news| s.finish(Done::Update(news)));
        });
    }

    /// Drops all videos that wait to be listened to.
    pub fn forget_loudness(&self) -> Vec<Job> {
        self.0.sound.jobs.lock().unwrap().drain(..).collect()
    }

    /// Drops all waiting questions for proportions.
    pub fn forget_sizes(&self) {
        self.0.slow.jobs.lock().unwrap().retain(|j| !matches!(j, Job::Sizes(..)));
    }
}

fn run(wic: &IWICImagingFactory, job: Job, shared: &Shared) -> Option<Done> {
    Some(match job {
        Job::Preview(path) => {
            let result = decode::decode(wic, &path, Some(shared.screen));
            Done::Image { path, full: false, result }
        }
        // Has a thread of its own.
        Job::Loudness(_) => return None,
        Job::Full(path) => {
            let result = decode::decode(wic, &path, None);
            Done::Image { path, full: true, result }
        }
        Job::Copy(path, turns) => {
            let pixels = upright(wic, &path, turns, None).ok();
            Done::Copy(path, turns, pixels)
        }
        Job::CopyDrawn(plan) => {
            let pixels = export::flat(wic, &plan).ok();
            Done::CopyDrawn(plan, pixels)
        }
        Job::Exif(path) => {
            let exif = decode::exif(wic, &path);
            Done::Exif(path, exif)
        }
        Job::Encode(plan, ready, shown) => {
            let sample = export::encode(wic, &plan, ready, shown);
            Done::Encode(plan, sample)
        }
        Job::Rescue(path) => {
            let found = rescue::rescue(wic, &path);
            Done::Rescue(path, found)
        }
        Job::Codes(path, turns) => {
            // Nobody asked for this: it must not be in the way of anything.
            let turned = Orientation::default().rotated(turns);
            let picture = decode::without_lock(wic, &path, CODES_SIDE);
            let found = picture.map(|p| codes::find(&p.oriented(turned)));
            Done::Codes(path, turns, found.unwrap_or_default())
        }
        Job::SiteIcon(host) => {
            let data = codes::icon_address(&host).and_then(|url| fetch::small(&url, 400 << 10));
            let icon = data.and_then(|d| decode::from_memory(wic, &d, 48).ok()).map(|i| i.0);
            Done::SiteIcon(host, icon)
        }
        Job::Portrait(id, path, at) => {
            let face = people::portrait(wic, &path, at, PORTRAIT);
            Done::Portrait(Job::Portrait(id, path, at).into(), face)
        }
        Job::Find(engine, subject, turns) => {
            let picture = match &subject {
                Subject::File(path) => upright(wic, path, turns, Some(shared.screen)),
                Subject::Frame(shot) => {
                    Ok(shot.1.as_ref().clone().oriented(Orientation::default().rotated(turns)))
                }
            };
            let page = picture.and_then(|p| search::prepare(wic, engine, &p));
            Done::Find(Job::Find(engine, subject, turns).into(), page)
        }
        Job::Folder(file) => {
            let list = file.parent().map(folder::list).unwrap_or_default();
            let at = list.iter().position(|e| e.path == file).unwrap_or(0);
            let near = at.saturating_sub(MEASURED_BESIDE)..at + MEASURED_BESIDE;
            let aspects = proportions(shared, &list, near);
            Done::Folder(file, list, aspects)
        }
        Job::Inside(dir) => {
            let folders = folder::subfolders(&dir).into_iter().map(|e| e.path).collect();
            Done::Inside(dir, folders)
        }
        Job::Small(query) => {
            let known = known(shared, &query);
            let count = small(shared, &query, &known.0).len();
            Done::Small(query, count)
        }
        Job::Gallery(query) => {
            let known = known(shared, &query);
            gallery(shared, query, known, Hits::default(), false)
        }
        Job::Remembered(query) => {
            let known = Known(Arc::new(remembered::load()?));
            gallery(shared, query, known, Hits::default(), true)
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
        Job::Thumb(path, side) => Done::Thumb { path, side, pixels: None, edge: 0.0, length: None },
        Job::Remember(_) | Job::WarmUp => return None,
        Job::Look(..)
        | Job::StopLooking
        | Job::Name(..)
        | Job::HidePerson(..)
        | Job::Who(_)
        | Job::WarmWords(_)
        | Job::ForgetLooks(..) => return None,
    })
}

/// Has pictures looked at whenever there is nothing else to do, and searches them.
fn seek(shared: &Shared) {
    // SAFETY: the thread keeps COM for its whole life.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut seeker = Seeker::default();
    let mut told = Instant::now();
    let tell = |seeker: &Seeker| shared.finish(Done::Seen(seeker.scan()));
    loop {
        let idle = seeker.scan().left == 0;
        match shared.looks.within(if idle { seeker::REST } else { Duration::ZERO }) {
            Some(Job::Gallery(query)) => {
                let known = known(shared, &query);
                let hits = seeker.hits(&query, &known.0);
                shared.finish(gallery(shared, query, known, hits, false));
            }
            Some(Job::Look(query, pace, limit)) => {
                let known = known(shared, &query);
                seeker.look_at(&query, &known.0, pace, limit);
                tell(&seeker);
            }
            Some(Job::StopLooking) => {
                seeker.stop();
                tell(&seeker);
            }
            Some(Job::WarmWords(by)) => seeker.warm_up(by),
            Some(Job::Name(faces, name)) => {
                seeker.name(&faces, &name);
                shared.finish(Done::Named);
            }
            Some(Job::HidePerson(faces, name, hidden)) => {
                seeker.hide(&faces, &name, hidden);
                shared.finish(Done::Named);
            }
            Some(Job::Who(path)) => {
                let newer = |j: &Job| matches!(j, Job::Who(_));
                let late = shared.looks.jobs.lock().unwrap().iter().any(newer);
                let who = (!late).then(|| seeker.who(&path));
                shared.finish(Done::Who(path, who));
            }
            Some(Job::ForgetLooks(brain, networks)) => {
                seeker.forget(brain, networks);
                shared.finish(Done::Studio(Made::Forgotten));
                tell(&seeker);
            }
            Some(_) => {}
            None if idle => seeker.rest(),
            None => {
                // The thumbnails of the gallery come first.
                seeker.look(Duration::from_millis(20), shared.thumbs.is_empty());
                if seeker.scan().left == 0 || told.elapsed() > Duration::from_millis(250) {
                    told = Instant::now();
                    tell(&seeker);
                }
            }
        }
    }
}

/// What there is at a place, after looking for it unless that is known.
fn known(shared: &Shared, query: &Query) -> Known {
    if let Some(known) = &query.known {
        return known.clone();
    }
    let known = Known(Arc::new(catalog::find(&query.place)));
    if query.place == Place::Home {
        shared.push(Job::Remember(known.clone()), false);
    }
    known
}

fn gallery(shared: &Shared, query: Query, known: Known, mut hits: Hits, old: bool) -> Done {
    if !query.how.shows(SMALL) {
        hits.small = small(shared, &query, &known.0);
    }
    if query.only == Only::Map {
        let shown = |e: &&Entry| {
            query.how.shows(&e.extension()) && !hits.small.contains(e.path.as_ref() as &Path)
        };
        let files: Vec<&Entry> = query.files(&known.0).filter(shown).collect();
        let count = files.len();
        let mut places = shared.places.lock().unwrap();
        let spots = places.get_or_insert_with(Places::open).of(&files);
        let all = files.into_iter().zip(spots);
        hits.spots = all.filter_map(|(e, spot)| Some((e.path.to_path_buf(), spot?))).collect();
        hits.placeless = count - hits.spots.len();
    }
    let list = query.arrange(&known.0, &hits);
    let aspects = proportions(shared, &list.files, 0..MEASURED_FIRST);
    Done::Gallery { query, known, list: Box::new(list), aspects, old }
}

/// Those of the pictures that are only icons.
fn small(shared: &Shared, query: &Query, found: &Found) -> HashSet<PathBuf> {
    let most = query.how.small_side;
    // Larger than such a picture could be even without being packed.
    let large = u64::from(most) * u64::from(most) * 4 + (256 << 10);
    let could =
        |e: &&Entry| e.bytes <= large && !e.is_video() && !folder::is_icon_ext(&e.extension());
    let files: Vec<&Entry> = query.files(found).filter(could).collect();
    let mut sides = shared.sides.lock().unwrap();
    let sides = sides.get_or_insert_with(|| Sizes::open("sides.bin"));
    let new: Vec<&Entry> =
        files.iter().copied().filter(|e| sides.get(e) == sizes::UNKNOWN).collect();
    let part = new.len().div_ceil(std::thread::available_parallelism().map_or(4, |n| n.get()));
    let read = |some: &[&Entry]| some.iter().map(|e| sizes::side(e)).collect::<Vec<f32>>();
    let read: Vec<f32> = std::thread::scope(|scope| {
        let all: Vec<_> =
            new.chunks(part.max(1)).map(|some| scope.spawn(move || read(some))).collect();
        all.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
    });
    if read.len() == new.len() {
        sides.add(&new.into_iter().zip(read).collect::<Vec<_>>());
    }
    let is_small = |e: &&Entry| (1.0..=most as f32).contains(&sides.get(e));
    files.into_iter().filter(is_small).map(|e| e.path.to_path_buf()).collect()
}

/// What is known about the proportions of files, after looking at some of them.
fn proportions(shared: &Shared, files: &[Entry], look: Range<usize>) -> Vec<f32> {
    let mut sizes = shared.sizes.lock().unwrap();
    let sizes = sizes.get_or_insert_with(|| Sizes::open("sizes.bin"));
    let mut aspects: Vec<f32> = files.iter().map(|e| sizes.get(e)).collect();
    let mut new = Vec::new();
    for (e, a) in files.iter().zip(&mut aspects).take(look.end).skip(look.start) {
        if *a == sizes::UNKNOWN {
            *a = sizes::aspect(e);
            new.push((e, *a));
        }
    }
    sizes.add(&new);
    aspects
}

fn measure(shared: &Shared, files: &[(usize, Entry)]) -> Vec<(usize, f32)> {
    let found: Vec<_> = files.iter().map(|(i, e)| (*i, sizes::aspect(e))).collect();
    let new: Vec<_> = files.iter().map(|(_, e)| e).zip(found.iter().map(|f| f.1)).collect();
    shared.sizes.lock().unwrap().get_or_insert_with(|| Sizes::open("sizes.bin")).add(&new);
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
