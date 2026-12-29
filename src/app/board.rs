//! Drawing on the picture, getting damaged ones back, and saving what came of
//! either.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows_numerics::Matrix3x2;

use super::{About, Action, App, Drag, Effect, MenuItem, Picture};
use crate::decode::{Orientation, Tones};
use crate::drawing::{self, Base, Content, Layer, Point, Stroke, Strokes, Tool};
use crate::export::{self, Format, Plan, Sample};
use crate::gfx::{Symbol, Texture};
use crate::loader::Job;
use crate::rescue::Rescued;
use crate::shell;
use crate::ui::{Extra, Id};

/// Colours to choose from, in two rows.
pub const INKS: [[f32; 3]; 12] = [
    [0.93, 0.20, 0.22],
    [0.98, 0.52, 0.12],
    [1.00, 0.84, 0.10],
    [0.30, 0.76, 0.36],
    [0.10, 0.66, 0.72],
    [0.18, 0.49, 0.96],
    [0.52, 0.34, 0.92],
    [0.95, 0.38, 0.66],
    [0.55, 0.36, 0.24],
    [1.00, 1.00, 1.00],
    [0.55, 0.56, 0.58],
    [0.05, 0.05, 0.06],
];
/// From the thinnest line to the thickest, on the screen.
const WIDTHS: (f32, f32) = (1.5, 72.0);
/// The trail of the laser is gone after this time.
pub const TRAIL: Duration = Duration::from_millis(1100);
/// Steps that can be undone.
const STEPS: usize = 200;
/// Of a JPEG that takes the place of the original.
const QUALITY: u8 = 95;

#[derive(Default)]
struct Drawing {
    strokes: Strokes,
    /// As it was before each step, and what was undone.
    before: Vec<Strokes>,
    after: Vec<Strokes>,
}

impl Drawing {
    /// Another step begins.
    fn keep(&mut self) {
        self.before.push(self.strokes.clone());
        let extra = self.before.len().saturating_sub(STEPS);
        self.before.drain(..extra);
        self.after.clear();
    }
}

/// A point the laser has been at. The first one of a line is not connected.
#[derive(Clone, Copy)]
pub struct Trail {
    pub at: Point,
    pub time: Instant,
    pub first: bool,
}

/// A picture with a drawing is being saved.
struct Keeping {
    plan: Plan,
    copy: bool,
    /// What is to be shown as soon as it has taken the place of the original.
    made: Option<(Texture, f32, Option<f32>, Option<Tones>)>,
}

pub struct Board {
    pub open: bool,
    pub tool: Tool,
    pub extra: Option<Extra>,
    /// Of every tool.
    widths: [f32; 4],
    inks: [[f32; 3]; 4],
    drawings: HashMap<PathBuf, Drawing>,
    /// What is being drawn at the moment.
    pub current: Option<Stroke>,
    pub laser: Vec<Trail>,
    rescued: Option<(PathBuf, Arc<Base>)>,
    keeping: Option<Keeping>,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            open: false,
            tool: Tool::Brush,
            extra: None,
            widths: [5.0, 24.0, 6.0, 30.0],
            inks: [INKS[0], INKS[2], INKS[0], INKS[0]],
            drawings: HashMap::new(),
            current: None,
            laser: Vec::new(),
            rescued: None,
            keeping: None,
        }
    }
}

impl Board {
    pub(super) fn is_keeping(&self) -> bool {
        self.keeping.is_some()
    }

    pub(super) fn stop_keeping(&mut self) {
        self.keeping = None;
    }

    /// On the screen.
    pub fn width(&self) -> f32 {
        self.widths[self.tool as usize]
    }

    pub fn ink(&self) -> [f32; 3] {
        self.inks[self.tool as usize]
    }

    pub(super) fn set_width_at(&mut self, t: f32) {
        let t = t.clamp(0.0, 1.0);
        self.widths[self.tool as usize] = WIDTHS.0 * (WIDTHS.1 / WIDTHS.0).powf(t);
    }

