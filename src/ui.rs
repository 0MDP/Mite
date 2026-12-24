//! Window layout and hit testing. Pure code: no Win32, no drawing.

use crate::gallery::PAD;
use crate::settings::{Backdrop, Bars};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    /// What both cover; without any size if there is no such part.
    pub fn meet(&self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        Self::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }
    pub fn inset(&self, d: f32) -> Self {
        self.inset_xy(d, d)
    }
    pub fn inset_xy(&self, dx: f32, dy: f32) -> Self {
        Self::new(
            self.x + dx,
            self.y + dy,
            (self.w - 2.0 * dx).max(0.0),
            (self.h - 2.0 * dy).max(0.0),
        )
    }
}

/// Everything that reacts to the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    Edit,
    Rotate,
    Delete,
    Print,
    Share,
    More,
    OpenWith,
    Minimize,
    Maximize,
    Close,
    Gallery,
    Filmstrip,
    Slideshow,
    Info,
    Ocr,
    Fit,
    ZoomLabel,
    ZoomOut,
    Slider,
    ZoomIn,
    Fullscreen,
    Prev,
    Next,
    OpenFile,
    /// Leads from a gallery to the one with every picture.
    Home,
    /// To the folder above.
    Up,
    /// Whether a gallery includes the folders inside.
    Subfolders,
    Search,
    SearchClear,
    Formats,
    Sort,
    Group,
    Look,
    Timeline,
    /// The bar with all buttons that floats on the picture.
    Tray,
    /// Puts that bar away, or brings it back.
    TrayToggle,
    VideoBar,
    Play,
    Seek,
    Mute,
    Volume,
    /// The path of a gallery, beside its parts: turns into a field.
    Path,
    /// One of the folders on the way to the one that is shown.
    Crumb(u8),
    GalleryBar,
    PanelClose,
    PanelCopy,
    Backdrop(Backdrop),
    /// What the mouse wheel does.
    Wheel,
    /// Shadows and light behind the pictures.
    Shades,
    /// Whether the corners of the picture are round.
    Rounded,
    /// Where the buttons around a picture are.
    Bars(Bars),
    /// Where the icons come from.
    Credit,
    Canvas,
    Film,
    FilmBar,
    FilmPrev,
    FilmNext,
    Panel,
}

pub const TITLE_H: f32 = 48.0;
/// Includes the line on top of it.
pub const STATUS_H: f32 = 49.0;
pub const FILM_H: f32 = 76.0;
/// Room for the scroll bar below the pictures of the filmstrip.
pub const FILM_BAR_H: f32 = 12.0;
pub const PANEL_W: f32 = 308.0;
/// Minimize, maximize and close are squares of this size, clear of the edge.
pub const CAPTION: f32 = 32.0;
pub const GAP: f32 = 8.0;
pub const MIN_W: f32 = 580.0;
pub const MIN_H: f32 = 420.0;
const BTN_W: f32 = 36.0;
const BTN_H: f32 = 32.0;
/// Buttons that belong together lie on a common plate, this far from its edge.
const PLATE: f32 = 2.0;
const PLATE_H: f32 = BTN_H + 2.0 * PLATE;
/// Between two plates.
const APART: f32 = 8.0;
const ZOOM_W: f32 = 66.0;
const FILM_BTN: f32 = 36.0;
/// Heading and buttons above the pictures of a gallery.
pub const HEADER_H: f32 = 80.0;
const HEADER_BTN: f32 = 52.0;
const SEARCH_W: f32 = 176.0;
/// Width of the timeline at the left edge.
const RAIL_W: f32 = 74.0;
/// Room for the time on either side of the bar below a video.
pub const TIME_W: f32 = 58.0;

#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub w: f32,
    pub h: f32,
    pub has_image: bool,
    /// Pictures in the folder.
    pub count: usize,
    pub filmstrip: bool,
    pub panel: bool,
    /// The panel shows the settings.
    pub settings: bool,
    /// How far the settings are scrolled.
    pub settings_scroll: f32,
    pub fullscreen: bool,
    /// The buttons float on the picture, or are put away.
    pub floating: bool,
    pub tray_hidden: bool,
    /// Shows a gallery instead of a picture.
    pub gallery: bool,
    /// The gallery is ordered by time.
    pub timeline: bool,
    /// Width of the "With subfolders" switch with its label, if there is one.
    pub subfolders_w: Option<f32>,
    /// Something is, or is about to be, searched for.
    pub searching: bool,
    pub search_text: bool,
    /// What is shown is a video, and whether it can be controlled already.
    pub video: bool,
    pub player: bool,
    /// Offers to open a file, because there is nothing else to click on.
    pub empty: bool,
    /// Width of the "Edit" button with its label.
    pub edit_w: f32,
    pub open_file_w: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub items: Vec<(Id, Rect)>,
    pub canvas: Rect,
    pub film: Option<Rect>,
    /// Scroll bar of the filmstrip, if not everything fits.
    pub film_bar: Option<Rect>,
    pub panel: Option<Rect>,
    pub title: Rect,
    /// Field with the path of a gallery.
    pub path: Rect,
    /// Parts of the path there was no room for; the last of them is a "…".
    pub hidden_crumbs: usize,
    pub header: Rect,
    pub timeline: Option<Rect>,
    pub status: Rect,
    /// Plates below groups of buttons, and the lines that divide these.
    pub islands: Vec<Rect>,
    pub lines: Vec<Rect>,
    /// The bar that floats on the picture; it has lines of its own.
    pub tray: Option<Rect>,
    pub tray_lines: Vec<Rect>,
    /// The part of the panel the settings scroll in, and how far they can.
    pub settings: Option<Rect>,
    pub settings_room: f32,
    /// Too narrow for button labels.
    pub compact: bool,
    /// The same for the buttons above a gallery, and for its search field.
    pub header_compact: bool,
    pub search_compact: bool,
}

