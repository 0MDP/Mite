//! What goes on while one does something else: downloads, and edits that are
//! applied to many pictures.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{About, App, Effect, Timer};
use crate::drawing::{Content, Layer};
use crate::edit::Recipe;
use crate::export::{Format, Plan, Sample};
use crate::fetch::{self, Brain, Progress};
use crate::folder;
use crate::gfx::Symbol;
use crate::loader::Job;
use crate::seeker::Task as Look;
use crate::shell;

/// How long the end of something is told.
pub(super) const NEWS_TIME: Duration = Duration::from_secs(6);
const QUALITY: u8 = 95;

pub struct Fetching {
    brain: Brain,
    stop: Arc<AtomicBool>,
    progress: Progress,
    /// It is not wanted any more, and what is there of it is to be deleted.
    drop: bool,
}

/// Pictures that are changed one after the other.
pub struct Batch {
    recipe: Recipe,
    left: VecDeque<PathBuf>,
    plan: Option<Plan>,
    done: usize,
    failed: usize,
    all: usize,
}

/// A card that tells about it.
pub struct Notice {
    pub title: String,
    pub detail: String,
    /// How much of it is done, 0 to 1.
    pub part: Option<f32>,
    /// None while it goes on, then whether it went well.
    pub ended: Option<bool>,
    pub symbol: Symbol,
    /// Closing the card only hides it.
    pub goes_on: bool,
    /// What one can do about it, beside closing the card.
    pub button: Option<&'static str>,
}

impl App {
    // ---- Downloads ----

    pub fn is_getting(&self, brain: Brain) -> bool {
        self.fetching.as_ref().is_some_and(|f| f.brain == brain) || self.fetch_next.contains(&brain)
    }