    /// Where the width is between the thinnest and the thickest, 0 to 1.
    pub fn width_at(&self) -> f32 {
        (self.width() / WIDTHS.0).ln() / (WIDTHS.1 / WIDTHS.0).ln()
    }
}

/// A bright colour, by its place in the rainbow.
pub fn rainbow(t: f32) -> [f32; 3] {
    let six = t.clamp(0.0, 1.0) * 6.0;
    [0.0, 4.0, 2.0].map(|shift| {
        let d = ((six + shift) % 6.0 - 3.0).abs() - 1.0;
        d.clamp(0.0, 1.0)
    })
}

impl App {
    // ---- Drawing ----

    /// Videos and pictures that move have nothing one could draw on.
    pub fn can_draw(&self) -> bool {
        self.editor.is_none()
            && !self.browsing
            && !self.is_video()
            && self.picture().is_some_and(|p| p.animation.is_none())
    }

    /// The button in the corner of the picture. It is only there while the pointer
    /// is on the part of the window with the picture, and goes with the other
    /// controls if these float.
    pub fn draw_visible(&self) -> bool {
        let floats = self.fullscreen || self.layout.tray.is_some();
        let over = self.mouse.is_some_and(|(x, y)| self.layout.canvas.contains(x, y));
        let near = self.hover == Some(Id::Draw);
        (self.quick_draw || self.board.open)
            && self.can_draw()
            && (self.board.open || near || over && (!floats || self.controls))
    }

    /// A ring as wide as the pen is on the screen instead of the pointer. The
    /// laser is seen by itself, but one also has to aim with it.
    pub fn pen_shown(&self) -> bool {
        let over = self.board.open && self.hover == Some(Id::Canvas) && self.can_draw();
        over && !self.ctrl && self.menu.is_none() && !self.layout.blocked()
    }

    /// From the pixels of the file to the screen. Whole pixels of the display
    /// keep the picture crisp at 100 %.
    pub fn placement(&self) -> Option<Matrix3x2> {
        let (p, stage) = (self.picture()?, self.stage()?);
        let r = self.view.image_rect(&stage);
        let snap = |v: f32| (v * self.scale).round() / self.scale;
        let center = (snap(r.x) + r.w / 2.0, snap(r.y) + r.h / 2.0);
        let size = (p.size.0 as f32, p.size.1 as f32);
        let place = drawing::placement(size, self.orientation(), self.view.scale(), center);
        Some(self.spun(center).map_or(place, |spun| place * spun))
    }

    /// What was drawn on the current picture.
    pub fn strokes(&self) -> &[Arc<Stroke>] {
        let of = |p| self.board.drawings.get(p);
        self.current.as_ref().and_then(of).map_or(&[], |d| &d.strokes)
    }

    /// There is something to be saved.
    pub fn unsaved(&self) -> bool {
        !self.browsing
            && self.current.is_some()
            && (!self.strokes().is_empty() || self.is_rescued())
    }

    pub fn is_rescued(&self) -> bool {
        self.board.rescued.as_ref().is_some_and(|(p, _)| Some(p) == self.current.as_ref())
    }

    /// What is to be saved: extra turns, its size and what else belongs to it.
    pub(super) fn output(&self) -> Option<(u8, (u32, u32), Option<Layer>)> {
        if let Some((size, layer)) = self.edited() {
            return Some((0, size, Some(layer)));
        }
        let turns = self.turns.get(self.current.as_ref()?).copied().unwrap_or(0);
        Some((turns, self.shown_size()?, self.layer()))
    }

    /// Everything that is to be saved with the picture.
    pub(super) fn layer(&self) -> Option<Layer> {
        let base = self.board.rescued.as_ref().filter(|_| self.is_rescued());
        let base = base.map(|(_, base)| base.clone());
        let strokes = self.strokes().to_vec();
        (base.is_some() || !strokes.is_empty())
            .then(|| Layer(Arc::new(Content { strokes, base, recipe: None })))
    }

