//! Window layout and hit testing. Pure code: no Win32, no drawing.

use crate::export::Format;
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
    /// Leads to where problems are reported.
    Bug,
    Minimize,
    Maximize,
    Close,
    Gallery,
    Filmstrip,
    Slideshow,
    /// Shows files on other devices.
    Cast,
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
    /// Makes the panel wider or narrower.
    PanelEdge,
    Backdrop(Backdrop),
    /// What the mouse wheel does.
    Wheel,
    /// Shadows and light behind the pictures.
    Shades,
    /// Whether the corners of the picture are round.
    Rounded,
    /// Where the buttons around a picture are.
    Bars(Bars),
    /// Whether videos start at once.
    Autoplay,
    DefaultVolume,
    /// Whether deleting several files has to be confirmed.
    AskDelete,
    /// Brings one of the excluded folders back.
    Include(u8),
    /// Asks for a folder to leave out of the gallery.
    Exclude,
    /// Where the icons come from.
    Credit,
    Canvas,
    Film,
    FilmBar,
    FilmPrev,
    FilmNext,
    /// Makes the filmstrip higher or lower.
    FilmGrip,
    Panel,
    /// The window for saving in another format or size, and what is around it.
    Dialog,
    Around,
    /// The picture in it, and what shows all of it again.
    Preview,
    PreviewFit,
    Format(Format),
    Quality,
    /// Width (0) or height (1).
    Side(u8),
    Percent(u8),
    KeepExif,
    Save,
    SaveMenu,
    Cancel,
    /// Whether to delete several files, and to ask that again.
    Yes,
    No,
    NotAgain,
}

pub const TITLE_H: f32 = 48.0;
/// Includes the line on top of it.
pub const STATUS_H: f32 = 49.0;
/// Height of the filmstrip, which the user can change.
pub const FILM_H: f32 = 76.0;
pub const FILM_HS: std::ops::RangeInclusive<f32> = 52.0..=180.0;
/// Room for the scroll bar below the pictures of the filmstrip.
pub const FILM_BAR_H: f32 = 12.0;
pub const PANEL_W: f32 = 308.0;
/// The user can change it, except for the settings.
pub const PANEL_WS: std::ops::RangeInclusive<f32> = 250.0..=640.0;
/// Minimize, maximize and close are squares of this size, clear of the edge.
pub const CAPTION: f32 = 32.0;
pub const GAP: f32 = 8.0;
/// From the sides of the window to what is beside them: as far as the plates in
/// the title bar are from the top.
pub const EDGE: f32 = (TITLE_H - PLATE_H) / 2.0;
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
/// Size of the handle on the filmstrip.
const GRIP: (f32, f32) = (28.0, 15.0);
/// From its right end to that of the filmstrip: clear of the round corner.
const GRIP_EDGE: f32 = 11.0;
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
    /// Its height, and the width of everything in it.
    pub film_h: f32,
    pub film_length: f32,
    pub panel: bool,
    pub panel_w: f32,
    /// It holds something that can be copied.
    pub panel_copy: bool,
    /// The panel shows the settings.
    pub settings: bool,
    /// How far the settings are scrolled.
    pub settings_scroll: f32,
    /// Number of folders that are left out of the gallery.
    pub excluded: usize,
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
    /// Of the video, in seconds.
    pub length: f32,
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
    /// Holds the buttons of the panel, with the lines between them.
    pub panel_plate: (Rect, Vec<Rect>),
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
    pub sections: Vec<(Section, Rect)>,
    pub settings_room: f32,
    /// Too narrow for button labels.
    pub compact: bool,
    /// The same for the buttons above a gallery, and for its search field.
    pub header_compact: bool,
    pub search_compact: bool,
    pub dialog: Option<Dialog>,
    /// The card with a question on it.
    pub question: Option<Rect>,
}

