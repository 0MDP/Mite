//! What is written on a picture: the text one asked for, and codes, which are
//! found without asking. Also how loud videos are, which is found the same way.

use std::path::PathBuf;

use super::info::INFO_TOP;
use super::{About, Action, App, Drag, Effect, Panel};
use crate::codes::Code;
use crate::fetch::Brain;
use crate::folder;
use crate::gfx::{Font, Gfx};
use crate::loader::Job;
use crate::loudness;
use crate::ocr::{Block, Reading, Slab, Spot};
use crate::studio::{Page, Task};
use crate::ui::{self, Id, Rect};

/// What is between the paragraphs in the panel, which are on plates like the details of
/// a file, and what is inside of a plate around the text.
const BETWEEN: f32 = 8.0;
const PAD: (f32, f32) = (13.0, 10.0);
const LINE: f32 = 20.0;
/// The line above a formula that tells what it is.
const KIND: f32 = 18.0;
/// How far the pointer may be from a code.
const NEAR: f32 = 12.0;
/// The card that tells where a code leads.
const CARD_H: f32 = 54.0;
/// How fast a video gets as loud as the others, in dB per second.
const GLIDE: f32 = 12.0;
/// Videos on either side of the current file that are listened to in advance.
const AHEAD: usize = 2;

pub enum TextScan {
    None,
    Running,
    Done(Reading),
    Failed,
}

/// A paragraph as it is in the panel.
pub struct Passage {
    /// From the top of the first one.
    y: f32,
    pub lines: Vec<String>,
    pub heading: bool,
    pub formula: bool,
}

/// Breaks a text into lines of at most this width.
pub(super) fn wrap(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let space = measure("a a") - measure("aa");
    let mut lines = Vec::new();
    for part in text.split("\r\n") {
        let (mut line, mut w) = (String::new(), 0.0);
        for word in part.split(' ') {
            let own = measure(word);
            if !line.is_empty() && w + space + own <= width {
                line = line + " " + word;
                w += space + own;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            if own <= width {
                (line, w) = (word.to_owned(), own);
                continue;
            }
            // Longer than a line, or of a language without spaces.
            w = 0.0;
            for c in word.chars() {
                let one = measure(c.encode_utf8(&mut [0; 4]));
                if w + one > width && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                    w = 0.0;
                }
                line.push(c);
                w += one;
            }
        }
        lines.push(line);
    }
    lines
}

impl App {
    // ---- Text ----

    pub fn reading(&self) -> Option<&Reading> {
        match &self.text {
            TextScan::Done(r) => Some(r),
            _ => None,
        }
    }

    /// The first time, whether better networks are wanted has to be known.
    pub(super) fn read_picture(&mut self) {
        if self.panel == Some(Panel::Text) {
            return self.act(Action::ClosePanel);
        }
        let missing = [Brain::Text, Brain::Formulas].iter().any(|b| !self.has(*b));
        if !self.asked_text && missing {
            return self.ask(About::Networks);
        }
        self.renew();
        self.read_again();
    }

    /// Reads what is on screen, and shows it in the panel.
    pub(super) fn read_again(&mut self) {
        let Some(path) = self.current.clone() else { return };
        let turns = self.turns.get(&path).copied().unwrap_or(0);
        let page = if self.is_video() {
            let Some(frame) = self.still() else { return };
            Page::Frame(frame)
        } else {
            Page::File(path)
        };
        self.forget_reading();
        let studio = self.loader.studio();
        studio.want(self.reads);
        studio.ask(Task::Read(self.reads, page, turns));
        self.panel = Some(Panel::Text);
        self.text = TextScan::Running;
        self.text_scroll = 0.0;
        self.relayout();
    }

    /// What is on its way is not wanted any more, either.
    pub(super) fn forget_reading(&mut self) {
        self.reads += 1;
        self.loader.want_reading(self.reads);
        self.text = TextScan::None;
        self.picked = None;
        self.passages.clear();
        self.code_over = None;
    }