    pub(super) fn toggle_board(&mut self) {
        if !self.board.open && !self.can_draw() {
            return;
        }
        // Closed, it would be easy to forget what has not been saved.
        if self.board.open && self.ask_to_discard() {
            return;
        }
        self.board.open = !self.board.open;
        (self.board.extra, self.menu) = (None, None);
        self.forget_text();
        self.relayout();
    }

    pub(super) fn take_tool(&mut self, tool: Tool) {
        self.board.tool = tool;
        if tool == Tool::Eraser && self.board.extra == Some(Extra::Colors) {
            self.board.extra = None;
        }
        self.relayout();
    }

    pub(super) fn show_extra(&mut self, extra: Extra) {
        if extra == Extra::Colors && self.board.tool == Tool::Eraser {
            self.board.tool = Tool::Brush;
        }
        self.board.extra = (self.board.extra != Some(extra)).then_some(extra);
        self.relayout();
    }

    pub(super) fn take_ink(&mut self, ink: [f32; 3]) {
        self.board.inks[self.board.tool as usize] = ink;
        self.dirty = true;
    }

    pub(super) fn thickness_to(&mut self, x: f32) {
        let Some(r) = self.layout.rect(Id::Thickness).map(crate::ui::thickness_track) else {
            return;
        };
        let t = ((x - r.x) / r.w).clamp(0.0, 1.0);
        self.board.set_width_at(t);
        self.dirty = true;
    }

    pub(super) fn hue_to(&mut self, x: f32) {
        if let Some(r) = self.layout.rect(Id::Hue) {
            self.take_ink(rainbow((x - r.x) / r.w));
        }
    }

    fn on_paper(&self, at: Point) -> Option<Point> {
        Some(drawing::back(&self.placement()?, at))
    }

    /// Width of the lines in pixels of the file.
    fn paper_width(&self) -> f32 {
        self.board.width() / self.view.scale().max(1e-6)
    }

    pub(super) fn start_stroke(&mut self, at: Point) {
        if self.board.extra.take().is_some() {
            self.relayout();
        }
        // What is being saved is what is on screen.
        if self.board.keeping.is_some() || self.saving {
            return;
        }
        let Some(p) = self.on_paper(at) else { return };
        let tool = self.board.tool;
        match tool {
            Tool::Brush | Tool::Marker => {
                let [r, g, b] = self.board.ink();
                let width = self.paper_width();
                let color = [r, g, b, tool.opacity()];
                self.board.current = Some(Stroke { points: vec![p], width, color });
            }
            Tool::Laser => {
                self.board.laser.push(Trail { at: p, time: Instant::now(), first: true });
            }
            Tool::Eraser => {}
        }
        self.drag = Some(Drag::Draw { last: p, kept: false });
        if tool == Tool::Eraser {
            self.draw_to(at);
        }
    }

    pub(super) fn draw_to(&mut self, at: Point) {
        let Some(p) = self.on_paper(at) else { return };
        let (radius, scale) = (self.paper_width() / 2.0, self.view.scale().max(1e-6));
        let Some(Drag::Draw { last, kept }) = &mut self.drag else { return };
        let from = std::mem::replace(last, p);
        self.dirty = true;
        match self.board.tool {
            Tool::Brush | Tool::Marker => {
                if let Some(s) = &mut self.board.current {
                    s.extend(p, 1.2 / scale);
                }
            }
            Tool::Laser => {
                self.board.laser.push(Trail { at: p, time: Instant::now(), first: false });
            }
            Tool::Eraser => {
                let Some(d) = self.current.as_ref().and_then(|c| self.board.drawings.get_mut(c))
                else {
                    return;
                };
                if let Some(left) = drawing::erase(&d.strokes, from, p, radius) {
                    if !std::mem::replace(kept, true) {
                        d.keep();
                    }
                    d.strokes = left;
                }
            }
        }
    }

