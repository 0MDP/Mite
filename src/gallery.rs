//! Where everything in the gallery goes. Pure code: no Win32, no drawing.

use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::catalog::{Heading, Known, Listing, Place};
use crate::folder::{Entry, Kind};
use crate::sizes;
use crate::ui::Rect;

/// Between folders, and between pictures of the usual size.
pub const GAP: f32 = 9.0;
/// Free space beside, above and below them.
pub const PAD: f32 = 24.0;
const FOLDER_W: f32 = 230.0;
const FOLDER_H: f32 = 46.0;
const HEADING: f32 = 48.0;
/// A person: a round face, the name, and the number of pictures.
const PERSON: (f32, f32) = (148.0, 180.0);
pub const FACE: f32 = 116.0;
/// Where a heading that stays on screen ends.
pub const STUCK: f32 = 46.0;
const BAR_W: f32 = 14.0;

/// Height of a row, which the user can change.
pub const SIZE: f32 = 210.0;
pub const SIZES: std::ops::RangeInclusive<f32> = 44.0..=560.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Whole pictures in rows of equal width, instead of squares cut out of them.
    pub river: bool,
    pub size: f32,
}

impl Look {
    /// How far apart and how round pictures of this size are: a little less
    /// than usual if they are small, and more if they are large.
    pub fn spread(self) -> f32 {
        const MOST: f32 = 0.2;
        let (least, most) = (*SIZES.start(), *SIZES.end());
        if self.size < SIZE {
            1.0 - MOST * ((SIZE - self.size) / (SIZE - least)).min(1.0)
        } else {
            1.0 + MOST * ((self.size - SIZE) / (most - SIZE)).min(1.0)
        }
    }
}

/// A month on the timeline.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub date: [u16; 2],
    /// Where its first picture is in the gallery.
    y: f32,
    /// Where it is on the timeline, 0 to 1.
    pub t: f32,
}

/// A line of the scale beside the gallery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    pub y: f32,
    pub kind: TickKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickKind {
    Plain,
    Month,
    /// Has the year written beside it, if there is room.
    Year(Option<u16>),
}

/// About how far apart the lines of the scale are, and at least the years.
const TICK_STEP: f32 = 7.0;
const YEAR_STEP: f32 = 19.0;

pub struct Gallery {
    pub place: Place,
    /// Everything there is, including what is not shown.
    pub known: Option<Known>,
    pub list: Listing,
    /// Width by height of each file; see `sizes` for the special values.
    pub aspects: Vec<f32>,
    pub loaded: bool,
    pub selected: Option<usize>,
    pub scroll: f32,
    pub target: f32,
    pub marks: Vec<Mark>,
    area: Rect,
    /// Between pictures of the current size.
    gap: f32,
    /// Of the folders, and of the headings above them. These tell whether the
    /// folders below are suggested, and how many they are.
    folder_cells: Vec<Rect>,
    folder_heads: Vec<(bool, usize, f32)>,
    /// Relative to the top of the contents.
    cells: Vec<Rect>,
    /// Tops of the headings.
    heads: Vec<f32>,
    height: f32,
}

impl Gallery {
    pub fn new(place: Place) -> Self {
        Self {
            place,
            known: None,
            list: Listing::default(),
            aspects: Vec::new(),
            loaded: false,
            selected: None,
            scroll: 0.0,
            target: 0.0,
            marks: Vec::new(),
            area: Rect::default(),
            gap: GAP,
            folder_cells: Vec::new(),
            folder_heads: Vec::new(),
            cells: Vec::new(),
            heads: Vec::new(),
            height: 0.0,
        }
    }

    pub fn files(&self) -> &[Entry] {
        &self.list.files
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.list.folders
    }

    pub fn is_empty(&self) -> bool {
        self.files().is_empty() && self.folder_count() == 0
    }

    /// Folders, or what is in their place.
    fn folder_count(&self) -> usize {
        self.list.folders.len().max(self.list.people.len())
    }

