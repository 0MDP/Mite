//! Layout of the editor. Everything one can change is below the picture, on a card
//! that is as high in every room; what has happened so far is beside it.

use super::*;

/// The groups of things that can be done to a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Room {
    Crop,
    Light,
    Color,
    Look,
    Draw,
    Erase,
    Behind,
    Hide,
}

impl Room {
    pub const ALL: [Self; 8] = [
        Self::Crop,
        Self::Light,
        Self::Color,
        Self::Look,
        Self::Draw,
        Self::Erase,
        Self::Behind,
        Self::Hide,
    ];
}

/// Size of what one can choose from in a room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    /// A number or an icon, with its name.
    Usual,
    /// A small picture with its name.
    Picture,
    /// Only a colour.
    Color,
}

/// Some of them that belong together, on a plate of their own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Set {
    pub count: usize,
    /// Width of what is written in front of it; 0 for nothing.
    pub label: f32,
}

pub struct EditInput<'a> {
    pub w: f32,
    pub h: f32,
    pub text: f32,
    pub room: Room,
    /// Width of the button of this room, with its name.
    pub room_w: f32,
    pub cells: &'a [Cell],
    pub sets: &'a [Set],
    /// There is something to turn up or down.
    pub scale: bool,
    /// Instead of all that: widths of the two buttons of an offer to download
    /// something, or the first alone if that is going on already.
    pub offer: Option<(f32, Option<f32>)>,
    /// Whether histogram and steps are shown, and how many steps there are.
    pub panel: bool,
    pub steps: usize,
    pub step: usize,
    /// How many of the last steps one has scrolled past.
    pub back: usize,
    /// There is something to be saved.
    pub changed: bool,
    pub keep_w: f32,
}

#[derive(Clone, Debug, Default)]
pub struct EditLayout {
    /// What everything one can change is on.
    pub card: Rect,
    /// The buttons below that, one for each room.
    pub rooms: Rect,
    /// One for each set, without a size if it has no plate.
    pub plates: Vec<Rect>,
    pub labels: Vec<Rect>,
    /// Lines between neighbours.
    pub lines: Vec<Rect>,
    /// Where the scale would be if there were one.
    pub note: Option<Rect>,
    pub panel: Option<Rect>,
    pub histogram: Rect,
    /// Heading of the steps, and the card they are on.
    pub past_head: Rect,
    pub past: Rect,
    /// Where the offer explains itself.
    pub offer: Option<Rect>,
}

/// The same in every room, so that the picture stays where it is.
const CARD_H: f32 = 122.0;
const CARD_PAD: f32 = 8.0;
const CELLS_H: f32 = 72.0;
const PLATE_CELLS_H: f32 = 62.0;
const RULER_H: f32 = 38.0;
const SETS_APART: f32 = 10.0;
/// Of the panel beside the picture.
pub const SIDE_W: f32 = 288.0;
const HISTOGRAM_H: f32 = 130.0;
const PANEL_HEAD: f32 = 48.0;
pub const PAST_H: f32 = 40.0;