    pub(super) fn end_stroke(&mut self) {
        if let (Some(s), Some(path), Some(p)) =
            (self.board.current.take(), self.current.clone(), self.picture())
        {
            let (w, h, r) = (p.size.0 as f32, p.size.1 as f32, s.width / 2.0);
            let on = |(x, y): &Point| *x > -r && *y > -r && *x < w + r && *y < h + r;
            // Beside the picture, nothing would be left of it.
            if s.points.iter().any(on) {
                let d = self.board.drawings.entry(path).or_default();
                d.keep();
                d.strokes.push(Arc::new(s));
            }
        }
        // The button for saving comes and goes with the drawing.
        self.relayout();
    }

    /// Takes back the last step, or that. Returns whether there was one.
    pub(super) fn step_back(&mut self, back: bool) -> bool {
        if self.board.keeping.is_some() || self.saving {
            return false;
        }
        let Some(d) = self.current.as_ref().and_then(|c| self.board.drawings.get_mut(c)) else {
            return false;
        };
        let (from, to) =
            if back { (&mut d.before, &mut d.after) } else { (&mut d.after, &mut d.before) };
        let Some(strokes) = from.pop() else { return false };
        to.push(std::mem::replace(&mut d.strokes, strokes));
        self.relayout();
        true
    }

    /// Lets the trail of the laser fade; returns whether some of it is left.
    pub(super) fn step_laser(&mut self) -> bool {
        // Where it is held still, it stays.
        if matches!(self.drag, Some(Drag::Draw { .. }))
            && let Some(last) = self.board.laser.last_mut()
        {
            last.time = Instant::now();
        }
        self.board.laser.retain(|t| t.time.elapsed() < TRAIL);
        !self.board.laser.is_empty()
    }

    // ---- Leaving ----

    /// Another file is about to be shown.
    pub(super) fn leave_board(&mut self) {
        (self.board.current, self.board.extra) = (None, None);
        self.board.laser.clear();
        if let Some((path, _)) = self.board.rescued.take() {
            // It has to be rescued again.
            self.pictures.remove(&path);
        }
    }

    /// A picture something was drawn on that has not been saved: the current one,
    /// if there is a choice.
    fn next_unsaved(&self) -> Option<PathBuf> {
        let lost = |p: &PathBuf| {
            self.board.drawings.get(p).is_some_and(|d| !d.strokes.is_empty()) && p.exists()
        };
        let here = self.current.clone().filter(lost);
        here.or_else(|| self.board.drawings.keys().filter(|p| lost(p)).min().cloned())
    }

    /// Goes to such a picture, so that one sees what the question is about.
    fn show_drawing(&mut self, path: PathBuf) {
        self.end_export();
        self.end_printing();
        if self.current.as_ref() == Some(&path) {
            if self.browsing {
                self.back_to_picture();
            }
        } else if self.files.iter().any(|e| e.path == path) {
            self.leave_gallery();
            self.show(path);
            self.relayout();
            self.show_tray();
            self.load_thumbs();
            self.load_film_sizes();
        } else {
            self.open(path);
        }
    }

    /// The window may be closed. If something that was drawn would be lost, that
    /// is asked first, for one picture after the other.
    pub fn may_close(&mut self) -> bool {
        if self.ask_to_leave_editor(About::Leaving) {
            return false;
        }
        let Some(path) = self.next_unsaved() else { return true };
        self.show_drawing(path);
        self.ask(About::Leaving);
        false
    }

    /// Closes without saving what was drawn on this picture.
    pub(super) fn give_up_drawing(&mut self) {
        self.editor = None;
        self.discard_drawing();
        if self.may_close() {
            self.effects.push(Effect::Close);
        }
    }

    /// Before the tools are put away: forgets what was drawn, but not without
    /// asking, also about pictures one has left. Returns whether there was any.
    pub(super) fn ask_to_discard(&mut self) -> bool {
        if let Some(Drag::Draw { .. }) = self.drag {
            self.end_drag();
        }
        let editing = self.editor.is_some();
        if editing || self.board.keeping.is_some() || self.saving || self.browsing {
            return false;
        }
        let Some(path) = self.next_unsaved() else { return false };
        self.show_drawing(path);
        self.ask(About::Discarding);
        true
    }

