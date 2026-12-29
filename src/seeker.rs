//! Has all pictures looked at in the background, one after the other, and finds
//! them again: by what they show, by what is written on them, and those that are
//! nearly the same.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

use crate::alike::{self, Prints};
use crate::catalog::{Found, Hits, Only, Query, within};
use crate::decode;
use crate::fetch::{self, Brain};
use crate::folder::Entry;
use crate::loader::THUMBS;
use crate::meaning::{self, Pace, Shelf, worth};
use crate::model::Network;
use crate::ocr::{self, Reading};
use crate::people::{self, Faces, Met, Names, Person};
use crate::ui::Rect;
use crate::written::{Fit, Texts, Wanted};
use crate::{shell, sizes};

/// After so long, what was opened is not needed for now.
pub const REST: Duration = Duration::from_secs(60);
/// Something has to have this much in common with a picture to be like it.
const LIKE: f32 = 0.72;

/// What can be done with a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Task {
    /// Find out what it shows.
    #[default]
    See,
    /// Read what is written on it.
    Read,
    /// Find the faces on it.
    Meet,
}

/// What is wanted to be known about all pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Senses {
    pub seen: bool,
    pub written: bool,
    /// Who is on it.
    pub met: bool,
}

impl Senses {
    pub fn any(self) -> bool {
        self.seen || self.written || self.met
    }
}

/// Somebody on a picture who is known from others.
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    pub id: people::Id,
    /// Both axes run from 0 to 1.
    pub at: Rect,
    /// Empty if nobody has said it.
    pub name: String,
    /// The number of pictures they are on.
    pub count: usize,
}

/// How far it is with the task it is at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    pub task: Task,
    pub left: usize,
    pub all: usize,
    /// So many new pictures were too many to begin with them unasked.
    pub waiting: usize,
}

enum Outcome {
    /// Without a direction if there is nothing to be seen.
    Way(Option<Vec<f32>>),
    Text(String),
    Faces(Vec<Met>),
    /// It could not be done now, but maybe the next time.
    Later,
}

struct Done {
    key: u64,
    task: Task,
    outcome: Outcome,
}

/// The networks, opened when they are first needed.
struct Tools {
    dir: PathBuf,
    eye: OnceLock<Option<Network>>,
    reader: ocr::Reader,
    /// Finds faces, and tells them apart.
    faces: OnceLock<Option<(Network, Network)>>,
}

impl Tools {
    fn new(dir: PathBuf) -> Self {
        let (eye, faces) = Default::default();
        Self { dir, eye, reader: ocr::Reader::gentle(), faces }
    }

    fn way(&self, wic: &IWICImagingFactory, e: &Entry) -> Outcome {
        let open = || Network::gentle(&self.dir.join(meaning::FILES[0]), 1).ok();
        let Some(eye) = self.eye.get_or_init(open) else { return Outcome::Later };
        match shell::thumbnail(&e.path, THUMBS[0]) {
            Some(p) => Outcome::Way(meaning::look(wic, eye, &p).ok()),
            // It may only be gone for the moment.
            None if !e.path.exists() => Outcome::Later,
            None => Outcome::Way(None),
        }
    }

    fn text(&self, wic: &IWICImagingFactory, e: &Entry) -> Outcome {
        let Ok(p) = decode::without_lock(wic, &e.path, ocr::SKIMMED) else {
            let there = e.path.exists();
            return if there { Outcome::Text(String::new()) } else { Outcome::Later };
        };
        match self.reader.skim(&self.dir, &p) {
            Ok(lines) => Outcome::Text(Reading::new(lines, (p.w, p.h), Vec::new()).text()),
            Err(_) => Outcome::Later,
        }
    }
}