    pub(super) fn on_read(&mut self, number: u64, read: Result<Reading, String>) {
        // The text comes first, and once more with its formulas.
        let more = self.reading().is_some_and(|r| r.unfinished);
        if number != self.reads || !(more || matches!(self.text, TextScan::Running)) {
            return;
        }
        if let (Some(old), Ok(new)) = (self.reading(), &read)
            && old.lines != new.lines
        {
            self.picked = None;
            if let Some(Drag::Text { .. }) = self.drag {
                self.drag = None;
            }
        }
        self.text = read.map_or(TextScan::Failed, TextScan::Done);
        // The panel has buttons to copy it now.
        self.relayout();
    }

    #[cfg(test)]
    pub fn start_reading_for_test(&mut self) {
        (self.panel, self.text) = (Some(Panel::Text), TextScan::Running);
        self.relayout();
    }

    #[cfg(test)]
    pub fn read_for_test(&mut self, reading: Reading) {
        self.panel = Some(Panel::Text);
        self.text = TextScan::Running;
        self.on_read(self.reads, Ok(reading));
    }

    #[cfg(test)]
    pub fn models_for_test(&mut self, models: [bool; Brain::ALL.len()], sites: bool) {
        (self.models, self.stored) = (models, 5 << 20);
        self.site_icons = sites;
        self.relayout();
    }

    /// The networks have changed: does it better, if it is still on screen.
    pub(super) fn on_reader(&mut self) {
        if self.panel == Some(Panel::Text) && !matches!(self.text, TextScan::None) {
            self.read_again();
        }
    }

    /// Where the picture that was read is, and how large a pixel of it is.
    fn placed(&self) -> Option<(&Reading, (f32, f32), f32)> {
        let r = self.view.image_rect(&self.stage()?);
        let reading = self.reading()?;
        Some((reading, (r.x, r.y), r.w / reading.size.0.max(1.0)))
    }

    fn on_page(&self, x: f32, y: f32) -> Option<(&Reading, f32, f32)> {
        let (reading, at, k) = self.placed()?;
        Some((reading, (x - at.0) / k, (y - at.1) / k))
    }

    /// The paragraphs on the picture, as they are on screen.
    pub fn blocks_on_screen(&self) -> Vec<Slab> {
        let Some((reading, at, k)) = self.placed() else { return Vec::new() };
        reading.blocks.iter().map(|b| b.at.placed(at, k).grown(5.0)).collect()
    }

    /// What has been picked of the text, as it is on screen.
    pub fn picked_on_screen(&self) -> Vec<Slab> {
        let (Some((reading, at, k)), Some((a, b))) = (self.placed(), self.picked) else {
            return Vec::new();
        };
        reading.marks(a, b).into_iter().map(|s| s.placed(at, k)).collect()
    }

    /// The paragraph under the pointer, on the picture or in the panel.
    pub fn block_over(&self) -> Option<usize> {
        let (x, y) = self.mouse?;
        match self.hover {
            Some(Id::Canvas) => self.block_on_canvas(x, y),
            Some(Id::Panel) => self.block_in_panel(x, y),
            _ => None,
        }
    }

    fn block_on_canvas(&self, x: f32, y: f32) -> Option<usize> {
        let (reading, x, y) = self.on_page(x, y)?;
        reading.block_at(x, y)
    }

    /// Whether the pointer is on letters that can be picked.
    pub fn on_letters(&self) -> bool {
        let at = self.mouse.filter(|_| self.hover == Some(Id::Canvas));
        let page = at.and_then(|(x, y)| self.on_page(x, y));
        page.is_some_and(|(r, x, y)| r.spot_on(x, y).is_some())
    }

    /// Begins to pick text, if there is some at this point.
    pub(super) fn press_text(&mut self, x: f32, y: f32) -> bool {
        self.picked = None;
        if self.block_on_canvas(x, y).is_none() {
            return false;
        }
        let from = self.on_page(x, y).and_then(|(r, x, y)| r.spot_near(x, y));
        self.drag = from.map(|from| Drag::Text { from, moved: false });
        from.is_some()
    }