    pub(super) fn discard_drawing(&mut self) {
        if let Some(path) = &self.current {
            self.board.drawings.remove(path);
        }
        (self.board.open, self.board.extra) = (false, None);
        self.board.laser.clear();
        self.relayout();
    }

    pub(super) fn forget_drawing(&mut self, path: &Path) {
        self.board.drawings.remove(path);
    }

    // ---- Damaged pictures ----

    /// Whether there may be something left in a file that cannot be shown.
    pub fn can_rescue(&self) -> bool {
        !self.is_video() && self.picture().is_none() && self.error().is_some()
    }

    pub fn is_rescuing(&self) -> bool {
        self.current.as_ref().is_some_and(|p| self.pending.contains(&Job::Rescue(p.clone())))
    }

    pub(super) fn rescue(&mut self) {
        if let Some(path) = self.current.clone().filter(|_| self.can_rescue()) {
            self.queue(Job::Rescue(path), true);
        }
    }

    pub(super) fn on_rescued(&mut self, path: PathBuf, found: Option<Rescued>) {
        self.pending.remove(&Job::Rescue(path.clone()));
        if self.current.as_ref() != Some(&path) || self.browsing {
            return;
        }
        let Some(found) = found else { return self.notify(self.s.cannot_rescue) };
        let percent = (found.part * 100.0).round().clamp(1.0, 100.0);
        let base =
            Base { pixels: found.pixels, orientation: found.orientation, profile: found.profile };
        if self.show_rescued(&path, &base, found.format) {
            self.board.rescued = Some((path, Arc::new(base)));
            self.notify(&format!("{}: {percent} %", self.s.rescued));
        } else {
            self.notify(self.s.cannot_rescue);
        }
        if let Some(stage) = self.stage() {
            self.view.reset(&stage);
        }
        self.relayout();
    }

    fn show_rescued(&mut self, path: &Path, base: &Base, format: &'static str) -> bool {
        let made = self.gfx.as_ref().map(|g| g.upload(base.pixels.clone(), base.profile.clone()));
        let Some(Ok(texture)) = made else { return false };
        let meta = std::fs::metadata(path).ok();
        let picture = Picture {
            size: (base.pixels.w, base.pixels.h),
            orientation: base.orientation,
            edge: Some(base.pixels.edge_brightness()),
            tones: base.pixels.tones(),
            format,
            bytes: meta.as_ref().map_or(0, |m| m.len()),
            modified: meta.and_then(|m| m.modified().ok()),
            texture,
            detail: 1.0,
            full: true,
            animation: None,
        };
        self.pictures.insert(path.to_owned(), picture);
        true
    }

    // ---- Saving ----

    pub(super) fn keep_menu(&mut self) {
        let s = self.s;
        let item = |icon: Symbol, label: &str, action| MenuItem {
            icon: Some(icon.into()),
            label: label.to_owned(),
            keys: String::new(),
            action,
            line_above: false,
            checked: None,
        };
        let keys = "Ctrl+C".to_owned();
        let items = vec![
            item(Symbol::Save, s.save_copy, Action::Keep { copy: true }),
            item(Symbol::SaveAs, s.save_as, Action::SaveAs),
            MenuItem { keys, line_above: true, ..item(Symbol::Copy, s.copy, Action::Copy) },
        ];
        self.open_menu(Id::KeepMenu, items);
    }