impl Tools {
    fn faces(&self, wic: &IWICImagingFactory, e: &Entry) -> Outcome {
        let open = || {
            let teller = Network::gentle(&self.dir.join(people::FILE), 1).ok()?;
            Some((Network::finder().ok()?, teller))
        };
        let Some((finder, teller)) = self.faces.get_or_init(open) else { return Outcome::Later };
        match decode::without_lock(wic, &e.path, people::LOOKED_AT) {
            Ok(p) => people::meet(finder, teller, &p).map_or(Outcome::Later, Outcome::Faces),
            Err(_) if e.path.exists() => Outcome::Faces(Vec::new()),
            Err(_) => Outcome::Later,
        }
    }
}

/// Threads that look at pictures, each at one of its own.
struct Crew {
    pace: Pace,
    todo: Sender<(Task, Entry)>,
    done: Receiver<Done>,
    /// What they are at right now, or do next.
    busy: HashSet<(Task, u64)>,
    threads: Vec<JoinHandle<()>>,
}

impl Crew {
    fn new(dir: PathBuf, pace: Pace) -> Self {
        let tools = Arc::new(Tools::new(dir));
        let (todo, work) = channel::<(Task, Entry)>();
        let (tell, done) = channel();
        let work = Arc::new(Mutex::new(work));
        let one = |_| {
            let (tools, work, tell) = (tools.clone(), work.clone(), tell.clone());
            std::thread::spawn(move || {
                // SAFETY: the thread keeps COM for its whole life. Thumbnails need
                // this kind of it. What it does can wait for everything else.
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                let Ok(wic) = decode::factory() else { return };
                loop {
                    // Ends when nobody can ask any more.
                    let next = work.lock().unwrap().recv();
                    let Ok((task, e)) = next else { return };
                    let outcome = match task {
                        Task::See => tools.way(&wic, &e),
                        Task::Read => tools.text(&wic, &e),
                        Task::Meet => tools.faces(&wic, &e),
                    };
                    if tell.send(Done { key: sizes::key(&e), task, outcome }).is_err() {
                        return;
                    }
                }
            })
        };
        let threads = (0..pace.threads()).map(one).collect();
        Self { pace, todo, done, busy: HashSet::new(), threads }
    }

    /// How many pictures they are given at the same time.
    fn most(&self, task: Task) -> usize {
        match task {
            Task::See => 2 * self.pace.threads(),
            Task::Read | Task::Meet => self.pace.threads(),
        }
    }

    /// Waits until none of them needs the networks any more.
    fn end(self) {
        drop((self.todo, self.done));
        for thread in self.threads {
            let _ = thread.join();
        }
    }
}

/// For one thread of its own.
#[derive(Default)]
pub struct Seeker {
    words: Option<meaning::Reader>,
    crew: Option<Crew>,
    pace: Option<Pace>,
    shelf: Option<Shelf>,
    texts: Option<Texts>,
    faces: Option<Faces>,
    names: Option<Names>,
    /// Everybody anywhere, and what that was made of.
    whole: Option<((u32, u32), Vec<Person>)>,
    /// For a single picture that somebody looks at.
    own: Option<Tools>,
    prints: Prints,
    /// For each task, what is left of it, and how much was done since there was
    /// nothing to do.
    todo: [VecDeque<Entry>; TASKS.len()],
    done: [usize; TASKS.len()],
    waiting: usize,
    asked: Option<Instant>,
}

const TASKS: [Task; 3] = [Task::See, Task::Read, Task::Meet];

/// Whether it is likely to have text on it that one searches for: these come first.
fn is_page(e: &Entry) -> bool {
    let path = e.path.to_string_lossy().to_lowercase();
    e.extension() == "png"
        || ["screen", "скрин", "снимок", "scan", "скан", "document", "документ"]
            .iter()
            .any(|part| path.contains(part))
}

impl Seeker {
    fn dir(brain: Brain) -> Option<PathBuf> {
        fetch::folder().filter(|dir| brain.is_here(dir))
    }

    fn shelf(&mut self) -> &mut Shelf {
        self.shelf.get_or_insert_with(|| Shelf::open(Shelf::place().as_deref()))
    }

    fn texts(&mut self) -> &mut Texts {
        self.texts.get_or_insert_with(|| Texts::open(Texts::place().as_deref()))
    }

