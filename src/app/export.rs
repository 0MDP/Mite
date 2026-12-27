//! The window in which a picture is saved in another format or size.

use std::path::PathBuf;
use std::sync::Arc;

use super::{Action, App, Drag, Effect, MenuItem};
use crate::drawing::Layer;
use crate::export::{self, Format, Plan, Ready, Sample};
use crate::field::{Edit, Field};
use crate::gfx::{Symbol, Texture};
use crate::loader::Job;
use crate::shell;
use crate::ui::{Id, Rect};
use crate::view::{Stage, View};

/// Sizes that are offered, in percent.
pub const PERCENTS: [u8; 4] = [100, 75, 50, 25];
const QUALITIES: std::ops::RangeInclusive<u8> = 10..=100;

/// What the buttons in it do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Format(Format),
    Percent(u8),
    Exif,
    Menu,
    /// Shows all of the preview again.
    WholePreview,
    Save {
        copy: bool,
    },
    Cancel,
}

pub struct Export {
    pub path: PathBuf,
    turns: u8,
    /// What was drawn on it.
    pub(super) layer: Option<Layer>,
    /// The picture as it is: its size when upright, in bytes, and its format.
    pub from: (u32, u32),
    pub bytes: u64,
    pub was: &'static str,
    /// Opened to change the size, not the format.
    pub resizing: bool,

    pub format: Format,
    pub quality: u8,
    pub size: (u32, u32),
    pub exif: bool,
    /// Width and height, as they are typed.
    pub sides: [Field; 2],
    /// Which part of the preview is seen.
    pub view: View,
    /// The longer side it has to be made for.
    shown: u32,

    ready: Option<Ready>,
    running: bool,
    pub made: Option<Made>,
    pub failed: bool,
    /// Save as soon as it is finished, as a copy or not.
    saving: Option<bool>,
}

/// What would be saved.
pub struct Made {
    plan: Plan,
    data: Arc<Vec<u8>>,
    pub texture: Option<Texture>,
    shown: u32,
}

impl Made {
    pub fn bytes(&self) -> u64 {
        self.data.len() as u64
    }
}

impl Export {
    fn plan(&self) -> Plan {
        Plan {
            path: self.path.clone(),
            turns: self.turns,
            layer: self.layer.clone(),
            format: self.format,
            // Makes no difference elsewhere, so nothing has to be done again.
            quality: if self.format == Format::Jpeg { self.quality } else { 0 },
            size: self.size,
            exif: self.exif && self.format.holds_exif(),
        }
    }

    /// Whether `made` is what the settings ask for.
    pub fn is_ready(&self) -> bool {
        self.made.as_ref().is_some_and(|m| m.plan == self.plan())
    }

    /// Whether saving takes the place of the original. Files with several
    /// pictures inside would lose the others.
    pub fn replaces(&self) -> bool {
        let rescued = self.layer.as_ref().is_some_and(|l| l.0.base.is_some());
        let single = self.ready.as_ref().is_none_or(|r| r.single());
        Format::of(self.was) == Some(self.format) && single && !rescued
    }

    pub fn percent(&self, percent: u8) -> (u32, u32) {
        let width = f64::from(self.from.0) * f64::from(percent) / 100.0;
        export::sized(self.from, 0, width.round().max(1.0) as u32)
    }

    pub fn typing(&self) -> bool {
        self.sides.iter().any(|f| f.active)
    }

    fn write_sides(&mut self, except: Option<usize>) {
        for (i, v) in [self.size.0, self.size.1].into_iter().enumerate() {
            if Some(i) != except {
                self.sides[i].clear();
                self.sides[i].insert(&v.to_string());
            }
        }
    }

    /// Takes over what was typed on one side.
    fn read_side(&mut self, side: usize) {
        if let Ok(v @ 1..) = self.sides[side].text().parse() {
            self.size = export::sized(self.from, side, v);
            self.write_sides(Some(side));
        }
    }

