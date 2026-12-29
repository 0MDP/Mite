//! Window layout and hit testing. Pure code: no Win32, no drawing.

mod editor;
mod welcome;

use crate::drawing::Tool;
use crate::export::Format;
use crate::gallery::PAD;
use crate::meaning::Pace;
use crate::settings::{Backdrop, Bars, FACES, Language, SCALES, Scheme, TEXT_SCALES};

pub use editor::*;
pub use welcome::*;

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
    /// Saves a drawing with the picture, and what other ways there are.
    Keep,
    KeepMenu,
    /// Tries to read what is left of a damaged picture.
    Rescue,
    /// Opens and closes the tools for drawing on the picture.
    Draw,
    /// The bar they are on, and what is beside it.
    Board,
    Beside,
    Tool(Tool),
    Extra(Extra),
    Thickness,
    Ink(u8),
    Hue,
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
    /// Turns as long as pictures are looked at in the background.
    Busy,
    /// Leads from a gallery to the one with every picture.
    Home,
    /// To the folder above.
    Up,
    /// Whether a gallery includes the folders inside.
    Subfolders,
    Search,
    SearchClear,
    /// Whether pictures are also found by what they show.
    Clever,
    /// Everything there is, or only what is nearly the same.
    Tab(Tab),
    /// What the person is called whose pictures are shown.
    PersonName,
    /// Chooses all but the best of those, or deletes what is chosen.
    Spare,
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
    Repeat,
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
    PanelMarkdown,
    /// Tells where the code under the pointer leads.
    CodeCard,
    /// Tells who the pointer is at.
    FaceCard,
    /// Leads back to everybody.
    AllPeople,
    /// Makes the panel wider or narrower.
    PanelEdge,
    Backdrop(Backdrop),
    Scheme(Scheme),
    /// A row with several small buttons to choose from, and these.
    Choice(Choice),
    Language(Language),
    /// In percent: of everything, and of the texts alone.
    UiScale(u8),
    TextScale(u8),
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
    IconSide,
    /// Whether all videos are equally loud.
    Even,
    /// Whether to ask sites that codes lead to for their icon.
    SiteIcons,
    MapOn,
    /// Closer, farther, everything, and who has made the map.
    MapIn,
    MapOut,
    MapAll,
    MapCredit,
    /// Whether people on pictures are pointed out.
    FaceNames,
    /// Whether deleted files are gone for good.
    ForGood,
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
    /// One of the networks that are offered.
    Want(u8),
    /// In the editor: leaves it, and steps through what was done.
    EditClose,
    EditUndo,
    EditRedo,
    Past(u8),
    /// Shows the picture as it was next to what it is now.
    Compare,
    /// Shows or hides the histogram and the steps.
    EditPanel,
    Room(Room),
    /// Something to choose in the current room, and how much of it.
    Cell(u8),
    Ruler,
    /// Downloads what is needed, or goes on without it.
    Get,
    Later,
    /// Tells how far something is that takes its time, and stops it.
    Notice,
    NoticeStop,
    /// Whether one can draw on a picture without opening the editor.
    QuickDraw,
    /// Something that takes up room on the disk, and deletes it.
    Stored,
    /// One of the networks.
    Model(u8),
    /// Whether they are also found by what is written on them.
    FindText,
    /// How fast pictures are looked at.
    Scan(Pace),
    /// In a question: one more folder to be hidden.
    HideOther,
    /// Which font texts are in.
    Face(u8),
    /// Whether the terms for the icons are accepted, and what these are.
    Consent,
    Terms,
    /// Shows the window that welcomes people, and what is only in there: choosing
    /// everything, or nothing at all; going back and on; one of the networks.
    Welcome,
    SetUp,
    Usual,
    Backward,
    Onward,
    Ahead(u8),
}

/// What a gallery shows of the files at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Photos,
    People,
    Map,
    Alike,
}

impl Tab {
    pub const ALL: [Self; 4] = [Self::Photos, Self::People, Self::Map, Self::Alike];
}

/// Settings with more than two values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Choice {
    Language,
    Face,
    UiScale,
    TextScale,
    Scheme,
    Scan,
}

impl Choice {
    /// Language and size of everything.
    const ALL: [Self; 4] = [Self::Language, Self::Face, Self::UiScale, Self::TextScale];

    /// `faces` tells which fonts there are, a bit for each.
    fn values(self, faces: u8) -> Vec<Id> {
        match self {
            Self::Face => {
                (0..FACES.len() as u8).filter(|f| faces & (1 << f) != 0).map(Id::Face).collect()
            }
            Self::Language => Language::ALL.map(Id::Language).to_vec(),
            Self::UiScale => SCALES.map(Id::UiScale).to_vec(),
            Self::TextScale => TEXT_SCALES.map(Id::TextScale).to_vec(),
            Self::Scheme => Scheme::ALL.map(Id::Scheme).to_vec(),
            Self::Scan => Pace::ALL.map(Id::Scan).to_vec(),
        }
    }
}

/// What can be chosen for a tool, beside the bar with the tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extra {
    Thickness,
    Colors,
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
pub const PLATE: f32 = 2.0;
/// Height of such a plate, and of the bars of a window in miniature.
pub const PLATE_H: f32 = BTN_H + 2.0 * PLATE;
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
/// The tabs below the heading.
const TABS_H: f32 = 46.0;
const HEADER_BTN: f32 = 52.0;
const SEARCH_W: f32 = 176.0;
/// Of the field for the name of a person.
const NAME_W: f32 = 236.0;
/// Width of the timeline at the left edge.
const RAIL_W: f32 = 74.0;
/// Room for the time on either side of the bar below a video.
pub const TIME_W: f32 = 58.0;