    /// Saves the picture with what is on it, as large as it is.
    pub(super) fn keep(&mut self, copy: bool) {
        if self.board.keeping.is_some() || self.saving {
            return;
        }
        let (Some(path), Some(p), Some((turns, size, Some(layer)))) =
            (self.current.clone(), self.picture(), self.output())
        else {
            return;
        };
        let format = match Format::suited(p.format) {
            // What is behind something is gone, and that has to be seen.
            f if self.makes_holes() && !f.holds_transparency() => Format::Png,
            f => f,
        };
        let quality = if format == Format::Jpeg { QUALITY } else { 0 };
        let copy = copy || Format::of(p.format) != Some(format) || self.is_rescued();
        let plan = Plan { path, turns, format, quality, size, exif: true, layer: Some(layer) };
        let (w, h) = self.size;
        self.loader.urgent(Job::Encode(plan.clone(), None, w.max(h).max(export::SHOWN)));
        self.board.keeping = Some(Keeping { plan, copy, made: None });
        self.notify(self.s.saving);
    }

    /// The edits leave a picture one can see through.
    pub(super) fn makes_holes(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| e.recipe.is_transparent())
    }

    /// Puts the picture on the clipboard with what is on it. Not as a file: that
    /// would be the one without.
    pub(super) fn copy_drawn(&mut self) {
        if let (Some(path), Some((turns, size, layer @ Some(_)))) =
            (self.current.clone(), self.output())
        {
            let format = Format::Png;
            let plan = Plan { path, turns, format, quality: 0, size, exif: false, layer };
            self.queue(Job::CopyDrawn(plan), true);
        }
    }

    /// Returns the sample if it was not made for this.
    pub(super) fn on_kept(
        &mut self,
        plan: &Plan,
        sample: Result<Sample, String>,
    ) -> Option<Result<Sample, String>> {
        let Some(k) = self.board.keeping.as_mut().filter(|k| k.plan == *plan) else {
            return Some(sample);
        };
        let Ok(s) = sample else {
            self.board.keeping = None;
            self.notify(self.s.failed);
            return None;
        };
        // Files with several pictures inside would lose the others.
        let replace = !k.copy && s.ready.single();
        let detail = s.pixels.w as f32 / plan.size.0.max(1) as f32;
        let (edge, tones) = (Some(s.pixels.edge_brightness()), s.pixels.tones());
        let texture = self.gfx.as_ref().and_then(|g| g.upload(s.pixels, s.profile).ok());
        k.made = texture.filter(|_| replace).map(|t| (t, detail, edge, tones));
        let (path, format) = (plan.path.clone(), plan.format);
        self.saving = true;
        self.effects.push(Effect::Save(shell::Save { data: s.data, path, format, replace }));
        None
    }

    /// What was drawn is part of a file now.
    pub(super) fn after_saving(&mut self, from: &Path, to: &Path) {
        let keeping = self.board.keeping.take();
        self.board.drawings.remove(from);
        if to != from {
            return;
        }
        if let Some(Keeping { plan, made: Some((texture, detail, edge, tones)), .. }) = keeping {
            // In place of the old one at once, so that nothing flickers.
            let meta = std::fs::metadata(to).ok();
            let picture = Picture {
                size: plan.size,
                orientation: Orientation::default(),
                edge,
                tones,
                format: plan.format.name(),
                bytes: meta.as_ref().map_or(0, |m| m.len()),
                modified: meta.and_then(|m| m.modified().ok()),
                texture,
                detail,
                full: detail >= 1.0,
                animation: None,
            };
            self.pictures.insert(to.to_owned(), picture);
        }
    }

    /// Another renderer has to show what cannot be loaded again.
    pub(super) fn redo_rescued(&mut self) {
        if let Some((path, base)) = self.board.rescued.clone()
            && !self.pictures.contains_key(&path)
        {
            self.show_rescued(&path, &base, "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::rainbow;

    #[test]
    fn the_rainbow_is_bright() {
        assert_eq!(rainbow(0.0), [1.0, 0.0, 0.0]);
        assert_eq!(rainbow(1.0 / 3.0), [0.0, 1.0, 0.0]);
        assert_eq!(rainbow(2.0 / 3.0), [0.0, 0.0, 1.0]);
        for i in 0..50 {
            assert!(rainbow(i as f32 / 50.0).contains(&1.0), "{i}");
        }
    }
}