impl Layout {
    pub fn rect(&self, id: Id) -> Option<Rect> {
        self.items.iter().find(|(i, _)| *i == id).map(|(_, r)| *r)
    }

    /// A button together with the plate it lies on.
    pub fn plate(&self, id: Id) -> Option<Rect> {
        let r = self.rect(id)?;
        let (x, y) = r.center();
        let holds = |p: &&Rect| p.contains(x, y);
        Some(self.islands.iter().chain(&self.tray).find(holds).copied().unwrap_or(r))
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Id> {
        let hidden = self.settings.is_some_and(|area| !area.contains(x, y));
        let there = |(id, r): &&(Id, Rect)| r.contains(x, y) && !(hidden && is_setting(*id));
        self.items.iter().rev().find(there).map(|(i, _)| *i)
    }

    /// Puts parts next to each other, on a plate that begins at `x` and `y`.
    /// Returns the plate and the lines on it.
    fn place(&mut self, x: f32, y: f32, parts: &[Part]) -> (Rect, Vec<Rect>) {
        let plate = Rect::new(x, y, width_of(parts), PLATE_H);
        let (mut x, mut lines) = (x + PLATE, Vec::new());
        for part in parts {
            match *part {
                Part::Button(id, w) => {
                    self.items.push((id, Rect::new(x, y + PLATE, w, BTN_H)));
                    x += w + PLATE;
                }
                Part::Line => {
                    lines.push(Rect::new(x + LINE_W / 2.0 - PLATE, y + 10.0, 1.0, PLATE_H - 20.0));
                    x += LINE_W - PLATE;
                }
            }
        }
        (plate, lines)
    }

    /// The same as a plate of its own.
    fn island(&mut self, x: f32, y: f32, parts: &[Part]) -> Rect {
        let (plate, lines) = self.place(x, y, parts);
        self.islands.push(plate);
        self.lines.extend(lines);
        plate
    }
}

/// What a plate is made of.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Button(Id, f32),
    Line,
}

/// Room for a line between two buttons, with what is on either side of it.
const LINE_W: f32 = 11.0;

fn width_of(parts: &[Part]) -> f32 {
    let one = |p: &Part| match p {
        Part::Button(_, w) => w + PLATE,
        Part::Line => LINE_W - PLATE,
    };
    PLATE + parts.iter().map(one).sum::<f32>()
}

fn is_setting(id: Id) -> bool {
    matches!(id, Id::Backdrop(_) | Id::Bars(_) | Id::Wheel | Id::Shades | Id::Rounded | Id::Credit)
}