    pub(super) fn pick_to(&mut self, from: Spot, x: f32, y: f32) {
        let to = self.on_page(x, y).and_then(|(r, x, y)| r.spot_near(x, y));
        self.picked = to.map(|to| (from, to));
        self.dirty = true;
    }

    /// The button was let go without having moved: that means the paragraph.
    pub(super) fn copy_block_at(&mut self, from: Spot) {
        let Some(reading) = self.reading() else { return };
        let holds = |b: &&Block| b.lines.contains(&from.0);
        let Some(b) = reading.blocks.iter().position(|b| holds(&b)) else { return };
        self.copy_block(b);
    }

    pub(super) fn copy_block(&mut self, index: usize) {
        let Some(b) = self.reading().and_then(|r| r.blocks.get(index)) else { return };
        let (text, lines) = (b.text.clone(), b.lines.clone());
        // So that one can see what was copied.
        self.picked = self.reading().and_then(|r| r.all_of(lines));
        self.dirty = true;
        self.effects.push(Effect::CopyText(text, self.s.text_copied));
    }

    /// A double click picks a word, and copies it instead of the paragraph.
    pub(super) fn pick_word(&mut self, x: f32, y: f32) -> bool {
        let word = self.on_page(x, y).and_then(|(r, x, y)| r.word_at(x, y));
        if word.is_none() {
            return self.block_on_canvas(x, y).is_some();
        }
        self.picked = word;
        self.dirty = true;
        self.copy_picked()
    }

    pub(super) fn pick_all(&mut self) {
        self.picked = self.reading().and_then(Reading::whole);
        self.dirty = true;
    }

    /// Returns whether anything was picked.
    pub(super) fn copy_picked(&mut self) -> bool {
        let (Some(r), Some((a, b))) = (self.reading(), self.picked) else { return false };
        let text = r.between(a, b);
        if text.is_empty() {
            return false;
        }
        self.effects.push(Effect::CopyText(text, self.s.text_copied));
        true
    }

    /// Whether what is written on the picture is shown, or looked for.
    pub fn shows_text(&self) -> bool {
        self.panel == Some(Panel::Text) && !self.browsing && self.layer().is_none()
    }

    pub(super) fn copy_shown_text(&mut self) {
        if !self.copy_picked() {
            let s = self.s;
            let searching = matches!(self.text, TextScan::Running);
            self.notify(if searching { s.reading_text } else { s.pick_first });
        }
    }

    pub(super) fn copy_all_text(&mut self, markdown: bool) {
        let Some(r) = self.reading().filter(|r| !r.blocks.is_empty()) else { return };
        let text = if markdown { r.markdown() } else { r.text() };
        self.effects.push(Effect::CopyText(text, self.s.text_copied));
    }

    // ---- The panel ----

    fn text_line(&self) -> f32 {
        LINE * f32::from(self.text_scale) / 100.0
    }

    /// What tells how much was found, above the paragraphs.
    pub fn text_summary(&self) -> Rect {
        let p = self.layout.panel.unwrap_or_default();
        let h = 30.0 + 36.0 * f32::from(self.text_scale) / 100.0;
        Rect::new(p.x + 14.0, p.y + INFO_TOP, p.w - 28.0, h)
    }

    /// Where the paragraphs are, and the lower end of which they are scrolled out of.
    pub fn text_area(&self) -> Rect {
        let p = self.layout.panel.unwrap_or_default();
        let y = self.text_summary().bottom() + BETWEEN / 2.0;
        Rect::new(p.x, y, p.w, (p.bottom() - y).max(0.0))
    }

