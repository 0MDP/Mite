//! The window in which one chooses how a photo is printed.

use std::path::PathBuf;

use windows::Win32::Foundation::HWND;

use super::{Action, App, Effect, MenuItem};
use crate::decode::Pixels;
use crate::drawing::Layer;
use crate::export::{Format, Plan};
use crate::gfx::Texture;
use crate::printing::{
    self, Abilities, MARGINS, MOST_COPIES, Mode, News, Order, Outcome, Paper, Quality, Sheets,
    Size, Task,
};
use crate::ui::{Id, Press};

/// What one can do there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PrintStep {
    Press(Press),
    Printer(usize),
    Paper(i16),
    Media(u32),
}

/// For the next photo; the printer is even remembered by the settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Habits {
    pub printer: Option<String>,
    size: Size,
    margin: u8,
    fill: bool,
}

impl Habits {
    pub fn with(printer: Option<String>) -> Self {
        Self { printer, size: Size::Page, margin: 10, fill: false }
    }
}

pub struct Printing {
    pub path: PathBuf,
    turns: u8,
    layer: Option<Layer>,
    /// Size of the photo when upright, with everything that was done to it.
    pub from: (u32, u32),
    /// Nothing before they are known.
    pub printers: Option<Vec<String>>,
    pub printer: usize,
    /// Nothing while it is asked, and what came of that.
    pub able: Option<Abilities>,
    pub silent: bool,
    /// How it is to be set: what one has chosen counts at once.
    mode: Mode,
    /// As one has chosen it, or else as the printer is set.
    pub quality: Quality,
    pub size: Size,
    pub margin: u8,
    pub fill: bool,
    pub copies: u16,
    pub wide: bool,
    /// Which way the paper lies was chosen, not found.
    laid: bool,
    /// What the photo looks like, and the same without colours.
    proof: Option<(Texture, Texture)>,
    pub failed: bool,
}

impl Printing {
    fn plan(&self) -> Plan {
        Plan {
            path: self.path.clone(),
            turns: self.turns,
            format: Format::Bmp,
            quality: 0,
            size: self.from,
            exif: false,
            layer: self.layer.clone(),
        }
    }

    pub fn paper(&self) -> Option<&Paper> {
        let papers = &self.able.as_ref()?.papers;
        papers.iter().find(|p| p.id == self.mode.paper()).or(papers.first())
    }

    pub fn media(&self) -> Option<&str> {
        let media = &self.able.as_ref()?.media;
        let now = media.iter().find(|(id, _)| *id == self.mode.media()).or(media.first())?;
        Some(&now.1)
    }

    pub fn in_color(&self) -> bool {
        self.mode.in_color() && self.able.as_ref().is_none_or(|a| a.color)
    }

    fn is_photo_wide(&self) -> bool {
        self.from.0 > self.from.1
    }

    /// The paper as it lies. Until one is known, it is what most people have.
    pub fn page(&self) -> (f32, f32) {
        let (w, h) = self.paper().map_or((210.0, 297.0), |p| p.size);
        let (short, long) = (w.min(h), w.max(h));
        if self.wide { (long, short) } else { (short, long) }
    }

    pub fn sheets(&self) -> Sheets {
        let (margin, copies) = (f32::from(self.margin), usize::from(self.copies));
        printing::sheets(self.page(), margin, self.size, self.is_photo_wide(), copies)
    }

    /// Up to the edge of the paper, or not, if the printer can do both.
    pub fn borderless(&self) -> Option<bool> {
        self.able.as_ref()?.borderless.then_some(self.margin == 0)
    }

    /// What cannot be printed on, around the paper as it lies.
    pub fn edges(&self) -> [f32; 4] {
        if self.borderless() == Some(true) {
            return [0.0; 4];
        }
        let [left, top, right, bottom] = self.able.as_ref().map_or([0.0; 4], |a| a.edges);
        // It is turned counterclockwise.
        if self.wide { [top, right, bottom, left] } else { [left, top, right, bottom] }
    }

    /// How large the photo gets, in centimetres, and how many pixels there are per inch.
    pub fn result(&self) -> (f32, f32, f32) {
        let cell = self.sheets().cells[0];
        let r = printing::placed(self.from, cell, self.fill);
        let seen = r.meet(cell);
        (seen.w / 10.0, seen.h / 10.0, self.from.0 as f32 / (r.w / 25.4).max(0.01))
    }

    pub fn proof(&self) -> Option<&Texture> {
        self.proof.as_ref().map(|(color, gray)| if self.in_color() { color } else { gray })
    }

    pub fn is_ready(&self) -> bool {
        self.able.as_ref().is_some_and(|a| !a.papers.is_empty())
    }

    pub fn is_empty(&self) -> bool {
        self.printers.as_ref().is_some_and(Vec::is_empty)
    }

    fn lay(&mut self) {
        if !self.laid {
            let paper = self.paper().map_or((210.0, 297.0), |p| p.size);
            let wide = self.is_photo_wide();
            self.wide = printing::suits_wide(paper, f32::from(self.margin), self.size, wide);
        }
    }
}