pub fn layout(i: &Input) -> Layout {
    let mut l = Layout::default();
    let several = i.count > 1;
    if i.fullscreen {
        l.canvas = Rect::new(0.0, 0.0, i.w, i.h);
        l.items.push((Id::Canvas, l.canvas));
        if i.has_image {
            side_buttons(&mut l, several);
            let y = i.h - 64.0;
            l.items.push((Id::Slideshow, Rect::new(i.w / 2.0 - 42.0, y, 40.0, 40.0)));
            l.items.push((Id::Fullscreen, Rect::new(i.w / 2.0 + 2.0, y, 40.0, 40.0)));
            if i.player {
                let bar = video_place(l.canvas, y - 13.0);
                video_bar(&mut l, bar);
            }
        }
        return l;
    }

    // Title bar: actions, name, "open with", caption buttons.
    use Part::{Button, Line};
    let button = |id| Button(id, BTN_W);
    let floating = i.floating && i.has_image;
    l.compact = i.w < 860.0;
    let top = (TITLE_H - PLATE_H) / 2.0;
    let mut x = GAP;
    if i.gallery {
        x = l.island(x, top, &[button(Id::Home), button(Id::Up)]).right() + APART;
    }
    if i.has_image {
        x = l.island(x, top, &[button(Id::Gallery)]).right() + APART;
    }
    if i.has_image && !floating {
        let edit = Button(Id::Edit, if l.compact { BTN_W } else { i.edit_w });
        let mut parts = vec![edit, Line, button(Id::Rotate), button(Id::Delete)];
        if !i.video {
            parts.push(button(Id::Print));
        }
        parts.extend([button(Id::Share), Line, button(Id::More)]);
        x = l.island(x, top, &parts).right() + APART;
    } else if !i.has_image && !i.gallery {
        x = l.island(x, top, &[button(Id::More)]).right() + APART;
    }
    let caption = [Id::Minimize, Id::Maximize, Id::Close].map(|id| Button(id, CAPTION));
    let mut right = l.island(i.w - GAP - width_of(&caption), top, &caption).x;
    let alone = match (i.gallery, i.has_image && !floating) {
        (true, _) => Some(Id::More),
        (_, true) => Some(Id::OpenWith),
        _ => None,
    };
    if let Some(id) = alone {
        let parts = [button(id)];
        right = l.island(right - APART - width_of(&parts), top, &parts).x;
    }
    // Centred in the window while there is room, otherwise in the gap that is left.
    let (gap_l, gap_r) = (x, right - APART);
    let half = (i.w / 2.0 - gap_l).min(gap_r - i.w / 2.0);
    l.title = if half > 110.0 && !i.gallery && !floating {
        Rect::new(i.w / 2.0 - half, top, half * 2.0, PLATE_H)
    } else {
        Rect::new(gap_l, top, (gap_r - gap_l).max(0.0), PLATE_H)
    };
    if floating {
        // Format and size have no other place then.
        let w = if l.title.w > 420.0 { 240.0 } else { 0.0 };
        l.status = Rect::new(gap_r - w, top, (w - 6.0).max(0.0), PLATE_H);
        l.title.w -= w + if w > 0.0 { APART } else { 0.0 };
        // A long name ends in the middle of the window.
        l.title.w = l.title.w.min(i.w / 2.0 - gap_l);
    }

    if i.gallery {
        // Up to the middle of the window.
        let w = (i.w / 2.0 - gap_l).max(160.0).min(l.title.w);
        l.path = Rect::new(gap_l, top, w, PLATE_H);
        l.items.push((Id::Path, l.path));
    }

    // Status bar.
    if i.has_image && !floating {
        let y = i.h - STATUS_H + 1.0 + (STATUS_H - 1.0 - PLATE_H) / 2.0;
        let left = l.island(GAP, y, &[button(Id::Filmstrip), button(Id::Slideshow)]);

        let mut zoom = vec![button(Id::Fit), Button(Id::ZoomLabel, ZOOM_W), Line];
        zoom.push(button(Id::ZoomOut));
        if i.w >= 860.0 {
            zoom.push(Button(Id::Slider, 130.0));
        }
        zoom.extend([button(Id::ZoomIn), Line, button(Id::Fullscreen)]);
        let zoom = l.island(i.w - GAP - width_of(&zoom), y, &zoom);

        let mut about = vec![button(Id::Info)];
        if !i.video {
            about.push(button(Id::Ocr));
        }
        let w = width_of(&about);
        // In the middle, unless the window is too narrow for that.
        let about = l.island((i.w / 2.0 - w / 2.0).min(zoom.x - APART - w), y, &about);
        let x = left.right() + 10.0;
        l.status = Rect::new(x, y, (about.x - 10.0 - x).max(0.0), PLATE_H);
    }

    // Content cards between the two bars.
    let bottom = i.h - GAP - if i.gallery || floating { 0.0 } else { STATUS_H };
    // As far from the plates above as from what is below.
    let start = if i.gallery { TITLE_H } else { (TITLE_H + PLATE_H) / 2.0 + GAP };
    let mut content = Rect::new(GAP, start, i.w - 2.0 * GAP, bottom - start);
    if i.panel {
        let w = PANEL_W.min(i.w * 0.45);
        let p = Rect::new(content.right() - w, content.y, w, content.h);
        content.w -= w + GAP;
        l.panel = Some(p);
        l.items.push((Id::Panel, p));
        l.items.push((Id::PanelClose, Rect::new(p.right() - 40.0, p.y + 8.0, 32.0, 32.0)));
        if i.settings {
            settings(&mut l, p, i.settings_scroll);
        } else {
            l.items.push((Id::PanelCopy, Rect::new(p.right() - 74.0, p.y + 8.0, 32.0, 32.0)));
        }
    }
    if i.has_image && i.filmstrip {
        let scrolls = film_length(i.count) > content.w - 2.0 * GAP;
        let h = if scrolls { FILM_H + FILM_BAR_H } else { FILM_H };
        content.h -= h + GAP;
        let f = Rect::new(content.x, content.bottom() + GAP, content.w, h);
        l.film = Some(f);
        l.items.push((Id::Film, f));
        if scrolls {
            let bar = Rect::new(f.x + GAP, f.y + FILM_H - 4.0, f.w - 2.0 * GAP, FILM_BAR_H + 2.0);
            l.film_bar = Some(bar);
            l.items.push((Id::FilmBar, bar));
            let y = f.y + (FILM_H - FILM_BTN) / 2.0;
            l.items.push((Id::FilmPrev, Rect::new(f.x + 12.0, y, FILM_BTN, FILM_BTN)));
            let x = f.right() - 12.0 - FILM_BTN;
            l.items.push((Id::FilmNext, Rect::new(x, y, FILM_BTN, FILM_BTN)));
        }
    }
    if i.gallery {
        // Pictures scroll on to the very edge of the window.
        content.h = i.h - content.y;
        if i.timeline && content.w > 420.0 {
            let rail = Rect::new(0.0, content.y, RAIL_W, content.h);
            l.timeline = Some(rail);
            l.items.push((Id::Timeline, rail));
            content.w -= RAIL_W - content.x;
            content.x = RAIL_W;
        }
        header(&mut l, i, Rect::new(content.x + PAD, content.y, content.w - 2.0 * PAD, HEADER_H));
        content.y += HEADER_H;
        content.h -= HEADER_H;
    }
    l.canvas = content;
    l.items.push((Id::Canvas, content));
    if i.has_image {
        side_buttons(&mut l, several);
        let bottom = l.canvas.bottom() - 12.0;
        if floating {
            tray(&mut l, i, bottom);
        } else if i.player {
            let bar = video_place(l.canvas, bottom);
            video_bar(&mut l, bar);
        }
    } else if i.empty {
        let (cx, cy) = content.center();
        let w = i.open_file_w;
        l.items.push((Id::OpenFile, Rect::new(cx - w / 2.0, cy + 34.0, w, 36.0)));
    }
    l
}