    fn faces(&mut self) -> &mut Faces {
        self.faces.get_or_insert_with(|| Faces::open(Faces::place().as_deref()))
    }

    fn names(&mut self) -> &mut Names {
        self.names.get_or_insert_with(|| Names::open(Names::place()))
    }

    /// Somebody has said who this is.
    pub fn name(&mut self, faces: &[people::Id], name: &str) {
        self.names().give(faces, name);
    }

    pub fn hide(&mut self, faces: &[people::Id], name: &str, hidden: bool) {
        self.names().hide(faces, name, hidden);
    }

    /// Everybody on all pictures there are, wherever.
    fn whole(&mut self) -> &[Person] {
        let state = (self.faces().changes(), self.names().changes());
        if self.whole.as_ref().is_none_or(|w| w.0 != state)
            && let (Some(faces), Some(names)) = (&self.faces, &self.names)
        {
            self.whole = Some((state, faces.everybody(names)));
        }
        self.whole.as_ref().map_or(&[], |w| &w.1)
    }

    /// Who is on a picture, of those who are on others too. It is looked at first if
    /// nobody has done that yet.
    pub fn who(&mut self, path: &Path) -> Vec<Sight> {
        self.asked = Some(Instant::now());
        let e = Entry::read(path.to_owned());
        let (key, ext) = (sizes::key(&e), e.extension());
        let still = !e.is_video() && ext != "gif" && ext != "ico";
        let Some(dir) = Self::dir(Brain::People).filter(|_| still) else { return Vec::new() };
        if !self.faces().has(key) {
            let Ok(wic) = decode::factory() else { return Vec::new() };
            let tools = self.own.get_or_insert_with(|| Tools::new(dir));
            let Outcome::Faces(all) = tools.faces(&wic, &e) else { return Vec::new() };
            self.faces().add(key, all);
        }
        let on: Vec<_> = self.faces().on(key).collect();
        if on.is_empty() {
            return Vec::new();
        }
        let everybody = self.whole();
        let one = |(id, at): (people::Id, Rect)| {
            let p = everybody.iter().find(|p| !p.hidden && p.faces.contains(&id))?;
            Some(Sight { id, at, name: p.name.clone(), count: p.files.len() })
        };
        on.into_iter().filter_map(one).collect()
    }

    fn everybody(&mut self, query: &Query, found: &Found) -> Vec<Person> {
        self.faces();
        self.names();
        let (Some(faces), Some(names)) = (&self.faces, &self.names) else { return Vec::new() };
        let shown = query.files(found).filter(|e| query.how.shows(&e.extension()));
        let files: Vec<_> = shown.map(|e| (sizes::key(e), &*e.path)).collect();
        people::everybody(&files, faces, names)
    }

    /// Gets ready for a search: that takes a moment.
    pub fn warm_up(&mut self, by: Senses) {
        self.asked = Some(Instant::now());
        if by.seen {
            if self.words.is_none() {
                self.words = Self::dir(Brain::Search).and_then(|d| meaning::Reader::open(&d));
            }
            self.shelf();
        }
        if by.written {
            self.texts();
        }
        if by.met {
            self.names();
        }
    }