    /// The part of the track that stands for the quality, 0 to 1.
    pub fn quality_at(&self) -> f32 {
        let (least, most) = (*QUALITIES.start(), *QUALITIES.end());
        f32::from(self.quality - least) / f32::from(most - least)
    }
}

impl App {
    pub(super) fn start_export(&mut self, resizing: bool) {
        let (Some(path), Some(p), Some((turns, from, layer))) =
            (self.current.clone(), self.picture(), self.output())
        else {
            return;
        };
        let (bytes, was) = (p.bytes, p.format);
        if self.is_video() {
            return;
        }
        let format = if self.makes_holes() { Format::Png } else { Format::suited(was) };
        let mut e = Export {
            turns,
            layer,
            path,
            from,
            bytes,
            was,
            resizing,
            format,
            quality: 90,
            size: from,
            exif: true,
            sides: Default::default(),
            view: View::default(),
            shown: export::SHOWN,
            ready: None,
            running: false,
            made: None,
            failed: false,
            saving: None,
        };
        e.write_sides(None);
        self.slideshow = false;
        self.export = Some(e);
        (self.menu, self.toast) = (None, None);
        self.relayout();
        if resizing {
            self.type_side(0);
        }
        self.encode();
    }

    pub(super) fn end_export(&mut self) {
        if self.export.take().is_some() {
            self.menu = None;
            self.end_drag();
            self.effects.push(Effect::StopTimer(super::Timer::Caret));
            self.set_hover(None);
            self.relayout();
        }
    }

    /// Has the file made, unless that is going on already: only the latest
    /// wishes matter when it is finished.
    pub(super) fn encode(&mut self) {
        let Some(e) = &mut self.export else { return };
        self.dirty = true;
        let sharp = e.made.as_ref().is_some_and(|m| m.shown >= e.shown);
        if e.running || (e.is_ready() && sharp) {
            return;
        }
        let plan = e.plan();
        e.running = true;
        let ready = e.ready.clone().filter(|r| r.suits(&plan));
        self.loader.urgent(Job::Encode(plan, ready, e.shown));
    }

    pub(super) fn on_encoded(&mut self, plan: Plan, sample: Result<Sample, String>) {
        let Some(sample) = self.on_applied(&plan, sample) else { return };
        let Some(sample) = self.on_kept(&plan, sample) else { return };
        let Some(e) = &mut self.export else { return };
        if plan.path != e.path || plan.turns != e.turns {
            return;
        }
        e.running = false;
        let current = plan == e.plan();
        match sample {
            Ok(s) => {
                e.failed = false;
                e.ready = Some(s.ready);
                let texture = self.gfx.as_ref().and_then(|g| g.upload(s.pixels, s.profile).ok());
                e.made = Some(Made { plan, data: s.data, texture, shown: s.shown });
            }
            Err(_) if current => {
                (e.failed, e.saving, e.made) = (true, None, None);
                return;
            }
            Err(_) => {}
        }
        if !current {
            self.encode();
        } else if let Some(copy) = e.saving.take() {
            self.save_export(copy);
        } else if !e.failed {
            // It may have been enlarged in the meantime.
            self.encode();
        }
    }

    // ---- The preview ----

    /// Measured in pixels of the original: that way the same part of the picture
    /// stays in view when the size changes.
    fn preview_stage(&self) -> Option<Stage> {
        let (e, d) = (self.export.as_ref()?, self.layout.dialog?);
        let (w, h) = (e.from.0 as f32, e.from.1 as f32);
        // Not enlarged by itself: one should see when it gets small.
        let max_fit = e.size.0 as f32 / w.max(1.0);
        Some(Stage { image: (w, h), viewport: d.preview.inset(10.0), dpi: self.scale, max_fit })
    }

    pub fn preview_place(&self) -> Option<Rect> {
        Some(self.export.as_ref()?.view.image_rect(&self.preview_stage()?))
    }