    /// Breaks the paragraphs into lines. `App::relayout` calls this.
    pub(super) fn arrange_passages(&mut self) {
        let (Some(p), Some(r)) = (self.layout.panel, self.reading()) else { return };
        if self.panel != Some(Panel::Text) {
            return;
        }
        let measure = |s: &str, font: Font| match &self.gfx {
            Some(g) => g.text_width(s, font),
            None => s.chars().count() as f32 * 7.0,
        };
        let mut y = 0.0;
        let one = |b: &Block| {
            let font = if b.rank > 0 { Font::Strong } else { Font::Body };
            let lines = wrap(&b.text, p.w - 28.0 - 2.0 * PAD.0, |s| measure(s, font));
            let passage = Passage { y, lines, heading: b.rank > 0, formula: b.formula };
            y += self.passage_height(&passage) + BETWEEN;
            passage
        };
        self.passages = r.blocks.iter().map(one).collect();
        self.text_scroll = self.text_scroll.min(self.text_room());
    }

    fn passage_height(&self, p: &Passage) -> f32 {
        let kind = if p.formula { KIND } else { 0.0 };
        kind + p.lines.len() as f32 * self.text_line() + 2.0 * PAD.1
    }

    /// The plate of a paragraph in the panel, and how high its lines are.
    pub fn passage_rect(&self, index: usize) -> (Rect, f32) {
        let area = self.text_area();
        let (y, h) = self.passages.get(index).map_or((0.0, 0.0), |p| (p.y, self.passage_height(p)));
        let y = area.y + BETWEEN / 2.0 + y - self.text_scroll;
        (Rect::new(area.x + 14.0, y, area.w - 28.0, h), self.text_line())
    }

    /// Where the lines of it begin.
    pub fn passage_text(&self, index: usize) -> Rect {
        let (r, _) = self.passage_rect(index);
        let kind = if self.passages.get(index).is_some_and(|p| p.formula) { KIND } else { 0.0 };
        let r = r.inset_xy(PAD.0, PAD.1);
        Rect { y: r.y + kind, h: r.h - kind, ..r }
    }

    pub(super) fn block_in_panel(&self, x: f32, y: f32) -> Option<usize> {
        self.layout.panel?;
        if self.panel != Some(Panel::Text) || y < self.text_area().y {
            return None;
        }
        (0..self.passages.len()).find(|i| self.passage_rect(*i).0.contains(x, y))
    }

    /// Whether it is what one has picked, so that it was copied.
    pub fn is_block_picked(&self, index: usize) -> bool {
        let Some(r) = self.reading().filter(|_| self.picked.is_some()) else { return false };
        r.blocks.get(index).is_some_and(|b| r.all_of(b.lines.clone()) == self.picked)
    }

    /// How far the text in the panel can be scrolled.
    pub(super) fn passages_room(&self, h: f32) -> f32 {
        let last = self.passages.last();
        let all = last.map_or(0.0, |p| p.y + self.passage_height(p));
        let above = h - self.text_area().h;
        (above + BETWEEN / 2.0 + all + 14.0 - h).max(0.0)
    }

    // ---- Codes ----

    /// Searches the current photo, once it can be seen.
    pub(super) fn look_for_codes(&mut self) {
        let Some(path) = self.current.clone().filter(|_| !self.browsing) else { return };
        if self.is_video() || !self.pictures.contains_key(&path) {
            if self.codes.take().is_some() {
                self.code_over = None;
            }
            return;
        }
        let turns = self.turns.get(&path).copied().unwrap_or(0);
        let known = self.codes.as_ref().is_some_and(|(p, t, _)| *p == path && *t == turns);
        if !known {
            self.codes = None;
            self.queue(Job::Codes(path, turns), false);
        }
    }

    pub(super) fn on_codes(&mut self, path: PathBuf, turns: u8, codes: Vec<Code>) {
        self.pending.remove(&Job::Codes(path.clone(), turns));
        let now = self.turns.get(&path).copied().unwrap_or(0);
        if self.current.as_ref() == Some(&path) && now == turns {
            self.codes = Some((path, turns, codes));
        }
    }

    /// Those that are to be seen now.
    pub fn codes(&self) -> &[Code] {
        let busy = self.browsing || self.slideshow || self.board.open || self.editor.is_some();
        if busy || self.export.is_some() || self.printing.is_some() {
            return &[];
        }
        match (self.reading(), &self.codes) {
            (Some(r), _) if !r.codes.is_empty() => &r.codes,
            (_, Some((path, _, codes))) if self.current.as_ref() == Some(path) => codes,
            _ => &[],
        }
    }