#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub w: f32,
    pub h: f32,
    pub has_image: bool,
    /// Pictures in the folder; none as long as that is not known.
    pub count: usize,
    /// There is something a slideshow could show.
    pub slides: bool,
    /// How large texts are, 1 being usual.
    pub text: f32,
    pub filmstrip: bool,
    /// Its height, and the width of everything in it.
    pub film_h: f32,
    pub film_length: f32,
    pub panel: bool,
    pub panel_w: f32,
    /// It holds something that can be copied.
    pub panel_copy: bool,
    /// The panel shows text, which can be copied in two ways.
    pub panel_text: bool,
    /// The panel shows the settings.
    pub settings: bool,
    /// How far the settings are scrolled.
    pub settings_scroll: f32,
    /// Number of folders that are left out of the gallery.
    pub excluded: usize,
    /// There are originals that can be deleted from the disk.
    pub stored: bool,
    /// Pictures may be looked at to find them by what they show.
    pub scan: bool,
    /// They are looked at right now.
    pub busy: bool,
    /// One can draw on the picture without opening the editor.
    pub quick_draw: bool,
    pub fullscreen: bool,
    /// The buttons float on the picture, or are put away.
    pub floating: bool,
    pub tray_hidden: bool,
    /// Shows a gallery instead of a picture.
    pub gallery: bool,
    /// The gallery is ordered by time.
    pub timeline: bool,
    /// Only pictures that are like others are shown: they have an order of their own.
    pub alike: bool,
    /// Everybody on them, instead of pictures.
    pub people: bool,
    /// The pictures of one of them, who may be given a name.
    pub person: bool,
    /// Widths of the tabs above a gallery, and of the button beside them.
    pub tabs_w: [f32; 4],
    /// Pictures are on a map, with a note this wide on who has made it.
    pub map: Option<f32>,
    pub spare_w: Option<f32>,
    /// Of the button that leads back to everybody.
    pub back_w: Option<f32>,
    /// Width of the "With subfolders" switch with its label, if there is one.
    pub subfolders_w: Option<f32>,
    /// Something is, or is about to be, searched for.
    pub searching: bool,
    pub search_text: bool,
    /// What is shown is a video, and whether it can be controlled already.
    pub video: bool,
    pub player: bool,
    /// There is nothing to be seen that could be zoomed or read.
    pub only_sound: bool,
    /// Of the video, in seconds.
    pub length: f32,
    /// The tools for drawing are open, with what is beside them.
    pub board: Option<Option<Extra>>,
    /// Something was drawn that can be saved.
    pub unsaved: bool,
    /// Width of the button that offers to repair the picture.
    pub rescue_w: Option<f32>,
    /// Offers to open a file, because there is nothing else to click on.
    pub empty: bool,
    /// Width of the "Edit" button with its label.
    pub edit_w: f32,
    /// The same for the one that saves a drawing.
    pub keep_w: f32,
    pub open_file_w: f32,
    /// Which fonts there are, a bit for each.
    pub faces: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// Holds the buttons on the map.
    pub map_plate: Option<Rect>,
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
    /// The bar with the tools for drawing, and the choices beside it.
    pub board: Option<Rect>,
    pub board_lines: Vec<Rect>,
    pub beside: Option<Rect>,
    /// A plate that stands out, and whether there is a label on it.
    pub bright: Option<Rect>,
    pub keep_label: bool,
    /// Below the controls of a video, unless these are on the floating bar, and
    /// the lines between them.
    pub video_plate: Option<Rect>,
    pub video_lines: Vec<Rect>,
    /// The part of the panel the settings scroll in, and how far they can.
    pub settings: Option<Rect>,
    pub sections: Vec<(Section, Rect)>,
    pub settings_room: f32,
    /// Too narrow for button labels.
    pub compact: bool,
    /// The same for the buttons above a gallery, and for its search field.
    pub header_compact: bool,
    pub search_compact: bool,
    /// And for the tabs.
    pub tabs_compact: bool,
    /// Holds the search field and the button beside it.
    pub search_plate: Rect,
    pub dialog: Option<Dialog>,
    /// The card with a question on it.
    pub question: Option<Rect>,
    pub edit: Option<EditLayout>,
    pub welcome: Option<WelcomeLayout>,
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
    /// Only a window on top of everything else can be used.
    pub fn blocked(&self) -> bool {
        self.dialog.is_some() || self.question.is_some()
    }

    pub fn plate(&self, id: Id) -> Option<Rect> {
        let r = self.rect(id)?;
        let (x, y) = r.center();
        let holds = |p: &&Rect| p.contains(x, y);
        Some(self.plates().find(holds).copied().unwrap_or(r))
    }

    fn plates(&self) -> impl Iterator<Item = &Rect> {
        let ours = self.islands.iter().chain(&self.video_plate);
        ours.chain(&self.tray).chain(&self.board).chain(&self.bright)
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Id> {
        if self.blocked() {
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
                    x += w + between(parts);
                }
                Part::Line => {
                    x -= between(parts);
                    lines.push(Rect::new(x + LINE_W / 2.0, y + 10.0, 1.0, PLATE_H - 20.0));
                    x += LINE_W;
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
        || matches!(
            id,
            Id::Preview | Id::PreviewFit | Id::Yes | Id::No | Id::NotAgain | Id::Want(_)
        )
        || id == Id::HideOther
}

/// Puts a question in the middle of everything else, with what can be ticked below it.
/// The buttons are as wide as their labels need; `text` is as in [`Input`].
pub fn question(l: &mut Layout, i: (f32, f32, f32), buttons: [f32; 2], choices: &[Id]) {
    const PAD: f32 = 20.0;
    let (w, h, text) = i;
    let high = 134.0 + 38.0 * choices.len() as f32;
    let size = ((404.0 * text.max(1.0)).min(w - 32.0), high);
    let card = Rect::new((w - size.0) / 2.0, (h - size.1) / 2.0, size.0, size.1);
    l.items.push((Id::Dialog, card));
    for (n, id) in choices.iter().enumerate() {
        let y = card.y + 78.0 + 36.0 * n as f32;
        l.items.push((*id, Rect::new(card.x + PAD - 8.0, y, card.w - 2.0 * PAD + 16.0, 32.0)));
    }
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

/// Between two buttons without a line, so that what lights up is as far from the
/// next one as from the edge of the plate. Most of it is 2 pixels inside its button.
fn between(parts: &[Part]) -> f32 {
    let has = |id| parts.iter().any(|p| matches!(p, Part::Button(i, _) if *i == id));
    if has(Id::TrayToggle) {
        TRAY_EDGE
    } else if has(Id::Close) || has(Id::KeepMenu) {
        // These light up as a whole.
        PLATE
    } else {
        0.0
    }
}

fn width_of(parts: &[Part]) -> f32 {
    let gap = between(parts);
    let one = |p: &Part| match p {
        Part::Button(_, w) => w + gap,
        Part::Line => LINE_W - gap,
    };
    2.0 * PLATE - gap + parts.iter().map(one).sum::<f32>()
}

fn is_setting(id: Id) -> bool {
    matches!(id, Id::Backdrop(_) | Id::Bars(_) | Id::Wheel | Id::Shades | Id::Rounded)
        || matches!(
            id,
            Id::Autoplay | Id::DefaultVolume | Id::IconSide | Id::Include(_) | Id::Exclude
        )
        || matches!(
            id,
            Id::AskDelete
                | Id::ForGood
                | Id::FaceNames
                | Id::Credit
                | Id::Choice(_)
                | Id::Language(_)
        )
        || matches!(id, Id::UiScale(_) | Id::TextScale(_) | Id::QuickDraw | Id::Stored)
        || matches!(
            id,
            Id::Even | Id::SiteIcons | Id::MapOn | Id::Model(_) | Id::Scan(_) | Id::FindText
        )
        || matches!(id, Id::Face(_) | Id::Consent | Id::Terms | Id::Welcome | Id::Ahead(_))
        || matches!(id, Id::Scheme(_))
}

pub fn layout(i: &Input) -> Layout {
    let mut l = Layout::default();
    let several = i.count > 1;
    if i.fullscreen {
        l.canvas = Rect::new(0.0, 0.0, i.w, i.h);
        l.items.push((Id::Canvas, l.canvas));
        if i.has_image {
            if i.board.is_none() {
                side_buttons(&mut l, several);
            }
            rescue_button(&mut l, i);
            let y = i.h - 64.0;
            let mut x = i.w / 2.0 - 20.0;
            if i.slides {
                l.items.push((Id::Slideshow, Rect::new(x - 20.0, y, 40.0, 40.0)));
                x += 20.0;
            }
            l.items.push((Id::Fullscreen, Rect::new(x, y, 40.0, 40.0)));
            if i.player {
                let bar = video_place(l.canvas, y - 13.0, i.length);
                video_bar(&mut l, bar, true);
            }
            if !i.video && i.quick_draw {
                board(&mut l, i, (20.0, i.h - 20.0));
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
        let mut parts = vec![button(Id::Bug), Line, button(id)];
        if i.unsaved && i.w < 680.0 {
            // Nobody wants to report anything right now.
            parts.drain(..2);
        }
        right = l.island(right - APART - width_of(&parts), top, &parts).x;
        if i.busy && i.w >= 760.0 {
            right -= 4.0 + BTN_H;
            l.items.push((Id::Busy, Rect::new(right, top + PLATE, BTN_H, BTN_H)));
        }
    }
    if i.unsaved && !i.gallery {
        l.keep_label = !l.compact;
        let w = if l.keep_label { i.keep_w } else { BTN_W };
        let parts = [Button(Id::Keep, w), Button(Id::KeepMenu, 24.0)];
        let (plate, _) = l.place(right - APART - width_of(&parts), top, &parts);
        l.bright = Some(plate);
        right = plate.x;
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
        // One file alone has nothing to leaf through.
        let mut left = Vec::new();
        if i.count != 1 {
            left.push(button(Id::Filmstrip));
        }
        if i.slides {
            left.push(button(Id::Slideshow));
        }
        let x = match left.is_empty() {
            true => EDGE + 6.0,
            false => l.island(EDGE, y, &left).right() + 10.0,
        };

        let mut zoom = Vec::new();
        if !i.only_sound {
            zoom.extend([button(Id::Fit), Button(Id::ZoomLabel, ZOOM_W), Line]);
            zoom.push(button(Id::ZoomOut));
            if i.w >= 860.0 {
                zoom.push(Button(Id::Slider, 130.0));
            }
            zoom.extend([button(Id::ZoomIn), Line]);
        }
        zoom.push(button(Id::Fullscreen));
        let zoom = l.island(i.w - EDGE - width_of(&zoom), y, &zoom);

        let mut about = vec![button(Id::Cast), button(Id::Info)];
        if !i.only_sound {
            about.push(button(Id::Ocr));
        }
        let w = width_of(&about);
        // In the middle, unless the window is too narrow for that.
        let about = l.island((i.w / 2.0 - w / 2.0).min(zoom.x - APART - w), y, &about);
        l.status = Rect::new(x, y, (about.x - 10.0 - x).max(0.0), PLATE_H);
    }

    // Content cards between the two bars.
    let bottom = i.h - if i.gallery || floating { EDGE } else { GAP + STATUS_H };
    // As far from the plates above as from what is below.
    let start = if i.gallery { TITLE_H } else { (TITLE_H + PLATE_H) / 2.0 + GAP };
    let mut content = Rect::new(EDGE, start, i.w - 2.0 * EDGE, bottom - start);
    if i.panel {
        let w = if i.settings { PANEL_W * i.text.max(1.0) } else { i.panel_w };
        let w = w.min(panel_most(i.w));
        let p = Rect::new(content.right() - w, content.y, w, content.h);
        content.w -= w + GAP;
        l.panel = Some(p);
        l.items.push((Id::Panel, p));
        let copies: &[Id] = match (i.panel_copy, i.panel_text) {
            (true, true) => &[Id::PanelMarkdown, Id::PanelCopy],
            (true, false) => &[Id::PanelCopy],
            _ => &[],
        };
        panel_buttons(&mut l, p, copies);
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
        content.y += HEADER_H + TABS_H;
        content.h -= HEADER_H + TABS_H;
    }
    if i.map.is_some() {
        content = Rect::new(content.x + 7.0, content.y + 6.0, content.w - 14.0, content.h - 18.0);
    }
    l.canvas = content;
    l.items.push((Id::Canvas, content));
    if let Some(w) = i.map {
        const AWAY: f32 = 14.0;
        let ids = [Id::MapIn, Id::MapOut, Id::MapAll];
        let h = 2.0 * PLATE + BTN_H * ids.len() as f32;
        let (x, y) = (content.right() - AWAY - PLATE_H, content.bottom() - AWAY - h);
        l.map_plate = Some(Rect::new(x, y, PLATE_H, h));
        for (n, id) in ids.into_iter().enumerate() {
            let y = y + PLATE + n as f32 * BTN_H;
            l.items.push((id, Rect::new(x + PLATE, y, PLATE_H - 2.0 * PLATE, BTN_H)));
        }
        let w = w.min(content.w - PLATE_H - 3.0 * AWAY);
        let y = content.bottom() - AWAY - 24.0;
        l.items.push((Id::MapCredit, Rect::new(content.x + AWAY, y, w, 24.0)));
    }
    if let Some(f) = l.film {
        // On the upper edge, in the free space below the picture and a little beyond.
        let grip = Rect::new(f.right() - GRIP_EDGE - GRIP.0, f.y - GRIP.1, GRIP.0, GRIP.1);
        l.items.push((Id::FilmGrip, grip));
    }
    if i.has_image {
        if i.board.is_none() {
            side_buttons(&mut l, several);
        }
        rescue_button(&mut l, i);
        let bottom = l.canvas.bottom() - 12.0;
        if floating {
            tray(&mut l, i, bottom);
        } else if i.player {
            let bar = video_place(l.canvas, bottom, i.length);
            video_bar(&mut l, bar, true);
        }
        if !i.video && i.quick_draw {
            // As far from what is below as the plates in the status bar are.
            let below = if l.film.is_some() || !floating { GAP - EDGE } else { 0.0 };
            let corner = (l.canvas.x, l.canvas.bottom() + below);
            board(&mut l, i, corner);
        }
    } else if i.empty {
        let (cx, cy) = content.center();
        let w = i.open_file_w;
        l.items.push((Id::OpenFile, Rect::new(cx - w / 2.0, cy + 34.0, w, 36.0)));
    }
    l
}

/// Below what is said about a damaged picture.
fn rescue_button(l: &mut Layout, i: &Input) {
    if let Some(w) = i.rescue_w {
        let (x, y) = l.canvas.center();
        l.items.push((Id::Rescue, Rect::new(x - w / 2.0, y + failure_drop(l.canvas), w, 34.0)));
    }
}

/// Side of the large icon in place of a picture that cannot be shown.
pub fn failure_icon(canvas: Rect) -> f32 {
    (canvas.h * 0.42).min(canvas.w * 0.4).clamp(56.0, 230.0)
}

/// From the middle of the canvas to what is below the texts there.
fn failure_drop(canvas: Rect) -> f32 {
    failure_icon(canvas) / 2.0 + 44.0
}

/// Drawing begins at a button in the lower left corner of the picture, which has
/// the shape of those in the status bar and is right above the first of them. The
/// tools unfold from it: to the right in a wide window, upwards in a high one.
fn board(l: &mut Layout, i: &Input, (left, bottom): (f32, f32)) {
    use Part::{Button, Line};
    let c = l.canvas;
    let mut parts = vec![Button(Id::Draw, BTN_W), Line];
    parts.extend(Tool::ALL.map(|t| Button(Id::Tool(t), BTN_W)));
    parts.extend([Line, Button(Id::Extra(Extra::Thickness), BTN_W)]);
    parts.push(Button(Id::Extra(Extra::Colors), BTN_W));
    let long = width_of(&parts);
    let high: f32 = parts.iter().map(|p| if *p == Line { LINE_W } else { BTN_H }).sum();
    let fits_up = c.h >= high + 80.0;
    let wide = (c.w >= c.h || !fits_up) && c.w >= long + 24.0;
    // Above whatever floats there already.
    let mut bottom = bottom;
    let need = if i.board.is_some() && wide { long } else { BTN_W + 2.0 * PLATE };
    let low = l.rect(Id::Slideshow).or(l.rect(Id::Fullscreen)).filter(|_| i.fullscreen);
    for bar in [l.tray, low].into_iter().flatten() {
        if left + need + APART > bar.x {
            bottom = bottom.min(bar.y - APART);
        }
    }
    let Some(beside) = i.board else {
        let r = Rect::new(left + PLATE, bottom - PLATE - BTN_H, BTN_W, BTN_H);
        return l.items.push((Id::Draw, r));
    };
    let bar = if wide {
        let bar = Rect::new(left, bottom - PLATE_H, long, PLATE_H);
        l.items.push((Id::Board, bar));
        l.board_lines = l.place(bar.x, bar.y, &parts).1;
        bar
    } else {
        // The button stays where it was, at the lower end.
        let h = high + 2.0 * PLATE;
        let bar = Rect::new(left, bottom - h, BTN_W + 2.0 * PLATE, h);
        l.items.push((Id::Board, bar));
        let x = bar.center().0 - BTN_W / 2.0;
        let mut y = bar.bottom() - PLATE;
        for part in &parts {
            match *part {
                Part::Button(id, w) => {
                    y -= BTN_H;
                    l.items.push((id, Rect::new(x, y, w, BTN_H)));
                }
                Part::Line => {
                    y -= LINE_W;
                    let at = y + LINE_W / 2.0;
                    l.board_lines.push(Rect::new(bar.x + 10.0, at, bar.w - 20.0, 1.0));
                }
            }
        }
        bar
    };
    l.board = Some(bar);
    if let Some(extra) = beside {
        board_extra(l, extra, bar, wide);
    }
}

/// The colours, or the thickness, next to the button they belong to.
fn board_extra(l: &mut Layout, extra: Extra, bar: Rect, wide: bool) {
    const INK: f32 = 30.0;
    const PAD: f32 = 9.0;
    let c = l.canvas;
    let Some(from) = l.rect(Id::Extra(extra)) else { return };
    let (w, h) = match extra {
        Extra::Thickness => (264.0, 46.0),
        Extra::Colors => (6.0 * INK + 2.0 * PAD, 2.0 * INK + 26.0 + 2.0 * PAD),
    };
    let (x, y) = if wide {
        (from.center().0 - w / 2.0, bar.y - APART - h)
    } else {
        (bar.right() + APART, from.center().1 - h / 2.0)
    };
    let x = x.min(c.right() - 8.0 - w).max(c.x + 8.0);
    let y = y.min(c.bottom() - 8.0 - h).max(c.y + 8.0);
    let card = Rect::new(x, y, w, h);
    l.items.push((Id::Beside, card));
    l.beside = Some(card);
    match extra {
        Extra::Thickness => l.items.push((Id::Thickness, card.inset(2.0))),
        Extra::Colors => {
            for n in 0..12u8 {
                let (column, row) = (f32::from(n % 6), f32::from(n / 6));
                let at = (card.x + PAD + column * INK, card.y + PAD + row * INK);
                l.items.push((Id::Ink(n), Rect::new(at.0, at.1, INK, INK)));
            }
            let y = card.y + PAD + 2.0 * INK + 4.0;
            l.items.push((Id::Hue, Rect::new(card.x + PAD + 4.0, y, 6.0 * INK - 8.0, 24.0)));
        }
    }
}

/// The line on which the thickness is set. To its right is what it looks like,
/// and the number.
pub fn thickness_track(row: Rect) -> Rect {
    Rect::new(row.x + 16.0, row.y, row.w - 16.0 - 102.0, row.h)
}

/// How wide the panel can be, so that the picture and the bar on it keep enough.
pub fn panel_most(w: f32) -> f32 {
    (w * 0.55).min(w - 320.0).min(*PANEL_WS.end()).max(*PANEL_WS.start())
}

/// Smaller than those of the window, which are right above them.
fn panel_buttons(l: &mut Layout, panel: Rect, copies: &[Id]) {
    const SIZE: (f32, f32) = (30.0, 26.0);
    let step = SIZE.0 + PLATE;
    // Before the last one is a line.
    let last = if copies.is_empty() { 0.0 } else { copies.len() as f32 * step + 5.0 - PLATE };
    let w = last + SIZE.0 + 2.0 * PLATE;
    let plate = Rect::new(panel.right() - 9.0 - w, panel.y + 9.0, w, SIZE.1 + 2.0 * PLATE);
    let y = plate.y + PLATE;
    let close = Rect::new(plate.right() - PLATE - SIZE.0, y, SIZE.0, SIZE.1);
    l.items.push((Id::PanelClose, close));
    let mut lines = Vec::new();
    for (n, id) in copies.iter().enumerate() {
        let x = plate.x + PLATE + n as f32 * step;
        l.items.push((*id, Rect { x, ..close }));
    }
    if !copies.is_empty() {
        lines.push(Rect::new(close.x - 3.0, plate.y + 8.0, 1.0, plate.h - 16.0));
    }
    l.panel_plate = (plate, lines);
}

/// The settings by what they are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Interface,
    Icons,
    Backdrop,
    Bars,
    Viewing,
    Video,
    Deleting,
    Hidden,
    Models,
    Stored,
}

/// Everything that can be set, one below the other.
fn settings(l: &mut Layout, panel: Rect, i: &Input) {
    const TALL: f32 = 56.0;
    const LOW: f32 = 50.0;
    const SPACE: f32 = 6.0;
    let mut hidden: Vec<_> =
        (0..i.excluded.min(255)).map(|n| (Id::Include(n as u8), LOW)).collect();
    hidden.push((Id::Exclude, 38.0));
    let models = 0..crate::fetch::Brain::ALL.len();
    let mut models: Vec<_> = models.map(|n| (Id::Model(n as u8), MODEL_H)).collect();
    models.push((Id::FindText, LOW));
    if i.scan {
        models.push((Id::Choice(Choice::Scan), 68.0));
    }
    let mut looks: Vec<_> =
        Choice::ALL.iter().map(|c| (Id::Choice(*c), choice_h(*c, i.faces, 26.0))).collect();
    looks.push((Id::Welcome, 38.0));
    let mut backdrops = vec![(Id::Choice(Choice::Scheme), choice_h(Choice::Scheme, i.faces, 26.0))];
    backdrops.extend(Backdrop::ALL.map(|b| (Id::Backdrop(b), TALL)));
    let mut sections = vec![
        (Section::Interface, looks),
        (Section::Icons, vec![(Id::Consent, LOW)]),
        (Section::Backdrop, backdrops),
        (Section::Bars, Bars::ALL.map(|b| (Id::Bars(b), TALL)).to_vec()),
        (
            Section::Viewing,
            vec![
                (Id::Wheel, LOW),
                (Id::Shades, LOW),
                (Id::Rounded, LOW),
                (Id::QuickDraw, LOW),
                (Id::SiteIcons, LOW),
                (Id::MapOn, LOW),
                (Id::FaceNames, LOW),
                (Id::IconSide, 62.0),
            ],
        ),
        (Section::Video, vec![(Id::Autoplay, LOW), (Id::DefaultVolume, 62.0), (Id::Even, LOW)]),
        (Section::Deleting, vec![(Id::AskDelete, LOW), (Id::ForGood, LOW)]),
        (Section::Hidden, hidden),
        (Section::Models, models),
    ];
    if i.stored {
        sections.push((Section::Stored, vec![(Id::Stored, LOW)]));
    }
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
                Id::Include(_) | Id::Stored => {
                    (id, Rect::new(row.right() - 40.0, y + (h - 32.0) / 2.0, 32.0, 32.0))
                }
                _ => (id, row),
            });
            if let Id::Choice(choice) = id {
                choices(l, choice, row, i.faces, 26.0);
            }
            y += h + SPACE;
        }
    }
    let y = top + all.max(area.h) - 30.0;
    l.items.push((Id::Credit, Rect::new(panel.right() - 144.0, y, 130.0, 24.0)));
    l.settings = Some(area);
}

