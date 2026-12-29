//! Draws the window in which one chooses how a photo is printed.

use super::*;
use crate::app::Printing;
use crate::app::flow::Key;
use crate::printing::{MARGINS, Quality, Size, placed};
use crate::ui::{Press, PrintLayout};

/// Below this many pixels per inch, one sees that there are too few.
const COARSE: f32 = 130.0;

impl App {
    pub(super) fn printing_window(&self, g: &Gfx) {
        if let (Some(p), Some(l)) = (&self.printing, &self.layout.printing) {
            self.window(g, Card::Printing, l.card, || self.printing_card(g, p, l));
        }
    }

    fn printing_card(&self, g: &Gfx, p: &Printing, l: &PrintLayout) {
        let (t, s) = (&self.theme, self.s);
        let line = |y: f32, h: f32| Rect::new(l.preview.x, l.card.y + y, l.card.w - 36.0, h);
        g.text(s.print, Font::Section, line(11.0, 24.0), Align::Left, t.text());
        let name = p.path.file_name().unwrap_or_default().to_string_lossy();
        g.text(&name, Font::Caption, line(34.0, 16.0), Align::Left, t.dim());
        self.sheet(g, p, l.preview);
        self.about_sheets(g, p, l.notes);

        if let Some(r) = self.layout.rect(Id::Printing(Press::Cancel)) {
            self.plate(g, r, self.glow_of(Id::Printing(Press::Cancel)));
            g.text(s.cancel, Font::Body, r, Align::Center, t.text());
        }
        if p.is_empty() {
            return self.no_printer(g, l.column);
        }
        self.fields(g, p);
        let labels =
            [s.quality, s.ink, s.paper_lies, s.copies, s.photo_size, s.on_paper, s.margins];
        for (r, name) in l.labels.iter().zip(labels) {
            g.text(name, Font::Caption, *r, Align::Left, t.dim());
        }
        for (n, quality) in Quality::ALL.into_iter().enumerate() {
            let name = [s.quality_draft, s.quality_medium, s.quality_high][n];
            self.chip(g, Id::Printing(Press::Quality(n as u8)), name, p.quality == quality);
        }
        for (on, name) in [(true, s.in_color), (false, s.in_gray)] {
            self.chip(g, Id::Printing(Press::Ink(on)), name, p.in_color() == on);
        }
        for wide in [false, true] {
            let id = Id::Printing(Press::Lie(wide));
            self.chip(g, id, "", p.wide == wide);
            if let Some(r) = self.layout.rect(id) {
                // A sheet of paper as it would lie there.
                let (w, h) = if wide { (17.0, 12.0) } else { (12.0, 17.0) };
                let (x, y) = r.center();
                let part = self.on_part(id, p.wide == wide);
                let c = blend(t.ink(0.75), t.accent(1.0), part);
                g.stroke(Rect::new(x - w / 2.0, y - h / 2.0, w, h), 2.0, 1.5, c);
            }
        }
        self.copies(g, p);
        for (n, size) in Size::ALL.into_iter().enumerate() {
            let name = match size {
                Size::Page => s.whole_page.to_owned(),
                Size::Cm(a, b) => format!("{a} × {b}"),
            };
            self.chip(g, Id::Printing(Press::Size(n as u8)), &name, p.size == size);
        }
        for (fill, name) in [(false, s.fit_paper), (true, s.fill_paper)] {
            self.chip(g, Id::Printing(Press::Fill(fill)), name, p.fill == fill);
        }
        for (n, mm) in MARGINS.into_iter().enumerate() {
            let id = Id::Printing(Press::Margin(n as u8));
            self.chip(g, id, &mm.to_string(), p.margin == mm);
        }
        let go = Id::Printing(Press::Go);
        if p.is_ready() && !p.failed {
            self.main_button(g, go, s.do_print);
        } else if let Some(r) = self.layout.rect(go) {
            self.plate(g, r, 0.0);
            g.text(s.do_print, Font::Strong, r, Align::Center, t.dim());
        }
    }