pub fn editor(i: &EditInput) -> Layout {
    use Part::{Button, Line};
    let mut l = Layout::default();
    let button = |id| Button(id, BTN_W);
    let top = EDGE;
    let compact = i.w < 760.0;
    let x = l.island(EDGE, top, &[button(Id::EditClose)]).right() + APART;
    let x = l.island(x, top, &[button(Id::EditUndo), button(Id::EditRedo)]).right() + APART;
    let caption = [Id::Minimize, Id::Maximize, Id::Close].map(|id| Button(id, CAPTION));
    let right = l.island(i.w - EDGE - width_of(&caption), top, &caption).x;
    let parts = [button(Id::EditPanel)];
    let mut right = l.island(right - APART - width_of(&parts), top, &parts).x;
    if i.changed {
        l.keep_label = !compact;
        let w = if l.keep_label { i.keep_w } else { BTN_W };
        let parts = [Button(Id::Keep, w), Button(Id::KeepMenu, 24.0)];
        let (plate, _) = l.place(right - APART - width_of(&parts), top, &parts);
        l.bright = Some(plate);
        right = plate.x;
    }
    let (gap_l, gap_r) = (x, right - APART);
    let half = (i.w / 2.0 - gap_l).min(gap_r - i.w / 2.0);
    l.title = if half > 110.0 {
        Rect::new(i.w / 2.0 - half, top, half * 2.0, PLATE_H)
    } else {
        Rect::new(gap_l, top, (gap_r - gap_l).max(0.0), PLATE_H)
    };

    let start = (TITLE_H + PLATE_H) / 2.0 + GAP;
    let mut e = EditLayout::default();
    let mut content = Rect::new(EDGE, start, i.w - 2.0 * EDGE, i.h - EDGE - start);
    if i.panel && i.w >= 760.0 {
        let side = Rect::new(content.right() - SIDE_W, start, SIDE_W, content.h);
        content.w -= SIDE_W + GAP;
        beside(&mut l, &mut e, i, side);
    }

    let width = |r: &Room| if *r == i.room { i.room_w } else { BTN_W };
    let mut rooms: Vec<Part> = Room::ALL.iter().map(|r| Button(Id::Room(*r), width(r))).collect();
    rooms.extend([Line, button(Id::Compare)]);
    let (w, bottom) = (width_of(&rooms), content.bottom());
    e.rooms = l.island((content.center().0 - w / 2.0).max(EDGE), bottom - PLATE_H, &rooms);
    e.card = Rect::new(content.x, bottom - PLATE_H - GAP - CARD_H, content.w, CARD_H);
    content.h = e.card.y - GAP - content.y;
    match i.offer {
        Some(buttons) => offer(&mut l, &mut e, i, buttons),
        None => cells(&mut l, &mut e, i),
    }
    l.canvas = content;
    // What lies on the picture comes first. The handles for cropping are around it.
    l.items.insert(0, (Id::Canvas, content.inset(-GAP / 2.0)));
    l.edit = Some(e);
    l
}

/// Histogram and steps, like the details of a file.
fn beside(l: &mut Layout, e: &mut EditLayout, i: &EditInput, side: Rect) {
    let inside = Rect::new(side.x + 14.0, side.y + PANEL_HEAD, side.w - 28.0, 0.0);
    e.panel = Some(side);
    e.histogram = Rect { h: HISTOGRAM_H, ..inside };
    e.past_head = Rect { y: e.histogram.bottom() + 10.0, h: 20.0, ..inside };
    let y = e.past_head.bottom() + 6.0;
    let room = ((side.bottom() - 14.0 - y) / PAST_H).floor().max(1.0) as usize;
    // As much of the end as possible, but never without the current step unless
    // one looks for others.
    let last = i.steps.saturating_sub(room);
    let first = if i.back > 0 { last.saturating_sub(i.back) } else { last.min(i.step) };
    let shown = first..i.steps.min(first + room);
    e.past = Rect { y, h: shown.len() as f32 * PAST_H, ..inside };
    for (row, n) in shown.enumerate() {
        let y = y + row as f32 * PAST_H;
        l.items.push((Id::Past(n as u8), Rect { y, h: PAST_H, ..inside }));
    }
}

/// An offer in the place of everything else.
fn offer(l: &mut Layout, e: &mut EditLayout, i: &EditInput, (get, later): (f32, Option<f32>)) {
    let area = e.card.inset_xy(18.0, 12.0);
    let both = get + later.map_or(0.0, |w| w + 8.0);
    let text = 400.0 * i.text.max(1.0);
    let (mut x, y, words);
    if area.w >= both + 28.0 + text {
        // Beside each other, together in the middle.
        let left = area.center().0 - (text + 28.0 + both) / 2.0;
        words = Rect::new(left, area.y, text, area.h);
        (x, y) = (left + text + 28.0, area.center().1 - 17.0);
    } else {
        words = Rect::new(area.x, area.y, area.w, area.h - 40.0);
        (x, y) = (area.center().0 - both / 2.0, area.bottom() - 34.0);
    }
    l.items.push((Id::Get, Rect::new(x, y, get, 34.0)));
    x += get + 8.0;
    if let Some(w) = later {
        l.items.push((Id::Later, Rect::new(x, y, w, 34.0)));
    }
    e.offer = Some(words);
}