    /// The pictures that are searched for, the best ones first.
    pub fn hits(&mut self, query: &Query, found: &Found) -> Hits {
        let shown = || query.files(found).filter(|e| query.how.shows(&e.extension()));
        match &query.only {
            Only::Everything => {
                self.warm_up(query.by);
                let (written, nearly) = self.written(query, found);
                let words = &query.how.search;
                let mut called = Vec::new();
                if query.by.met && self.names().has(words) {
                    let everybody = self.everybody(query, found).into_iter();
                    let these =
                        everybody.filter(|p| !p.hidden && people::is_called(&p.name, words));
                    called = these.map(|p| (p.name, p.files)).collect();
                }
                Hits { written, nearly, called, seen: self.seen(query, found), ..Hits::default() }
            }
            Only::People(hidden) => {
                self.asked = Some(Instant::now());
                let mut people = self.everybody(query, found);
                let all = people.len();
                people.retain(|p| p.hidden == *hidden);
                Hits { unseen: all - people.len(), people, ..Hits::default() }
            }
            Only::Person(id) => {
                self.asked = Some(Instant::now());
                let mut people = self.everybody(query, found);
                if people.iter().any(|p| p.faces.contains(id)) {
                    people.retain(|p| p.faces.contains(id));
                } else {
                    // It is on a picture that is somewhere else.
                    let same = self.whole().iter().find(|p| p.faces.contains(id));
                    let same: HashSet<_> = same.into_iter().flat_map(|p| &p.faces).collect();
                    people.retain(|p| p.faces.iter().any(|f| same.contains(f)));
                }
                Hits { people, ..Hits::default() }
            }
            // These have nothing to do with what can be seen on them.
            Only::Map | Only::Around(_) => Hits::default(),
            Only::Alike => {
                self.asked = Some(Instant::now());
                self.shelf();
                let files: Vec<&Entry> = shown().collect();
                let shelf = self.shelf.as_ref();
                let sets = shelf.map(|s| alike::sets(&files, s, &mut self.prints));
                let path = |i: usize| files[i].path.to_path_buf();
                let one = |set: Vec<usize>| set.into_iter().map(path).collect();
                let sets = sets.unwrap_or_default().into_iter().map(one).collect();
                Hits { sets, ..Hits::default() }
            }
            Only::Like(path) => {
                let Some(way) = self.way_of(path) else { return Hits::default() };
                let shelf = self.shelf();
                let common = |e: &&Entry| shelf.common(sizes::key(e), &way);
                let mut all: Vec<(f32, &Path)> = shown()
                    .filter_map(|e| Some((common(&e)?, &*e.path)))
                    .filter(|(v, _)| *v > LIKE)
                    .collect();
                // The picture itself first, whatever rounding makes of it.
                all.iter_mut().filter(|(_, p)| *p == path).for_each(|a| a.0 = 2.0);
                all.sort_by(|a, b| b.0.total_cmp(&a.0));
                all.truncate(300);
                let seen = all.into_iter().map(|(_, p)| p.to_owned()).collect();
                Hits { seen, ..Hits::default() }
            }
        }
    }

    fn seen(&mut self, query: &Query, found: &Found) -> Vec<PathBuf> {
        let words = self.words.as_ref().filter(|_| query.by.seen);
        let Some(way) = words.and_then(|r| r.way(&query.how.search)) else { return Vec::new() };
        let shelf = self.shelf();
        let there = query.files(found).filter(|e| query.how.shows(&e.extension()));
        let all = there.filter_map(|e| Some((shelf.common(sizes::key(e), &way)?, &*e.path)));
        worth(all.collect())
    }

