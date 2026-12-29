//! Layout of the window that welcomes people. What can be chosen is on the left, one
//! page after the other; on the right, a window in miniature shows what comes of it.

use super::*;
use crate::fetch::Brain;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// Whether to choose anything at all.
    Hello,
    Text,
    Backdrop,
    Bars,
    /// What to download before it is needed.
    Ahead,
    Icons,
    /// Not questions about the look, but whether Mite is to be one of the programs
    /// of the user.
    Install,
    Installed,
    Remove,
    Removed,
}

impl Page {
    pub const ALL: [Self; 6] =
        [Self::Hello, Self::Text, Self::Backdrop, Self::Bars, Self::Ahead, Self::Icons];

    /// The buttons of a page with nothing but the logo and two of them. The second
    /// one of some is something to choose.
    pub fn buttons(self) -> Option<(Id, Option<Id>)> {
        Some(match self {
            Self::Hello => (Id::SetUp, Some(Id::Usual)),
            Self::Install => (Id::Install, Some(Id::Mark)),
            Self::Installed => (Id::Launch, Some(Id::MakeDefault)),
            Self::Remove => (Id::Uninstall, Some(Id::Mark)),
            Self::Removed => (Id::Onward, None),
            _ => return None,
        })
    }
}

pub struct WelcomeInput {
    pub w: f32,
    pub h: f32,
    /// How much larger everything is than in the rest of the program.
    pub zoom: f32,
    pub text: f32,
    pub page: Page,
    pub faces: u8,
    pub scroll: f32,
    /// How many lines the note below the heading has, and what is said about the
    /// icons.
    pub note: usize,
    pub about: usize,
    /// Widths of the buttons below, and of the two links.
    pub back_w: f32,
    pub on_w: f32,
    pub links: [f32; 2],
}

#[derive(Clone, Debug, Default)]
pub struct WelcomeLayout {
    /// The window in miniature, if there is room for it.
    pub stage: Option<Rect>,
    pub head: Rect,
    pub note: Rect,
    /// The name of the program, on the first page.
    pub logo: Rect,
    /// Above the choices, if there are two kinds of them.
    pub labels: Option<[Rect; 2]>,
    /// The icons as they are, and those of Windows.
    pub samples: Option<[Rect; 2]>,
    pub about: Rect,
    /// Tells how far one is.
    pub steps: Rect,
}

/// Height of a line of a longer text.
pub const LINE_H: f32 = 21.0;
const COLUMN: f32 = 440.0;
/// The window in miniature is this much wider than high.
const STAGE: f32 = 1.42;
/// Height of the logo.
const LOGO: f32 = 72.0;

/// There is little to read and much room, so everything is larger than usual as long
/// as the window leaves enough.
pub fn welcome_zoom(w: f32, h: f32) -> f32 {
    (w / 1000.0).min(h / 620.0).clamp(1.0, 1.25)
}