fn cells(l: &mut Layout, e: &mut EditLayout, i: &EditInput) {
    let area = e.card.inset_xy(CARD_PAD, CARD_PAD);
    let scale = Rect { y: e.card.bottom() - 4.0 - RULER_H, h: RULER_H, ..area };
    let zone = Rect { h: CELLS_H, ..area };
    // Many colours are in two rows.
    let rows = |n: usize| if n > 8 { 2 } else { 1 };
    let mut from = 0;
    let sets: Vec<(&[Cell], f32)> = i
        .sets
        .iter()
        .map(|s| {
            let part = &i.cells[from..from + s.count];
            from += s.count;
            (part, s.label)
        })
        .collect();
    let wide = |all: &[Cell]| match all.first() {
        None => 0.0,
        Some(Cell::Usual) => 78.0 * i.text.max(1.0) * all.len() as f32,
        Some(Cell::Picture) => 92.0 * all.len() as f32,
        Some(Cell::Color) => 30.0 * all.len().div_ceil(rows(all.len())) as f32 + 8.0,
    };
    let gaps = SETS_APART * sets.len().saturating_sub(1) as f32;
    let all: f32 = sets.iter().map(|(c, _)| wide(c)).sum();
    let mut labels: f32 = sets.iter().map(|(_, w)| if *w > 0.0 { w + 10.0 } else { 0.0 }).sum();
    if all + gaps + labels > zone.w {
        // What the icons say has to be enough.
        labels = 0.0;
    }
    let k = ((zone.w - gaps) / all.max(1.0)).min(1.0);
    let mut x = zone.center().0 - (all * k + gaps + labels) / 2.0;
    let mut n = 0;
    for (cells, label) in sets {
        let w = if labels > 0.0 { label } else { 0.0 };
        e.labels.push(Rect::new(x, zone.y, w, zone.h));
        if w > 0.0 {
            x += w + 10.0;
        }
        let whole = Rect::new(x, zone.y, wide(cells) * k, zone.h);
        let plate = Rect { y: zone.y + (CELLS_H - PLATE_CELLS_H) / 2.0, h: PLATE_CELLS_H, ..whole };
        let kind = cells.first().copied();
        e.plates.push(match kind {
            Some(Cell::Usual | Cell::Color) => plate,
            _ => Rect::default(),
        });
        let rows = rows(cells.len());
        let across = cells.len().div_ceil(rows).max(1);
        for at in 0..cells.len() {
            let (row, column) = ((at / across) as f32, (at % across) as f32);
            let r = match kind {
                Some(Cell::Color) => {
                    let side = (plate.w - 8.0) / across as f32;
                    let high = 29.0f32;
                    let top = plate.center().1 - high * rows as f32 / 2.0;
                    Rect::new(plate.x + 4.0 + column * side, top + row * high, side, high)
                }
                Some(Cell::Picture) => {
                    let side = whole.w / across as f32;
                    Rect { x: whole.x + column * side, w: side, ..whole }
                }
                _ => {
                    let side = plate.w / across as f32;
                    if at > 0 {
                        let x = plate.x + column * side - 0.5;
                        e.lines.push(Rect::new(x, plate.y + 17.0, 1.0, plate.h - 34.0));
                    }
                    Rect { x: plate.x + column * side, w: side, ..plate }
                }
            };
            l.items.push((Id::Cell(n), r));
            n += 1;
        }
        x += whole.w + SETS_APART;
    }
    if i.scale {
        let w = scale.w.min(620.0);
        l.items.push((Id::Ruler, Rect { x: scale.center().0 - w / 2.0, w, ..scale }));
    } else {
        e.note = Some(scale);
    }
}