    pub(super) fn fit_preview(&mut self) {
        if let (Some(stage), Some(e)) = (self.preview_stage(), &mut self.export) {
            e.view.relayout(&stage);
        }
    }

    pub(super) fn zoom_preview(&mut self, ticks: f32, at: (f32, f32)) {
        let (Some(stage), Some(e)) = (self.preview_stage(), &mut self.export) else { return };
        let scale = e.view.target_scale() * 1.25f32.powf(ticks);
        if scale <= stage.fit_scale() * 1.001 {
            return e.view.zoom_to_fit(&stage);
        }
        e.view.zoom_at(&stage, scale, at);
        // Now every pixel counts.
        e.shown = export::SHOWN_LARGE;
        self.encode();
    }

    pub(super) fn grab_preview(&mut self, from: (f32, f32)) {
        if let (Some(stage), Some(e)) = (self.preview_stage(), &self.export)
            && e.view.can_drag(&stage)
        {
            self.drag = Some(Drag::Preview { from });
        }
    }

    pub(super) fn drag_preview(&mut self, dx: f32, dy: f32) {
        if let (Some(stage), Some(e)) = (self.preview_stage(), &mut self.export) {
            e.view.drag(&stage, dx, dy);
            self.dirty = true;
        }
    }

    fn save_export(&mut self, copy: bool) {
        let Some(e) = &mut self.export else { return };
        if self.saving || e.failed {
            return;
        }
        let Some(made) = e.made.as_ref().filter(|m| m.plan == e.plan()) else {
            e.saving = Some(copy);
            return self.encode();
        };
        let save = shell::Save {
            data: made.data.clone(),
            path: e.path.clone(),
            format: e.format,
            replace: !copy && e.replaces(),
        };
        self.saving = true;
        self.effects.push(Effect::Save(save));
    }

    /// Where the file is now, or none if it was not saved. Then the window stays.
    pub fn on_saved(&mut self, from: PathBuf, to: Option<PathBuf>) {
        self.saving = false;
        self.dirty = true;
        if self.on_batch_saved(&from, to.as_deref()) {
            return;
        }
        let kept = self.board.is_keeping();
        let drawn = kept || self.export.as_ref().is_some_and(|e| e.layer.is_some());
        let Some(to) = to else { return self.board.stop_keeping() };
        self.end_export();
        if self.editor.take().is_some() {
            // What was done is part of a file now.
            self.drag = None;
            self.set_hover(None);
            self.view.fit = true;
        }
        if from == to {
            // The turn is part of the file now.
            self.turns.remove(&from);
            self.pictures.remove(&from);
            self.thumbs.remove(&from);
            self.exif = None;
            self.forget_text();
            self.view.fit = true;
        }
        let here = !self.browsing && self.current.as_ref() == Some(&from);
        if drawn {
            self.after_saving(&from, &to);
        }
        let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.notify(&format!("{}: {name}", self.s.saved));
        if drawn && here {
            // The original is as it was; one wants to see what one has drawn.
            self.show(to);
        }
        self.forget_lists();
        self.refresh();
        self.load();
        self.relayout();
    }

    pub(super) fn act_in_export(&mut self, step: Step) {
        let Some(e) = &mut self.export else { return };
        match step {
            Step::Cancel => return self.end_export(),
            Step::Save { copy } => return self.save_export(copy),
            Step::Menu => {
                let item = MenuItem {
                    icon: Some(Symbol::Copy.into()),
                    label: self.s.save_copy.to_owned(),
                    keys: String::new(),
                    action: Action::Export(Step::Save { copy: true }),
                    line_above: false,
                    checked: None,
                };
                return self.open_menu(Id::SaveMenu, vec![item]);
            }
            Step::WholePreview => {
                if let (Some(stage), Some(e)) = (self.preview_stage(), &mut self.export) {
                    e.view.zoom_to_fit(&stage);
                }
                return;
            }
            Step::Format(format) => e.format = format,
            Step::Exif => e.exif = !e.exif,
            Step::Percent(percent) => {
                e.size = e.percent(percent);
                e.write_sides(None);
            }
        }
        e.failed = false;
        self.relayout();
        self.encode();
    }