    /// The people that can be seen, or are about to be.
    pub fn people_near(&self) -> impl Iterator<Item = usize> {
        let (top, bottom) = (self.target - 0.3 * self.area.h, self.target + 1.3 * self.area.h);
        let near = move |r: &Rect| r.bottom() > top && r.y < bottom;
        let all = if self.list.people.is_empty() { &[][..] } else { &self.folder_cells[..] };
        let near: Vec<usize> = (0..all.len()).filter(|i| near(&all[*i])).collect();
        near.into_iter()
    }

    fn aspect(&self, index: usize) -> f32 {
        sizes::or_usual(self.aspects.get(index).copied(), &self.files()[index])
    }

    /// Lays everything out again. What was at the top stays at the top, or
    /// `hold` stays where it was.
    pub fn arrange(&mut self, area: Rect, look: Look, hold: Option<usize>) {
        let rest = self.scroll - self.target;
        let top = || (self.target > 0.0).then(|| self.visible(self.target).start);
        let anchor = hold
            .or_else(top)
            .and_then(|i| Some((i, self.cells.get(i)?.center().1 - self.target)))
            .filter(|(i, _)| *i < self.files().len());

        self.area = area;
        self.gap = GAP * look.spread();
        if !self.list.spots.is_empty() {
            // They are on a map instead.
            (self.scroll, self.target, self.height) = (0.0, 0.0, 0.0);
            self.cells.clear();
            self.heads.clear();
            self.folder_cells.clear();
            self.folder_heads.clear();
            return self.marks.clear();
        }
        let width = (area.w - 2.0 * PAD).max(1.0);
        let grouped = !self.list.groups.is_empty();
        let mut y = self.place_folders(width);
        if y == 0.0 && !grouped {
            y = 8.0;
        }

        self.cells.clear();
        self.heads.clear();
        let counts: Vec<usize> = if grouped {
            self.list.groups.iter().map(|(_, n)| *n).collect()
        } else {
            vec![self.files().len()]
        };
        for n in counts {
            if grouped {
                self.heads.push(y);
                y += HEADING;
            }
            let end = self.cells.len() + n;
            y = if look.river {
                self.river(end, y, width, look.size)
            } else {
                self.squares(end, y, width, look.size)
            };
        }
        self.height = y - self.gap + PAD;
        self.mark();

        if let Some((i, d)) = anchor
            && let Some(c) = self.cells.get(i)
        {
            self.target = c.center().1 - d;
        }
        // A scroll that is under way goes on.
        self.target = self.clamp(self.target);
        self.scroll = self.clamp(self.target + rest);
    }

    /// Puts the folders above everything else; returns where they end.
    fn place_folders(&mut self, width: f32) -> f32 {
        let columns = ((width + GAP) / (FOLDER_W + GAP)).floor().max(1.0);
        let whole = (width - (columns - 1.0) * GAP) / columns;
        self.folder_cells.clear();
        self.folder_heads.clear();
        if !self.list.people.is_empty() {
            return self.place_people(width);
        }
        let kinds = &self.list.kinds;
        let suggested = kinds.iter().filter(|k| **k == Kind::Suggested).count();
        let (mut x, mut y) = (PAD, 8.0);
        for (i, kind) in kinds.iter().enumerate() {
            let head = match kind {
                Kind::Suggested if i == 0 => Some((true, suggested)),
                Kind::Plain if suggested > 0 && i == suggested => Some((false, kinds.len() - i)),
                _ => None,
            };
            if let Some((first, count)) = head {
                y = if i == 0 { 0.0 } else { y + FOLDER_H + GAP };
                self.folder_heads.push((first, count, y));
                (x, y) = (PAD, y + HEADING);
            }
            // The letter of a drive says enough.
            let w = if matches!(kind, Kind::Drive { .. }) { (whole - GAP) / 2.0 } else { whole };
            if x + w > PAD + width + 0.5 {
                (x, y) = (PAD, y + FOLDER_H + GAP);
            }
            self.folder_cells.push(Rect::new(x, y, w, FOLDER_H));
            x += w + GAP;
        }
        if kinds.is_empty() { 0.0 } else { y + FOLDER_H + GAP }
    }