/// A card for something that goes on while one does something else, below the
/// buttons at the top. `button` is the width of what one can do about it.
pub fn notice(l: &mut Layout, (w, h): (f32, f32), text: f32, button: Option<f32>) {
    let more = button.map_or(0.0, |b| b - 30.0);
    let size = ((330.0 * text.max(1.0) + more).min(w - 2.0 * EDGE), 62.0);
    // Where it covers nothing one needs, as it may stay for minutes.
    let past = l.edit.as_ref().and_then(|e| e.panel).filter(|_| w >= 1200.0);
    let low = match past {
        Some(p) => Some(p.bottom()),
        None if l.header.w > 0.0 => Some(h),
        None => None,
    };
    let y = low.map_or(TITLE_H + 6.0, |y| y - size.1 - 12.0);
    let right = l.panel.filter(|p| p.x > size.0 + 2.0 * EDGE).map_or(w - EDGE, |p| p.x);
    let x = right - size.0 - 6.0;
    let r = Rect::new(x, y, size.0, size.1);
    l.items.push((Id::Notice, r));
    let stop = Rect::new(r.right() - 38.0, r.y + 6.0, 32.0, 32.0);
    if let Some(b) = button {
        // Beside each other, in the middle.
        let y = r.center().1 - BTN_H / 2.0;
        l.items.push((Id::Renew, Rect::new(stop.x - 6.0 - b, y, b, BTN_H)));
        l.items.push((Id::NoticeStop, Rect { y, ..stop }));
    } else {
        l.items.push((Id::NoticeStop, stop));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>(w: f32, h: f32, cells: &'a [Cell], sets: &'a [Set]) -> EditInput<'a> {
        EditInput {
            w,
            h,
            text: 1.0,
            room: Room::Light,
            room_w: 110.0,
            cells,
            sets,
            scale: true,
            offer: None,
            panel: true,
            steps: 40,
            step: 3,
            back: 0,
            changed: true,
            keep_w: 120.0,
        }
    }

    #[test]
    fn nothing_overlaps_or_leaves_the_window() {
        let mut inks = vec![Cell::Usual; 3];
        inks.extend([Cell::Color; 12]);
        let set = |count, label| Set { count, label };
        let rooms = [
            (vec![Cell::Usual; 8], vec![set(1, 0.0), set(7, 0.0)]),
            (vec![Cell::Usual; 5], vec![set(3, 60.0), set(2, 90.0)]),
            (vec![Cell::Usual; 1], vec![set(1, 0.0), set(0, 200.0)]),
            (vec![Cell::Picture; 8], vec![set(8, 0.0)]),
            (inks, vec![set(3, 0.0), set(12, 0.0)]),
        ];
        for (w, h) in [(MIN_W, MIN_H), (800.0, 500.0), (1560.0, 820.0), (2560.0, 1400.0)] {
            for (cells, sets) in &rooms {
                for offer in [None, Some((150.0, Some(200.0)))] {
                    let l = editor(&EditInput { offer, ..input(w, h, cells, sets) });
                    let (all, canvas) = (&l.items[1..], l.canvas);
                    assert!(canvas.w > 200.0 && canvas.h > 150.0, "{w}×{h}: {canvas:?}");
                    // As far from the picture as the buttons above it.
                    let card = l.edit.as_ref().unwrap().card;
                    assert_eq!(card.y - canvas.bottom(), GAP);
                    assert_eq!(canvas.y - l.islands[0].bottom(), GAP);
                    for (n, (id, r)) in all.iter().enumerate() {
                        let inside = r.x >= 0.0 && r.y >= 0.0 && r.right() <= w && r.bottom() <= h;
                        assert!(inside, "{w}×{h}: {id:?} {r:?}");
                        let on = r.inset(0.1).meet(canvas);
                        assert!(on.w * on.h < 1.0, "{w}×{h}: {id:?} {r:?}");
                        for (other, o) in &all[n + 1..] {
                            let both = r.inset(0.1).meet(o.inset(0.1));
                            assert!(both.w * both.h <= 0.0, "{w}×{h}: {id:?} {other:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_current_step_can_be_seen() {
        let (cells, sets) = ([Cell::Usual], [Set { count: 1, label: 0.0 }]);
        for step in [0, 3, 39] {
            let i = EditInput { step, ..input(1200.0, 500.0, &cells, &sets) };
            assert!(editor(&i).rect(Id::Past(step as u8)).is_some(), "{step}");
        }
        // Others can be looked for.
        let i = EditInput { step: 39, back: 100, ..input(1200.0, 500.0, &cells, &sets) };
        assert!(editor(&i).rect(Id::Past(0)).is_some());
    }
}