pub fn welcome(i: &WelcomeInput) -> Layout {
    let mut l = Layout::default();
    let caption = [Id::Minimize, Id::Maximize, Id::Close].map(|id| Part::Button(id, CAPTION));
    // These stay as they are everywhere else.
    l.island(i.w * i.zoom - EDGE - width_of(&caption), EDGE, &caption);
    let ours = l.items.iter_mut().map(|(_, r)| r).chain(&mut l.islands);
    ours.for_each(|r| {
        *r = Rect::new(r.x / i.zoom, r.y / i.zoom, r.w / i.zoom, r.h / i.zoom);
    });
    // What is behind goes on loading as if this were not here.
    l.canvas = Rect::new(0.0, TITLE_H, i.w, i.h - TITLE_H);

    let text = i.text.max(1.0);
    let side = if i.w < 700.0 { 20.0 } else { 48.0 };
    let wide = (COLUMN * text).min(i.w - 2.0 * side);
    let rest = i.w - wide - 3.0 * side;
    let stage = (rest >= 300.0).then(|| {
        let w = rest.min((i.h - TITLE_H - 72.0) * STAGE).min(860.0);
        let at = Rect::new(i.w - side - rest, TITLE_H, rest, i.h - TITLE_H - 24.0).center();
        Rect::new(at.0 - w / 2.0, at.1 - w / STAGE / 2.0, w, w / STAGE)
    });
    let x = if stage.is_some() { side } else { (i.w - wide) / 2.0 };
    let line = LINE_H * i.text;
    let mut p = WelcomeLayout { stage, ..Default::default() };

    if let Some((first, second)) = i.page.buttons() {
        let note = i.note as f32 * line;
        let all = 40.0 + 6.0 + LOGO + 20.0 + note + 32.0 + 2.0 * 46.0 + 10.0;
        let y = (TITLE_H + (i.h - TITLE_H - all) * 0.44).max(TITLE_H);
        p.head = Rect::new(x, y, wide, 40.0);
        p.logo = Rect::new(x, y + 46.0, wide, LOGO);
        p.note = Rect::new(x, p.logo.bottom() + 20.0, wide, note);
        let y = p.note.bottom() + 32.0;
        l.items.push((first, Rect::new(x, y, wide, 46.0)));
        l.items.extend(second.map(|id| (id, Rect::new(x, y + 56.0, wide, 46.0))));
        l.welcome = Some(p);
        return l;
    }

    // Always in the same place, so that one can click on without looking.
    let y = i.h - 24.0 - 38.0;
    l.items.push((Id::Backward, Rect::new(x, y, i.back_w, 38.0)));
    l.items.push((Id::Onward, Rect::new(x + wide - i.on_w, y, i.on_w, 38.0)));
    let (from, to) = (x + i.back_w + 20.0, x + wide - i.on_w - 20.0);
    p.steps = Rect::new(from, y, (to - from).max(0.0), 38.0);
    let area = Rect::new(x - 4.0, TITLE_H + 4.0, wide + 16.0, y - 16.0 - TITLE_H - 4.0);

    // First everything as if it began at 0, then where it belongs.
    const SPACE: f32 = 8.0;
    p.head = Rect::new(x, 0.0, wide, 44.0);
    p.note = Rect::new(x, 50.0, wide, i.note as f32 * line);
    let mut y = p.note.bottom() + 22.0;
    let first = l.items.len();
    match i.page {
        // These are done already.
        Page::Hello | Page::Install | Page::Installed | Page::Remove | Page::Removed => {}
        Page::Text => {
            for choice in Choice::ALL {
                // The fonts are worth a closer look.
                let one = if choice == Choice::Face { 56.0 } else { 30.0 };
                let row = Rect::new(x, y, wide, choice_h(choice, i.faces, one));
                l.items.push((Id::Choice(choice), row));
                choices(&mut l, choice, row, i.faces, one);
                y = row.bottom() + SPACE;
            }
        }
        Page::Backdrop => {
            const LABEL: f32 = 24.0;
            let first = Rect::new(x, y - 6.0, wide, LABEL);
            let row = Rect::new(x, first.bottom() + 4.0, wide, 150.0);
            y = tiles(&mut l, &Scheme::ALL.map(Id::Scheme), row) + 4.0;
            let second = Rect::new(x, y, wide, LABEL);
            let row = Rect { y: second.bottom() + 4.0, ..row };
            y = tiles(&mut l, &Backdrop::ALL.map(Id::Backdrop), row);
            p.labels = Some([first, second]);
        }
        Page::Bars => {
            y = tiles(&mut l, &Bars::ALL.map(Id::Bars), Rect::new(x, y, wide, 196.0)) + 4.0;
            for id in [Id::Shades, Id::Rounded, Id::QuickDraw, Id::Wheel] {
                l.items.push((id, Rect::new(x, y, wide, 50.0)));
                y += 50.0 + SPACE;
            }
        }
        Page::Ahead => {
            for n in 0..Brain::ALL.len() as u8 {
                l.items.push((Id::Ahead(n), Rect::new(x, y, wide, 56.0)));
                y += 56.0 + SPACE;
            }
        }
        Page::Icons => {
            let one = Rect::new(x, y, wide, 62.0);
            p.samples = Some([one, Rect { y: one.bottom() + SPACE, ..one }]);
            y += 2.0 * (62.0 + SPACE) + 12.0;
            p.about = Rect::new(x, y, wide, i.about as f32 * line);
            y = p.about.bottom() + 6.0;
            let [credit, terms] = i.links;
            l.items.push((Id::Credit, Rect::new(x, y, credit, 26.0)));
            l.items.push((Id::Terms, Rect::new(x + credit + 20.0, y, terms, 26.0)));
            y += 26.0 + 14.0;
            l.items.push((Id::Consent, Rect::new(x, y, wide, 60.0)));
            y += 60.0 + SPACE;
        }
    }
    let all = y - SPACE;
    l.settings_room = (all - area.h).max(0.0);
    let free = (area.h - all).max(0.0);
    let down = area.y + (free * 0.4).min(56.0) - i.scroll.clamp(0.0, l.settings_room);
    l.items[first..].iter_mut().for_each(|(_, r)| r.y += down);
    let samples = p.samples.iter_mut().flatten().chain(p.labels.iter_mut().flatten());
    samples.chain([&mut p.head, &mut p.note, &mut p.about]).for_each(|r| r.y += down);
    l.settings = Some(area);
    l.welcome = Some(p);
    l
}

