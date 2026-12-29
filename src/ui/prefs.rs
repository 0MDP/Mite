//! Layout of the settings, which take up the whole window: what they are about on the
//! left, what can be set in the middle, and, if there is room, a window in miniature
//! that shows what comes of it.

use super::*;
use crate::fetch::Brain;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    Looks,
    Text,
    Viewing,
    Gallery,
    Video,
    Files,
    Models,
    About,
}

impl Topic {
    pub const ALL: [Self; 8] = [
        Self::Looks,
        Self::Text,
        Self::Viewing,
        Self::Gallery,
        Self::Video,
        Self::Files,
        Self::Models,
        Self::About,
    ];

    /// Whether one would want to see what comes of a choice.
    fn has_stage(self) -> bool {
        matches!(self, Self::Looks | Self::Text | Self::Viewing | Self::Gallery)
    }

    /// Where something is set.
    #[cfg(test)]
    pub fn of(id: Id) -> Self {
        let i = PrefsInput { excluded: 9, stored: true, scan: true, ..PrefsInput::default() };
        let there = |t: &Self| prefs(&PrefsInput { topic: *t, ..i }).rect(id).is_some();
        Self::ALL.into_iter().find(there).unwrap_or_else(|| panic!("{id:?} is not a setting"))
    }
}

/// What is said above some of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Head {
    Scheme,
    Backdrop,
    Bars,
    Photo,
    Leafing,
    Hidden,
    Stored,
    Search,
}

#[derive(Clone, Copy)]
pub struct PrefsInput {
    pub w: f32,
    pub h: f32,
    pub topic: Topic,
    pub faces: u8,
    pub scroll: f32,
    /// How many lines the note below the heading has, and the height of one.
    pub note: usize,
    pub line: f32,
    /// Width of the longest topic.
    pub topic_w: f32,
    /// How many folders are hidden, and whether there are originals and networks.
    pub excluded: usize,
    pub stored: bool,
    pub scan: bool,
    /// This copy is not yet one of the user's programs.
    pub install: bool,
}