/// Everything that can be set, one below the other. Moves up by `scroll`.
fn settings(l: &mut Layout, panel: Rect, scroll: f32) {
    const TALL: f32 = 56.0;
    const LOW: f32 = 50.0;
    const SPACE: f32 = 6.0;
    let area = Rect::new(panel.x, panel.y + 46.0, panel.w, panel.h - 47.0);
    let mut y = SETTINGS_HEAD;
    let mut rows = Vec::new();
    let mut row = |id, h: f32| {
        rows.push((id, y, h));
        y += h + SPACE;
    };
    Backdrop::ALL.into_iter().for_each(|b| row(Id::Backdrop(b), TALL));
    y += SETTINGS_HEAD;
    let mut row = |id, h: f32| {
        rows.push((id, y, h));
        y += h + SPACE;
    };
    Bars::ALL.into_iter().for_each(|b| row(Id::Bars(b), TALL));
    y += SPACE;
    for id in [Id::Wheel, Id::Shades, Id::Rounded] {
        rows.push((id, y, LOW));
        y += LOW + SPACE;
    }
    // The last line stays at the bottom if there is more room than needed.
    let all = y + 30.0;
    l.settings_room = (all - area.h).max(0.0);
    let top = area.y - scroll.clamp(0.0, l.settings_room);
    for (id, y, h) in rows {
        l.items.push((id, Rect::new(panel.x + 14.0, top + y, panel.w - 28.0, h)));
    }
    let y = top + all.max(area.h) - 30.0;
    l.items.push((Id::Credit, Rect::new(panel.right() - 144.0, y, 130.0, 24.0)));
    l.settings = Some(area);
}

/// Height of a heading in the settings.
pub const SETTINGS_HEAD: f32 = 28.0;

/// All buttons on one bar on the picture, ending at `bottom`. What there is no
/// room for can be found in the menu. The controls of a video are on the same
/// bar, above the buttons, and are put away together with them.
fn tray(l: &mut Layout, i: &Input, bottom: f32) {
    use Part::{Button, Line};
    let button = |id| Button(id, BTN_W);
    let c = l.canvas;
    if i.tray_hidden {
        // Only a handle is left.
        let bar = Rect::new(c.center().0 - 28.0, bottom - 20.0, 56.0, 20.0);
        l.items.push((Id::TrayToggle, bar));
        l.tray = Some(bar);
        return;
    }
    let mut groups = [
        vec![button(Id::Edit), button(Id::Rotate), button(Id::Delete), button(Id::Share)],
        vec![button(Id::ZoomOut), Button(Id::ZoomLabel, ZOOM_W), button(Id::ZoomIn)],
        vec![button(Id::Fullscreen), button(Id::More), Button(Id::TrayToggle, 26.0)],
    ];
    l.compact = true;
    let room = c.w - 16.0;
    let parts = |groups: &[Vec<Part>]| groups.join(&Line);
    for id in [Id::ZoomOut, Id::ZoomIn, Id::Share, Id::Rotate] {
        if width_of(&parts(&groups)) > room {
            groups.iter_mut().for_each(|g| g.retain(|p| *p != button(id)));
        }
    }
    let parts = parts(&groups);
    // The plate has a wider edge here.
    let w = width_of(&parts);
    let (x, y) = (c.center().0 - w / 2.0, bottom - PLATE_H - TRAY_EDGE);
    let mut bar = Rect::new(x, y, w, PLATE_H);
    if i.player {
        // Room to go to a certain moment.
        let wide = w.max(TRAY_VIDEO_W.min(room));
        bar = Rect::new(c.center().0 - wide / 2.0, y - TRAY_VIDEO_H, wide, PLATE_H + TRAY_VIDEO_H);
    }
    l.items.push((Id::Tray, bar.inset(-TRAY_EDGE)));
    l.tray_lines = l.place(x, y, &parts).1;
    if i.player {
        video_bar(l, Rect { h: TRAY_VIDEO_H, ..bar });
    }
    l.tray = Some(bar.inset(-TRAY_EDGE));
}