    fn place_people(&mut self, width: f32) -> f32 {
        let (w, h) = PERSON;
        // The first and the last face of a row are at the edges.
        let beside = (w - FACE) / 2.0;
        let width = width + 2.0 * beside;
        let columns = (width / w).floor().max(1.0);
        let wide = if columns > 1.0 { (width - w) / (columns - 1.0) } else { width };
        let n = self.list.people.len();
        for i in 0..n {
            let (row, column) = (i / columns as usize, i % columns as usize);
            let (x, y) = (PAD - beside + column as f32 * wide, 8.0 + row as f32 * h);
            self.folder_cells.push(Rect::new(x, y, w, h));
        }
        8.0 + n.div_ceil(columns as usize) as f32 * h
    }

    fn squares(&mut self, end: usize, mut y: f32, width: f32, size: f32) -> f32 {
        let gap = self.gap;
        let columns = ((width + gap) / (size + gap)).round().max(1.0);
        let side = (width - (columns - 1.0) * gap) / columns;
        let columns = columns as usize;
        let count = end - self.cells.len();
        for n in 0..count {
            if n > 0 && n % columns == 0 {
                y += side + gap;
            }
            let x = PAD + (n % columns) as f32 * (side + gap);
            self.cells.push(Rect::new(x, y, side, side));
        }
        if count > 0 { y + side + gap } else { y }
    }

    /// Fills rows that all end at the same edge, by varying their height.
    fn river(&mut self, end: usize, mut y: f32, width: f32, size: f32) -> f32 {
        let gap = self.gap;
        while self.cells.len() < end {
            let first = self.cells.len();
            let (mut sum, mut n, mut full) = (0.0, 0, false);
            while first + n < end && !full {
                let a = self.aspect(first + n);
                let gaps = n as f32 * gap;
                let (now, next) = (sum * size + gaps - gap, (sum + a) * size + gaps);
                full = next >= width;
                // One more makes the row lower, stopping here makes it higher.
                if full && n > 0 && next - width > width - now {
                    break;
                }
                sum += a;
                n += 1;
            }
            let fitting = (width - (n - 1) as f32 * gap) / sum;
            // The end of a group does not have to fill its row.
            let h = if full { fitting } else { fitting.min(size) };
            let mut x = PAD;
            for i in first..first + n {
                let w = self.aspect(i) * h;
                self.cells.push(Rect::new(x, y, w, h));
                x += w + gap;
            }
            y += h + gap;
        }
        y
    }

    // ---- Timeline ----

    fn mark(&mut self) {
        self.marks.clear();
        let n = self.list.marks.len() as f32;
        let mut t = 0.0;
        for (date, first) in &self.list.marks {
            let Some(c) = self.cells.get(*first) else { continue };
            // A group begins with its heading.
            let head = self.heads.partition_point(|h| *h <= c.y).checked_sub(1);
            let y = match head.map(|h| self.heads[h]) {
                Some(h) if c.y - h < HEADING + 1.0 => h,
                _ => c.y,
            };
            // Months take room by what they hold, but none of them vanishes.
            if let Some(last) = self.marks.last() {
                t += 0.45 * (y - last.y) / self.height + 0.55 / n;
            }
            self.marks.push(Mark { date: *date, y, t });
        }
        if let Some(last) = self.marks.last() {
            let whole = t + 0.45 * (self.height - last.y) / self.height + 0.55 / n;
            self.marks.iter_mut().for_each(|m| m.t /= whole);
        }
    }

    /// The scale of a timeline of the height `h`, from top to bottom: lines at
    /// even distances, like on the ring of a lens. Months and years are marked
    /// on the line that is closest to where they begin.
    pub fn ticks(&self, h: f32) -> Vec<Tick> {
        let n = (h / TICK_STEP).max(1.0) as usize;
        let step = h / n as f32;
        let plain = |i| Tick { y: step * i as f32, kind: TickKind::Plain };
        let mut out: Vec<Tick> = (0..=n).map(plain).collect();
        let (mut label, mut year) = (f32::MIN, 0);
        for m in &self.marks {
            let tick = &mut out[((m.t * n as f32).round() as usize).min(n)];
            if m.date[0] != year {
                year = m.date[0];
                let room = tick.y - label >= YEAR_STEP;
                if room {
                    label = tick.y;
                }
                // The first of several years on the same line keeps its name.
                if room || !matches!(tick.kind, TickKind::Year(_)) {
                    tick.kind = TickKind::Year(room.then_some(year));
                }
            } else if tick.kind == TickKind::Plain {
                tick.kind = TickKind::Month;
            }
        }
        out
    }