    // ---- The fields for the size ----

    /// Begins to type in one of them. Everything is selected first.
    fn type_side(&mut self, side: usize) {
        self.leave_sides();
        let Some(e) = &mut self.export else { return };
        e.sides[side].active = true;
        e.sides[side].edit(Edit::SelectAll);
        self.show_caret();
    }

    /// What was typed and is not a size is replaced by the one in effect.
    pub(super) fn leave_sides(&mut self) {
        let Some(e) = &mut self.export else { return };
        if e.typing() {
            e.sides.iter_mut().for_each(|f| (f.active, f.all) = (false, false));
            e.write_sides(None);
            self.effects.push(Effect::StopTimer(super::Timer::Caret));
        }
    }

    pub(super) fn click_side(&mut self, side: usize, x: f32) {
        let Some(e) = &self.export else { return };
        if !e.sides[side].active {
            return self.type_side(side);
        }
        let Some((area, moved)) = self.side_area(side) else { return };
        let count = self.characters_before(&e.sides[side], x - area.x + moved);
        if let Some(e) = &mut self.export {
            e.sides[side].place(count);
        }
        self.show_caret();
    }

    /// To the other one.
    pub fn next_side(&mut self) {
        let Some(e) = &self.export else { return };
        self.type_side(usize::from(e.sides[0].active));
    }

    /// Something typed (`Ok`) or changed in one of them.
    pub(super) fn edit_side(&mut self, what: Result<&str, Edit>) {
        let Some(e) = &mut self.export else { return };
        let Some(side) = e.sides.iter().position(|f| f.active) else { return };
        let field = &mut e.sides[side];
        match what {
            Ok(s) => {
                let left = if field.all { 5 } else { 5usize.saturating_sub(field.text().len()) };
                let digits: String = s.chars().filter(char::is_ascii_digit).take(left).collect();
                if digits.is_empty() {
                    return;
                }
                field.insert(&digits);
            }
            Err(edit) => drop(field.edit(edit)),
        }
        e.read_side(side);
        e.failed = false;
        self.fit_preview();
        self.show_caret();
        self.encode();
    }

    /// Where the number is, and how far it is moved to the left.
    pub fn side_area(&self, side: usize) -> Option<(Rect, f32)> {
        let r = self.layout.rect(Id::Side(side as u8))?;
        let field = &self.export.as_ref()?.sides[side];
        Some(self.typing_area(field, r.inset_xy(12.0, 0.0)))
    }

    // ---- The quality ----

    pub(super) fn grab_quality(&mut self, x: f32) {
        self.drag = Some(Drag::Quality);
        self.quality_to(x);
    }

    pub(super) fn quality_to(&mut self, x: f32) {
        let Some(r) = self.layout.rect(Id::Quality) else { return };
        let (least, most) = (f32::from(*QUALITIES.start()), f32::from(*QUALITIES.end()));
        let t = ((x - r.x - 8.0) / (r.w - 16.0)).clamp(0.0, 1.0);
        self.set_quality(least + (most - least) * t);
    }

    pub(super) fn set_quality(&mut self, quality: f32) {
        let Some(e) = &mut self.export else { return };
        let quality = (quality.round() as u8).clamp(*QUALITIES.start(), *QUALITIES.end());
        if e.format == Format::Jpeg && quality != e.quality {
            (e.quality, e.failed) = (quality, false);
            self.encode();
        }
    }

    /// What was made belongs to a renderer that is gone.
    pub(super) fn redo_export(&mut self) {
        if let Some(e) = &mut self.export {
            e.made = None;
            self.encode();
        }
    }
}