/// The window for saving a picture in another format or size.
#[derive(Clone, Copy, Debug)]
pub struct Dialog {
    pub card: Rect,
    pub preview: Rect,
    /// Two lines below the picture.
    pub sizes: Rect,
    /// Where the labels of format, quality and size are.
    pub labels: [Rect; 3],
    pub note: Rect,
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
        if self.dialog.is_some() || self.question.is_some() {
            let there = |(id, r): &&(Id, Rect)| r.contains(x, y) && in_dialog(*id);
            let found = self.items.iter().rev().find(there).map(|(i, _)| *i);
            // The window itself can still be moved and closed.
            return found.or_else(|| match self.hit_below(x, y) {
                caption @ Some(Id::Minimize | Id::Maximize | Id::Close) => caption,
                None if y < TITLE_H => None,
                _ => Some(Id::Around),
            });
        }
        self.hit_below(x, y)
    }

    fn hit_below(&self, x: f32, y: f32) -> Option<Id> {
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

fn in_dialog(id: Id) -> bool {
    matches!(id, Id::Dialog | Id::Format(_) | Id::Quality | Id::Side(_) | Id::Percent(_))
        || matches!(id, Id::KeepExif | Id::Save | Id::SaveMenu | Id::Cancel)
        || matches!(id, Id::Preview | Id::PreviewFit | Id::Yes | Id::No | Id::NotAgain)
}

/// Puts a question in the middle of everything else, with a choice below it.
/// The buttons are as wide as their labels need.
pub fn question(l: &mut Layout, w: f32, h: f32, buttons: [f32; 2]) {
    const PAD: f32 = 20.0;
    let size = (404.0f32.min(w - 32.0), 172.0);
    let card = Rect::new((w - size.0) / 2.0, (h - size.1) / 2.0, size.0, size.1);
    l.items.push((Id::Dialog, card));
    let row = Rect::new(card.x + PAD - 8.0, card.y + 78.0, card.w - 2.0 * PAD + 16.0, 32.0);
    l.items.push((Id::NotAgain, row));
    let (y, [no, yes]) = (card.bottom() - 16.0 - 34.0, buttons);
    let right = card.right() - PAD;
    l.items.push((Id::Yes, Rect::new(right - yes, y, yes, 34.0)));
    l.items.push((Id::No, Rect::new(right - yes - 8.0 - no, y, no, 34.0)));
    l.question = Some(card);
}

/// Puts the window for saving in the middle of everything else.
pub fn dialog(l: &mut Layout, w: f32, h: f32, format: Format, percents: &[u8]) {
    const PAD: f32 = 18.0;
    const COLUMN: f32 = 276.0;
    let size = ((w - 32.0).min(880.0), (h - 32.0).min(540.0));
    let card = Rect::new((w - size.0) / 2.0, (h - size.1) / 2.0, size.0, size.1);
    l.items.push((Id::Dialog, card));
    let top = card.y + 58.0;
    let left = card.w - COLUMN - 3.0 * PAD;
    let sizes = Rect::new(card.x + PAD, card.bottom() - PAD - 36.0, left, 36.0);
    let preview = Rect::new(sizes.x, top, left, sizes.y - top - 10.0);

    l.items.push((Id::Preview, preview));
    let fit = Rect::new(preview.right() - 48.0, preview.bottom() - 40.0, 40.0, 32.0);
    l.items.push((Id::PreviewFit, fit));

    // Spreads a little if there is room.
    let gap = ((card.h - 388.0) / 8.0).clamp(0.0, 14.0) + 8.0;
    let x = card.right() - PAD - COLUMN;
    let mut y = top - 2.0;
    let mut labels = [Rect::default(); 3];
    let mut label = |n: usize, y: &mut f32| {
        labels[n] = Rect::new(x, *y, COLUMN, 16.0);
        *y += 20.0;
    };
    let mut row = |ids: &[Id], y: f32, h: f32, gap: f32| {
        let one = (COLUMN + gap) / ids.len() as f32;
        for (i, id) in ids.iter().enumerate() {
            l.items.push((*id, Rect::new(x + i as f32 * one, y, one - gap, h)));
        }
    };
    label(0, &mut y);
    row(&Format::ALL.map(Id::Format), y, 30.0, 4.0);
    y += 30.0 + gap;
    label(1, &mut y);
    if format == Format::Jpeg {
        row(&[Id::Quality], y, 22.0, 0.0);
    }
    y += 22.0 + gap;
    label(2, &mut y);
    row(&[Id::Side(0), Id::Side(1)], y, 32.0, 24.0);
    y += 38.0;
    let percents: Vec<Id> = percents.iter().map(|p| Id::Percent(*p)).collect();
    row(&percents, y, 26.0, 4.0);
    y += 26.0 + gap + 2.0;
    row(&[Id::KeepExif], y, 48.0, 0.0);

    let y = card.bottom() - PAD - 34.0;
    let (cancel, arrow) = (92.0, 34.0);
    let save = COLUMN - cancel - 8.0 - arrow - 1.0;
    l.items.push((Id::Cancel, Rect::new(x, y, cancel, 34.0)));
    l.items.push((Id::Save, Rect::new(x + cancel + 8.0, y, save, 34.0)));
    l.items.push((Id::SaveMenu, Rect::new(x + COLUMN - arrow, y, arrow, 34.0)));
    let note = Rect::new(x, y - 22.0, COLUMN, 16.0);
    l.dialog = Some(Dialog { card, preview, sizes, labels, note });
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
    matches!(id, Id::Backdrop(_) | Id::Bars(_) | Id::Wheel | Id::Shades | Id::Rounded)
        || matches!(id, Id::Autoplay | Id::DefaultVolume | Id::Include(_) | Id::Exclude)
        || matches!(id, Id::AskDelete | Id::Credit)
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
                let bar = video_place(l.canvas, y - 13.0, i.length);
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
    let top = EDGE;
    let mut x = EDGE;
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
    let mut right = l.island(i.w - EDGE - width_of(&caption), top, &caption).x;
    let beside = match (i.gallery, i.has_image && !floating) {
        (true, _) => Some(Id::More),
        (_, true) => Some(Id::OpenWith),
        _ => None,
    };
    if let Some(id) = beside {
        let parts = [button(Id::Bug), Line, button(id)];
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
        let left = l.island(EDGE, y, &[button(Id::Filmstrip), button(Id::Slideshow)]);

        let mut zoom = vec![button(Id::Fit), Button(Id::ZoomLabel, ZOOM_W), Line];
        zoom.push(button(Id::ZoomOut));
        if i.w >= 860.0 {
            zoom.push(Button(Id::Slider, 130.0));
        }
        zoom.extend([button(Id::ZoomIn), Line, button(Id::Fullscreen)]);
        let zoom = l.island(i.w - EDGE - width_of(&zoom), y, &zoom);

        let about = [button(Id::Cast), button(Id::Info), button(Id::Ocr)];
        let w = width_of(&about);
        // In the middle, unless the window is too narrow for that.
        let about = l.island((i.w / 2.0 - w / 2.0).min(zoom.x - APART - w), y, &about);
        let x = left.right() + 10.0;
        l.status = Rect::new(x, y, (about.x - 10.0 - x).max(0.0), PLATE_H);
    }

    // Content cards between the two bars.
    let bottom = i.h - if i.gallery || floating { EDGE } else { GAP + STATUS_H };
    // As far from the plates above as from what is below.
    let start = if i.gallery { TITLE_H } else { (TITLE_H + PLATE_H) / 2.0 + GAP };
    let mut content = Rect::new(EDGE, start, i.w - 2.0 * EDGE, bottom - start);
    if i.panel {
        let w = if i.settings { PANEL_W } else { i.panel_w }.min(panel_most(i.w));
        let p = Rect::new(content.right() - w, content.y, w, content.h);
        content.w -= w + GAP;
        l.panel = Some(p);
        l.items.push((Id::Panel, p));
        panel_buttons(&mut l, p, i.panel_copy);
        if i.settings {
            settings(&mut l, p, i);
        } else {
            l.items.push((Id::PanelEdge, Rect::new(p.x - GAP, p.y, GAP + 3.0, p.h)));
        }
    }
    if i.has_image && i.filmstrip {
        let scrolls = i.film_length > content.w - 2.0 * GAP;
        let h = if scrolls { i.film_h + FILM_BAR_H } else { i.film_h };
        content.h -= h + GAP;
        let f = Rect::new(content.x, content.bottom() + GAP, content.w, h);
        l.film = Some(f);
        l.items.push((Id::Film, f));
        if scrolls {
            // Its line is in the middle between the pictures and the lower edge.
            let y = f.y + i.film_h - 5.0;
            let bar = Rect::new(f.x + GAP, y, f.w - 2.0 * GAP, FILM_BAR_H + 2.0);
            l.film_bar = Some(bar);
            l.items.push((Id::FilmBar, bar));
            let y = f.y + (i.film_h - FILM_BTN) / 2.0;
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
    if let Some(f) = l.film {
        // On the upper edge, in the free space below the picture and a little beyond.
        let grip = Rect::new(f.right() - GRIP_EDGE - GRIP.0, f.y - GRIP.1, GRIP.0, GRIP.1);
        l.items.push((Id::FilmGrip, grip));
    }
    if i.has_image {
        side_buttons(&mut l, several);
        let bottom = l.canvas.bottom() - 12.0;
        if floating {
            tray(&mut l, i, bottom);
        } else if i.player {
            let bar = video_place(l.canvas, bottom, i.length);
            video_bar(&mut l, bar);
        }
    } else if i.empty {
        let (cx, cy) = content.center();
        let w = i.open_file_w;
        l.items.push((Id::OpenFile, Rect::new(cx - w / 2.0, cy + 34.0, w, 36.0)));
    }
    l
}

/// How wide the panel can be, so that the picture and the bar on it keep enough.
pub fn panel_most(w: f32) -> f32 {
    (w * 0.55).min(w - 320.0).min(*PANEL_WS.end()).max(*PANEL_WS.start())
}

/// Smaller than those of the window, which are right above them.
fn panel_buttons(l: &mut Layout, panel: Rect, copy: bool) {
    const SIZE: (f32, f32) = (30.0, 26.0);
    let count = if copy { 2.0 } else { 1.0 };
    let w = count * SIZE.0 + 2.0 * PLATE + (count - 1.0) * 5.0;
    let plate = Rect::new(panel.right() - 9.0 - w, panel.y + 9.0, w, SIZE.1 + 2.0 * PLATE);
    let y = plate.y + PLATE;
    let close = Rect::new(plate.right() - PLATE - SIZE.0, y, SIZE.0, SIZE.1);
    l.items.push((Id::PanelClose, close));
    let mut lines = Vec::new();
    if copy {
        l.items.push((Id::PanelCopy, Rect { x: plate.x + PLATE, ..close }));
        lines.push(Rect::new(close.x - 3.0, plate.y + 8.0, 1.0, plate.h - 16.0));
    }
    l.panel_plate = (plate, lines);
}

/// The settings by what they are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Backdrop,
    Bars,
    Viewing,
    Video,
    Deleting,
    Hidden,
}

/// Everything that can be set, one below the other.
fn settings(l: &mut Layout, panel: Rect, i: &Input) {
    const TALL: f32 = 56.0;
    const LOW: f32 = 50.0;
    const SPACE: f32 = 6.0;
    let mut hidden: Vec<_> =
        (0..i.excluded.min(255)).map(|n| (Id::Include(n as u8), LOW)).collect();
    hidden.push((Id::Exclude, 38.0));
    let sections = [
        (Section::Backdrop, Backdrop::ALL.map(|b| (Id::Backdrop(b), TALL)).to_vec()),
        (Section::Bars, Bars::ALL.map(|b| (Id::Bars(b), TALL)).to_vec()),
        (Section::Viewing, [Id::Wheel, Id::Shades, Id::Rounded].map(|id| (id, LOW)).to_vec()),
        (Section::Video, vec![(Id::Autoplay, LOW), (Id::DefaultVolume, 62.0)]),
        (Section::Deleting, vec![(Id::AskDelete, LOW)]),
        (Section::Hidden, hidden),
    ];
    let head = SPACE + SETTINGS_HEAD;
    let rows = sections.iter().flat_map(|(_, rows)| rows).map(|(_, h)| h + SPACE);
    // The last line stays at the bottom if there is more room than needed.
    let all = rows.sum::<f32>() + sections.len() as f32 * head + 30.0;
    let area = Rect::new(panel.x, panel.y + 46.0, panel.w, panel.h - 47.0);
    l.settings_room = (all - area.h).max(0.0);
    let top = area.y - i.settings_scroll.clamp(0.0, l.settings_room);
    let mut y = top - SPACE;
    for (section, rows) in sections {
        let line = Rect::new(panel.x + 18.0, y + SPACE + 4.0, panel.w - 36.0, SETTINGS_HEAD - 6.0);
        l.sections.push((section, line));
        y += head;
        for (id, h) in rows {
            let row = Rect::new(panel.x + 14.0, y, panel.w - 28.0, h);
            l.items.push(match id {
                // Only its button reacts: nobody should bring a folder back by accident.
                Id::Include(_) => {
                    (id, Rect::new(row.right() - 40.0, y + (h - 32.0) / 2.0, 32.0, 32.0))
                }
                _ => (id, row),
            });
            y += h + SPACE;
        }
    }
    let y = top + all.max(area.h) - 30.0;
    l.items.push((Id::Credit, Rect::new(panel.right() - 144.0, y, 130.0, 24.0)));
    l.settings = Some(area);
}

/// The line in the row of the default volume.
pub fn volume_track(row: Rect) -> Rect {
    Rect::new(row.x + 18.0, row.y + 30.0, row.w - 36.0, 26.0)
}

/// Height of a heading in the settings.
const SETTINGS_HEAD: f32 = 28.0;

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
        let wide = w.max(video_width(i.length).min(TRAY_VIDEO_W).min(room));
        bar = Rect::new(c.center().0 - wide / 2.0, y - TRAY_VIDEO_H, wide, PLATE_H + TRAY_VIDEO_H);
    }
    l.items.push((Id::Tray, bar.inset(-TRAY_EDGE)));
    l.tray_lines = l.place(x, y, &parts).1;
    if i.player {
        video_bar(l, Rect { h: TRAY_VIDEO_H, ..bar });
    }
    l.tray = Some(bar.inset(-TRAY_EDGE));
}