    /// The first sheet as it will come out of the printer.
    fn sheet(&self, g: &Gfx, p: &Printing, area: Rect) {
        let t = &self.theme;
        g.fill(area, 8.0, t.ink(0.045));
        let sheets = p.sheets();
        // Turns and changes its size before one's eyes.
        let glide = |n: u8, to: f32| self.flow.motion.follow(Key::Sheet(n), to, SMOOTH);
        let page = (glide(0, sheets.page.0), glide(1, sheets.page.1));
        let room = area.inset(24.0);
        let k = (room.w / page.0).min(room.h / page.1).max(0.01);
        let (x, y) = area.center();
        let (w, h) = (page.0 * k, page.1 * k);
        let paper = Rect::new(x - w / 2.0, y - h / 2.0, w, h);
        g.shadow(paper, 22.0, rgba(0.0, 0.0, 0.0, if t.dark { 0.45 } else { 0.22 }));
        g.fill(paper, 1.5, rgba(1.0, 1.0, 1.0, 1.0));
        // Where no printer can print, nothing will be.
        let [left, top, right, bottom] = p.edges().map(|v| v * k);
        let ink = Rect::new(
            paper.x + left,
            paper.y + top,
            paper.w - left - right,
            paper.h - top - bottom,
        );
        let on = sheets.on(0, usize::from(p.copies));
        for (n, cell) in sheets.cells.iter().enumerate() {
            // As a part of the paper, so that it goes along with it.
            let key = |i: usize| u8::try_from(2 + n * 4 + i).unwrap_or(u8::MAX);
            let side = |i: usize, v: f32| match n < 30 {
                true => glide(key(i), v),
                false => v,
            };
            let cell = Rect::new(
                paper.x + side(0, cell.x / sheets.page.0) * paper.w,
                paper.y + side(1, cell.y / sheets.page.1) * paper.h,
                side(2, cell.w / sheets.page.0) * paper.w,
                side(3, cell.h / sheets.page.1) * paper.h,
            );
            if n >= on {
                // There is room for one more.
                g.stroke(cell.inset(0.5), 1.0, 1.0, rgba(0.0, 0.0, 0.0, 0.10));
                continue;
            }
            let photo = placed(p.from, cell, p.fill);
            let seen = photo.meet(cell).meet(ink);
            if seen.w <= 0.0 || seen.h <= 0.0 {
                continue;
            }
            match p.proof() {
                Some(proof) => g.clipped(seen, 0.0, || g.image(&proof.bitmap, photo)),
                None => g.fill(seen, 0.0, rgba(0.0, 0.0, 0.0, 0.07)),
            }
        }
        if p.margin > 0 {
            let m = f32::from(p.margin) * k;
            g.stroke(paper.inset(m), 0.0, 1.0, t.accent(0.35));
        }
    }

    fn about_sheets(&self, g: &Gfx, p: &Printing, r: Rect) {
        let (t, s) = (&self.theme, self.s);
        let half = Rect { h: r.h / 2.0, ..r };
        let below = Rect { y: half.bottom(), ..half };
        if p.failed {
            return g.text(s.failed, Font::Caption, half, Align::Left, t.dim());
        }
        let number = |v: f32| s.number(f64::from(v), 1);
        let (w, h, dpi) = p.result();
        let size = format!("{} × {} {}", number(w), number(h), s.cm);
        let sheets = format!("{}: {}", s.sheets, p.sheets().count);
        let first = format!("{}: {size}  ·  {sheets}", s.photo_on_paper);
        g.text(&first, Font::Caption, half, Align::Left, t.text());
        let coarse = if dpi < COARSE { s.few_dots } else { s.enough_dots };
        let second = format!("{} {}  ·  {coarse}", dpi.round(), s.dots);
        g.text(&second, Font::Caption, below, Align::Left, t.dim());
    }