    /// Where the gallery is now on the timeline, 0 to 1.
    pub fn now(&self) -> f32 {
        let (start, end) = self.last_screen();
        let s = self.scroll;
        // The top of the screen cannot reach the end of the pictures: over the
        // last screen, the place that counts moves down to the bottom.
        let place =
            if s > start { start + (s - start) * (self.height - start) / (end - start) } else { s };
        self.time_at(place)
    }

    /// The scroll position for which `now` is `t`.
    pub fn scroll_for(&self, t: f32) -> f32 {
        let (start, end) = self.last_screen();
        let place = self.scroll_to_time(t.clamp(0.0, 1.0));
        if place > start {
            start + (place - start) * (end - start) / (self.height - start)
        } else {
            place
        }
    }

    fn last_screen(&self) -> (f32, f32) {
        let end = self.clamp(f32::MAX);
        ((end - self.area.h).max(0.0), end)
    }

    /// Position on the timeline that belongs to a scroll position.
    fn time_at(&self, scroll: f32) -> f32 {
        self.convert(scroll, |m| (m.y, m.t), (self.height, 1.0))
    }

    /// And the other way round.
    fn scroll_to_time(&self, t: f32) -> f32 {
        self.convert(t, |m| (m.t, m.y), (1.0, self.height))
    }

    /// Straight lines from month to month.
    fn convert(&self, v: f32, pair: impl Fn(&Mark) -> (f32, f32), end: (f32, f32)) -> f32 {
        let Some(n) = self.marks.partition_point(|m| pair(m).0 <= v).checked_sub(1) else {
            return self.marks.first().map_or(0.0, |m| pair(m).1);
        };
        let a = pair(&self.marks[n]);
        let b = self.marks.get(n + 1).map_or(end, &pair);
        a.1 + (b.1 - a.1) * ((v - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0)
    }

    pub fn month_at(&self, t: f32) -> Option<[u16; 2]> {
        let n = self.marks.partition_point(|m| m.t <= t + 1e-4).max(1) - 1;
        self.marks.get(n).map(|m| m.date)
    }

    // ---- Looking things up ----

    pub fn clamp(&self, scroll: f32) -> f32 {
        scroll.clamp(0.0, (self.height - self.area.h).max(0.0))
    }

    fn on_screen(&self, r: Rect) -> Rect {
        Rect { x: r.x + self.area.x, y: r.y + self.area.y - self.scroll, ..r }
    }

    /// Where a picture is on screen.
    pub fn cell(&self, index: usize) -> Rect {
        self.on_screen(self.cells[index])
    }

    /// The same if there may be none: on a map, pictures have no cells.
    pub fn cell_of(&self, index: usize) -> Option<Rect> {
        self.cells.get(index).map(|r| self.on_screen(*r))
    }

    pub fn folder(&self, index: usize) -> Rect {
        self.on_screen(self.folder_cells[index])
    }

    /// The headings above the folders: whether they are about suggested ones,
    /// how many these are, and where the heading is on screen.
    pub fn folder_headings(&self) -> impl Iterator<Item = (bool, usize, Rect)> + '_ {
        let w = self.area.w - 2.0 * PAD;
        let head = move |(first, count, y): &(bool, usize, f32)| {
            (*first, *count, self.on_screen(Rect::new(PAD, *y, w, HEADING)))
        };
        self.folder_heads.iter().map(head)
    }