/// The part of the floating bar that controls a video.
const TRAY_VIDEO_W: f32 = 520.0;
const TRAY_VIDEO_H: f32 = 38.0;

const TRAY_EDGE: f32 = 3.0;

/// Heading of a gallery, and to its right, from the right: the search field,
/// four menus, and the switch for subfolders.
fn header(l: &mut Layout, i: &Input, head: Rect) {
    const H: f32 = PLATE_H;
    let tight = head.w < 430.0;
    let button = if tight { BTN_H } else { HEADER_BTN };
    let menus = [Id::Formats, Id::Sort, Id::Group, Id::Look].map(|id| Part::Button(id, button));
    let menus_w = width_of(&menus) + APART;
    let small = if i.subfolders_w.is_some() { H + APART } else { 0.0 };
    // The heading keeps some room, unless something is being searched for.
    let rest = head.w - menus_w - small;
    let search = if rest - SEARCH_W > 170.0 {
        SEARCH_W
    } else if i.searching {
        SEARCH_W.min(rest - 4.0).max(H)
    } else {
        H
    };
    l.search_compact = search < 60.0;
    let y = head.y + (HEADER_H - H) / 2.0;
    let mut x = head.right() - search;
    l.items.push((Id::Search, Rect::new(x, y, search, H)));
    if i.search_text && !l.search_compact {
        l.items.push((Id::SearchClear, Rect::new(head.right() - 31.0, y + 5.0, 26.0, 26.0)));
    }
    x -= menus_w;
    l.island(x, y, &menus);
    l.header_compact = tight;
    if let Some(wide) = i.subfolders_w {
        let room = x - APART - head.x;
        let w = if room - wide > 170.0 { wide } else { H };
        x -= w + APART;
        l.items.push((Id::Subfolders, Rect::new(x, y, w, H)));
    }
    l.header = Rect { w: (x - 12.0 - head.x).max(0.0), ..head };
}

/// How close to the left or right edge the pointer has to be for the button
/// there to appear.
pub fn side_zone(canvas: Rect) -> f32 {
    (canvas.w * 0.08).clamp(76.0, 130.0)
}

fn side_buttons(l: &mut Layout, several: bool) {
    if several {
        let c = l.canvas;
        let y = c.y + c.h / 2.0 - 22.0;
        l.items.push((Id::Prev, Rect::new(c.x + 12.0, y, 44.0, 44.0)));
        l.items.push((Id::Next, Rect::new(c.right() - 56.0, y, 44.0, 44.0)));
    }
}

/// Where the controls of a video are if they have a bar of their own, which
/// ends at `bottom`.
fn video_place(canvas: Rect, bottom: f32) -> Rect {
    const H: f32 = 48.0;
    let w = (canvas.w - 32.0).min(680.0);
    Rect::new(canvas.center().0 - w / 2.0, bottom - H, w, H)
}

fn video_bar(l: &mut Layout, bar: Rect) {
    const BTN: f32 = 36.0;
    let w = bar.w;
    l.items.push((Id::VideoBar, bar));
    let part = |x: f32, w: f32| Rect::new(x, bar.y + (bar.h - BTN) / 2.0, w, BTN);
    l.items.push((Id::Play, part(bar.x + 6.0, BTN)));
    let mut right = bar.right() - 6.0;
    if w >= 440.0 {
        right -= 92.0;
        l.items.push((Id::Volume, part(right, 92.0)));
    }
    right -= BTN;
    l.items.push((Id::Mute, part(right, BTN)));
    let left = bar.x + 6.0 + BTN + TIME_W;
    l.items.push((Id::Seek, part(left, (right - TIME_W - left).max(20.0))));
}

/// Space for the separator between two parts of the path.
pub const CRUMB_GAP: f32 = 14.0;
/// Room at the end of the path for the arrow that hints at a list.
pub const PATH_ARROW: f32 = 30.0;
/// Width of the "…" for the parts that are left out.
const CRUMB_MORE: f32 = 26.0;

/// Puts the parts of the path next to each other. If there is not enough room,
/// the first ones are left out, except for a "…" that leads to the last of them.
pub fn place_crumbs(l: &mut Layout, widths: &[f32]) {
    let area = Rect { x: l.path.x + 4.0, w: l.path.w - 4.0 - PATH_ARROW, ..l.path };
    let gaps = widths.len().saturating_sub(1) as f32 * CRUMB_GAP;
    let mut first = 0;
    if widths.iter().sum::<f32>() + gaps > area.w {
        let mut room = area.w - CRUMB_MORE;
        first = widths.len();
        while first > 0 {
            room -= widths[first - 1] + CRUMB_GAP;
            if room < 0.0 && first < widths.len() {
                break;
            }
            first -= 1;
        }
    }
    l.hidden_crumbs = first;
    let (mut x, r) = (area.x, l.path);
    if first > 0 {
        l.items.push((Id::Crumb(first as u8 - 1), Rect::new(x, r.y, CRUMB_MORE, r.h)));
        x += CRUMB_MORE + CRUMB_GAP;
    }
    for (n, w) in widths.iter().enumerate().skip(first) {
        let w = w.min(area.right() - x);
        l.items.push((Id::Crumb(n as u8), Rect::new(x, r.y, w, r.h)));
        x += w + CRUMB_GAP;
    }
}