    /// Its corners on the screen, a little around it.
    pub fn code_shape(&self, index: usize) -> Option<[(f32, f32); 4]> {
        let r = self.view.image_rect(&self.stage()?);
        let place = |(x, y): (f32, f32)| (r.x + x * r.w, r.y + y * r.h);
        let corners = self.codes().get(index)?.corners.map(place);
        let (x, y) = corners.iter().fold((0.0, 0.0), |a, c| (a.0 + c.0 / 4.0, a.1 + c.1 / 4.0));
        Some(corners.map(|c| {
            let far = (c.0 - x).hypot(c.1 - y).max(1.0);
            let k = (far + 9.0) / far;
            (x + (c.0 - x) * k, y + (c.1 - y) * k)
        }))
    }

    fn code_bounds(&self, index: usize) -> Option<Rect> {
        let c = self.code_shape(index)?;
        let of = |f: fn(f32, f32) -> f32, v: [f32; 4]| v.into_iter().reduce(f).unwrap_or(0.0);
        let (xs, ys) = (c.map(|c| c.0), c.map(|c| c.1));
        let (x, y) = (of(f32::min, xs), of(f32::min, ys));
        Some(Rect::new(x, y, of(f32::max, xs) - x, of(f32::max, ys) - y))
    }

    /// The code the pointer is at, and the card beside it.
    pub fn code_card(&self) -> Option<(&Code, Rect)> {
        let (index, w) = self.code_over?;
        let code = self.codes().get(index)?;
        let (r, c) = (self.code_bounds(index)?, self.layout.canvas);
        let x = (r.center().0 - w / 2.0).clamp(c.x + 8.0, (c.right() - w - 8.0).max(c.x + 8.0));
        let below = r.bottom() + 6.0;
        let y = if below + CARD_H < c.bottom() - 8.0 { below } else { r.y - 6.0 - CARD_H };
        let y = y.clamp(c.y + 8.0, (c.bottom() - CARD_H - 8.0).max(c.y + 8.0));
        Some((code, Rect::new(x, y, w, CARD_H)))
    }

    /// What is written on the card: where it leads, and all of it.
    pub fn code_words(&self, code: &Code) -> (String, String) {
        let whole: String = code.text.split_whitespace().collect::<Vec<_>>().join(" ");
        match code.host() {
            Some(host) => (host.to_owned(), whole),
            None => (self.s.code_text.to_owned(), whole),
        }
    }

    /// The pointer has moved.
    pub(super) fn track_code(&mut self, x: f32, y: f32) {
        let on_card = self.code_card().is_some_and(|(_, r)| r.inset(-NEAR).contains(x, y));
        let free = matches!(self.layout.hit(x, y), Some(Id::Canvas | Id::Prev | Id::Next));
        if on_card || self.menu.is_some() {
            return;
        }
        let near =
            |i: &usize| self.code_bounds(*i).is_some_and(|r| r.inset(-NEAR / 2.0).contains(x, y));
        let over = (0..self.codes().len()).find(near).filter(|_| free);
        if over == self.code_over.map(|o| o.0) {
            return;
        }
        self.dirty = true;
        let Some(i) = over else { return self.code_over = None };
        let code = &self.codes()[i];
        let (title, whole) = self.code_words(code);
        let width = |g: &Gfx| {
            let (a, b) = (g.text_width(&title, Font::Strong), g.text_width(&whole, Font::Caption));
            a.max(b) + 96.0
        };
        let w = self.gfx.as_ref().map_or(280.0, width).clamp(180.0, 380.0);
        let host = code.host().filter(|_| self.site_icons).map(str::to_owned);
        self.code_over = Some((i, w));
        if let Some(host) = host.filter(|h| !self.sites.contains_key(h)) {
            self.sites.insert(host.clone(), None);
            self.queue(Job::SiteIcon(host), false);
        }
    }