    /// What opens a list, with what is chosen from it.
    fn fields(&self, g: &Gfx, p: &Printing) {
        let (t, s) = (&self.theme, self.s);
        let printer = p.printers.as_ref().and_then(|all| all.get(p.printer));
        let waits = if p.silent { s.printer_silent } else { s.printer_asked };
        let known = |v: Option<&str>| v.unwrap_or(if p.silent { "—" } else { "…" }).to_owned();
        let able = p.able.is_some();
        for (press, label, value) in [
            (Press::Printer, s.printer, printer.map_or(s.printer_asked.to_owned(), Clone::clone)),
            (Press::Paper, s.paper, known(p.paper().map(|p| &*p.name))),
            (Press::Media, s.paper_kind, known(p.media())),
        ] {
            let id = Id::Printing(press);
            let Some(r) = self.layout.rect(id) else { continue };
            let open = self.menu.as_ref().is_some_and(|m| m.owner == id);
            self.plate(g, r, if open { 1.5 } else { self.glow_of(id) });
            let label = match press {
                Press::Printer if !able && printer.is_some() => waits,
                _ => label,
            };
            let w = r.w - 13.0 - 26.0;
            let (name, at) = if r.h > 41.0 {
                let y = r.center().1 - 19.0;
                g.text(
                    label,
                    Font::Caption,
                    Rect::new(r.x + 13.0, y, w, 17.0),
                    Align::Left,
                    t.dim(),
                );
                (value, Rect::new(r.x + 13.0, y + 17.0, w, 20.0))
            } else {
                (value, Rect::new(r.x + 13.0, r.y, w, r.h))
            };
            let name = self.cut_to(g, &name, Font::Body, w);
            g.text(&name, Font::Body, at, Align::Left, t.text());
            let arrow = Rect::new(r.right() - 28.0, r.y, 18.0, r.h);
            g.icon('\u{E70D}', Font::IconCaption, arrow, t.dim());
        }
        let id = Id::Printing(Press::Setup);
        if let Some(r) = self.layout.rect(id) {
            self.plate(g, r, self.glow_of(id));
            let c = if able { t.text() } else { t.ink(0.35) };
            self.live(g, id, r, || g.symbol(Symbol::Settings, SYMBOL, r, c));
        }
    }

    fn copies(&self, g: &Gfx, p: &Printing) {
        let t = &self.theme;
        let ids = [Press::Fewer, Press::Copies, Press::More].map(Id::Printing);
        let [Some(a), Some(b), Some(c)] = ids.map(|id| self.layout.rect(id)) else { return };
        let whole = Rect { w: c.right() - a.x, ..a };
        g.fill(whole, 6.0, t.ink(0.035));
        g.stroke(whole, 6.0, 1.0, t.ink(0.10));
        for (id, r, sign) in [(ids[0], a, '\u{E738}'), (ids[2], c, '\u{E710}')] {
            let c = self.button_in(g, id, r.inset(2.0), false, 4.0);
            self.live(g, id, r, || g.icon(sign, Font::IconCaption, r, c));
        }
        g.text(&p.copies.to_string(), Font::Strong, b, Align::Center, t.text());
    }

    fn no_printer(&self, g: &Gfx, r: Rect) {
        let (t, s) = (&self.theme, self.s);
        let (x, y) = r.center();
        let tile = Rect::new(x - 32.0, y - 104.0, 64.0, 64.0);
        g.fill(tile, 14.0, t.ink(0.05));
        g.stroke(tile, 14.0, 1.0, t.faint());
        g.symbol(Symbol::Print, 30.0, tile, t.ink(0.55));
        let line = |y: f32, h: f32| Rect::new(r.x, y, r.w, h);
        g.text(s.no_printers, Font::Section, line(y - 28.0, 26.0), Align::Center, t.text());
        g.text(s.no_printers_note, Font::Caption, line(y, 18.0), Align::Center, t.dim());
        self.main_button(g, Id::Printing(Press::Add), s.add_printer);
    }
}