/// Height of a row about a network. Its name needs the whole width.
const MODEL_H: f32 = 58.0;

/// How many values of a choice are next to each other.
const FACES_BESIDE: usize = 3;

/// Height of a row with these choices, each as high as `h`.
fn choice_h(choice: Choice, faces: u8, h: f32) -> f32 {
    let beside = if choice == Choice::Face { FACES_BESIDE } else { usize::MAX };
    let lines = choice.values(faces).len().div_ceil(beside).max(1) as f32;
    42.0 + lines * h + (lines - 1.0) * 4.0
}

/// The buttons in such a row.
fn choices(l: &mut Layout, choice: Choice, row: Rect, faces: u8, h: f32) {
    let values = choice.values(faces);
    let beside = if choice == Choice::Face { FACES_BESIDE } else { values.len() };
    let one = (row.w - 2.0 * 10.0 + 4.0) / beside as f32;
    for (n, value) in values.into_iter().enumerate() {
        let (x, y) = ((n % beside) as f32 * one, (n / beside) as f32 * (h + 4.0));
        l.items.push((value, Rect::new(row.x + 10.0 + x, row.y + 33.0 + y, one - 4.0, h)));
    }
}

/// The line in the row of the default volume, and of the size of icons.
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
    let mut groups = vec![
        vec![button(Id::Edit), button(Id::Rotate), button(Id::Delete), button(Id::Share)],
        vec![button(Id::ZoomOut), Button(Id::ZoomLabel, ZOOM_W), button(Id::ZoomIn)],
        vec![button(Id::Fullscreen), button(Id::More), Button(Id::TrayToggle, 26.0)],
    ];
    if i.only_sound {
        groups.remove(1);
    }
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
        video_bar(l, Rect { h: TRAY_VIDEO_H, ..bar }, false);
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
    let menus = [Id::Formats, Id::Sort, Id::Group, Id::Look].into_iter();
    let menus = menus.filter(|id| !(i.alike && matches!(id, Id::Sort | Id::Group)));
    let menus = menus.filter(|id| !(i.people && *id == Id::Look));
    let menus: Vec<_> = menus.map(|id| Part::Button(id, button)).collect();
    let menus_w = width_of(&menus) + APART;
    let small = if i.subfolders_w.is_some() { H + APART } else { 0.0 };
    // At its end is a square button, behind a line.
    let clever = LINE_W + BTN_H;
    // The heading keeps some room, unless something is being searched for.
    let rest = head.w - menus_w - small - clever;
    let search = if rest - SEARCH_W > 170.0 {
        SEARCH_W
    } else if i.searching {
        SEARCH_W.min(rest - 4.0).max(H)
    } else {
        H
    };
    l.search_compact = search < 60.0;
    let y = head.y + (HEADER_H - H) / 2.0;
    let mut x = head.right() - search - clever;
    l.search_plate = Rect::new(x, y, search + clever, H);
    l.items.push((Id::Search, Rect::new(x, y, search, H)));
    if i.search_text && !l.search_compact {
        l.items.push((Id::SearchClear, Rect::new(x + search - 29.0, y + 5.0, 26.0, 26.0)));
    }
    l.lines.push(Rect::new(x + search + LINE_W / 2.0 - PLATE, y + 10.0, 1.0, H - 20.0));
    let button = Rect::new(head.right() - PLATE - BTN_H, y + PLATE, BTN_H, BTN_H);
    l.items.push((Id::Clever, button));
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

    let y = head.y + HEADER_H - 2.0;
    let beside = if i.person { Some(NAME_W) } else { i.spare_w };
    let beside: f32 = [beside, i.back_w].iter().flatten().map(|w| w + APART).sum();
    l.tabs_compact = i.tabs_w.iter().sum::<f32>() + 2.0 * PLATE + beside > head.w;
    let wide = |n: usize| if l.tabs_compact { HEADER_BTN } else { i.tabs_w[n] };
    let tabs = Tab::ALL.map(|t| Part::Button(Id::Tab(t), wide(t as usize)));
    let mut end = l.island(head.x, y, &tabs).right() + APART;
    if let Some(w) = i.back_w {
        let w = if l.tabs_compact { H } else { w };
        l.items.push((Id::AllPeople, Rect::new(end, y, w, H)));
        end += w + APART;
    }
    if i.person {
        let w = NAME_W.min(head.right() - end);
        l.items.push((Id::PersonName, Rect::new(end, y, w, H)));
    } else if let Some(w) = i.spare_w {
        l.items.push((Id::Spare, Rect::new(end, y, w.min(head.right() - end), H)));
    }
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
    const REST: f32 = 342.0;
    let doubled = (length / 5.0).max(1.0).log2();
    REST + (160.0 + 70.0 * doubled).min(800.0)
}