/// Filmstrip cell geometry: the horizontal position of cell `n` relative to
/// the start of the strip's content.
pub const CELL_W: f32 = 72.0;
pub const CELL_GAP: f32 = 6.0;

pub fn film_offset(index: usize) -> f32 {
    index as f32 * (CELL_W + CELL_GAP)
}

/// Width of all cells together.
fn film_length(count: usize) -> f32 {
    (film_offset(count) - CELL_GAP).max(0.0)
}

/// Scroll position that centres `index`, within the ends of the strip.
pub fn film_center_scroll(film: Rect, count: usize, index: usize) -> f32 {
    film_clamp(film, count, film_offset(index) + CELL_W / 2.0 - film.w / 2.0)
}

pub fn film_clamp(film: Rect, count: usize, scroll: f32) -> f32 {
    let room = film_length(count) - (film.w - 2.0 * GAP);
    if room <= 0.0 {
        // Few pictures: centre the whole strip.
        return room / 2.0;
    }
    scroll.clamp(0.0, room)
}

/// How far the strip can still be scrolled to either side.
pub fn film_room(film: Rect, count: usize, scroll: f32) -> (f32, f32) {
    let room = film_length(count) - (film.w - 2.0 * GAP);
    if room <= 0.0 { (0.0, 0.0) } else { (scroll.max(0.0), (room - scroll).max(0.0)) }
}

/// The part of the scroll bar that stands for the visible cells.
pub fn film_thumb(bar: Rect, count: usize, scroll: f32) -> Rect {
    let total = film_length(count).max(bar.w);
    let w = (bar.w * bar.w / total).max(40.0);
    let room = (total - bar.w).max(1.0);
    Rect::new(bar.x + (bar.w - w) * (scroll / room).clamp(0.0, 1.0), bar.y, w, bar.h)
}

/// Scroll position that puts the left end of the thumb at `x`.
pub fn film_scroll_at(bar: Rect, count: usize, x: f32) -> f32 {
    let thumb = film_thumb(bar, count, 0.0);
    let t = (x - bar.x) / (bar.w - thumb.w).max(1.0);
    t.clamp(0.0, 1.0) * (film_length(count) - bar.w).max(0.0)
}

pub fn film_cell(film: Rect, scroll: f32, index: usize) -> Rect {
    Rect::new(film.x + GAP + film_offset(index) - scroll, film.y + GAP, CELL_W, FILM_H - 2.0 * GAP)
}