    pub(super) fn open_code(&mut self) {
        let Some((code, _)) = self.code_card() else { return };
        let effect = match code.link() {
            Some(link) => Effect::OpenLink(link.to_owned()),
            None => Effect::CopyText(code.text.clone(), self.s.text_copied),
        };
        self.effects.push(effect);
    }

    // ---- Networks in the settings ----

    /// Downloads one, stops that, or asks whether to delete it.
    pub(super) fn switch_model(&mut self, brain: Brain) {
        if self.is_getting(brain) {
            self.stop_getting(brain);
        } else if self.has(brain) {
            self.ask(About::Forgetting(brain));
        } else {
            self.get(brain);
        }
    }

    pub(super) fn forget_model(&mut self, brain: Brain) {
        if brain == Brain::Search {
            return self.forget_looks();
        }
        if brain == Brain::People {
            return self.forget_people();
        }
        if brain == Brain::Text {
            self.forget_texts(true);
        }
        self.loader.studio().ask(Task::Forget(brain));
        if let Some(e) = self.editor.as_mut().filter(|_| brain == Brain::Eraser) {
            e.warm = false;
        }
    }

    // ---- How loud videos are ----

    /// What the sound of the current video is multiplied with.
    fn wanted_gain(&self) -> f32 {
        let loud = self.current.as_ref().and_then(|p| self.loud.get(p));
        loud.filter(|_| self.even).map_or(1.0, |l| loudness::gain(*l))
    }

    /// Another video begins: at once as loud as it should be.
    pub(super) fn begin_gain(&mut self) {
        self.gain = self.wanted_gain();
    }

    /// Nobody should be startled when it becomes known in the middle.
    pub(super) fn step_gain(&mut self, dt: f32) -> bool {
        let to = self.wanted_gain();
        if self.gain == to {
            return false;
        }
        let k = 10f32.powf(GLIDE * dt / 20.0);
        let next = if self.gain < to { (self.gain * k).min(to) } else { (self.gain / k).max(to) };
        self.gain = if self.video.as_ref().is_some_and(|v| v.is_playing()) { next } else { to };
        self.tell_volume();
        self.gain != to
    }

    /// Listens to the current video, and to those that are next.
    pub(super) fn listen_near(&mut self) {
        for job in self.loader.forget_loudness() {
            self.pending.remove(&job);
        }
        if !self.even || self.browsing || self.minimized {
            return;
        }
        let Some(i) = self.index() else { return };
        let videos = |e: &&folder::Entry| e.is_video() && !e.is_in_cloud();
        let after = self.files[i..].iter().filter(videos).take(AHEAD + 1);
        let before = self.files[..i].iter().rev().filter(videos).take(AHEAD);
        let mut near: Vec<_> = after.enumerate().chain(before.enumerate()).collect();
        near.sort_by_key(|(n, _)| *n);
        let near = near.into_iter().map(|(_, e)| e.path.clone());
        let new: Vec<PathBuf> = near.filter(|p| !self.loud.contains_key(p)).collect();
        for path in new {
            self.queue(Job::Loudness(path), false);
        }
    }

    pub(super) fn on_loudness(&mut self, path: PathBuf, loud: f32) {
        self.pending.remove(&Job::Loudness(path.clone()));
        self.loud.insert(path, loud);
    }
}

/// The networks in the order of the settings.
pub fn model_rows() -> impl Iterator<Item = (Id, Brain)> {
    Brain::ALL.into_iter().enumerate().map(|(n, b)| (ui::Id::Model(n as u8), b))
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn long_texts_are_broken() {
        let one = |s: &str| s.chars().count() as f32;
        assert_eq!(wrap("one two three", 8.0, one), ["one two", "three"]);
        assert_eq!(wrap("a\r\nb c", 8.0, one), ["a", "b c"]);
        assert_eq!(wrap("人人人人人", 2.0, one), ["人人", "人人", "人"]);
        assert_eq!(wrap("x abcdefgh y", 5.0, one), ["x", "abcde", "fgh y"]);
        assert_eq!(wrap("", 5.0, one), [""]);
    }
}