/// Where the controls of a video are if they have a bar of their own, which
/// ends at `bottom`.
fn video_place(canvas: Rect, bottom: f32, length: f32) -> Rect {
    let w = (canvas.w - 32.0).min(video_width(length));
    Rect::new(canvas.center().0 - w / 2.0, bottom - PLATE_H, w, PLATE_H)
}

/// Three groups: playing, going to a certain moment, and the sound, with lines
/// between them on a plate, unless they are on the floating bar.
fn video_bar(l: &mut Layout, bar: Rect, plate: bool) {
    const VOLUME: f32 = 92.0;
    let (edge, gap, apart) = if plate { (PLATE, LINE_W, 0.0) } else { (6.0, 0.0, TRAY_EDGE) };
    l.items.push((Id::VideoBar, bar));
    let mut put = |id, x: f32, w: f32| {
        l.items.push((id, Rect::new(x, bar.y + (bar.h - BTN_H) / 2.0, w, BTN_H)));
        x + w
    };
    let mut left = put(Id::Play, bar.x + PLATE, BTN_W);
    if bar.w >= 360.0 {
        left = put(Id::Repeat, left + apart, BTN_W);
    }
    let mut right = bar.right() - edge;
    if bar.w >= 490.0 {
        right -= VOLUME;
        put(Id::Volume, right, VOLUME);
    }
    right -= BTN_W;
    put(Id::Mute, right, BTN_W);
    let middle = Rect { x: left + gap, w: right - left - 2.0 * gap, ..bar };
    put(Id::Seek, middle.x + TIME_W, (middle.w - 2.0 * TIME_W).max(20.0));
    if plate {
        l.video_plate = Some(bar);
        let line = |x: f32| Rect::new(x - 0.5, bar.y + 10.0, 1.0, bar.h - 20.0);
        l.video_lines = vec![line(left + gap / 2.0), line(right - gap / 2.0)];
    }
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
            slides: true,
            text: 1.0,
            filmstrip: true,
            film_h: FILM_H,
            film_length: Strip::even(40, FILM_H).length(),
            panel: true,
            panel_w: PANEL_W,
            panel_copy: true,
            settings: false,
            settings_scroll: 0.0,
            excluded: 2,
            stored: true,
            scan: true,
            panel_text: false,
            busy: true,
            quick_draw: true,
            fullscreen: false,
            floating: false,
            tray_hidden: false,
            gallery: false,
            timeline: false,
            alike: false,
            people: false,
            person: false,
            tabs_w: [90.0, 100.0, 95.0, 120.0],
            map: None,
            spare_w: None,
            back_w: None,
            subfolders_w: None,
            searching: false,
            search_text: false,
            video: false,
            player: false,
            only_sound: false,
            length: 0.0,
            board: None,
            unsaved: false,
            rescue_w: None,
            empty: false,
            edit_w: 110.0,
            keep_w: 124.0,
            open_file_w: 160.0,
            faces: 0b111111,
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
                    let (subfolders_w, spare_w) = (Some(150.0), Some(190.0));
                    let l = layout(&Input { searching, subfolders_w, spare_w, ..i });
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
        for h in [MIN_H, 600.0, 2900.0] {
            let i = Input { settings: true, ..input(1000.0, h) };
            let l = layout(&i);
            let area = l.settings.unwrap();
            assert_eq!(l.settings_room == 0.0, h == 2900.0);
            // What is scrolled away does not take clicks.
            let single = |id| is_setting(id) && !matches!(id, Id::Choice(_));
            for (id, r) in l.items.iter().filter(|(id, _)| single(*id)) {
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
    fn drawing_tools_fit() {
        let sizes = [(MIN_W, MIN_H), (MIN_W, 900.0), (900.0, 1100.0), (1500.0, 800.0)];
        for ((w, h), n) in sizes.into_iter().flat_map(|s| (0..4).map(move |n| (s, n))) {
            let (floating, fullscreen) = (n % 2 == 1, n >= 2);
            let i = Input { floating, fullscreen, panel: false, ..input(w, h) };
            for board in [None, Some(None), Some(Some(Extra::Colors)), Some(Some(Extra::Thickness))]
            {
                let l = layout(&Input { board, ..i });
                let draw = l.rect(Id::Draw).unwrap();
                assert_eq!(l.hit(draw.center().0, draw.center().1), Some(Id::Draw));
                assert_eq!(l.board.is_some(), board.is_some());
                let ours = l.board.iter().chain(&l.beside).chain([&draw]);
                // Reaches a little closer to what is below than the picture.
                let area = Rect { h: l.canvas.h + GAP - EDGE, ..l.canvas };
                for r in ours {
                    assert_eq!(r.meet(area), *r, "{r:?} in {w} x {h}, {n}");
                    assert!(l.tray.is_none_or(|t| !overlaps(t, *r)), "{r:?} in {w} x {h}, {n}");
                }
                if let (Some(a), Some(b)) = (l.board, l.beside) {
                    assert!(!overlaps(a, b), "{w} x {h}, {n}");
                }
                for (id, r) in &l.items {
                    if matches!(id, Id::Tool(_) | Id::Extra(_)) {
                        assert_eq!(r.meet(l.board.unwrap()), *r);
                        assert_eq!(l.hit(r.center().0, r.center().1), Some(*id));
                    }
                    if matches!(id, Id::Ink(_) | Id::Hue | Id::Thickness) {
                        assert_eq!(r.meet(l.beside.unwrap()), *r);
                    }
                }
            }
        }
    }

    #[test]
    fn drawing_begins_right_above_the_filmstrip_button() {
        for (w, h) in [(1500.0, 800.0), (700.0, 1200.0)] {
            for board in [None, Some(None)] {
                let i = Input { filmstrip: false, panel: false, board, ..input(w, h) };
                let l = layout(&i);
                let (a, b) = (l.rect(Id::Draw).unwrap(), l.rect(Id::Filmstrip).unwrap());
                assert_eq!((a.x, a.w, a.h), (b.x, b.w, b.h));
                // The line above the status bar is in the middle between them.
                let line = h - STATUS_H + 0.5;
                assert!((line - a.bottom() - (b.y - line)).abs() < 1.1, "{a:?} {b:?}");
                let film = layout(&Input { filmstrip: true, ..i });
                let gap = film.film.unwrap().y - film.rect(Id::Draw).unwrap().bottom();
                assert_eq!(gap, EDGE + PLATE);
            }
        }
    }

    #[test]
    fn a_drawing_can_be_saved_at_any_width() {
        for w in [MIN_W, 679.0, 680.0, 900.0, 1600.0] {
            for floating in [false, true] {
                let l = layout(&Input { unsaved: true, floating, ..input(w, 700.0) });
                let plate = l.bright.unwrap();
                assert!(!overlaps(plate, l.title), "{:?} {plate:?} at {w}", l.title);
                assert!(l.islands.iter().all(|i| !overlaps(*i, plate)), "{w}");
                let (x, y) = l.rect(Id::KeepMenu).unwrap().center();
                assert_eq!(l.hit(x, y), Some(Id::KeepMenu));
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
            assert!(l.rect(Id::Print).is_none());
            assert_eq!(l.video_plate, Some(bar));
            for (id, r) in &l.items {
                if matches!(id, Id::Play | Id::Repeat | Id::Seek | Id::Mute | Id::Volume) {
                    assert_eq!(r.meet(bar), *r, "{id:?} at {w}");
                    assert!(l.video_lines.iter().all(|line| !overlaps(*line, *r)));
                }
            }
        }
    }

    #[test]
    fn useless_buttons_are_left_out() {
        for w in [MIN_W, 1500.0] {
            let i = Input { count: 1, slides: false, filmstrip: false, ..input(w, 700.0) };
            let l = layout(&i);
            assert!(l.rect(Id::Filmstrip).is_none() && l.rect(Id::Slideshow).is_none());
            assert!(l.rect(Id::Fit).is_some() && l.status.x < 20.0);
            let l = layout(&Input { fullscreen: true, ..i });
            assert_eq!(l.rect(Id::Fullscreen).unwrap().center().0, w / 2.0);

            let sound = Input { count: 9, video: true, player: true, only_sound: true, ..i };
            let l = layout(&sound);
            assert!(l.rect(Id::Filmstrip).is_some() && l.rect(Id::Slideshow).is_none());
            for id in [Id::Fit, Id::ZoomLabel, Id::ZoomIn, Id::Slider, Id::Ocr] {
                assert!(l.rect(id).is_none(), "{id:?}");
            }
            assert!(l.rect(Id::Info).is_some() && l.rect(Id::Fullscreen).is_some());
            let l = layout(&Input { floating: true, ..sound });
            assert!(l.rect(Id::ZoomLabel).is_none() && l.tray_lines.len() == 1);
        }
    }

    /// What lights up of a button is 2 pixels inside it.
    #[test]
    fn buttons_are_as_far_apart_as_from_the_edge() {
        for floating in [false, true] {
            let l = layout(&Input { floating, ..input(1500.0, 800.0) });
            let edge = |plate: Rect, id| l.rect(id).unwrap().x - plate.x;
            let gap = |a, b| l.rect(b).unwrap().x - l.rect(a).unwrap().right();
            if floating {
                let side = edge(l.tray.unwrap(), Id::Edit) + 2.0;
                assert_eq!(side, gap(Id::Edit, Id::Rotate) + 4.0);
            } else {
                let plate = l.islands.iter().find(|i| i.contains(EDGE + 60.0, EDGE + 9.0));
                let side = edge(*plate.unwrap(), Id::Edit) + 2.0;
                assert_eq!(side, gap(Id::Rotate, Id::Delete) + 4.0);
            }
            // These light up as a whole.
            let plate = *l.islands.iter().find(|i| i.right() == 1500.0 - EDGE).unwrap();
            assert_eq!(edge(plate, Id::Minimize), gap(Id::Minimize, Id::Maximize));
        }
    }

    #[test]
    fn choices_fit_into_their_row() {
        for text in [0.9, 1.0, 1.3] {
            let l = layout(&Input { settings: true, text, ..input(MIN_W, 1500.0) });
            for choice in Choice::ALL {
                let row = l.rect(Id::Choice(choice)).unwrap();
                for id in choice.values(0b111111) {
                    let r = l.rect(id).unwrap();
                    assert!(r.x > row.x && r.right() < row.right() && r.bottom() < row.bottom());
                    assert_eq!(l.hit(r.center().0, r.center().1), Some(id));
                }
            }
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