/// The cells that are at least partly visible.
pub fn film_visible(film: Rect, count: usize, scroll: f32) -> std::ops::Range<usize> {
    let step = CELL_W + CELL_GAP;
    let first = ((scroll - GAP) / step).floor().max(0.0) as usize;
    let last = ((scroll + film.w) / step).ceil().max(0.0) as usize;
    first.min(count)..last.min(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(w: f32, h: f32) -> Input {
        Input {
            w,
            h,
            has_image: true,
            count: 40,
            filmstrip: true,
            panel: true,
            settings: false,
            settings_scroll: 0.0,
            fullscreen: false,
            floating: false,
            tray_hidden: false,
            gallery: false,
            timeline: false,
            subfolders_w: None,
            searching: false,
            search_text: false,
            video: false,
            player: false,
            empty: false,
            edit_w: 110.0,
            open_file_w: 160.0,
        }
    }

    fn overlaps(a: Rect, b: Rect) -> bool {
        a.x < b.right() - 0.01
            && b.x < a.right() - 0.01
            && a.y < b.bottom() - 0.01
            && b.y < a.bottom() - 0.01
    }

    #[test]
    fn bar_buttons_never_overlap() {
        for w in [MIN_W, 700.0, 859.0, 860.0, 1000.0, 1920.0, 3840.0] {
            let l = layout(&input(w, 700.0));
            let bars: Vec<_> = l
                .items
                .iter()
                .filter(|(_, r)| r.bottom() <= TITLE_H || r.y >= 700.0 - STATUS_H)
                .collect();
            for (n, a) in bars.iter().enumerate() {
                assert!(a.1.x >= 0.0 && a.1.right() <= w + 0.01, "{:?} leaves {w}", a.0);
                for b in &bars[n + 1..] {
                    assert!(!overlaps(a.1, b.1), "{:?} overlaps {:?} at {w}", a.0, b.0);
                }
            }
        }
    }

    #[test]
    fn title_text_stays_clear_of_buttons() {
        for w in [MIN_W, 700.0, 900.0, 1600.0] {
            let l = layout(&input(w, 700.0));
            for (id, r) in &l.items {
                if r.bottom() <= TITLE_H {
                    assert!(!overlaps(*r, l.title), "{id:?} covers the title at {w}");
                }
            }
        }
    }

    #[test]
    fn buttons_win_over_the_canvas() {
        let l = layout(&input(1200.0, 800.0));
        let (x, y) = l.rect(Id::Next).unwrap().center();
        assert_eq!(l.hit(x, y), Some(Id::Next));
        let (x, y) = l.rect(Id::PanelClose).unwrap().center();
        assert_eq!(l.hit(x, y), Some(Id::PanelClose));
        let (x, y) = l.rect(Id::FilmNext).unwrap().center();
        assert_eq!(l.hit(x, y), Some(Id::FilmNext));
    }

    #[test]
    fn bottom_buttons_are_centred_below_the_line() {
        let h = 700.0;
        let l = layout(&input(1200.0, h));
        for id in [Id::Filmstrip, Id::Slideshow, Id::Info, Id::ZoomIn, Id::Fullscreen] {
            let r = l.rect(id).unwrap();
            assert_eq!(r.y - (h - STATUS_H + 1.0), h - r.bottom(), "{id:?}");
        }
        assert!(l.film.unwrap().bottom() < h - STATUS_H);
    }

    #[test]
    fn gallery_parts_stay_apart() {
        for w in [MIN_W, 900.0, 2000.0] {
            for panel in [false, true] {
                let i = input(w, 700.0);
                let i = Input { gallery: true, timeline: true, has_image: false, panel, ..i };
                for searching in [false, true] {
                    let l = layout(&Input { searching, subfolders_w: Some(150.0), ..i });
                    for (n, a) in l.items.iter().enumerate().filter(|(_, i)| i.0 != Id::Panel) {
                        assert!(a.1.x >= 0.0 && a.1.right() <= w, "{:?} leaves {w}", a.0);
                        for b in l.items[n + 1..].iter().filter(|i| i.0 != Id::Panel) {
                            assert!(!overlaps(a.1, b.1), "{:?} and {:?} at {w}", a.0, b.0);
                        }
                    }
                    assert!(l.canvas.w > 200.0 && l.canvas.bottom() == 700.0);
                }
            }
        }
    }

    #[test]
    fn settings_can_all_be_reached() {
        for h in [MIN_H, 600.0, 900.0] {
            let i = Input { settings: true, ..input(1000.0, h) };
            let l = layout(&i);
            let area = l.settings.unwrap();
            assert_eq!(l.settings_room == 0.0, h == 900.0);
            // What is scrolled away does not take clicks.
            for (id, r) in l.items.iter().filter(|(id, _)| is_setting(*id)) {
                let (x, y) = r.center();
                assert_eq!(l.hit(x, y) == Some(*id), area.contains(x, y), "{id:?} in {h}");
            }
            let end = layout(&Input { settings_scroll: 9999.0, ..i });
            let last = end.rect(Id::Credit).unwrap();
            assert!(end.rect(Id::Rounded).unwrap().bottom() < last.y);
            assert!(last.bottom() < end.panel.unwrap().bottom() - 2.0, "{last:?} in {h}");
        }
    }

    #[test]
    fn plates_hold_their_buttons() {
        for floating in [false, true] {
            for w in [MIN_W, 860.0, 1500.0] {
                let l = layout(&Input { floating, panel: false, ..input(w, 700.0) });
                for (n, a) in l.islands.iter().enumerate() {
                    assert!(a.x >= GAP - 0.01 && a.right() <= w - GAP + 0.01);
                    assert!(!overlaps(*a, l.title) && !overlaps(*a, l.status), "{a:?} at {w}");
                    assert!(l.islands[n + 1..].iter().all(|b| !overlaps(*a, *b)), "{a:?} at {w}");
                }
                assert!(!overlaps(l.title, l.status));
                assert_eq!(l.tray.is_some(), floating);
            }
        }
    }

    #[test]
    fn picture_is_as_far_from_the_top_as_from_the_bottom() {
        for (floating, filmstrip) in [(false, false), (false, true), (true, false), (true, true)] {
            let l = layout(&Input { floating, filmstrip, ..input(1200.0, 700.0) });
            let end = if floating { 700.0 } else { 700.0 - STATUS_H };
            let below = l.film.map_or(end, |f| f.y) - l.canvas.bottom();
            assert_eq!(l.canvas.y - l.islands[0].bottom(), below);
        }
    }

    #[test]
    fn floating_bar_can_be_put_away() {
        let l = layout(&Input { floating: true, tray_hidden: true, ..input(1200.0, 700.0) });
        let (x, y) = l.tray.unwrap().center();
        assert_eq!(l.hit(x, y), Some(Id::TrayToggle));
        assert!(l.rect(Id::More).is_none() && l.tray.unwrap().bottom() < l.canvas.bottom());
        // It takes the controls of a video with it.
        let i = Input { floating: true, tray_hidden: true, player: true, ..input(1200.0, 700.0) };
        assert!(layout(&i).rect(Id::VideoBar).is_none());
    }

    #[test]
    fn floating_bar_fits_on_the_picture() {
        for (w, h) in [(MIN_W, MIN_H), (900.0, 700.0), (2000.0, 900.0)] {
            for panel in [false, true] {
                let i = Input { floating: true, video: true, player: true, panel, ..input(w, h) };
                let l = layout(&i);
                let (bar, video) = (l.tray.unwrap(), l.rect(Id::VideoBar).unwrap());
                assert!(bar.x >= l.canvas.x && bar.right() <= l.canvas.right(), "{bar:?} at {w}");
                assert!(bar.y > l.canvas.y && video.y > bar.y && video.w <= bar.w);
                let play = l.rect(Id::Play).unwrap();
                assert!(play.bottom() <= l.rect(Id::Edit).unwrap().y + 1.0);
                assert_eq!(l.hit(play.center().0, play.center().1), Some(Id::Play));
                assert!(l.title.right() <= w / 2.0 + 0.01);
                for id in [Id::Edit, Id::Delete, Id::ZoomLabel, Id::Fullscreen, Id::More] {
                    let r = l.rect(id).unwrap();
                    assert!(r.x > bar.x && r.right() < bar.right(), "{id:?} at {w}");
                    let (x, y) = r.center();
                    assert_eq!(l.hit(x, y), Some(id));
                }
                assert!(l.rect(Id::Info).is_none() && l.rect(Id::OpenWith).is_none());
            }
        }
    }

    #[test]
    fn video_controls_fit() {
        for (w, fullscreen) in [(MIN_W, false), (1400.0, false), (1400.0, true)] {
            let l = layout(&Input { video: true, player: true, fullscreen, ..input(w, 700.0) });
            let bar = l.rect(Id::VideoBar).unwrap();
            let parts = [Id::Play, Id::Seek, Id::Mute].map(|id| l.rect(id).unwrap());
            assert!(parts.iter().all(|r| r.x >= bar.x && r.right() <= bar.right()));
            assert!(parts.windows(2).all(|p| p[0].right() <= p[1].x));
            let (x, y) = parts[1].center();
            assert_eq!(l.hit(x, y), Some(Id::Seek));
            assert!(l.rect(Id::Print).is_none() && l.rect(Id::Ocr).is_none());
        }
    }

    #[test]
    fn long_paths_lose_their_start() {
        let l = layout(&Input { gallery: true, has_image: false, ..input(1000.0, 500.0) });
        assert!((l.path.right() - 500.0).abs() < 0.1, "as far as the middle");
        let place = |widths: &[f32]| {
            let mut l = l.clone();
            place_crumbs(&mut l, widths);
            l
        };
        assert_eq!(place(&[60.0, 80.0]).hidden_crumbs, 0);
        for widths in [&[150.0; 5][..], &[50.0, 900.0], &[900.0], &[180.0, 180.0, 30.0]] {
            let l = place(widths);
            let last = l.rect(Id::Crumb(widths.len() as u8 - 1)).unwrap();
            assert!(last.w > 25.0 && last.right() <= l.path.right(), "{widths:?}: {last:?}");
            let more = l.hidden_crumbs.checked_sub(1).map(|n| l.rect(Id::Crumb(n as u8)).unwrap());
            assert!(more.is_none_or(|r| r.w == CRUMB_MORE));
        }
        let l = place(&[150.0; 5]);
        assert_eq!(l.hidden_crumbs, 3);
        assert!(l.rect(Id::Crumb(1)).is_none());
    }

    #[test]
    fn scroll_bar_only_when_needed() {
        let few = layout(&Input { count: 3, panel: false, ..input(1200.0, 800.0) });
        assert!(few.film.is_some() && few.film_bar.is_none());
        assert!(few.rect(Id::FilmNext).is_none());
        assert_eq!(film_room(few.film.unwrap(), 3, -300.0), (0.0, 0.0));
        assert!(layout(&input(1200.0, 800.0)).film_bar.is_some());
    }

    #[test]
    fn scroll_bar_and_position_agree() {
        let l = layout(&input(1200.0, 800.0));
        let (film, bar) = (l.film.unwrap(), l.film_bar.unwrap());
        for count in [40, 5_000] {
            let end = film_clamp(film, count, f32::MAX);
            for scroll in [0.0, end / 3.0, end] {
                let thumb = film_thumb(bar, count, scroll);
                assert!(thumb.x >= bar.x && thumb.right() <= bar.right() + 0.01);
                let back = film_scroll_at(bar, count, thumb.x);
                assert!((back - scroll).abs() < end * 1e-3, "{back} is not {scroll}");
            }
            assert_eq!(film_room(film, count, end).1, 0.0);
        }
    }

    #[test]
    fn filmstrip_only_lists_visible_cells() {
        let film = Rect::new(8.0, 0.0, 800.0, FILM_H);
        let scroll = film_center_scroll(film, 100_000, 50_000);
        let seen = film_visible(film, 100_000, scroll);
        assert!(seen.contains(&50_000));
        assert!(seen.len() < 20);
        assert_eq!(film_visible(film, 0, 0.0).len(), 0);
    }
}