fn without_colors(p: &Pixels) -> Pixels {
    let gray = |p: &[u8; 4]| {
        let [b, g, r] = [p[0], p[1], p[2]].map(u32::from);
        let v = ((r * 54 + g * 183 + b * 19) >> 8) as u8;
        [v, v, v, p[3]]
    };
    let data = p.data.as_chunks::<4>().0.iter().flat_map(gray).collect();
    Pixels { w: p.w, h: p.h, data }
}

impl App {
    pub(super) fn start_printing(&mut self) {
        if self.board.is_keeping() || self.saving {
            return;
        }
        let Some(p) = self.printing_of_current() else { return };
        self.loader.printing(Task::Printers);
        self.loader.printing(Task::Proof(p.plan()));
        self.show_printing(p);
    }

    fn printing_of_current(&mut self) -> Option<Printing> {
        let (path, (turns, from, layer)) = (self.current.clone()?, self.output()?);
        if self.is_video() {
            return None;
        }
        let habits = self.printed.clone();
        let mut p = Printing {
            path,
            turns,
            layer,
            from,
            printers: None,
            printer: 0,
            able: None,
            silent: false,
            mode: Mode::default(),
            quality: Quality::Usual,
            size: habits.size,
            margin: habits.margin,
            fill: habits.fill,
            copies: 1,
            wide: false,
            laid: false,
            proof: None,
            failed: false,
        };
        p.lay();
        Some(p)
    }

    fn show_printing(&mut self, p: Printing) {
        self.slideshow = false;
        (self.printing, self.menu, self.toast) = (Some(p), None, None);
        self.end_drag();
        self.set_hover(None);
        self.relayout();
    }

    pub(super) fn end_printing(&mut self) {
        let Some(p) = self.printing.take() else { return };
        let printer = p.printers.as_ref().and_then(|all| all.get(p.printer).cloned());
        self.printed = Habits {
            printer: printer.or(self.printed.printer.take()),
            size: p.size,
            margin: p.margin,
            fill: p.fill,
        };
        self.menu = None;
        self.set_hover(None);
        self.relayout();
    }

    pub(super) fn on_printing(&mut self, news: News) {
        let s = self.s;
        if let News::Printed(outcome) = news {
            return match outcome {
                Outcome::Sent => self.notify(s.print_sent),
                Outcome::Failed => self.notify(s.print_failed),
                Outcome::Cancelled => {}
            };
        }
        let Some(p) = &mut self.printing else { return };
        match news {
            News::Printers(all, usual) => {
                let last = self.printed.printer.as_ref();
                let last = last.and_then(|last| all.iter().position(|n| n == last));
                p.printer = last.unwrap_or(usual);
                p.printers = Some(all);
                self.ask_printer(None);
            }
            News::Abilities(name, found) => {
                let chosen = p.printers.as_ref().and_then(|all| all.get(p.printer));
                if chosen != Some(&name) {
                    return;
                }
                p.silent = found.is_none();
                if let Some(found) = found {
                    p.mode = found.mode.clone();
                    if p.quality == Quality::Usual {
                        p.quality = found.quality;
                    }
                    if self.asked_driver
                        && found.borderless
                        && found.is_borderless != (p.margin == 0)
                    {
                        p.margin = if found.is_borderless { 0 } else { 10 };
                    }
                    self.asked_driver = false;
                    p.able = Some(found);
                }
                p.lay();
                self.relayout();
            }
            News::Proof(plan, made) => {
                if plan != p.plan() {
                    return;
                }
                let made = made.zip(self.gfx.as_ref()).and_then(|((pixels, profile), g)| {
                    let gray = g.upload(without_colors(&pixels), profile.clone()).ok()?;
                    Some((g.upload(pixels, profile).ok()?, gray))
                });
                (p.failed, p.proof) = (made.is_none(), made);
            }
            News::Printed(_) => {}
        }
        self.dirty = true;
    }

    /// The textures belong to a renderer that is gone.
    pub(super) fn redo_proof(&mut self) {
        if let Some(p) = &mut self.printing {
            p.proof = None;
            let plan = p.plan();
            self.loader.printing(Task::Proof(plan));
        }
    }

    fn ask_printer(&mut self, mode: Option<Mode>) {
        let Some(p) = &self.printing else { return };
        if let Some(name) = p.printers.as_ref().and_then(|all| all.get(p.printer)) {
            self.loader.printing(Task::Abilities(name.clone(), mode));
        }
        self.relayout();
    }

    /// Changes how the printer is set. What else that changes comes a moment later.
    fn set_printer(&mut self, change: impl FnOnce(&mut Mode)) {
        let Some(p) = &mut self.printing else { return };
        change(&mut p.mode);
        p.lay();
        let mode = p.mode.clone();
        self.ask_printer(Some(mode));
    }