    /// Those it is written on, and, only if there are none, those with something
    /// close to it.
    fn written(&mut self, query: &Query, found: &Found) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let wanted = Wanted::new(&query.how.search).filter(|_| query.by.written);
        let Some(wanted) = wanted else { return Default::default() };
        let texts = self.texts();
        let there = query.files(found).filter(|e| query.how.shows(&e.extension()));
        let (mut written, mut nearly) = (Vec::new(), Vec::new());
        for e in there {
            match texts.fit(sizes::key(e), &wanted) {
                Some(Fit::Nearly) => nearly.push(e.path.to_path_buf()),
                Some(_) => written.push(e.path.to_path_buf()),
                None => {}
            }
        }
        if !written.is_empty() {
            nearly.clear();
        }
        (written, nearly)
    }

    /// Where a picture points, after looking at it if nobody has yet.
    fn way_of(&mut self, path: &Path) -> Option<Vec<f32>> {
        let e = Entry::read(path.to_owned());
        let key = sizes::key(&e);
        if !self.shelf().has(key) {
            let tools = Tools::new(Self::dir(Brain::Search)?);
            if let Outcome::Way(way) = tools.way(&decode::factory().ok()?, &e) {
                self.shelf().add(key, way.as_deref());
            }
        }
        self.shelf().way(key)
    }

    /// From now on, these pictures are looked at, and then what is left of others.
    /// Of the new ones there have to be fewer than `limit`.
    pub fn look_at(&mut self, query: &Query, found: &Found, pace: Pace, limit: usize) {
        if self.scan().left == 0 {
            self.done = Default::default();
        }
        self.pace = Some(pace);
        // Others go on with it.
        self.crew.take_if(|c| c.pace != pace);
        let hidden = |e: &Entry| query.excluded.iter().any(|dir| within(&e.path, dir));
        let busy = self.crew.as_ref().map(|c| c.busy.clone()).unwrap_or_default();
        let mut todo: [(Vec<Entry>, Vec<Entry>); TASKS.len()] = Default::default();
        let mut still: [HashSet<u64>; TASKS.len()] = Default::default();
        let mut waiting = [0; TASKS.len()];
        for (n, task) in TASKS.into_iter().enumerate() {
            let before = std::mem::take(&mut self.todo[n]);
            let wanted = match task {
                Task::See => query.by.seen && Self::dir(Brain::Search).is_some(),
                Task::Read => query.by.written && Self::dir(Brain::Text).is_some(),
                Task::Meet => query.by.met && Self::dir(Brain::People).is_some(),
            };
            if !wanted {
                self.done[n] = 0;
                continue;
            }
            match task {
                Task::See => drop(self.shelf()),
                Task::Read => drop(self.texts()),
                Task::Meet => drop(self.faces()),
            }
            let (shelf, texts, faces) = (&self.shelf, &self.texts, &self.faces);
            let known = |key: u64| match task {
                Task::See => shelf.as_ref().is_some_and(|s| s.has(key)),
                Task::Read => texts.as_ref().is_some_and(|t| t.has(key)),
                Task::Meet => faces.as_ref().is_some_and(|f| f.has(key)),
            };
            let mut listed = HashSet::new();
            let mut new = |e: &Entry| {
                let key = sizes::key(e);
                let ext = e.extension();
                // On these there is nothing to be read, nor anybody, or it moves.
                let still = !e.is_video() && ext != "gif" && ext != "ico";
                // Nothing is downloaded only for this.
                (task == Task::See || still)
                    && !known(key)
                    && !busy.contains(&(task, key))
                    && !e.is_in_cloud()
                    && listed.insert(key)
            };
            let mut files: Vec<Entry> = query.files(found).filter(|e| new(e)).cloned().collect();
            files.sort_by_cached_key(|e| {
                let page = task == Task::Read && is_page(e);
                (!query.how.shows(&e.extension()), !page, Reverse(e.modified.max(e.created)))
            });
            // What was allowed before is not asked about again.
            let allowed: HashSet<u64> = before.iter().map(sizes::key).collect();
            let was_there = |key: u64| {
                task == Task::Meet && self.faces.as_ref().is_some_and(|f| f.was_there(key))
            };
            let allowed: HashSet<u64> = files
                .iter()
                .map(sizes::key)
                .filter(|key| allowed.contains(key) || was_there(*key))
                .collect();
            let known = files.iter().filter(|e| allowed.contains(&sizes::key(e))).count();
            // Each of them is asked about on its own: a few new pictures do not wait
            // because there is much to be read.
            waiting[n] = Some(files.len() - known).filter(|new| *new >= limit).unwrap_or(0);
            let rest = before.into_iter().filter(|e| !hidden(e) && new(e)).collect();
            todo[n] = (files, rest);
            let all: HashSet<u64> = todo[n].0.iter().map(sizes::key).collect();
            still[n] = allowed.intersection(&all).copied().collect();
        }
        self.waiting = waiting.into_iter().max().unwrap_or(0);
        for (n, (mut files, rest)) in todo.into_iter().enumerate() {
            if waiting[n] > 0 {
                files.retain(|e| still[n].contains(&sizes::key(e)));
            }
            self.todo[n] = files.into_iter().chain(rest).collect();
        }
    }

    /// Nothing is looked at any more.
    pub fn stop(&mut self) {
        (self.crew, self.pace, self.done, self.todo) = Default::default();
        self.waiting = 0;
    }

    /// The first task that is not over yet.
    pub fn scan(&self) -> Scan {
        let one = |(n, task): (usize, Task)| {
            let busy = |c: &Crew| c.busy.iter().filter(|(t, _)| *t == task).count();
            let left = self.todo[n].len() + self.crew.as_ref().map_or(0, busy);
            Scan { task, left, all: self.done[n] + left, waiting: self.waiting }
        };
        let all = TASKS.into_iter().enumerate().map(one);
        let last = all.clone().rfind(|s| s.all > 0);
        let last = last.unwrap_or(Scan { waiting: self.waiting, ..Scan::default() });
        all.into_iter().find(|s| s.left > 0).unwrap_or(last)
    }

    /// Goes on for up to `time`, with more pictures unless something else needs the
    /// computer.
    pub fn look(&mut self, time: Duration, more: bool) {
        self.forget_words();
        if self.crew.is_none() {
            let Some(dir) = fetch::folder() else { return self.stop() };
            self.crew = Some(Crew::new(dir, self.pace.unwrap_or(Pace::Slow)));
        }
        let Some(crew) = &mut self.crew else { return };
        for (n, task) in TASKS.into_iter().enumerate() {
            while more && crew.busy.len() < crew.most(task) {
                let Some(e) = self.todo[n].pop_front() else { break };
                let key = sizes::key(&e);
                if crew.todo.send((task, e)).is_err() {
                    return self.stop();
                }
                crew.busy.insert((task, key));
            }
        }
        let mut next = crew.done.recv_timeout(time);
        // Nobody is there who could.
        if matches!(next, Err(RecvTimeoutError::Disconnected)) {
            return self.stop();
        }
        while let Ok(Done { key, task, outcome }) = next {
            crew.busy.remove(&(task, key));
            self.done[task as usize] += 1;
            match outcome {
                Outcome::Way(way) => {
                    let open = || Shelf::open(Shelf::place().as_deref());
                    self.shelf.get_or_insert_with(open).add(key, way.as_deref());
                }
                Outcome::Text(text) => {
                    let open = || Texts::open(Texts::place().as_deref());
                    self.texts.get_or_insert_with(open).add(key, &text);
                }
                Outcome::Faces(all) => {
                    let open = || Faces::open(Faces::place().as_deref());
                    self.faces.get_or_insert_with(open).add(key, all);
                }
                Outcome::Later => {}
            }
            next = crew.done.try_recv().map_err(|_| RecvTimeoutError::Timeout);
        }
    }

    fn forget_words(&mut self) {
        if self.asked.is_none_or(|a| a.elapsed() > REST) {
            self.words = None;
        }
    }

    /// Frees the memory.
    pub fn rest(&mut self) {
        let prints = std::mem::take(&mut self.prints);
        *self = Self { done: self.done, waiting: self.waiting, prints, ..Self::default() };
    }

    /// Deletes these networks and everything they have found out. The text that
    /// was read can go alone.
    pub fn forget(&mut self, brain: Brain, networks: bool) {
        self.crew.take().into_iter().for_each(Crew::end);
        self.todo = Default::default();
        self.done = Default::default();
        let kept = match brain {
            Brain::Search => {
                (self.shelf, self.words, self.prints) = (None, None, HashMap::new());
                Shelf::place()
            }
            Brain::People => {
                (self.faces, self.names, self.whole, self.own) = Default::default();
                Faces::place().map(|p| std::fs::remove_file(Faces::old_place(&p)));
                // Without the faces, nobody knows whose names these were.
                Names::place().map(std::fs::remove_file);
                Faces::place()
            }
            _ => {
                self.texts = None;
                Texts::place()
            }
        };
        if let Some(dir) = fetch::folder().filter(|_| networks) {
            brain.delete(&dir);
        }
        if let Some(path) = kept {
            let _ = std::fs::remove_file(path);
        }
    }
}