/// The part of the floating bar that controls a video, at most this wide.
const TRAY_VIDEO_W: f32 = 760.0;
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

/// How wide the controls of a video of this length would like to be. Each time
/// a video is twice as long, the line to seek on grows by the same piece.
fn video_width(length: f32) -> f32 {
    // Buttons, times and volume.
    const REST: f32 = 292.0;
    let doubled = (length / 5.0).max(1.0).log2();
    REST + (160.0 + 70.0 * doubled).min(800.0)
}

/// Where the controls of a video are if they have a bar of their own, which
/// ends at `bottom`.
fn video_place(canvas: Rect, bottom: f32, length: f32) -> Rect {
    const H: f32 = 48.0;
    let w = (canvas.w - 32.0).min(video_width(length));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strip::Strip;

    fn input(w: f32, h: f32) -> Input {
        Input {
            w,
            h,
            has_image: true,
            count: 40,
            filmstrip: true,
            film_h: FILM_H,
            film_length: Strip::even(40, FILM_H).length(),
            panel: true,
            panel_w: PANEL_W,
            panel_copy: true,
            settings: false,
            settings_scroll: 0.0,
            excluded: 2,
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
            length: 0.0,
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
        for h in [MIN_H, 600.0, 1300.0] {
            let i = Input { settings: true, ..input(1000.0, h) };
            let l = layout(&i);
            let area = l.settings.unwrap();
            assert_eq!(l.settings_room == 0.0, h == 1300.0);
            // What is scrolled away does not take clicks.
            for (id, r) in l.items.iter().filter(|(id, _)| is_setting(*id)) {
                let (x, y) = r.center();
                assert_eq!(l.hit(x, y) == Some(*id), area.contains(x, y), "{id:?} in {h}");
            }
            let end = layout(&Input { settings_scroll: 9999.0, ..i });
            let last = end.rect(Id::Credit).unwrap();
            assert!(end.rect(Id::Exclude).unwrap().bottom() < last.y);
            assert!(last.bottom() < end.panel.unwrap().bottom() - 2.0, "{last:?} in {h}");
        }
    }

    #[test]
    fn plates_hold_their_buttons() {
        for floating in [false, true] {
            for w in [MIN_W, 860.0, 1500.0] {
                let l = layout(&Input { floating, panel: false, ..input(w, 700.0) });
                for (n, a) in l.islands.iter().enumerate() {
                    assert!(a.x >= EDGE - 0.01 && a.right() <= w - EDGE + 0.01);
                    // As far from the sides as from the top and the bottom.
                    assert!(a.y == EDGE || 700.0 - a.bottom() == EDGE);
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
            let end = if floating { 700.0 + GAP - EDGE } else { 700.0 - STATUS_H };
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
    fn saving_fits() {
        for (w, h) in [(MIN_W, MIN_H), (1000.0, 700.0), (2500.0, 1400.0)] {
            let mut l = layout(&input(w, h));
            dialog(&mut l, w, h, Format::Jpeg, &[100, 50]);
            let d = l.dialog.unwrap();
            let parts: Vec<_> =
                l.items.iter().filter(|i| in_dialog(i.0) && i.0 != Id::Dialog).collect();
            // The button for the preview lies on it.
            let apart = |i: &&&(Id, Rect)| !matches!(i.0, Id::Preview | Id::PreviewFit);
            let mut all: Vec<Rect> = parts.iter().filter(apart).map(|i| i.1).collect();
            let fit = l.rect(Id::PreviewFit).unwrap();
            assert_eq!(fit.meet(d.preview), fit);
            all.extend(d.labels.iter().chain([&d.note, &d.preview, &d.sizes]));
            for (n, a) in all.iter().enumerate() {
                assert_eq!(a.meet(d.card), *a, "{a:?} in {w}");
                assert!(all[n + 1..].iter().all(|b| !overlaps(*a, *b)), "{a:?} in {w}");
            }
            assert!(d.preview.w > 150.0 && d.preview.h > 200.0, "{:?}", d.preview);
            for (id, r) in parts {
                assert_eq!(l.hit(r.center().0, r.center().1), Some(*id));
            }
            // Nothing below it reacts, except the buttons of the window.
            for (id, at) in [(Id::Close, Id::Close), (Id::Edit, Id::Around)] {
                let (x, y) = l.rect(id).unwrap().center();
                let covered = d.card.contains(x, y);
                assert_eq!(l.hit(x, y), Some(if covered { Id::Dialog } else { at }));
            }
            assert_eq!(l.hit(d.preview.x + 1.0, d.preview.y + 1.0), Some(Id::Preview));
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
            assert!(l.rect(Id::Print).is_none());
        }
    }

    #[test]
    fn long_videos_have_a_longer_bar() {
        for floating in [false, true] {
            let i =
                Input { video: true, player: true, floating, panel: false, ..input(1500.0, 700.0) };
            let width = |length| layout(&Input { length, ..i }).rect(Id::VideoBar).unwrap().w;
            let all = [0.0, 5.0, 40.0, 120.0, 7200.0, 90_000.0].map(width);
            assert!(all.is_sorted() && all[3] > all[1] + 100.0, "{all:?}");
            assert!(all[0] >= 440.0 && all[4] == all[5], "{all:?}");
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
        let strip = Strip::even(3, FILM_H);
        let few = Input { count: 3, film_length: strip.length(), ..input(1200.0, 800.0) };
        let few = layout(&Input { panel: false, ..few });
        assert!(few.film.is_some() && few.film_bar.is_none());
        assert!(few.rect(Id::FilmNext).is_none());
        assert_eq!(strip.room(few.film.unwrap(), -300.0), (0.0, 0.0));
        assert!(layout(&input(1200.0, 800.0)).film_bar.is_some());
    }

    #[test]
    fn scroll_bar_and_position_agree() {
        let l = layout(&input(1200.0, 800.0));
        let (film, bar) = (l.film.unwrap(), l.film_bar.unwrap());
        for count in [40, 5_000] {
            let strip = Strip::even(count, FILM_H);
            let end = strip.clamp(film, f32::MAX);
            for scroll in [0.0, end / 3.0, end] {
                let thumb = strip.thumb(bar, scroll);
                assert!(thumb.x >= bar.x && thumb.right() <= bar.right() + 0.01);
                let back = strip.scroll_at(bar, thumb.x);
                assert!((back - scroll).abs() < end * 1e-3, "{back} is not {scroll}");
            }
            assert_eq!(strip.room(film, end).1, 0.0);
        }
    }
}