    /// The driver has a window of its own for what nobody else knows. Blocks.
    pub fn driver_question(&self) -> Option<impl FnOnce(HWND) -> Option<Mode> + use<>> {
        let p = self.printing.as_ref().filter(|p| p.able.is_some())?;
        let (name, mode) = (p.printers.as_ref()?.get(p.printer)?.clone(), p.mode.clone());
        let (quality, borderless) = (p.quality, p.borderless());
        Some(move |window| printing::ask_driver(window, &name, &mode, quality, borderless))
    }

    pub fn on_driver_answer(&mut self, mode: Mode) {
        if let Some(p) = &mut self.printing {
            // It was asked about this, too.
            p.quality = Quality::Usual;
            self.asked_driver = true;
            self.set_printer(|m| *m = mode);
        }
    }

    pub(super) fn act_in_printing(&mut self, step: PrintStep) {
        let Some(p) = &mut self.printing else { return };
        match step {
            PrintStep::Printer(n) if n != p.printer => {
                (p.printer, p.able, p.silent) = (n, None, false);
                p.quality = Quality::Usual;
                return self.ask_printer(None);
            }
            PrintStep::Printer(_) => {}
            PrintStep::Paper(id) => return self.set_printer(|m| m.set_paper(id)),
            PrintStep::Media(id) => return self.set_printer(|m| m.set_media(id)),
            PrintStep::Press(press) => match press {
                Press::Printer | Press::Paper | Press::Media => {
                    return self.print_menu(press);
                }
                Press::Setup => return self.effects.push(Effect::AskDriver),
                Press::Add => return self.effects.push(Effect::PrinterSettings),
                Press::Lie(wide) => (p.wide, p.laid) = (wide, true),
                Press::Quality(n) => p.quality = Quality::ALL[usize::from(n)],
                Press::Ink(on) => return self.set_printer(|m| m.set_color(on)),
                Press::Size(n) => p.size = Size::ALL[usize::from(n)],
                Press::Fill(on) => p.fill = on,
                Press::Margin(n) => p.margin = MARGINS[usize::from(n)],
                Press::Fewer => p.copies = p.copies.saturating_sub(1).max(1),
                Press::More => p.copies = (p.copies + 1).min(MOST_COPIES),
                Press::Copies => {}
                Press::Cancel => return self.end_printing(),
                Press::Go => return self.send_to_printer(),
            },
        }
        p.lay();
        self.relayout();
    }

    /// More copies or fewer.
    pub(super) fn wheel_in_printing(&mut self, over: Option<Id>, ticks: f32) {
        if let Some(Id::Printing(Press::Fewer | Press::Copies | Press::More)) = over {
            let press = if ticks > 0.0 { Press::More } else { Press::Fewer };
            self.act_in_printing(PrintStep::Press(press));
        }
    }

    fn send_to_printer(&mut self) {
        let Some(p) = self.printing.as_ref().filter(|p| p.is_ready() && !p.failed) else { return };
        let Some(printer) = p.printers.as_ref().and_then(|all| all.get(p.printer)) else { return };
        let order = Order {
            printer: printer.clone(),
            mode: p.mode.clone(),
            quality: p.quality,
            borderless: p.borderless(),
            plan: p.plan(),
            from: p.from,
            wide: p.wide,
            sheets: p.sheets(),
            copies: usize::from(p.copies),
            fill: p.fill,
            output: None,
        };
        self.loader.printing(Task::Print(Box::new(order)));
        self.end_printing();
        self.notify(self.s.print_sending);
    }

    fn print_menu(&mut self, press: Press) {
        let Some(p) = &self.printing else { return };
        let item = |label: &str, step, checked| MenuItem {
            icon: None,
            label: label.to_owned(),
            keys: String::new(),
            action: Action::Printing(step),
            line_above: false,
            checked: Some(checked),
        };
        let able = p.able.as_ref();
        let items: Vec<MenuItem> = match press {
            Press::Printer => {
                let all = p.printers.iter().flatten().enumerate();
                all.map(|(n, name)| item(name, PrintStep::Printer(n), n == p.printer)).collect()
            }
            Press::Paper => {
                let now = p.paper().map(|p| p.id);
                let all = able.into_iter().flat_map(|a| &a.papers);
                all.map(|p| item(&p.name, PrintStep::Paper(p.id), Some(p.id) == now)).collect()
            }
            Press::Media => {
                let (now, all) = (p.media(), able.into_iter().flat_map(|a| &a.media));
                all.map(|(id, n)| item(n, PrintStep::Media(*id), Some(&**n) == now)).collect()
            }
            _ => Vec::new(),
        };
        if !items.is_empty() {
            self.open_menu(Id::Printing(press), items);
        }
    }

    /// As if these were the answers of a printer. None is asked.
    #[cfg(test)]
    pub fn print_for_test(&mut self, printers: &[&str], able: Option<Abilities>) {
        let Some(p) = self.printing_of_current() else { return };
        self.loader.printing(Task::Proof(p.plan()));
        self.show_printing(p);
        if let Some(p) = &mut self.printing {
            p.printers = Some(printers.iter().map(|n| (*n).to_owned()).collect());
            p.quality = able.as_ref().map_or(p.quality, |a| a.quality);
            p.able = able;
            p.lay();
        }
        self.relayout();
    }
}