/// Large buttons next to each other. Returns where they end.
pub(super) fn tiles(l: &mut Layout, ids: &[Id], all: Rect) -> f32 {
    const APART: f32 = 10.0;
    let one = (all.w + APART) / ids.len() as f32;
    for (n, id) in ids.iter().enumerate() {
        l.items.push((*id, Rect { x: all.x + n as f32 * one, w: one - APART, ..all }));
    }
    all.bottom() + 8.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(w: f32, h: f32, page: Page) -> WelcomeInput {
        WelcomeInput {
            w,
            h,
            zoom: welcome_zoom(w, h),
            text: 1.0,
            page,
            faces: 0b111111,
            scroll: 0.0,
            note: 2,
            about: 3,
            back_w: 100.0,
            on_w: 110.0,
            links: [80.0, 130.0],
        }
    }

    #[test]
    fn everything_is_in_the_window() {
        for (w, h) in [(MIN_W, MIN_H), (900.0, 600.0), (1200.0, 800.0), (2560.0, 1400.0)] {
            let others = [Page::Install, Page::Installed, Page::Remove, Page::Removed];
            for page in Page::ALL.into_iter().chain(others) {
                let l = welcome(&input(w, h, page));
                let p = l.welcome.as_ref().unwrap();
                let inside = |r: Rect| r.x >= 0.0 && r.right() <= w && r.w > 0.0;
                assert!(l.items.iter().all(|(_, r)| inside(*r)), "{page:?} at {w}");
                if let Some(s) = p.stage {
                    assert!(s.y >= TITLE_H && s.bottom() <= h && s.right() <= w);
                    assert!(l.items.iter().all(|(id, r)| {
                        matches!(id, Id::Minimize | Id::Maximize | Id::Close) || r.right() <= s.x
                    }));
                }
                // The end can be reached.
                let end = welcome(&WelcomeInput { scroll: 9999.0, ..input(w, h, page) });
                if let Some(area) = end.settings {
                    let low = end.items.iter().filter(|(id, _)| is_setting(*id));
                    assert!(low.map(|(_, r)| r.bottom()).fold(0.0, f32::max) <= area.bottom());
                }
            }
        }
        assert!(welcome(&input(1100.0, 700.0, Page::Text)).welcome.unwrap().stage.is_some());
        assert!(welcome(&input(MIN_W, MIN_H, Page::Text)).welcome.unwrap().stage.is_none());
    }
}