    /// All headings, with the files below them, and where they are.
    pub fn all_headings(&self) -> impl Iterator<Item = (&Heading, Range<usize>, Rect)> + '_ {
        let mut end = 0;
        self.heads.iter().zip(&self.list.groups).map(move |(y, (h, n))| {
            end += n;
            let r = self.on_screen(Rect::new(PAD, *y, self.area.w - 2.0 * PAD, HEADING));
            (h, end - n..end, r)
        })
    }

    /// Visible headings, with the files below them, and where they are on screen.
    pub fn headings(&self) -> impl Iterator<Item = (&Heading, Range<usize>, Rect)> + '_ {
        let a = self.area;
        self.all_headings().filter(move |(_, _, r)| r.bottom() > a.y && r.y < a.bottom())
    }

    /// The heading of what fills the screen once it has left it, with the files below
    /// it, and how far the next one has pushed it up. Only where the pictures do not
    /// tell themselves what they are doing there.
    pub fn stuck(&self) -> Option<(&Heading, usize, f32)> {
        let on_screen = |y: &f32| y - self.scroll;
        let i = self.heads.partition_point(|y| on_screen(y) < -4.0).checked_sub(1)?;
        let (heading, count) = self.list.groups.get(i)?;
        let found = matches!(
            heading,
            Heading::Named
                | Heading::Written
                | Heading::Nearly
                | Heading::Seen
                | Heading::Like(_)
                | Heading::Called(_)
        );
        let next = self.heads.get(i + 1).map_or(f32::MAX, on_screen);
        found.then_some((heading, *count, (next - STUCK - 4.0).min(0.0)))
    }

    /// Where it is: above the pictures, which are not seen behind it.
    pub fn band(&self) -> Option<Rect> {
        let (.., pushed) = self.stuck()?;
        Some(Rect { h: (STUCK + pushed).max(0.0), ..self.area })
    }

    /// The first of those that are nearly the same.
    pub fn is_best(&self, index: usize) -> bool {
        let mut start = 0;
        self.list.groups.iter().any(|(heading, n)| {
            start += n;
            *heading == Heading::Alike && start - n == index
        })
    }

    /// All others of them.
    pub fn spare(&self) -> impl Iterator<Item = &Entry> {
        let alike = |(heading, n): &(Heading, usize)| (*heading == Heading::Alike, *n);
        let all = self.list.groups.iter().map(alike);
        let spare = all.flat_map(|(alike, n)| (0..n).map(move |i| alike && i > 0));
        self.files().iter().zip(spare).filter(|(_, spare)| *spare).map(|(e, _)| e)
    }

    /// The pictures that can be seen, at least partly, when scrolled to `top`.
    pub fn visible(&self, top: f32) -> Range<usize> {
        self.between(top, top + self.area.h)
    }

    /// Visible parts of the pictures, and what lies just below the window.
    pub fn shapes(&self, below: f32) -> impl Iterator<Item = (usize, Rect)> {
        let (s, a) = (self.scroll, self.area);
        let cut = move |i| {
            let r = self.cell(i);
            let y = r.y.max(a.y);
            (i, Rect { y, h: r.bottom() - y, ..r })
        };
        self.between(s, s + a.h + below).map(cut)
    }

    /// The pictures up to a good half of a screen before and after.
    pub fn nearby(&self, top: f32) -> Range<usize> {
        self.between(top - 0.6 * self.area.h, top + 1.6 * self.area.h)
    }

    fn between(&self, top: f32, bottom: f32) -> Range<usize> {
        // Rows only ever go down, and a row has one height.
        let first = self.cells.partition_point(|r| r.bottom() <= top);
        first..self.cells.partition_point(|r| r.y < bottom).max(first)
    }

    /// Whether pictures can be seen at this place.
    fn is_open(&self, x: f32, y: f32) -> bool {
        self.area.contains(x, y) && self.band().is_none_or(|b| y >= b.bottom())
    }

    pub fn picture_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.is_open(x, y) {
            return None;
        }
        self.visible(self.scroll).find(|i| self.cell(*i).contains(x, y))
    }

    /// The picture at this height that is closest to a point.
    pub fn closest(&self, x: f32, y: f32) -> Option<usize> {
        let half = self.gap / 2.0 + 0.5;
        let y = y.clamp(self.area.y, self.area.bottom());
        let far = |i: &usize| {
            let r = self.cell(*i);
            ((r.x - x).max(x - r.right()).max(0.0) * 8.0) as u32
        };
        self.visible(self.scroll)
            .filter(|i| {
                let r = self.cell(*i);
                r.y - half <= y && y <= r.bottom() + half
            })
            .min_by_key(far)
    }

    /// Height of the part that can be seen.
    pub fn page(&self) -> f32 {
        self.area.h
    }

    pub fn folder_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.is_open(x, y) {
            return None;
        }
        let near = |i: &usize| match self.list.people.is_empty() {
            true => self.folder(*i).contains(x, y),
            false => {
                let (cx, cy) = self.face(*i).center();
                (x - cx).hypot(y - cy) <= FACE / 2.0 + 2.0
            }
        };
        (0..self.folder_cells.len()).find(near)
    }

    /// The round picture of a person.
    pub fn face(&self, index: usize) -> Rect {
        let r = self.folder(index);
        Rect::new(r.center().0 - FACE / 2.0, r.y + 8.0, FACE, FACE)
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.files().iter().position(|e| e.path.as_os_str() == path.as_os_str())
    }

    /// The picture closest to `from` in the next row down or up.
    pub fn row_from(&self, from: usize, down: bool) -> usize {
        let a = self.cells[from];
        let row = |y: f32| {
            self.cells.partition_point(|r| r.y < y)..self.cells.partition_point(|r| r.y <= y)
        };
        let here = row(a.y);
        let next = if down { Some(here.end) } else { here.start.checked_sub(1) };
        let Some(next) = next.and_then(|i| self.cells.get(i)) else { return from };
        let distance = |i: &usize| ((self.cells[*i].center().0 - a.center().0).abs() * 8.0) as u32;
        row(next.y).min_by_key(distance).unwrap_or(from)
    }

    /// Scrolls no further than needed to show a picture, or to its middle.
    pub fn reveal(&mut self, index: usize, center: bool) {
        let Some(r) = self.cells.get(index) else { return };
        self.target = self.clamp(if !center && r.y <= self.cells[0].y {
            // The folders are above the first row.
            0.0
        } else if center {
            r.y + r.h / 2.0 - self.area.h / 2.0
        } else {
            // The heading above the first row comes along.
            self.target.min(r.y - HEADING).max(r.bottom() + PAD - self.area.h)
        });
    }

    /// Forgets a file. The layout is out of date until `arrange`.
    pub fn remove(&mut self, path: &Path) {
        self.selected = None;
        let Some(i) = self.index_of(path) else { return };
        self.list.files.remove(i);
        if i < self.aspects.len() {
            self.aspects.remove(i);
        }
        let mut end = 0;
        let group = self.list.groups.iter_mut().find(|(_, n)| {
            end += n;
            end > i
        });
        let mut alone = None;
        if let Some((heading, n)) = group {
            *n -= 1;
            // There is nothing left it could be like.
            alone = (*heading == Heading::Alike && *n == 1).then(|| end - 2);
        }
        self.list.groups.retain(|(_, n)| *n > 0);

        let marks = &mut self.list.marks;
        marks.iter_mut().filter(|m| m.1 > i).for_each(|m| m.1 -= 1);
        // A month ends where the next one begins; an empty one goes.
        let count = self.list.files.len();
        let ends: Vec<usize> = marks.iter().skip(1).map(|m| m.1).chain([count]).collect();
        let mut end = ends.into_iter();
        marks.retain(|m| end.next().is_some_and(|e| m.1 < e));
        if let Some(path) = alone.map(|i| self.list.files[i].path.clone()) {
            self.remove(&path);
        }
    }

    // ---- Scroll bar ----

    /// The bar and its movable part, if not everything fits.
    pub fn bar(&self) -> Option<(Rect, Rect)> {
        let a = self.area;
        if self.height <= a.h + 0.5 {
            return None;
        }
        let bar = Rect::new(a.right() - BAR_W, a.y + 4.0, BAR_W, a.h - 12.0);
        let h = (bar.h * a.h / self.height).max(40.0);
        let y = bar.y + (bar.h - h) * (self.scroll / (self.height - a.h)).clamp(0.0, 1.0);
        Some((bar, Rect::new(bar.x, y, bar.w, h)))
    }

    /// Scroll position that puts the top of the movable part at `y`.
    pub fn scroll_at(&self, y: f32) -> f32 {
        let Some((bar, thumb)) = self.bar() else { return 0.0 };
        let t = (y - bar.y) / (bar.h - thumb.h).max(1.0);
        t.clamp(0.0, 1.0) * (self.height - self.area.h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(80.0, 120.0, 1000.0, 600.0);
    const RIVER: Look = Look { river: true, size: 160.0 };
    const SQUARES: Look = Look { river: false, size: 160.0 };

    fn gallery(folders: usize, months: &[usize], look: Look) -> Gallery {
        let mut g = Gallery::new(Place::Home);
        g.list.folders = (0..folders).map(|n| PathBuf::from(format!("{n}"))).collect();
        let drive = Kind::Drive { name: String::new(), removable: false };
        let kinds = [Kind::Suggested, Kind::Suggested, Kind::Plain, Kind::Plain, drive];
        g.list.kinds = (0..folders).map(|n| kinds[n.min(4)].clone()).collect();
        let count = months.iter().sum::<usize>();
        g.list.files = (0..count).map(|n| Entry::new(format!("{n}.png").into())).collect();
        g.aspects = (0..count).map(|n| [0.0, 0.66, 1.0, 1.5, 9.0, -1.0, 0.1][n % 7]).collect();
        let mut first = 0;
        for (m, n) in months.iter().enumerate() {
            let date = [2020 - m as u16 / 12, 12 - m as u16 % 12];
            g.list.groups.push((Heading::Month(date), *n));
            g.list.marks.push((date, first));
            first += n;
        }
        g.arrange(AREA, look, None);
        g
    }

    #[test]
    fn cells_stay_inside_and_apart() {
        for look in [RIVER, SQUARES, Look { size: 44.0, ..RIVER }, Look { size: 560.0, ..RIVER }] {
            let g = gallery(7, &[3, 11, 1, 40], look);
            for i in 1..7 {
                let (p, r) = (g.folder(i - 1), g.folder(i));
                assert!(r.x >= p.right() + GAP - 0.1 || r.y >= p.bottom() + GAP - 0.1);
                assert!(r.right() <= AREA.right() - PAD + 0.1);
            }
            let heads: Vec<_> = g.folder_headings().collect();
            assert_eq!((heads.len(), heads[0].0, heads[0].1, heads[1].1), (2, true, 2, 5));
            assert!(heads[1].2.y >= g.folder(1).bottom() && heads[1].2.bottom() <= g.folder(2).y);
            for i in 0..g.files().len() {
                let r = g.cell(i);
                assert!(r.x >= AREA.x + PAD - 0.1 && r.right() <= AREA.right() - PAD + 0.1);
                assert!(r.y > g.folder(6).bottom() && r.h > 20.0);
                if i > 0 {
                    let p = g.cell(i - 1);
                    let gap = GAP * look.spread() - 0.1;
                    let apart = r.x >= p.right() + gap || r.y >= p.bottom() + gap;
                    assert!(apart, "{i} covers the one before");
                }
            }
        }
    }

    #[test]
    fn small_pictures_are_closer_together() {
        let spread = |size| Look { size, ..RIVER }.spread();
        assert_eq!([44.0, SIZE, 560.0].map(spread), [0.8, 1.0, 1.2]);
        assert!(spread(100.0) > 0.8 && spread(100.0) < 1.0);
    }

    #[test]
    fn river_rows_end_at_the_same_edge() {
        let g = gallery(0, &[60], RIVER);
        let ends: Vec<f32> =
            (0..59).filter(|i| g.cell(i + 1).y > g.cell(*i).y).map(|i| g.cell(i).right()).collect();
        assert!(ends.len() > 4);
        assert!(ends.iter().all(|x| (x - (AREA.right() - PAD)).abs() < 0.1), "{ends:?}");
    }

    #[test]
    fn visible_matches_a_full_search() {
        for look in [RIVER, SQUARES] {
            let mut g = gallery(2, &[3, 11, 1, 400, 7], look);
            for step in 0..60 {
                g.scroll = g.clamp(step as f32 * 333.0);
                let slow: Vec<_> = (0..g.files().len())
                    .filter(|i| g.cell(*i).bottom() > AREA.y && g.cell(*i).y < AREA.bottom())
                    .collect();
                assert_eq!(g.visible(g.scroll).collect::<Vec<_>>(), slow);
            }
        }
    }

    #[test]
    fn rows_are_walked_across_months() {
        // Five columns.
        let g = gallery(0, &[2, 9], Look { size: 180.0, ..SQUARES });
        assert_eq!(g.row_from(1, true), 3);
        assert_eq!(g.row_from(3, true), 8);
        assert_eq!(g.row_from(6, false), 1, "the closest one of a shorter row");
        assert_eq!(g.row_from(0, false), 0);
        assert_eq!(g.row_from(10, true), 10);
    }

    #[test]
    fn zooming_and_resizing_keep_the_place() {
        for look in [RIVER, SQUARES] {
            let mut g = gallery(0, &[500], look);
            g.reveal(250, true);
            g.scroll = g.target;
            let before = g.cell(250).center().1;
            g.arrange(AREA, Look { size: 260.0, ..look }, Some(250));
            assert!((g.cell(250).center().1 - before).abs() < 0.5);
            let top = g.visible(g.target).start;
            g.arrange(Rect { w: 700.0, h: 500.0, ..AREA }, look, None);
            assert!(g.visible(g.target).contains(&top));
        }
    }

    #[test]
    fn scale_is_even() {
        const H: f32 = 600.0;
        // One huge month, and far more months than there is room for.
        for months in [vec![3000, 900], vec![2; 400], vec![5, 1], vec![1; 14]] {
            let ticks = gallery(0, &months, RIVER).ticks(H);
            let gaps = ticks.windows(2).map(|t| t[1].y - t[0].y);
            assert!(gaps.into_iter().all(|d| (d - TICK_STEP).abs() < 0.2), "{months:?}");
            assert!((ticks.last().unwrap().y - H).abs() < 0.01);
            assert_eq!(ticks[0], Tick { y: 0.0, kind: TickKind::Year(Some(2020)) });
            let named = ticks.iter().filter(|t| matches!(t.kind, TickKind::Year(Some(_))));
            let named: Vec<f32> = named.map(|t| t.y).collect();
            assert!(named.windows(2).all(|y| y[1] - y[0] >= YEAR_STEP), "{named:?}");
        }
    }

    #[test]
    fn timeline_goes_both_ways() {
        let mut g = gallery(0, &[1, 900, 3, 3, 50], RIVER);
        assert_eq!(g.marks.len(), 5);
        assert!(g.marks.windows(2).all(|m| m[1].t - m[0].t > 0.09), "every month can be hit");
        for t in [0.0, 0.2, 0.55, 0.93] {
            assert!((g.time_at(g.scroll_to_time(t)) - t).abs() < 1e-3);
        }
        for t in [0.0, 0.4, 0.97, 1.0] {
            g.scroll = g.scroll_for(t);
            assert_eq!(g.clamp(g.scroll), g.scroll);
            assert!((g.now() - t).abs() < 1e-3, "{} is not {t}", g.now());
        }
        assert_eq!(g.month_at(0.0), Some([2020, 12]));
        assert_eq!(g.month_at(g.marks[2].t), Some([2020, 10]));
        assert_eq!(g.month_at(1.0), Some([2020, 8]));
    }

    #[test]
    fn removing_empties_months() {
        let mut g = gallery(0, &[1, 2, 1], SQUARES);
        g.remove(Path::new("0.png"));
        assert_eq!(g.list.groups.iter().map(|g| g.1).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(g.list.marks, [([2020, 11], 0), ([2020, 10], 2)]);
        g.remove(Path::new("3.png"));
        assert_eq!(g.list.marks, [([2020, 11], 0)]);
        assert_eq!((g.files().len(), g.aspects.len()), (2, 2));
    }

    #[test]
    fn nothing_to_show_is_no_problem() {
        let mut g = gallery(0, &[], RIVER);
        assert!(g.is_empty() && g.bar().is_none());
        assert_eq!(g.visible(0.0), 0..0);
        assert_eq!(g.picture_at(200.0, 200.0), None);
        assert_eq!((g.time_at(5.0), g.month_at(0.5)), (0.0, None));
        g.arrange(Rect::new(0.0, 0.0, 10.0, 10.0), RIVER, None);
    }
}