#[cfg(test)]
impl Default for PrefsInput {
    fn default() -> Self {
        Self {
            w: 1400.0,
            h: 900.0,
            topic: Topic::Looks,
            faces: 0b111111,
            scroll: 0.0,
            note: 1,
            line: LINE_H,
            topic_w: 150.0,
            excluded: 0,
            stored: false,
            scan: false,
            install: true,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PrefsLayout {
    /// Beside the button that leads back.
    pub title: Rect,
    /// The topics are only icons.
    pub narrow: bool,
    pub head: Rect,
    pub note: Rect,
    /// The name of the program.
    pub logo: Option<Rect>,
    /// What is set together lies on a common plate.
    pub plates: Vec<Rect>,
    pub heads: Vec<(Head, Rect)>,
    /// Everything that can be set, over the whole width, even if only its button
    /// reacts.
    pub rows: Vec<(Id, Rect)>,
    pub stage: Option<Rect>,
}

/// Height of a row with a name and a note, with one line, and with a slider.
const ROW: f32 = 58.0;
const LINK: f32 = 46.0;
const SLIDE: f32 = 66.0;
const CHIP: f32 = 30.0;
/// Between two plates.
const SPACE: f32 = 14.0;
const HEAD: f32 = 26.0;
/// The window in miniature is this much wider than high.
const STAGE: f32 = 1.38;

enum Group {
    /// On a plate, one below the other.
    Rows(Vec<(Id, f32)>),
    /// Pictures to choose from, next to each other.
    Tiles(Vec<Id>, f32),
}

fn groups(i: &PrefsInput) -> Vec<(Option<Head>, Group)> {
    let choice = |c: Choice| {
        let h = if c == Choice::Face { 56.0 } else { CHIP };
        (Id::Choice(c), choice_h(c, i.faces, h) + 4.0)
    };
    let rows = |ids: &[Id]| Group::Rows(ids.iter().map(|id| (*id, ROW)).collect());
    match i.topic {
        Topic::Looks => vec![
            (Some(Head::Scheme), Group::Tiles(Scheme::ALL.map(Id::Scheme).to_vec(), 160.0)),
            (Some(Head::Backdrop), Group::Tiles(Backdrop::ALL.map(Id::Backdrop).to_vec(), 160.0)),
            (None, Group::Rows(vec![choice(Choice::Motion), (Id::Consent, ROW)])),
        ],
        Topic::Text => vec![
            (None, Group::Rows(vec![choice(Choice::Language), choice(Choice::Face)])),
            (None, Group::Rows(vec![choice(Choice::UiScale), choice(Choice::TextScale)])),
        ],
        Topic::Viewing => vec![
            (Some(Head::Bars), Group::Tiles(Bars::ALL.map(Id::Bars).to_vec(), 196.0)),
            (
                Some(Head::Photo),
                rows(&[Id::Shades, Id::Rounded, Id::Enlarge, Id::QuickDraw, Id::FaceNames]),
            ),
            (
                Some(Head::Leafing),
                Group::Rows(vec![(Id::Wheel, ROW), (Id::Endless, ROW), choice(Choice::Slide)]),
            ),
            (None, rows(&[Id::SiteIcons])),
        ],
        Topic::Gallery => {
            // Only the button of these reacts.
            let mut hidden: Vec<_> =
                (0..i.excluded.min(255)).map(|n| (Id::Include(n as u8), ROW)).collect();
            hidden.push((Id::Exclude, LINK));
            vec![
                (None, Group::Rows(vec![(Id::IconSide, SLIDE), (Id::MapOn, ROW)])),
                (Some(Head::Hidden), Group::Rows(hidden)),
            ]
        }
        Topic::Video => vec![(
            None,
            Group::Rows(vec![(Id::Autoplay, ROW), (Id::Even, ROW), (Id::DefaultVolume, SLIDE)]),
        )],
        Topic::Files => {
            let mut own = vec![(Id::MakeDefault, LINK)];
            own.extend(i.install.then_some((Id::Install, LINK)));
            let mut all =
                vec![(None, Group::Rows(own)), (None, rows(&[Id::AskDelete, Id::ForGood]))];
            if i.stored {
                all.push((Some(Head::Stored), rows(&[Id::Stored])));
            }
            all
        }
        Topic::Models => {
            let mut search = vec![(Id::FindText, ROW)];
            if i.scan {
                search.push(choice(Choice::Scan));
            }
            let models: Vec<Id> = (0..Brain::ALL.len() as u8).map(Id::Model).collect();
            vec![(None, rows(&models)), (Some(Head::Search), Group::Rows(search))]
        }
        Topic::About => {
            let links = |ids: &[Id]| Group::Rows(ids.iter().map(|id| (*id, LINK)).collect());
            let updates = vec![choice(Choice::Updates), (Id::CheckNow, LINK)];
            vec![
                (None, Group::Rows(updates)),
                (None, links(&[Id::Welcome, Id::Bug])),
                (None, links(&[Id::Credit, Id::Terms])),
                (None, links(&[Id::Reset])),
            ]
        }
    }
}

pub fn prefs(i: &PrefsInput) -> Layout {
    let mut l = Layout::default();
    let mut p = PrefsLayout::default();
    let caption = [Id::Minimize, Id::Maximize, Id::Close].map(|id| Part::Button(id, CAPTION));
    let caption = l.island(i.w - EDGE - width_of(&caption), EDGE, &caption);
    let back = l.island(EDGE, EDGE, &[Part::Button(Id::PrefsBack, BTN_W)]);
    let x = back.right() + 14.0;
    p.title = Rect::new(x, EDGE, caption.x - x - 12.0, PLATE_H);

    p.narrow = i.w < 880.0;
    let nav_w = if p.narrow { 44.0 } else { (i.topic_w + 62.0).clamp(190.0, 280.0) };
    let nav_x = if p.narrow { EDGE } else { 14.0 };
    // All of them have to fit, also into the lowest window.
    let one = ((i.h - TITLE_H - 24.0) / Topic::ALL.len() as f32).min(44.0);
    for (n, topic) in Topic::ALL.into_iter().enumerate() {
        let y = TITLE_H + 12.0 + n as f32 * one;
        l.items.push((Id::Topic(topic), Rect::new(nav_x, y, nav_w, one - 4.0)));
    }

    // The middle and the stage share the rest.
    let side = if p.narrow { 14.0 } else { 34.0 };
    let left = nav_x + nav_w + side;
    let room = i.w - left - side;
    let wide = (room - side).min(480.0);
    let rest = room - wide - side;
    let wide = if i.topic.has_stage() && rest >= 320.0 {
        // On a wide screen, both get wider.
        let wide = (room * 0.44).clamp(480.0, 580.0);
        let rest = room - wide - side;
        let (top, bottom) = (TITLE_H + 12.0, i.h - 24.0);
        let w = rest.min((bottom - top) * STAGE).min(900.0);
        let h = w / STAGE;
        let x = left + wide + side + (rest - w) / 2.0;
        p.stage = Some(Rect::new(x, top + (bottom - top - h) * 0.42, w, h));
        wide
    } else {
        room.min(640.0)
    };
    let area = Rect::new(left - 6.0, TITLE_H + 2.0, wide + 18.0, i.h - TITLE_H - 2.0);

    // First everything as if it began at 0, then where it belongs.
    p.head = Rect::new(left, 8.0, wide, 44.0);
    p.note = Rect::new(left, 54.0, wide, i.note as f32 * i.line);
    let mut y = p.note.bottom() + 18.0;
    if i.topic == Topic::About {
        let logo = Rect::new(left, y, wide, 72.0);
        p.logo = Some(logo);
        y = logo.bottom() + 22.0;
    }
    let first = l.items.len();
    for (head, group) in groups(i) {
        if let Some(head) = head {
            p.heads.push((head, Rect::new(left + 2.0, y, wide - 4.0, HEAD - 6.0)));
            y += HEAD;
        }
        match group {
            Group::Tiles(ids, h) => {
                y = tiles(&mut l, &ids, Rect::new(left, y, wide, h)) - 8.0 + SPACE;
            }
            Group::Rows(rows) => {
                let top = y;
                for (id, h) in rows {
                    let row = Rect::new(left, y, wide, h);
                    p.rows.push((id, row));
                    l.items.push(match id {
                        // Nobody should bring a folder back by accident.
                        Id::Include(_) | Id::Stored => {
                            (id, Rect::new(row.right() - 44.0, y + (h - 32.0) / 2.0, 32.0, 32.0))
                        }
                        _ => (id, row),
                    });
                    if let Id::Choice(choice) = id {
                        let one = if choice == Choice::Face { 56.0 } else { CHIP };
                        choices(&mut l, choice, row, i.faces, one);
                    }
                    y += h;
                }
                p.plates.push(Rect::new(left, top, wide, y - top));
                y += SPACE;
            }
        }
    }
    let all = y - SPACE + 20.0;
    l.settings_room = (all - area.h).max(0.0);
    let down = area.y - i.scroll.clamp(0.0, l.settings_room);
    l.items[first..].iter_mut().for_each(|(_, r)| r.y += down);
    let texts = [&mut p.head, &mut p.note].into_iter().chain(&mut p.logo);
    let heads = p.heads.iter_mut().map(|(_, r)| r).chain(p.rows.iter_mut().map(|(_, r)| r));
    texts.chain(heads).chain(&mut p.plates).for_each(|r| r.y += down);
    l.settings = Some(area);
    l.prefs = Some(p);
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(f32, f32); 5] =
        [(MIN_W, MIN_H), (870.0, 600.0), (1240.0, 700.0), (1600.0, 900.0), (3400.0, 1400.0)];

    fn everything() -> impl Iterator<Item = PrefsInput> {
        SIZES.into_iter().flat_map(|(w, h)| {
            Topic::ALL.map(|topic| PrefsInput {
                w,
                h,
                topic,
                excluded: 3,
                stored: true,
                scan: true,
                ..PrefsInput::default()
            })
        })
    }

    #[test]
    fn everything_can_be_reached() {
        for i in everything() {
            let l = prefs(&i);
            let (area, w) = (l.settings.unwrap(), i.w);
            for (id, r) in &l.items {
                assert!(r.x >= 0.0 && r.right() <= w && r.w > 20.0, "{id:?} at {w}");
                let (x, y) = r.center();
                if !is_setting(*id) {
                    assert_eq!(l.hit(x, y), Some(*id));
                    assert!(r.bottom() <= i.h, "{id:?} at {w}");
                } else if !matches!(id, Id::Choice(_)) {
                    // What is scrolled away does not take clicks.
                    assert_eq!(l.hit(x, y) == Some(*id), area.contains(x, y), "{id:?} at {w}");
                }
            }
            let end = prefs(&PrefsInput { scroll: 9999.0, ..i });
            let low = end.items.iter().filter(|(id, _)| is_setting(*id));
            assert!(low.map(|(_, r)| r.bottom()).fold(0.0, f32::max) < area.bottom());
            if let Some(s) = l.prefs.unwrap().stage {
                assert!(s.x > area.right() && s.right() < w && s.bottom() < i.h, "{s:?}");
                assert!(s.y >= TITLE_H);
            }
        }
        let stage = |w| prefs(&PrefsInput { w, ..PrefsInput::default() }).prefs.unwrap().stage;
        assert!(stage(1240.0).is_some() && stage(900.0).is_none());
    }

    #[test]
    fn choices_fit_into_their_row() {
        for i in everything() {
            let l = prefs(&i);
            for (id, row) in &l.prefs.as_ref().unwrap().rows {
                let Id::Choice(choice) = id else { continue };
                for id in choice.values(0b111111) {
                    let r = l.rect(id).unwrap();
                    assert!(r.x > row.x && r.right() < row.right() && r.bottom() < row.bottom());
                }
            }
        }
    }
}