    pub(super) fn get(&mut self, brain: Brain) {
        if self.is_getting(brain) {
            return;
        }
        self.clever |= brain == Brain::Search;
        if self.fetching.is_some() {
            self.fetch_next.push_back(brain);
            return self.relayout();
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.loader.fetch(brain, stop.clone());
        self.fetching = Some(Fetching { brain, stop, progress: Progress::Looking, drop: false });
        (self.news, self.flow.news) = (None, None);
        self.relayout();
    }

    /// Whoever has had an earlier version of the one that reads gets this one as well,
    /// as soon as it is needed.
    pub(super) fn renew(&mut self) {
        if fetch::folder().is_some_and(|dir| Brain::Text.is_outdated(&dir)) {
            self.get(Brain::Text);
        }
    }

    /// Whoever switches it off does not want what is there of it, either.
    pub(super) fn stop_getting(&mut self, brain: Brain) {
        self.fetch_next.retain(|b| *b != brain);
        if let Some(f) = self.fetching.as_mut().filter(|f| f.brain == brain) {
            f.drop = true;
            f.stop.store(true, Ordering::Relaxed);
        }
        self.relayout();
    }

    pub(super) fn on_fetch(&mut self, brain: Brain, progress: Progress) {
        let Some(f) = self.fetching.as_mut().filter(|f| f.brain == brain) else { return };
        f.progress = progress;
        self.dirty = true;
        let s = self.s;
        let ended = match progress {
            Progress::Looking | Progress::Loading { .. } | Progress::Checking => return,
            Progress::Finished => Some((s.fetched, s.fetched_note, true)),
            Progress::Failed => Some((s.not_fetched, s.not_fetched_note, false)),
            Progress::Cancelled => None,
        };
        let dropped = self.fetching.take().is_some_and(|f| f.drop);
        if dropped {
            self.forget_model(brain);
        }
        if let Some((title, note, well)) = ended {
            self.tell(title.to_owned(), note.to_owned(), well);
        }
        if let Some(dir) = fetch::folder().filter(|_| progress == Progress::Finished) {
            brain.tidy(&dir);
        }
        self.count_stored();
        if brain == Brain::Icons {
            self.take_icons();
        }
        self.warm_up_eraser();
        if progress == Progress::Finished && matches!(brain, Brain::Text | Brain::Formulas) {
            self.on_reader();
        }
        if progress == Progress::Finished
            && matches!(brain, Brain::Search | Brain::Text | Brain::People)
        {
            self.look_after_getting();
            self.search_anew();
        }
        if let Some(next) = self.fetch_next.pop_front() {
            self.get(next);
        }
        self.relayout();
    }

    #[cfg(test)]
    pub fn fetch_for_test(&mut self, brain: Brain, progress: Progress) {
        let stop = Arc::default();
        self.fetching.get_or_insert(Fetching { brain, stop, progress, drop: false });
        self.on_fetch(brain, progress);
        self.relayout();
    }

    // ---- The card ----

    pub(super) fn tell(&mut self, title: String, detail: String, well: bool) {
        let symbol = if well { Symbol::Done } else { Symbol::Info };
        let ended = Some(well);
        let (part, goes_on, button) = (None, false, None);
        self.news = Some(Notice { title, detail, part, ended, symbol, goes_on, button });
        self.flow.news = Some(Instant::now());
        self.effects.push(Effect::SetTimer(Timer::News, NEWS_TIME));
    }

    pub fn notice(&self) -> Option<Notice> {
        let s = self.s;
        if let Some(b) = &self.batch {
            let at = b.done + b.failed;
            return Some(Notice {
                title: s.applying.to_owned(),
                detail: format!("{at} {} {}", s.of, b.all),
                part: Some(at as f32 / b.all.max(1) as f32),
                ended: None,
                symbol: Symbol::Edit,
                goes_on: false,
                button: None,
            });
        }
        if let Some(n) = &self.news {
            let (title, detail) = (n.title.clone(), n.detail.clone());
            return Some(Notice { title, detail, ..*n });
        }
        let Some(f) = &self.fetching else {
            if let Some(notice) = self.update_notice() {
                return Some(notice);
            }
            let (task, done, all) = self.scan_progress()?;
            let (title, symbol) = match task {
                Look::See => (s.scanning, Symbol::Sparkles),
                Look::Read => (s.reading_all, Symbol::Letters),
                Look::Meet => (s.meeting_all, Symbol::People),
            };
            return Some(Notice {
                title: title.to_owned(),
                detail: format!("{done} {} {}", s.of, s.count(all, s.files)),
                part: Some(done as f32 / all as f32),
                ended: None,
                symbol,
                goes_on: true,
                button: None,
            });
        };
        let title = match f.brain {
            Brain::Text => s.getting_text,
            Brain::Formulas => s.getting_formulas,
            Brain::Eraser => s.getting_eraser,
            Brain::Cutter => s.getting_cutter,
            Brain::Search => s.getting_search,
            Brain::People => s.getting_people,
            Brain::Icons => s.getting_icons,
        };
        let (detail, part) = self.how_far(f.progress, f.brain.bytes());
        let (title, symbol) = (title.to_owned(), Symbol::FolderDownloads);
        Some(Notice { title, detail, part, ended: None, symbol, goes_on: false, button: None })
    }

    /// In words, and as a part of the whole.
    pub(super) fn how_far(&self, progress: Progress, all: u64) -> (String, Option<f32>) {
        let s = self.s;
        let mb = |bytes: f64| s.number(bytes / 1e6, if bytes < 10e6 { 1 } else { 0 });
        match progress {
            Progress::Loading { done, speed } => {
                let of = format!("{} {} {} {}", mb(done as f64), s.of, mb(all as f64), s.mb);
                let speed = if speed > 0.0 {
                    format!("{} {}", mb(speed), s.mb_per_second)
                } else {
                    String::new()
                };
                (format!("{of}   {speed}"), Some(done as f32 / all as f32))
            }
            Progress::Looking => (s.looking_for_server.to_owned(), Some(0.0)),
            _ => (s.checking_file.to_owned(), Some(1.0)),
        }
    }

    pub(super) fn stop_waiting(&mut self) {
        if self.batch.is_some() {
            return self.end_batch();
        }
        self.flow.news = None;
        if self.news.take().is_none() {
            match &self.fetching {
                Some(f) => f.stop.store(true, Ordering::Relaxed),
                None if self.update_notice().is_some() => self.put_update_away(),
                None => self.scan_card = false,
            }
        }
        self.relayout();
    }

    // ---- The same edits for many pictures ----

    /// Those of these files the copied edits can be applied to.
    pub(super) fn applicable(&self, files: &[PathBuf]) -> Vec<PathBuf> {
        if self.copied.is_none() || self.batch.is_some() {
            return Vec::new();
        }
        let still = |p: &&PathBuf| {
            let ext = p.extension().unwrap_or_default().to_ascii_lowercase();
            !folder::is_video(p) && ext != "gif" && ext != "ico"
        };
        files.iter().filter(still).cloned().collect()
    }

    pub(super) fn ask_to_apply(&mut self, files: Vec<PathBuf>) {
        if !files.is_empty() {
            self.ask(About::Applying(files));
        }
    }

    #[cfg(test)]
    pub fn apply_for_test(&mut self, files: Vec<PathBuf>) {
        self.apply_to(files);
    }

    pub(super) fn apply_to(&mut self, files: Vec<PathBuf>) {
        let Some(recipe) = self.copied.clone().filter(|_| self.batch.is_none()) else { return };
        let (all, left) = (files.len(), files.into());
        self.batch = Some(Batch { recipe, left, plan: None, done: 0, failed: 0, all });
        self.next_of_batch();
        self.relayout();
    }

    fn next_of_batch(&mut self) {
        let Some(b) = &mut self.batch else { return };
        let Some(path) = b.left.pop_front() else { return self.end_batch() };
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let format = match ext.as_str() {
            "png" => Format::Png,
            "tif" | "tiff" => Format::Tiff,
            "bmp" | "dib" => Format::Bmp,
            _ => Format::Jpeg,
        };
        let mut recipe = b.recipe.clone();
        // One that is only turned on screen would stay as it is.
        let turns = self.turns.get(&path).copied().unwrap_or(0);
        let geometry = &mut recipe.geometry;
        geometry.orientation = geometry.orientation.rotated(turns);
        let content = Content { strokes: Vec::new(), base: None, recipe: Some(recipe) };
        let plan = Plan {
            path,
            turns: 0,
            format,
            quality: if format == Format::Jpeg { QUALITY } else { 0 },
            // As large as it is.
            size: (0, 0),
            exif: true,
            layer: Some(Layer(Arc::new(content))),
        };
        b.plan = Some(plan.clone());
        self.loader.later(Job::Encode(plan, None, 64));
        self.dirty = true;
    }

    /// Returns the sample if it was not made for this.
    pub(super) fn on_applied(
        &mut self,
        plan: &Plan,
        sample: Result<Sample, String>,
    ) -> Option<Result<Sample, String>> {
        let ours = self.batch.as_ref().is_some_and(|b| b.plan.as_ref() == Some(plan));
        if !ours {
            // Of one that was stopped, nobody wants to know.
            return (plan.size != (0, 0)).then_some(sample);
        }
        let Ok(made) = sample else {
            self.count_of_batch(false);
            return None;
        };
        let ext = plan.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let same = ext == plan.format.extension()
            || matches!(ext.as_str(), "jpeg" | "jpe" | "jfif" | "tiff" | "dib");
        self.saving = true;
        self.effects.push(Effect::Save(shell::Save {
            data: made.data,
            path: plan.path.clone(),
            format: plan.format,
            replace: same && made.ready.single(),
        }));
        None
    }

    fn count_of_batch(&mut self, well: bool) {
        if let Some(b) = &mut self.batch {
            b.plan = None;
            if well {
                b.done += 1
            } else {
                b.failed += 1
            }
            self.next_of_batch();
        }
    }

    /// Returns whether it was one of these files.
    pub(super) fn on_batch_saved(&mut self, from: &Path, to: Option<&Path>) -> bool {
        let ours = |b: &super::Batch| b.plan.as_ref().is_some_and(|p| p.path == from);
        if !self.batch.as_ref().is_some_and(ours) {
            return false;
        }
        if to == Some(from) {
            self.turns.remove(from);
            self.pictures.remove(from);
            self.thumbs.remove(from);
            self.exif = None;
            if self.current.as_deref() == Some(from) && !self.browsing {
                self.load();
            }
        }
        self.count_of_batch(to.is_some());
        true
    }

    fn end_batch(&mut self) {
        let Some(b) = self.batch.take() else { return };
        let s = self.s;
        let mut detail = s.count(b.done, s.files);
        if b.failed > 0 {
            detail += &format!(", {}: {}", s.not_applied, b.failed);
        }
        self.tell(s.applied.to_owned(), detail, b.failed == 0);
        self.forget_lists();
        self.refresh();
        self.load();
        self.relayout();
    }
}
