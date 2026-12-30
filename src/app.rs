//! Application state and what every command does to it.
//!
//! Nothing here blocks or shows system UI. Whatever does (dialogs, resizing
//! the window, the Recycle Bin) is queued as an [`Effect`] and carried out by
//! `window.rs` once the state is no longer borrowed: those calls send messages
//! back to our own window while they run.

mod address;
mod atlas;
mod board;
mod deletion;
mod editor;
mod export;
pub mod flow;
mod info;
mod installing;
mod outside;
pub mod parts;
mod people;
mod prefs;
mod printing;
mod reading;
mod seeing;
mod updating;
mod waiting;
mod welcome;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Shell::IAssocHandler;

use crate::catalog::{
    Filters, Group, Heading, How, Known, Listing, Only, Place, Query, SMALL, SMALL_SIDES, Sort,
    within,
};
use crate::codes::Code;
use crate::decode::{Decoded, Exif, Frame, Orientation, Pixels, Tones};
use crate::drawing::{Point, Tool};
use crate::edit::Recipe;
use crate::fetch::Brain;
use crate::field::{Edit, Field};
use crate::folder::{self, Entry};
use crate::gallery::{Gallery, Look, SIZE, SIZES};
use crate::gfx::{Font, Gfx, Icon, Symbol, Texture};
use crate::i18n::{Strings, strings};
use crate::icons::{self, Pack};
use crate::loader::{Done, Job, Loader, MOVING_THREADS, THUMBS, TINY};
use crate::meaning::Pace;
use crate::ocr::Spot;
use crate::paint::Theme;
use crate::people::Person;
use crate::rescue::{self, Harm};
use crate::search::Engine;
use crate::seeker::Sight;
use crate::seeker::{Scan, Senses};
use crate::settings::{Backdrop, Bars, Language, Motion, Repeat, Scheme, Settings, Updates};
use crate::setup::Task;
use crate::shell::Locale;
use crate::sound::{BANDS, Bands};
use crate::strip::Strip;
use crate::ui::{self, Extra, Id, Layout, Rect, Room, Tab, Topic};
use crate::video::Player;
use crate::view::{self, Stage, View};
use crate::{shell, sizes};
pub use address::{MAX_RECENT, shortened};
use atlas::Atlas;
pub use board::{Board, INKS, TRAIL, Trail, rainbow};
pub use deletion::{About, FINDERS, NETWORKS, Question};
pub use editor::{Aspect, Control, EditCursor, Editor, Hold};
pub use export::{Export, PERCENTS, Step};
use flow::{DISSOLVE, Flow, TURN};
#[cfg(test)]
pub use info::Does;
pub use info::{Block, INFO_TOP, Info, SAMPLE_BYTES, SAMPLE_SIZE};
use outside::Tv;
use updating::Updater;
use waiting::{Batch, Fetching};

pub use reading::{TextScan, model_rows};
pub use seeing::Offered;

pub use prefs::Prefs;
pub use printing::{PrintStep, Printing};
pub use waiting::Notice;
pub use welcome::{ICONS8, Samples, Welcome};

/// Pictures decoded ahead on either side of the current one.
const PREFETCH: usize = 2;
/// Bytes of thumbnails kept in video memory before distant ones are dropped.
const MAX_THUMBS: usize = 300 << 20;
/// Bytes of GIFs that move in the gallery; any more stay still.
const MAX_MOVING: usize = 384 << 20;
/// Videos whose own volume is remembered.
pub const MAX_VOLUMES: usize = 500;
/// A file goes along when the pressed button has moved this far.
const DRAG_START: f32 = 6.0;
/// The caret of a text field appears and disappears this often.
const BLINK: Duration = Duration::from_millis(530);
/// Zooming the gallery by one step.
const GALLERY_ZOOM: f32 = 1.15;
/// How long unpacking thumbnails may hold up a single frame.
const UNPACKING: Duration = Duration::from_millis(4);
/// This close to the edge of the gallery, it scrolls while files are picked.
const CHOOSE_EDGE: f32 = 26.0;
/// How many thumbnails are let go of at once.
const FORGOTTEN: usize = 400;
/// A video starts after a moment, so that leafing past it stays quick.
const PLAY_DELAY: Duration = Duration::from_millis(60);
/// Its neighbours are opened when one stays at a file for longer than this.
const PREPARE_DELAY: Duration = Duration::from_millis(120);
/// A video takes this long to replace its thumbnail, which shows another moment.
const BLEND: Duration = Duration::from_millis(160);
/// Loading a gallery is only worth mentioning after this time.
const SLOW: Duration = Duration::from_millis(300);
/// How often Windows is told that somebody is watching.
const AWAKE: Duration = Duration::from_secs(20);
/// Seconds until a press has spread over its button.
const RIPPLE: f32 = 0.35;
const TOAST_TIME: Duration = Duration::from_millis(1800);
const TIP_DELAY: Duration = Duration::from_millis(550);
/// The same until the name of a file in the gallery is shown.
const NAME_DELAY: Duration = Duration::from_millis(1300);
/// The same until a menu opens beside another one.
const MENU_DELAY: Duration = Duration::from_millis(260);
/// How long the full-screen controls stay after the pointer stops.
const CONTROLS_TIME: Duration = Duration::from_millis(2500);
/// The same once the pointer has left the video.
const LEAVE_TIME: Duration = Duration::from_millis(350);
/// A second click this soon after a picture was opened from the gallery was
/// meant for the gallery.
const DOUBLE_CLICK: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Timer {
    Animation = 1,
    Slide,
    Tip,
    Controls,
    Toast,
    Play,
    Slow,
    /// The next frame of a GIF in the gallery or the filmstrip.
    Moving,
    Caret,
    /// Get the videos next to the current file ready.
    Prepare,
    /// The pointer has left the menu that another one opened.
    Menu,
    /// The pointer rests on a file in the gallery.
    Name,
    /// What has ended has been told for long enough.
    News,
    /// The sign for work in the background turns.
    Spin,
    /// Ask for the map again.
    Map,
    /// Whether there is a newer version.
    Update,
}

impl Timer {
    pub const ALL: [Self; 16] = [
        Self::Animation,
        Self::Slide,
        Self::Tip,
        Self::Controls,
        Self::Toast,
        Self::Play,
        Self::Slow,
        Self::Moving,
        Self::Caret,
        Self::Prepare,
        Self::Menu,
        Self::Name,
        Self::News,
        Self::Spin,
        Self::Map,
        Self::Update,
    ];
}

pub enum Effect {
    Close,
    Minimize,
    ToggleMaximize,
    ToggleFullscreen,
    Title(String),
    SetTimer(Timer, Duration),
    StopTimer(Timer),
    Capture(bool),
    ShowOpenDialog,
    Recycle(Vec<PathBuf>),
    /// Deletes files for good.
    Destroy(Vec<PathBuf>),
    /// Bring files back, and tell `on_restored`.
    Restore(Vec<shell::Recycled>),
    /// Let the user drag files to another program.
    DragOut(Vec<PathBuf>),
    /// Let the user choose a folder and give it to `exclude`.
    AskFolder,
    /// Let the user choose a picture and give it to `borrow_from`.
    AskPicture,
    /// Put the original in the place of this picture, and tell `on_reverted`.
    Revert(PathBuf),
    /// Write a file, and tell `on_saved`.
    Save(shell::Save),
    SaveSettings,
    /// Puts this program among those of the user, and tells `on_installed`.
    Install {
        on_desktop: bool,
    },
    /// Takes it away, and tells `on_removed`.
    Uninstall {
        forget: bool,
    },
    Launch(PathBuf),
    /// Windows asks which program is to open pictures.
    MakeDefault,
    /// Deletes the icons, and says so if that does not work.
    DropIcons {
        tell: bool,
    },
    Edit(PathBuf),
    /// The driver of a printer has questions of its own.
    AskDriver,
    /// Where printers are added.
    PrinterSettings,
    Share(PathBuf),
    Reveal(PathBuf),
    Wallpaper(PathBuf),
    Properties(PathBuf),
    ListHandlers(PathBuf),
    OpenWith(IAssocHandler, PathBuf),
    OpenWithDialog(PathBuf),
    Backdrop(Backdrop),
    /// What Windows draws around the window, and Mica.
    Frame {
        dark: bool,
    },
    CopyText(String, &'static str),
    /// Give the text on the clipboard to `type_text`.
    Paste,
    /// With the pixels, if it is a single picture.
    CopyFiles(Vec<PathBuf>, Option<Pixels>),
    /// Open a page in the browser.
    OpenLink(String),
    LookForDevices,
    /// Open a video, start it if videos start at once, and give it to `on_player`.
    Play(PathBuf),
    /// Open a video without playing it and give it to `on_prepared`.
    Prepare(PathBuf),
    KeepAwake,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Edit,
    Rotate(u8),
    Delete,
    Print,
    Share,
    MoreMenu,
    OpenWithMenu,
    OpenWith(usize),
    ChooseApp,
    /// Where to search the web for the picture.
    SearchMenu,
    FindWith(Engine),
    /// The devices files can be shown on.
    CastMenu,
    LookAgain,
    CastTo(usize),
    StopCasting,
    WirelessDisplay,
    /// Opens the page where problems are reported.
    Issues,
    OpenFile,
    Copy,
    CopyPath,
    CopyAllText,
    /// Only text: never the picture, as long as the text of it is shown.
    CopyPicked,
    Reveal,
    Wallpaper,
    Properties,
    /// Open the window for saving in another format, or size.
    SaveAs,
    Resize,
    /// Something in that window.
    Export(Step),
    Printing(PrintStep),
    /// Between the picture and the gallery it is in, both ways.
    Gallery,
    Home,
    Crumb(u8),
    /// To the folder above, in the gallery.
    Up,
    /// Up or down by rows, in the gallery.
    Row(isize),
    /// Opens the selected picture of the gallery.
    Open,
    SortMenu,
    GroupMenu,
    LookMenu,
    FormatMenu,
    /// From no folders inside to those one level down, to all of them.
    Subfolders,
    Search,
    ClearSearch,
    /// Whether pictures are also found by what they show, and how fast they are
    /// looked at for that.
    Clever,
    Scan(Pace),
    /// Whether they are also found by what is written on them.
    FindText,
    /// Shows pictures like the current one.
    Alike,
    /// Shows everything at a place, or what is nearly the same.
    Tab(Tab),
    /// Chooses what is there more than once, or deletes what is chosen.
    Spare,
    /// Tells how far the work in the background is.
    Busy,
    /// Asks for one more folder to be hidden, in the question about that.
    HideOther,
    /// Turns the path into a field to type into.
    EditPath,
    /// Goes to a folder from the list below that field.
    Offer(usize),
    /// Changes what the mouse wheel does.
    Wheel,
    /// Shadows and light behind the pictures, or none.
    Shades,
    /// Round corners of the picture, or none.
    Rounded,
    Bars(Bars),
    /// Puts the floating bar away, or brings it back.
    TrayToggle,
    /// In the menu of the zoom: the row with the slider.
    ZoomSlider,
    /// Shows or hides pictures that are only icons.
    Small,
    /// Up to which size they are icons.
    /// Videos start as soon as they are opened, or wait.
    Autoplay,
    /// Whether deleting several files has to be confirmed.
    AskDelete,
    /// What to do about the question on screen.
    Answer(bool),
    NotAgain,
    /// Brings back what was deleted last.
    Undo,
    /// The same for a step of a drawing that was taken back.
    Redo,
    /// Opens or closes the tools for drawing, and what they do.
    Draw,
    Take(Tool),
    Extra(Extra),
    Ink(u8),
    /// Saves the picture with what was drawn on it.
    Keep {
        copy: bool,
    },
    KeepMenu,
    /// Reads what is left of a damaged picture.
    Rescue,
    /// Everything about editing, see `editor`.
    EditClose,
    EditPanel,
    Compare,
    Past(u8),
    Room(Room),
    Cell(u8),
    SetAspect(Aspect),
    Borrow,
    StopBorrowing,
    /// Downloads what a room needs, or does without.
    Get,
    Later,
    /// Keeps the edits for other pictures, and applies them to those chosen.
    CopyEdits,
    ApplyEdits,
    Revert,
    NoticeStop,
    /// Whether one can draw without opening the editor.
    QuickDraw,
    DeleteStored,
    /// Downloads one of the networks, or deletes it.
    Model(u8),
    /// One of the networks offered in a question.
    Want(u8),
    /// All videos equally loud, or as they are.
    Even,
    /// Icons of the sites that codes lead to.
    SiteIcons,
    MapOn,
    /// Opens the page of those who have made the map.
    MapCredit,
    /// Opens the pictures at one place of the map, or brings them closer.
    OpenPin(usize),
    NearPin(usize),
    /// Goes where the code under the pointer leads.
    OpenCode,
    /// Shows all pictures of the person the pointer is at.
    OpenFace,
    /// Back to everybody.
    AllPeople,
    ShowPerson(crate::people::Id),
    /// Hides them, or shows them again.
    HidePerson(crate::people::Id, bool),
    /// Whether people on pictures are pointed out.
    FaceNames,
    /// Whether deleted files are gone for good.
    ForGood,
    /// Picks all of the text that was read.
    PickAll,
    CopyMarkdown,
    /// Asks for a folder that no gallery is to show.
    Exclude,
    /// Shows the excluded folder with this number again.
    Include(u8),
    /// Opens the page of those who drew the icons.
    Credit,
    Terms,
    /// Which font texts are in.
    Face(u8),
    /// The terms for the icons are accepted, or not any more.
    Consent,
    /// Something else in the settings, and what is set there.
    Topic(Topic),
    Motion(Motion),
    Slide(u8),
    Updates(Updates),
    CheckNow,
    /// The button on the card about a newer version.
    Renew,
    Enlarge,
    Endless,
    /// Everything is to be as it was at first.
    Reset,
    /// Shows the window that welcomes people; what follows is only in there.
    Welcome,
    SetUp,
    Usual,
    Backward,
    Onward,
    Ahead(u8),
    /// About being one of the user's programs.
    Install,
    Launch,
    Uninstall,
    Mark,
    MakeDefault,
    SortBy(Sort),
    Descending(bool),
    GroupBy(Group),
    River(bool),
    /// Shows or hides the format with this number in the list.
    Format(usize),
    /// Shows or hides all pictures, or all videos.
    Kind {
        videos: bool,
    },
    /// What the menu of a thumbnail offers, with the file it belongs to.
    On(Deed),
    PlayPause,
    /// By so many seconds.
    Skip(f32),
    Mute,
    /// Whether the video begins again at its end, or another one.
    Repeat,
    Louder(f32),
    Filmstrip,
    Slideshow,
    Info,
    Ocr,
    Settings,
    Scheme(Scheme),
    Backdrop(Backdrop),
    Language(Language),
    /// In percent.
    UiScale(u8),
    TextScale(u8),
    ClosePanel,
    FilmPage(f32),
    Fit,
    ZoomMenu,
    ZoomTo(f32),
    ZoomStep(f32),
    Fullscreen,
    Go(isize),
    First,
    Last,
    Minimize,
    Maximize,
    Close,
    Escape,
}

pub struct Animation {
    frames: Vec<Frame>,
    at: usize,
}

/// A GIF that moves in the gallery.
struct Moving {
    side: i32,
    /// None if it turned out not to move.
    frames: Vec<Frame>,
    at: usize,
    due: Instant,
    bitmap: Option<ID2D1Bitmap1>,
}

impl Moving {
    fn bytes(&self) -> usize {
        self.frames.iter().map(|f| f.pixels.data.len()).sum()
    }
}

/// A decoded picture on the GPU.
pub struct Picture {
    pub size: (u32, u32),
    pub orientation: Orientation,
    pub format: &'static str,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
    pub texture: Texture,
    /// Bitmap pixels per image pixel; 1 at full resolution.
    pub detail: f32,
    pub full: bool,
    /// Brightness along the edges, if it was looked at.
    edge: Option<f32>,
    /// Of photos, for the information about them.
    pub tones: Option<Tones>,
    animation: Option<Animation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Info,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Open,
    Reveal,
    Copy,
    CopyPath,
    Properties,
    Delete,
    /// Leaves a folder out of the gallery.
    Hide,
    /// Shows pictures that are like this one.
    Alike,
}

pub struct MenuItem {
    pub icon: Option<Icon>,
    pub label: String,
    pub keys: String,
    pub action: Action,
    pub line_above: bool,
    /// For choices: whether this one is in effect. Its tick replaces the icon.
    pub checked: Option<bool>,
}

pub struct Menu {
    pub owner: Id,
    pub rect: Rect,
    /// This many items at the start are buttons in a row, without labels.
    pub buttons: usize,
    /// The pointer has rested on one of them: tell what it does.
    pub tip: bool,
    pub items: Vec<MenuItem>,
    pub selected: Option<usize>,
    /// The menu beside it, from which it was opened.
    pub parent: Option<Box<Menu>>,
    /// The item of that menu which leads to this one.
    from: usize,
    /// The pointer is elsewhere, so this one is about to close.
    leaving: bool,
    /// Height of all items together, and how far they are scrolled.
    height: f32,
    scroll: f32,
}

/// Their licence asks for a link in the application.
pub const ICONS_BY: &str = "https://icons8.com";
/// Who has made the map, as they want it to be said.
pub const MAP_CREDIT: &str = "OpenFreeMap © OpenMapTiles, OpenStreetMap";
const MAP_TERMS: &str = "https://www.openstreetmap.org/copyright";
pub const ICON_TERMS: &str = "https://icons8.com/license";
pub const ISSUES: &str = "https://github.com/0MDP/Mite/issues";

pub const MENU_ROW: f32 = 36.0;
pub const MENU_PAD: f32 = 5.0;
pub const MENU_LINE: f32 = 9.0;
/// Height of the buttons on top of a menu.
const MENU_BUTTON: f32 = 40.0;

impl Menu {
    pub fn row(&self, index: usize) -> Rect {
        let (n, all) = (self.buttons, self.rect.inset(MENU_PAD));
        let y = all.y - self.scroll;
        if index < n {
            let w = all.w / n as f32;
            return Rect::new(all.x + index as f32 * w, y, w, MENU_BUTTON);
        }
        let lines = self.items[..=index].iter().filter(|i| i.line_above).count() as f32;
        let above = if n > 0 { MENU_BUTTON } else { 0.0 };
        let y = y + above + (index - n) as f32 * MENU_ROW + lines * MENU_LINE;
        Rect { y, h: MENU_ROW, ..all }
    }

    /// What lights up of one of the buttons in the first row: as far from the next
    /// one as from the edge.
    pub fn button(&self, index: usize) -> Rect {
        let r = self.row(index);
        let step = (r.w * self.buttons as f32 + MENU_PAD) / self.buttons as f32;
        let x = r.x - index as f32 * (r.w - step);
        Rect { x, w: step - MENU_PAD, h: r.h - MENU_PAD, ..r }
    }

    fn covers(&self, x: f32, y: f32) -> bool {
        self.rect.contains(x, y) || self.parent.as_ref().is_some_and(|p| p.covers(x, y))
    }

    /// Another item of the menu beside it.
    fn other_in_parent(&self, x: f32, y: f32) -> Option<usize> {
        let p = self.parent.as_ref().filter(|_| !self.rect.contains(x, y))?;
        p.at(x, y).filter(|i| *i != self.from)
    }

    fn scroll_to(&mut self, scroll: f32) {
        self.scroll = scroll.clamp(0.0, (self.height - self.rect.h).max(0.0));
    }

    fn leads_on(&self, index: usize) -> bool {
        self.items[index].action.leads_on()
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.rect.contains(x, y) {
            return None;
        }
        (0..self.items.len()).find(|i| self.row(*i).contains(x, y))
    }
}

enum Drag {
    /// Draws or erases; the last point of the picture. `kept` says that this can
    /// be undone already.
    Draw {
        last: Point,
        kept: bool,
    },
    Thickness,
    Hue,
    /// Selects in the field that has this name.
    Typed(Id),
    /// Picks some of the text on the picture, beginning here.
    Text {
        from: Spot,
        moved: bool,
    },
    /// Picks what lies between two files in the gallery.
    Choose {
        from: usize,
        to: usize,
        before: HashSet<PathBuf>,
    },
    Picture {
        from: (f32, f32),
    },
    /// The map: where the pointer was and when, and how fast it goes.
    Map {
        last: (f32, f32),
        when: Instant,
        pace: (f32, f32),
        moved: bool,
    },
    Slider,
    /// Holds the scroll bar's thumb this far from its left end.
    FilmBar {
        grip: f32,
    },
    GalleryBar {
        grip: f32,
    },
    Timeline,
    /// Goes on playing afterwards if it did before.
    Seek {
        playing: bool,
    },
    Volume,
    DefaultVolume,
    IconSide,
    Quality,
    /// The picture in the window for saving.
    Preview {
        from: (f32, f32),
    },
    /// Holds the edge of the panel this far from where it is.
    PanelEdge {
        grip: f32,
    },
    /// Something in the editor.
    Edit(Hold),
    /// The handle of the filmstrip, taken at this height of the strip and `y`.
    FilmGrip {
        from: (f32, f32),
        moved: bool,
    },
}

/// Part of the path above a gallery.
pub struct Crumb {
    pub label: String,
    pub place: Place,
}

/// A program in the "Open with" menu.
struct Program {
    icon: Option<Texture>,
    open: IAssocHandler,
}

#[derive(Default)]
struct Thumb {
    /// `None` while loading, or if there is no thumbnail.
    texture: Option<Texture>,
    /// Size that is here, and the size asked for last.
    have: i32,
    asked: i32,
    /// Of a video, in seconds.
    length: Option<f64>,
    /// Brightness along the edges.
    edge: f32,
}

impl Thumb {
    fn bytes(&self) -> usize {
        self.texture.as_ref().map_or(0, |t| {
            let (w, h) = t.size();
            (w * h * 4.0) as usize
        })
    }
}

/// What a video looks and sounds like at the moment, while that is shown.
pub struct Live {
    /// The frame that was looked at last, and when.
    frame: u64,
    looked: Option<Instant>,
    /// What the numbers on screen are moving to.
    tones: Option<Tones>,
    pub sound: Bands,
}

impl Default for Live {
    fn default() -> Self {
        Self { frame: 0, looked: None, tones: None, sound: [0.0; BANDS] }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Folder(usize),
    /// In the list of everybody.
    Person(usize),
    Picture(usize),
    /// Keeps only the first of those from here on that are nearly the same.
    KeepBest(usize),
}

#[derive(Clone, Copy, PartialEq)]
struct Laid {
    size: (u32, u32),
    scale: f32,
    fullscreen: bool,
    /// The middle of the picture, on the screen.
    middle: (f32, f32),
}

pub struct App {
    pub gfx: Option<Gfx>,
    pub loader: Loader,
    pub s: &'static Strings,
    pub theme: Theme,
    pub scheme: Scheme,
    pub backdrop: Backdrop,
    /// Client size in pixels, and pixels per layout unit.
    pub size: (u32, u32),
    pub scale: f32,
    /// What Windows asks for, and what the user makes of it, in percent.
    dpi: f32,
    pub ui_scale: u8,
    pub text_scale: u8,
    pub language: Language,
    /// For dates.
    pub locale: Locale,
    pub layout: Layout,

    pub files: Vec<Entry>,
    /// Their proportions, see `sizes`, and where that puts them in the filmstrip.
    aspects: Vec<f32>,
    pub strip: Strip,
    /// Like `list_id`, for the files of the filmstrip.
    film_id: u64,
    pub current: Option<PathBuf>,
    /// Where `current` was found last; checked before searching all files.
    at: Cell<usize>,
    pub gallery: Gallery,
    /// The gallery is on screen, not a picture.
    pub browsing: bool,
    pub crumbs: Vec<Crumb>,
    pub how: How,
    pub look: Look,
    pub search: Field,
    /// The name of a person.
    pub who: Field,
    person: Option<Person>,
    /// None for those of whom there is no picture any more.
    pub portraits: HashMap<crate::people::Id, Option<Texture>>,
    /// Holds the path only while it is typed.
    pub path: Field,
    /// Folders listed below the path, and where one went by typing before.
    offers: Vec<PathBuf>,
    recent: Vec<PathBuf>,
    /// Folders that no gallery shows.
    pub excluded: Vec<PathBuf>,
    /// The folders inside the one that was typed last.
    inside: Option<(PathBuf, Vec<PathBuf>)>,
    usual: OnceCell<Vec<address::Usual>>,
    /// The caret is in its visible half second.
    pub caret: bool,
    /// Numbers of photos, videos and hidden files in the gallery.
    pub counts: (usize, usize, usize),
    /// How many of the pictures are icons, and what was asked for that.
    small: Option<(Query, usize)>,
    /// Show the start of the next list that arrives.
    rewind: bool,
    /// Loading the gallery takes a while.
    pub slow: bool,
    /// Tells answers about an old list from those about the current one.
    list_id: u64,
    /// The gallery `files` come from, if not simply from the folder.
    source: Option<Place>,
    pressed_item: Option<Item>,
    pressed_at: (f32, f32),
    /// These keys were held down when the button was pressed.
    pub ctrl: bool,
    pub shift: bool,
    /// Files that were picked in the gallery to do something with all of them.
    chosen: HashSet<PathBuf>,
    /// The one picked last: with Shift, everything from there on is.
    anchor: Option<PathBuf>,
    /// The file in the gallery whose name is shown.
    pub named: Option<usize>,
    opened: Option<Instant>,
    pictures: HashMap<PathBuf, Picture>,
    errors: HashMap<PathBuf, String>,
    /// Videos no program could play, because a part of the file is missing.
    harmed: HashMap<PathBuf, Harm>,
    pending: HashSet<Job>,
    thumbs: HashMap<PathBuf, Thumb>,
    /// Thumbnails that are still to be unpacked, and when that was done last.
    arrived: VecDeque<Done>,
    unpacked: Option<Instant>,
    /// The gallery was scrolled: the next frame asks for what it needs.
    scrolled: bool,
    moving: HashMap<PathBuf, Moving>,
    /// Quarter turns made here; files are never modified.
    turns: HashMap<PathBuf, u8>,

    /// Plays the current file, if it is a video.
    pub video: Option<Player>,
    /// It is known which device videos can be drawn with.
    can_play: bool,
    /// Videos next to the current file, waiting at their first frame, and those
    /// that are being opened.
    prepared: Vec<Player>,
    preparing: HashSet<PathBuf>,
    /// When the current video took the place of its thumbnail.
    begun: Option<Instant>,
    /// The thumbnail was shown in the meantime.
    waited: bool,
    pub volume: f32,
    pub muted: bool,
    /// Of videos without a volume of their own, and the others.
    pub default_volume: f32,
    volumes: Vec<(PathBuf, f32)>,
    pub autoplay: bool,
    pub repeat: Repeat,
    /// It was still playing a moment ago, and where.
    played: Option<f64>,
    /// The video follows another one that has come to its end.
    follows: bool,
    awake: Option<Instant>,

    pub wheel_leafs: bool,
    /// Shadows and light behind the pictures.
    pub shades: bool,
    /// Round corners of the picture.
    pub rounded: bool,
    pub bars: Bars,
    /// Until it is brought back, or the program ends.
    pub tray_hidden: bool,
    /// How far the settings are scrolled, and how far they are going to be.
    pub settings_scroll: f32,
    settings_target: f32,
    filters: Filters,
    /// How strongly pictures in the gallery or the filmstrip are lit by the pointer.
    lit: HashMap<usize, f32>,
    /// Parts of a step of the wheel that touchpads have sent so far.
    wheel_rest: f32,
    pub view: View,
    pub filmstrip: bool,
    /// The height it is to have, if the window has room for that.
    film_h: f32,
    panel_w: f32,
    pub film_scroll: f32,
    film_target: f32,
    pub panel: Option<Panel>,
    pub exif: Option<(PathBuf, Exif)>,
    pub text: TextScan,
    /// How many times something was read, to tell what is outdated.
    reads: u64,
    /// The part of the text that is picked.
    picked: Option<(Spot, Spot)>,
    /// The text as it is in the panel.
    pub passages: Vec<reading::Passage>,
    /// What codes were found in a file that is turned this often.
    codes: Option<(PathBuf, u8, Vec<Code>)>,
    /// The one the pointer is at, and how wide its card is.
    code_over: Option<(usize, f32)>,
    /// Who is on a picture, and which of them the pointer is at, with the width of
    /// the card for them.
    sights: Option<(PathBuf, Vec<Sight>)>,
    face_over: Option<(usize, f32)>,
    pub face_names: bool,
    /// Deleted files do not go to the Recycle Bin.
    pub for_good: bool,
    /// Icons of the sites they lead to, if they have one, and whether to ask.
    pub sites: HashMap<String, Option<Texture>>,
    pub site_icons: bool,
    asked_text: bool,
    asked_search: bool,
    /// The pictures that are looked at to find them by what they show, how many of
    /// them are left and how many there are, and when a search has last used that.
    /// The last one tells whether they are looked at, or only counted.
    looked_at: Option<(Known, Vec<PathBuf>, Senses, bool)>,
    pub unseen: Scan,
    sought: Instant,
    /// Whether that is wanted, how fast it may be done, and whether it was put off.
    clever: bool,
    /// Whether they are also found by what is written on them, once that is known.
    pub find_text: Option<bool>,
    /// Which of the files at a place the gallery shows.
    pub only: Only,
    /// What one has stepped back from, the last one first to be returned to.
    ahead: Vec<Only>,
    /// Galleries one has come from, with how far down one was, and those one has stepped
    /// back from.
    trail: Vec<(Place, f32)>,
    onward: Vec<(Place, f32)>,
    /// Where to go on in the gallery that is about to be listed.
    resume: Option<f32>,
    /// How far down one was in the tabs of this gallery that were left.
    left_at: Vec<(Only, f32)>,
    /// What the keyboard has got to, unless that is the picture or the gallery itself.
    pub focus: Option<parts::What>,
    /// What painting has told about the parts of the window.
    drawn: RefCell<parts::Drawn>,
    /// There is a timeline beside the gallery.
    railed: bool,
    scan_on: Option<PathBuf>,
    /// How far the sign for it has turned, 0 to 1.
    pub spin: f32,
    pub scan: Option<Pace>,
    put_off: bool,
    /// A card tells how far it is.
    scan_card: bool,
    /// After the questions, something is going to be typed.
    then_type: bool,
    /// The last press on a button: where it was, and how far it has spread.
    pub ripple: Option<(Id, (f32, f32), f32)>,
    /// Whether all videos are to be equally loud, how loud they are, and what the
    /// sound of the current one is multiplied with.
    pub even: bool,
    loud: HashMap<PathBuf, f32>,
    gain: f32,
    /// Frames of videos that were looked up in the web.
    finds: u64,
    pub text_scroll: f32,
    pub menu: Option<Menu>,
    /// The menu beside which the next one is to open.
    beside: Option<Menu>,
    pub tv: Tv,
    pub board: Board,
    /// The current file turned out to have sound, but no picture.
    pub only_sound: bool,
    /// Size and date of the current file, if there is no picture that knows them.
    basics: Option<(PathBuf, u64, Option<SystemTime>)>,
    pub live: Live,
    /// A picture is about to be saved in another format or size.
    pub export: Option<Export>,
    /// The current picture is about to be printed.
    pub printing: Option<Printing>,
    printed: printing::Habits,
    /// What the driver was told in its own window is still to be looked at.
    asked_driver: bool,
    /// Whether to delete several files, and whether that is asked at all.
    pub question: Option<Question>,
    pub editor: Option<Editor>,
    /// Edits for other pictures.
    copied: Option<Recipe>,
    batch: Option<Batch>,
    fetching: Option<Fetching>,
    fetch_next: VecDeque<Brain>,
    news: Option<Notice>,
    pub updates: Updates,
    updates_asked: u64,
    pub updater: Updater,
    pub quick_draw: bool,
    /// What is asked the first time.
    pub welcome: Option<Welcome>,
    /// This window is only there to install or to remove Mite. It leaves no trace.
    pub setup: bool,
    /// The settings are open, and what they were about the last time.
    pub prefs: Option<Prefs>,
    last_topic: Topic,
    pub samples: Samples,
    /// Which font texts are in, and which there are, a bit for each.
    pub face: u8,
    pub faces: u8,
    /// Whether the terms for the icons are accepted, and the icons.
    pub icons: Option<bool>,
    /// Whether a map may be downloaded, and the map.
    pub map: Option<bool>,
    pub atlas: Atlas,
    pub pack: Option<Rc<Pack>>,
    /// Bytes of the originals, and which networks there are.
    pub stored: u64,
    pub models: [bool; Brain::ALL.len()],
    pub ask_delete: bool,
    /// What can be brought back, the last at the end.
    recycled: Vec<Vec<shell::Recycled>>,
    /// Files are being replaced; what is in the folder has to wait.
    saving: bool,
    programs: Vec<Program>,

    pub mouse: Option<(f32, f32)>,
    pub hover: Option<Id>,
    pub pressed: Option<Id>,
    /// Hover highlight per control, 0 to 1, eased.
    pub glow: HashMap<Id, f32>,
    pub tip: Option<Id>,
    drag: Option<Drag>,
    pub toast: Option<String>,
    /// Whether things move, and what is moving.
    pub motion: Motion,
    pub flow: Flow,
    /// What the place of the picture depended on when it got there.
    laid: Option<Laid>,
    /// Seconds a picture is shown in a slideshow.
    pub slide: u8,
    /// Small pictures are enlarged until they fill the window.
    pub enlarge: bool,
    /// After the last picture comes the first one.
    pub endless: bool,

    pub fullscreen: bool,
    pub maximized: bool,
    minimized: bool,
    pub controls: bool,
    /// The pointer has left the video, and its controls are about to go.
    leaving: bool,
    /// The file the menu of a thumbnail belongs to.
    target: Option<PathBuf>,
    pub slideshow: bool,
    last_frame: Option<Instant>,
    pub dirty: bool,
    pub effects: Vec<Effect>,
}

impl App {
    pub fn new(loader: Loader, s: &'static Strings, theme: Theme, settings: Settings) -> Self {
        Self {
            gfx: None,
            loader,
            s,
            theme,
            scheme: settings.scheme,
            backdrop: settings.backdrop,
            size: (0, 0),
            scale: 1.0,
            dpi: 1.0,
            ui_scale: settings.ui_scale,
            text_scale: settings.text_scale,
            welcome: None,
            setup: false,
            prefs: None,
            last_topic: Topic::Looks,
            samples: Samples::default(),
            face: settings.face,
            faces: 1,
            icons: settings.icons,
            map: settings.map,
            atlas: Atlas::default(),
            pack: (settings.icons != Some(false)).then(|| icons::load(Symbol::COUNT)).flatten(),
            language: settings.language,
            locale: Locale::new(settings.language.locale()),
            layout: Layout::default(),
            files: Vec::new(),
            aspects: Vec::new(),
            strip: Strip::default(),
            film_id: 0,
            current: None,
            at: Cell::new(0),
            gallery: Gallery::new(Place::Home),
            browsing: true,
            crumbs: Vec::new(),
            how: settings.how,
            look: settings.look,
            search: Field::default(),
            who: Field::default(),
            person: None,
            portraits: HashMap::new(),
            path: Field::default(),
            offers: Vec::new(),
            recent: settings.recent,
            excluded: settings.excluded,
            inside: None,
            usual: OnceCell::new(),
            caret: false,
            counts: (0, 0, 0),
            small: None,
            rewind: false,
            slow: false,
            list_id: 0,
            source: None,
            pressed_item: None,
            pressed_at: (0.0, 0.0),
            ctrl: false,
            shift: false,
            chosen: HashSet::new(),
            anchor: None,
            named: None,
            opened: None,
            pictures: HashMap::new(),
            errors: HashMap::new(),
            harmed: HashMap::new(),
            pending: HashSet::new(),
            thumbs: HashMap::new(),
            arrived: VecDeque::new(),
            unpacked: None,
            scrolled: false,
            moving: HashMap::new(),
            turns: HashMap::new(),
            video: None,
            can_play: false,
            prepared: Vec::new(),
            preparing: HashSet::new(),
            begun: None,
            waited: false,
            volume: settings.volume,
            muted: settings.muted,
            default_volume: settings.volume,
            volumes: settings.volumes,
            autoplay: settings.autoplay,
            repeat: settings.repeat,
            played: None,
            follows: false,
            awake: None,
            wheel_leafs: settings.wheel_leafs,
            shades: settings.glow,
            rounded: settings.rounded,
            bars: settings.bars,
            tray_hidden: false,
            settings_scroll: 0.0,
            settings_target: 0.0,
            filters: settings.filters,
            lit: HashMap::new(),
            wheel_rest: 0.0,
            view: View::default(),
            filmstrip: settings.filmstrip,
            film_h: settings.film_h,
            panel_w: settings.panel_w,
            film_scroll: 0.0,
            film_target: 0.0,
            panel: None,
            exif: None,
            text: TextScan::None,
            reads: 0,
            picked: None,
            passages: Vec::new(),
            codes: None,
            code_over: None,
            sights: None,
            face_over: None,
            face_names: settings.face_names,
            for_good: settings.for_good,
            sites: HashMap::new(),
            site_icons: settings.site_icons,
            asked_text: settings.asked_text,
            asked_search: settings.asked_search,
            looked_at: None,
            unseen: Scan::default(),
            sought: Instant::now(),
            clever: settings.clever,
            find_text: settings.find_text,
            only: Only::Everything,
            ahead: Vec::new(),
            trail: Vec::new(),
            onward: Vec::new(),
            resume: None,
            left_at: Vec::new(),
            focus: None,
            drawn: RefCell::default(),
            railed: false,
            scan_on: settings.scan_on,
            spin: 0.0,
            scan: settings.scan,
            put_off: settings.put_off,
            scan_card: false,
            then_type: false,
            ripple: None,
            even: settings.even,
            loud: HashMap::new(),
            gain: 1.0,
            finds: 0,
            text_scroll: 0.0,
            menu: None,
            beside: None,
            tv: Tv::default(),
            board: Board::default(),
            only_sound: false,
            basics: None,
            live: Live::default(),
            export: None,
            printing: None,
            printed: printing::Habits::with(settings.printer),
            asked_driver: false,
            question: None,
            editor: None,
            copied: None,
            batch: None,
            fetching: None,
            fetch_next: VecDeque::new(),
            news: None,
            quick_draw: settings.quick_draw,
            stored: 0,
            models: Default::default(),
            ask_delete: settings.ask_delete,
            recycled: Vec::new(),
            saving: false,
            programs: Vec::new(),
            mouse: None,
            hover: None,
            pressed: None,
            glow: HashMap::new(),
            tip: None,
            drag: None,
            toast: None,
            motion: settings.motion,
            flow: Flow::default(),
            laid: None,
            slide: settings.slide,
            updates: settings.updates,
            updates_asked: settings.updates_asked,
            updater: Updater::default(),
            enlarge: settings.enlarge,
            endless: settings.endless,
            fullscreen: false,
            maximized: false,
            minimized: false,
            controls: false,
            leaving: false,
            target: None,
            slideshow: false,
            last_frame: None,
            dirty: true,
            // An update has brought them along again.
            effects: Vec::from_iter(
                (settings.icons == Some(false)).then_some(Effect::DropIcons { tell: false }),
            ),
        }
    }

    /// What is remembered until the next start, apart from the window's place.
    pub fn settings(&self) -> Settings {
        Settings {
            window: None,
            maximized: false,
            printer: self.printed.printer.clone(),
            filmstrip: self.filmstrip,
            scheme: self.scheme,
            backdrop: self.backdrop,
            language: self.language,
            ui_scale: self.ui_scale,
            text_scale: self.text_scale,
            face: self.face,
            icons: self.icons,
            map: self.map,
            how: self.how.clone(),
            look: self.look,
            film_h: self.film_h,
            panel_w: self.panel_w,
            ask_delete: self.ask_delete,
            volume: self.default_volume,
            volumes: self.volumes.clone(),
            autoplay: self.autoplay,
            repeat: self.repeat,
            muted: self.muted,
            wheel_leafs: self.wheel_leafs,
            glow: self.shades,
            rounded: self.rounded,
            quick_draw: self.quick_draw,
            even: self.even,
            site_icons: self.site_icons,
            face_names: self.face_names,
            for_good: self.for_good,
            asked_text: self.asked_text,
            asked_search: self.asked_search,
            clever: self.clever,
            find_text: self.find_text,
            scan: self.scan,
            put_off: self.put_off,
            scan_on: self.scan_on.clone(),
            others: Vec::new(),
            motion: self.motion,
            slide: self.slide,
            updates: self.updates,
            updates_asked: self.updates_asked,
            enlarge: self.enlarge,
            endless: self.endless,
            bars: self.bars,
            filters: self.filters.clone(),
            recent: self.recent.clone(),
            excluded: self.excluded.clone(),
        }
    }

    // ---- Geometry ----

    pub fn width(&self) -> f32 {
        self.size.0 as f32 / self.scale
    }

    pub fn height(&self) -> f32 {
        self.size.1 as f32 / self.scale
    }

    /// The window has got this size, in pixels, on a screen with this scale.
    pub fn resize(&mut self, size: (u32, u32), dpi: f32) {
        self.flow.resized();
        (self.size, self.dpi) = (size, dpi);
        self.rescale();
        self.relayout();
    }

    /// Everything can be larger or smaller than Windows asks for, but never so
    /// large that the buttons had no room any more.
    pub(super) fn rescale(&mut self) {
        let wanted = self.dpi * f32::from(self.ui_scale) / 100.0;
        let (w, h) = self.size;
        let room = (w as f32 / ui::MIN_W).min(h as f32 / ui::MIN_H);
        self.scale = wanted.min(room.max(self.dpi));
        let zoom = ui::welcome_zoom(self.width(), self.height());
        if let Some(w) = &mut self.welcome {
            w.zoom = zoom;
            self.scale *= zoom;
        }
    }

    fn set_ui_scale(&mut self, percent: u8) {
        self.ui_scale = percent;
        let before = self.scale;
        self.rescale();
        self.relayout();
        // The picture itself stays as large as it was.
        if !self.view.fit
            && let Some(stage) = self.stage()
        {
            let to = self.view.target_scale() * before / self.scale;
            self.view.zoom_at(&stage, to, stage.viewport.center());
        }
        self.load();
        self.sharpen();
    }

    fn set_text_scale(&mut self, percent: u8) {
        self.text_scale = percent;
        self.scale_text();
        self.relayout();
    }

    fn scale_text(&self) {
        if let Some(g) = &self.gfx {
            g.scale_text(f32::from(self.text_scale) / 100.0);
        }
    }

    fn set_language(&mut self, language: Language) {
        self.language = language;
        self.s = strings(language);
        self.locale = Locale::new(language.locale());
        // These contain names of folders.
        self.usual = OnceCell::new();
        if self.browsing {
            self.crumbs = self.crumbs_to(&self.gallery.place);
            let title = self.crumbs.last().map(|c| c.label.clone()).unwrap_or_default();
            self.effects.push(Effect::Title(title));
        }
        self.relayout();
    }

    /// Whether pictures may be looked at to find them by what they show.
    fn has_scan(&self) -> bool {
        self.scan.is_some()
            && (self.models[Brain::Search as usize]
                || self.models[Brain::People as usize]
                || self.find_text == Some(true))
    }

    /// Whether there is anything a slideshow could go through.
    fn has_slides(&self) -> bool {
        self.slideshow || (self.files.len() != 1 && !self.only_sound)
    }

    pub fn relayout(&mut self) {
        if self.prefs.is_none() || self.welcome.is_some() {
            return self.lay_out();
        }
        // What is behind the settings is kept in order, too.
        let prefs = self.prefs.take();
        self.lay_out();
        self.prefs = prefs;
        if let Some(l) = self.prefs_layout() {
            self.layout = l;
            self.lay_over();
        }
    }

    fn lay_out(&mut self) {
        let film_before = self.layout.film;
        self.strip = self.fill_strip();
        // Until it is known what there is, everything stays where it is.
        self.railed = match (self.is_mapped(), self.gallery.loaded) {
            (true, _) => false,
            (_, true) => self.gallery.list.marks.len() > 1,
            _ => self.railed && matches!(self.only, Only::Everything | Only::Person(_)),
        };
        let editor = self.welcome_layout().or_else(|| self.editor_layout());
        let label = |text: &str, extra: f32| {
            self.gfx.as_ref().map_or(80.0, |g| g.text_width(text, Font::Body)) + extra
        };
        self.layout = if let Some(l) = editor {
            l
        } else {
            ui::layout(&ui::Input {
                w: self.width(),
                h: self.height(),
                has_image: self.current.is_some() && !self.browsing,
                count: self.files.len(),
                slides: self.has_slides(),
                filmstrip: self.filmstrip && self.files.len() > 1,
                film_h: self.film_height(),
                film_length: self.strip.length(),
                panel: self.panel.is_some(),
                panel_w: self.panel_w,
                panel_copy: match (self.panel, &self.text) {
                    (Some(Panel::Text), TextScan::Done(r)) => !r.blocks.is_empty(),
                    (panel, _) => panel == Some(Panel::Info),
                },
                panel_text: self.panel == Some(Panel::Text),
                busy: self.unseen.left > 0,
                quick_draw: self.quick_draw,
                fullscreen: self.fullscreen,
                floating: self.bars == Bars::Floating,
                tray_hidden: self.tray_hidden,
                gallery: self.browsing,
                timeline: self.railed,
                map: (self.is_mapped() && !self.gallery.is_empty())
                    .then(|| {
                        self.gfx.as_ref().map_or(240.0, |g| g.text_width(MAP_CREDIT, Font::Caption))
                    })
                    .map(|w| w + 20.0),
                video: self.is_video(),
                player: self.video.is_some() && (self.picture().is_some() || self.only_sound),
                only_sound: self.only_sound,
                board: self.board.open.then_some(self.board.extra).filter(|_| !self.is_video()),
                unsaved: self.unsaved(),
                rescue_w: self.can_rescue().then(|| {
                    let s = self.s;
                    [s.rescue, s.rescuing].map(|l| label(l, 40.0)).into_iter().fold(0.0, f32::max)
                }),
                length: self.video.as_ref().map_or(0.0, |v| v.duration() as f32),
                empty: self.gallery.loaded
                    && self.gallery.is_empty()
                    && self.how.search.is_empty()
                    && self.only == Only::Everything,
                alike: !matches!(self.only, Only::Everything | Only::Person(_) | Only::Around(_)),
                people: matches!(self.only, Only::People(_) | Only::Map),
                back_w: self.back_label().map(|text| label(text, 48.0)),
                person: self.person().is_some(),
                tabs_w: [self.s.tab_photos, self.s.tab_people, self.s.tab_map, self.s.tab_alike]
                    .map(|name| label(name, 50.0)),
                spare_w: self.spare_label().map(|text| label(&text, 28.0)),
                // As wide in every state, so that it stays under the pointer.
                subfolders_w: self.gallery.place.dir().map(|_| {
                    let s = self.s;
                    let labels = [s.subfolders, s.subfolders_one, s.subfolders_all];
                    labels.map(|l| label(l, 48.0)).into_iter().fold(0.0, f32::max)
                }),
                searching: self.search.active || !self.search.text().is_empty(),
                search_text: !self.search.text().is_empty(),
                edit_w: label(self.s.edit, 48.0),
                keep_w: label(self.s.save, 48.0),
                open_file_w: label(self.s.open_file, 56.0),
            })
        };
        self.lay_over();
        self.fit_preview();
        self.arrange_passages();
        self.dirty = true;
        let laid = self.laid.take();
        if self.editor.is_some() && self.welcome.is_none() {
            return self.fit_editor();
        }
        if self.browsing {
            return self.arrange_gallery(None);
        }
        let middle = self.layout.canvas.center();
        let (size, scale, fullscreen) = (self.size, self.scale, self.fullscreen);
        let now = Laid { size, scale, fullscreen, middle };
        if let Some(stage) = self.stage() {
            match laid.filter(|l| Laid { middle, ..*l } == now) {
                // Only what is around the picture has changed.
                Some(before) if self.drag.is_none() && !self.is_still() => {
                    self.view.glide(&stage, before.middle);
                }
                _ => self.view.relayout(&stage),
            }
        }
        self.laid = Some(now);
        if let Some(film) = self.layout.film {
            let index = self.index().unwrap_or(0);
            self.film_target = self.strip.center(film, index);
            if film_before != Some(film) {
                self.film_scroll = self.film_target;
            }
        }
    }

    /// What lies on top of everything else.
    fn lay_over(&mut self) {
        let label = |text: &str, extra: f32| {
            self.gfx.as_ref().map_or(80.0, |g| g.text_width(text, Font::Body)) + extra
        };
        if let Some(n) = self.notice().filter(|_| !self.fullscreen) {
            let text = f32::from(self.text_scale) / 100.0;
            let size = (self.width(), self.height());
            let button = n.button.map(|s| label(s, 28.0));
            ui::notice(&mut self.layout, size, text, button);
        }
        if let Some(e) = &self.export {
            let (w, h) = (self.width(), self.height());
            ui::dialog(&mut self.layout, w, h, e.format, &PERCENTS);
        }
        if let Some(p) = &self.printing {
            let size = (self.width(), self.height());
            let media = p.media().is_some();
            let ready = match p.is_empty() {
                true => Err(label(self.s.add_printer, 40.0)),
                false => Ok(()),
            };
            ui::printing(&mut self.layout, size, media, ready);
        }
        if let Some(q) = &self.question {
            let (w, h) = (self.width(), self.height());
            let choices = self.choices(q);
            let buttons = q.answers(self.s, self.for_good).map(|s| label(s, 40.0).max(96.0));
            let text = f32::from(self.text_scale) / 100.0;
            ui::question(&mut self.layout, (w, h, text), buttons, &choices);
        }
        if self.layout.settings.is_some() {
            let room = self.layout.settings_room;
            self.settings_scroll = self.settings_scroll.min(room);
            self.settings_target = self.settings_target.min(room);
        }
    }

    // ---- Filmstrip ----

    /// Leaves most of a small window to the picture.
    fn film_height(&self) -> f32 {
        self.film_h.min(self.height() * 0.3).max(*ui::FILM_HS.start())
    }

    /// Makes the filmstrip larger or smaller; what is at `x` stays there.
    fn zoom_film(&mut self, ticks: f32, x: f32) {
        // Goes on from what is seen: more than fits would only be made up for.
        self.resize_film(self.film_height() * 1.12f32.powf(ticks), x);
    }

    fn resize_film(&mut self, h: f32, x: f32) {
        let Some(film) = self.layout.film.filter(|_| !self.files.is_empty()) else { return };
        self.film_h = h.clamp(*ui::FILM_HS.start(), *ui::FILM_HS.end());
        self.film_h = self.film_height();
        let far = |i: &usize| {
            let (middle, _) = self.strip.cell(film, self.film_target, *i).center();
            (middle - x).abs() as u32
        };
        let held = self.strip.visible(film, self.film_target).min_by_key(far).unwrap_or(0);
        let at = self.strip.middle(held) - self.film_target;
        self.relayout();
        if let Some(film) = self.layout.film {
            self.film_target = self.strip.clamp(film, self.strip.middle(held) - at);
            self.film_scroll = self.film_target;
        }
        self.load();
    }

    /// Puts the left edge of the panel at `x`.
    fn resize_panel(&mut self, x: f32) {
        let Some(p) = self.layout.panel else { return };
        let most = ui::panel_most(self.width());
        self.panel_w = (p.right() - x).clamp(*ui::PANEL_WS.start(), most);
        self.relayout();
        self.text_scroll = self.text_scroll.min(self.text_room());
        self.load();
    }

    /// Whole pictures if the gallery shows them whole too.
    fn fill_strip(&self) -> Strip {
        if !self.look.river {
            return Strip::even(self.files.len(), self.film_height());
        }
        let known = self.aspects.iter().copied().map(Some).chain(std::iter::repeat(None));
        let aspects = self.files.iter().zip(known).map(|(e, a)| sizes::or_usual(a, e));
        Strip::river(aspects, self.film_height())
    }

    /// More is known about the proportions. What is in the middle stays there.
    fn refill_strip(&mut self) {
        let Some(film) = self.layout.film.filter(|_| self.look.river) else { return };
        let seen = self.strip.visible(film, self.film_target);
        let current = self.index().filter(|i| seen.contains(i));
        let held = current.unwrap_or((seen.start + seen.end) / 2);
        let place = self.strip.middle(held);
        let (at, rest) = (self.film_target, self.film_scroll - self.film_target);
        self.relayout();
        if let Some(film) = self.layout.film {
            self.film_target = self.strip.clamp(film, at + self.strip.middle(held) - place);
            self.film_scroll = self.film_target + rest;
        }
    }

    /// Has the proportions looked up that are not known yet.
    fn load_film_sizes(&mut self) {
        if !self.look.river || self.layout.film.is_none() {
            return;
        }
        self.loader.forget_sizes();
        self.list_id += 1;
        self.film_id = self.list_id;
        let files = self.files.iter().zip(&self.aspects).enumerate();
        let unknown: Vec<(usize, Entry)> = files
            .filter(|(_, (_, a))| **a == sizes::UNKNOWN)
            .map(|(i, (e, _))| (i, e.clone()))
            .collect();
        for part in unknown.chunks(200) {
            self.loader.later(Job::Sizes(self.film_id, part.to_vec()));
        }
    }

    fn arrange_gallery(&mut self, hold: Option<usize>) {
        self.gallery.arrange(self.layout.canvas, self.look, hold);
        self.fit_map();
        self.layout.items.retain(|(id, _)| !matches!(id, Id::GalleryBar | Id::Crumb(_)));
        if let Some((bar, _)) = self.gallery.bar() {
            self.layout.items.push((Id::GalleryBar, bar));
        }
        if self.path.active {
            return;
        }
        let width = |c: &Crumb| {
            self.gfx.as_ref().map_or(80.0, |g| g.text_width(&c.label, Font::Body)) + 20.0
        };
        let widths: Vec<f32> = self.crumbs.iter().map(width).collect();
        ui::place_crumbs(&mut self.layout, &widths);
    }

    pub fn picture(&self) -> Option<&Picture> {
        self.pictures.get(self.current.as_ref()?)
    }

    pub fn error(&self) -> Option<&str> {
        self.errors.get(self.current.as_ref()?).map(|s| s.as_str())
    }

    pub fn thumb(&self, path: &Path) -> Option<&ID2D1Bitmap1> {
        self.thumbs.get(path)?.texture.as_ref().map(|t| &t.bitmap)
    }

    /// What a file looks like in the gallery at this moment.
    pub fn tile(&self, path: &Path) -> Option<&ID2D1Bitmap1> {
        self.moving.get(path).and_then(|m| m.bitmap.as_ref()).or_else(|| self.thumb(path))
    }

    /// How bright a file is along its edges, 0 to 1, once its thumbnail is here.
    pub fn tile_brightness(&self, path: &Path) -> Option<f32> {
        self.thumbs.get(path).filter(|t| t.texture.is_some()).map(|t| t.edge)
    }

    /// How bright the current picture is along its edges, 0 to 1.
    pub fn edge_brightness(&self) -> f32 {
        let thumb = || self.thumbs.get(self.current.as_ref()?).map(|t| t.edge);
        self.picture().and_then(|p| p.edge).or_else(thumb).unwrap_or(0.0)
    }

    /// Length of a video in seconds, once its thumbnail is here.
    pub fn length(&self, path: &Path) -> Option<f64> {
        self.thumbs.get(path)?.length
    }

    /// The current file is a video, whether or not it can be played.
    pub fn is_video(&self) -> bool {
        self.current.as_ref().is_some_and(|p| folder::is_video(p))
    }

    /// How the current picture is turned: by its camera and by the user.
    pub fn orientation(&self) -> Orientation {
        let turns = self.current.as_ref().and_then(|p| self.turns.get(p)).copied().unwrap_or(0);
        self.picture().map(|p| p.orientation).unwrap_or_default().rotated(turns)
    }

    /// Size of the current picture as shown, in image pixels.
    pub fn shown_size(&self) -> Option<(u32, u32)> {
        Some(self.orientation().apply_size(self.picture()?.size))
    }

    pub fn stage(&self) -> Option<Stage> {
        let (w, h) = self.shown_size()?;
        Some(Stage {
            image: (w as f32, h as f32),
            viewport: self.layout.canvas,
            dpi: self.scale,
            max_fit: if self.enlarge { view::MAX_FIT_ZOOM } else { 1.0 },
        })
    }

    pub fn index(&self) -> Option<usize> {
        let current = self.current.as_ref()?;
        let is_it = |e: &Entry| e.path.as_os_str() == current.as_os_str();
        if self.files.get(self.at.get()).is_some_and(is_it) {
            return Some(self.at.get());
        }
        let found = self.files.iter().position(is_it)?;
        self.at.set(found);
        Some(found)
    }

    /// Zoom in percent, as people understand it: 100 is one pixel per pixel.
    pub fn percent(&self) -> f32 {
        self.view.target_scale() * self.scale * 100.0
    }

    // ---- Opening and loading ----

    /// Tells the state about a job that was queued before it existed.
    pub fn expect(&mut self, job: Job) {
        self.pending.insert(job);
    }

    pub fn open(&mut self, path: PathBuf) {
        // It would be gone without a word.
        if self.ask_to_leave_editor(About::Discarding) {
            return;
        }
        self.editor = None;
        self.close_prefs();
        let path = std::path::absolute(&path).unwrap_or(path);
        if path.is_dir() {
            return self.open_gallery(Place::Folder(path));
        }
        self.files.clear();
        self.aspects.clear();
        self.source = None;
        self.end_search();
        self.only = Only::Everything;
        self.question = None;
        self.leave_gallery();
        self.queue(Job::Folder(path.clone()), false);
        self.show(path);
        self.relayout();
        self.show_tray();
    }

    // ---- Gallery ----

    pub fn open_gallery(&mut self, place: Place) {
        // How far down the folders inside are shown makes no other gallery of it.
        if self.gallery.place.dir() != place.dir() && (self.browsing || self.gallery.loaded) {
            self.trail.push(self.stand());
            self.onward.clear();
        }
        self.resume = None;
        self.enter_gallery(place);
    }

    /// The gallery one is in, and how far down.
    fn stand(&self) -> (Place, f32) {
        (self.gallery.place.clone(), self.gallery.target)
    }

    /// Back to the gallery one has come from, or else one folder up.
    fn step_home(&mut self) {
        let up = || Some((self.crumbs.get(self.crumbs.len().checked_sub(2)?)?.place.clone(), 0.0));
        let Some((place, down)) = self.trail.last().cloned().or_else(up) else { return };
        self.trail.pop();
        self.onward.push(self.stand());
        self.enter_gallery(place);
        self.resume = Some(down);
    }

    /// The same way in the other direction. Tells whether there was one.
    fn step_onward(&mut self) -> bool {
        let Some((place, down)) = self.onward.pop() else { return false };
        self.trail.push(self.stand());
        self.enter_gallery(place);
        self.resume = Some(down);
        true
    }

    fn enter_gallery(&mut self, place: Place) {
        if self.fullscreen {
            self.slideshow = false;
            self.effects.push(Effect::ToggleFullscreen);
        }
        let kept = self.gallery.place == place && self.gallery.loaded;
        if !self.browsing {
            self.keep_picture(kept);
        } else if !kept {
            self.keep_view(TURN, None);
        }
        // Whoever comes back finds everything where it was.
        if !kept {
            self.start_wave();
        }
        self.panel = None;
        self.stop_typing();
        self.end_export();
        self.end_printing();
        self.question = None;
        self.forget_reading();
        self.menu = None;
        self.drag = None;
        self.board.current = None;
        self.browsing = true;
        self.forget_prepared();
        self.effects.push(Effect::StopTimer(Timer::Animation));
        if let Some(v) = &mut self.video {
            v.play(false);
        }
        if self.gallery.place.dir() != place.dir() {
            self.end_search();
            self.only = Only::Everything;
            self.ahead.clear();
            self.left_at.clear();
        }
        if !kept {
            self.gallery = Gallery::new(place.clone());
            self.chosen.clear();
            self.counts = (0, 0, 0);
            self.rewind = false;
            self.slow = false;
            self.effects.push(Effect::SetTimer(Timer::Slow, SLOW));
        }
        self.how.formats = self.filters.get(&place.key()).cloned().unwrap_or_default();
        self.lit.clear();
        self.crumbs = self.crumbs_to(&place);
        let title = self.crumbs.last().map(|c| c.label.clone()).unwrap_or_default();
        self.effects.push(Effect::Title(title));
        let job = self.gallery_job(place, None);
        if !self.pending.contains(&job) {
            self.queue(job, true);
        }
        self.end_shift();
        self.relayout();
        self.find_current(kept);
        self.land();
        self.load();
        self.load_sizes();
    }

    fn gallery_job(&self, place: Place, known: Option<Known>) -> Job {
        let (how, excluded) = (self.how.clone(), self.excluded.clone());
        let only = self.only.clone();
        let searching = only == Only::Everything && !how.search.trim().is_empty();
        let by = if searching { self.senses() } else { Senses::default() };
        Job::Gallery(Query { place, how, only, by, excluded, known })
    }

    #[cfg(test)]
    pub fn is_listing(&self) -> bool {
        self.pending.iter().any(|j| matches!(j, Job::Gallery(_)))
    }

    /// Selects the picture one came from. If the gallery was `kept`, it stays as it
    /// was left, as long as that picture can be seen.
    fn find_current(&mut self, kept: bool) {
        if self.is_mapped() {
            return self.on_spots();
        }
        self.stop_travel();
        let current = self.current.as_ref();
        self.gallery.selected = current.and_then(|p| self.gallery.index_of(p));
        if let Some(i) = self.gallery.selected {
            if !kept || !self.gallery.visible(self.gallery.target).contains(&i) {
                self.gallery.reveal(i, !kept);
            }
            self.gallery.scroll = self.gallery.target;
        }
    }

    /// How far down the gallery shows what is inside.
    pub fn subfolders_label(&self) -> &'static str {
        match self.gallery.place {
            Place::Near(_) => self.s.subfolders_one,
            Place::Tree(_) => self.s.subfolders_all,
            _ => self.s.subfolders,
        }
    }

    /// The gallery the current picture belongs to.
    fn its_gallery(&self) -> Place {
        let folder = || Some(Place::Folder(self.current.as_ref()?.parent()?.to_owned()));
        self.source.clone().or_else(folder).unwrap_or(Place::Home)
    }

    fn leave_gallery(&mut self) {
        self.browsing = false;
        self.forget_name();
        self.lit.clear();
        self.moving.clear();
        self.effects.push(Effect::StopTimer(Timer::Moving));
        self.stop_typing();
        self.menu = None;
        self.drag = None;
    }

    /// Goes back to the picture the gallery was opened from.
    fn back_to_picture(&mut self) {
        let index = self.current.as_ref().and_then(|p| self.gallery.index_of(p));
        match index {
            Some(i) => self.keep_gallery(i),
            None => self.keep_view(TURN, None),
        }
        self.return_to_picture();
    }

    fn return_to_picture(&mut self) {
        let Some(path) = &self.current else { return };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.effects.push(Effect::Title(name));
        self.leave_gallery();
        self.relayout();
        self.show_tray();
        self.start_animation();
        match &mut self.video {
            Some(v) => v.play(self.autoplay),
            None => self.start_video(),
        }
        self.effects.push(Effect::SetTimer(Timer::Prepare, PREPARE_DELAY));
        self.load();
        self.refresh();
        self.load_film_sizes();
    }

    fn open_from_gallery(&mut self, index: usize) {
        let Some(path) = self.gallery.files().get(index).map(|e| e.path.clone()) else { return };
        self.keep_gallery(index);
        self.gallery.selected = Some(index);
        self.files = self.gallery.files().to_vec();
        self.aspects = self.gallery.aspects.clone();
        self.at.set(index);
        self.source = Some(self.gallery.place.clone());
        // From here on the way forward leads to this picture.
        self.onward.clear();
        self.ahead.clear();
        self.opened = Some(Instant::now());
        if self.current.as_ref() == Some(&path) {
            return self.return_to_picture();
        }
        self.leave_gallery();
        self.show(path);
        self.relayout();
        self.show_tray();
        self.load_thumbs();
        self.load_film_sizes();
    }

    fn on_gallery(&mut self, query: Query, known: Known, list: Listing, aspects: Vec<f32>) {
        // The order was changed again in the meantime: another answer will come.
        let other =
            query.how != self.how || query.excluded != self.excluded || query.only != self.only;
        if self.gallery.place == query.place {
            // Two questions may cross: one for what there is, one for its order.
            let newer = query.known.is_none() && self.gallery.known.as_ref() != Some(&known);
            if other && newer {
                self.gallery.known = Some(known.clone());
            }
            let older = query.known.is_some() && query.known != self.gallery.known;
            if (other && newer) || (!other && older) {
                let job = self.gallery_job(query.place, self.gallery.known.clone());
                return self.queue(job, true);
            }
        }
        if other {
            return;
        }
        if !self.browsing && self.source.as_ref() == Some(&query.place) {
            self.on_folder(list.files.clone(), aspects.clone());
        }
        if self.gallery.place != query.place {
            return;
        }
        let same = self.gallery.list == list;
        let first = !self.gallery.loaded;
        self.gallery.known = Some(known);
        self.gallery.loaded = true;
        self.look_at_pictures();
        if let Some(person) = &list.person {
            self.on_person(Person::clone(person));
        }
        if same && !first {
            return;
        }
        let turned = std::mem::take(&mut self.flow.turned);
        if self.browsing && !first && self.flow.past.is_none() && !self.is_mapped() {
            self.keep_view(TURN, None);
        }
        self.end_shift();
        if turned {
            self.start_wave();
        }
        let selected =
            self.gallery.selected.and_then(|i| Some(self.gallery.files().get(i)?.path.clone()));
        self.lit.clear();
        let old = std::mem::take(&mut self.gallery.list);
        self.forget_changed(&old.files, &list.files);
        self.gallery.list = list;
        self.gallery.aspects = aspects;
        if !self.chosen.is_empty() {
            // Nothing is to happen to files that cannot be seen.
            let chosen = std::mem::take(&mut self.chosen);
            let there = self.gallery.files().iter().map(|e| &e.path);
            self.chosen = there.filter(|p| chosen.contains(*p)).cloned().collect();
        }
        self.gallery.selected = selected.and_then(|p| self.gallery.index_of(&p));
        if std::mem::take(&mut self.rewind) {
            (self.gallery.scroll, self.gallery.target) = (0.0, 0.0);
        }
        self.count();
        if self.browsing {
            self.adopt_aspects();
            self.relayout();
            if first || self.is_mapped() {
                self.find_current(false);
            }
            if let Some(down) = self.resume.take_if(|_| first) {
                let down = self.gallery.clamp(down);
                (self.gallery.scroll, self.gallery.target) = (down, down);
            }
            self.load();
            self.load_sizes();
        }
    }

    fn count(&mut self) {
        let files = self.gallery.files();
        let videos = files.iter().filter(|e| e.is_video()).count();
        let all = self.gallery.known.as_ref().map_or(0, |k| k.0.files.len());
        self.counts = (files.len() - videos, videos, all.saturating_sub(files.len()));
    }

    /// Thumbnails tell the proportions of files that do not do so themselves.
    fn adopt_aspects(&mut self) -> bool {
        let (files, aspects) = match self.browsing {
            true => (&self.gallery.list.files, &mut self.gallery.aspects),
            false => (&self.files, &mut self.aspects),
        };
        let mut changed = false;
        for (e, a) in files.iter().zip(aspects).filter(|(_, a)| **a <= 0.0) {
            if let Some(t) = self.thumbs.get(&e.path).and_then(|t| t.texture.as_ref()) {
                let (w, h) = t.size();
                *a = w / h.max(1.0);
                changed = true;
            }
        }
        changed && self.look.river
    }

    /// Has the proportions looked up that are not known yet.
    fn load_sizes(&mut self) {
        self.loader.forget_sizes();
        self.list_id += 1;
        if !self.look.river {
            return;
        }
        let files = self.gallery.files().iter().zip(&self.gallery.aspects).enumerate();
        let unknown: Vec<(usize, Entry)> = files
            .filter(|(_, (_, a))| **a == sizes::UNKNOWN)
            .map(|(i, (e, _))| (i, e.clone()))
            .collect();
        for part in unknown.chunks(200) {
            self.loader.later(Job::Sizes(self.list_id, part.to_vec()));
        }
    }

    fn on_sizes(&mut self, list: u64, found: Vec<(usize, f32)>) -> bool {
        if list != self.list_id {
            return false;
        }
        let film = list == self.film_id;
        let aspects = if film { &mut self.aspects } else { &mut self.gallery.aspects };
        for (i, v) in found {
            if let Some(a) = aspects.get_mut(i).filter(|a| **a <= 0.0) {
                *a = v;
            }
        }
        film != self.browsing
    }

    /// Asks for the same files in another order or choice.
    fn change_how(&mut self, rewind: bool, change: impl FnOnce(&mut How)) {
        change(&mut self.how);
        self.rewind |= rewind;
        let job = self.gallery_job(self.gallery.place.clone(), self.gallery.known.clone());
        self.queue(job, true);
    }

    /// The same for formats, which every place remembers for itself.
    fn change_formats(&mut self, change: impl FnOnce(&mut How)) {
        self.change_how(false, change);
        let (key, formats) = (self.gallery.place.key(), self.how.formats.clone());
        if formats.is_empty() {
            self.filters.remove(&key);
        } else {
            self.filters.insert(key, formats);
        }
    }

    /// Larger or smaller pictures; the one at `at` stays where it is.
    pub fn zoom_gallery(&mut self, size: f32, at: Option<(f32, f32)>) {
        self.look.size = size.clamp(*SIZES.start(), *SIZES.end());
        let hold = at.and_then(|(x, y)| self.gallery.picture_at(x, y));
        self.shift_gallery(None);
        self.arrange_gallery(hold);
        self.load();
        self.dirty = true;
    }

    /// Drops what is known about files that other programs have changed.
    fn forget_changed(&mut self, old: &[Entry], new: &[Entry]) {
        let old: HashMap<_, _> = old.iter().map(|e| (e.path.as_os_str(), e.modified)).collect();
        for e in new {
            let differs = |known: Option<SystemTime>| known.is_some() && known != e.modified;
            let stale = e.modified.is_some()
                && self.pictures.get(&e.path).is_some_and(|p| p.modified != e.modified);
            let changed = old.get(e.path.as_os_str()).is_some_and(|m| differs(*m));
            if stale || (changed && self.thumbs.contains_key(&e.path)) {
                self.pictures.remove(&e.path);
                self.errors.remove(&e.path);
                self.thumbs.remove(&e.path);
                self.moving.remove(&e.path);
                self.exif = None;
                if self.current.as_ref() == Some(&e.path) {
                    self.start_video();
                }
            }
        }
    }

    // ---- Typing ----

    /// Everything is listed again; the field is empty.
    fn end_search(&mut self) {
        self.stop_typing();
        self.search.clear();
        self.how.search.clear();
    }

    /// Something is being typed.
    pub fn typing(&self) -> bool {
        let export = self.export.as_ref().is_some_and(|e| e.typing());
        self.search.active || self.path.active || self.who.active || export
    }

    fn start_typing(&mut self) {
        if self.is_clever() && self.find_text == Some(true) {
            self.renew();
        }
        if self.ask_before_search() {
            return;
        }
        self.type_search();
    }

    fn type_search(&mut self) {
        let by = self.senses();
        if by.any() {
            self.loader.urgent(Job::WarmWords(by));
        }
        self.stop_typing();
        self.search.active = true;
        self.look_at_pictures();
        self.menu = None;
        self.show_caret();
        self.relayout();
    }

    fn stop_typing(&mut self) {
        self.end_name(true);
        if self.path.active {
            self.end_path();
            if self.browsing {
                self.relayout();
            }
        }
        if std::mem::take(&mut self.search.active) {
            self.search.unselect();
            self.effects.push(Effect::StopTimer(Timer::Caret));
            if self.browsing {
                self.relayout();
            }
        }
    }

    fn show_caret(&mut self) {
        self.caret = true;
        self.effects.push(Effect::SetTimer(Timer::Caret, BLINK));
        self.dirty = true;
    }

    /// The text in the field has changed.
    fn search_again(&mut self) {
        self.show_caret();
        self.relayout();
        let text = self.search.text().to_owned();
        self.change_how(true, |how| how.search = text);
    }

    /// Something was typed or pasted; only text fields take that.
    pub fn type_text(&mut self, s: &str) {
        if self.export.is_some() {
            self.edit_side(Ok(s));
        } else if self.path.active && self.browsing {
            self.path.insert(s);
            self.show_caret();
            self.offer();
        } else if self.who.active {
            self.who.insert(s);
            self.show_caret();
        } else if self.search.active && self.browsing {
            self.search.insert(s);
            self.search_again();
        }
    }

    pub fn edit_text(&mut self, edit: Edit) {
        if self.export.is_some() {
            self.edit_side(Err(edit));
        } else if self.path.active {
            self.path.edit(edit);
            self.show_caret();
            self.offer();
        } else if self.who.active {
            self.who.edit(edit);
            self.show_caret();
        } else if self.search.edit(edit) {
            self.search_again();
        } else {
            self.show_caret();
        }
    }

    /// Goes from the field to what was found.
    pub fn leave_search(&mut self, select: bool) {
        self.stop_typing();
        if select && self.gallery.selected.is_none() {
            self.select(0);
        }
    }

    /// Where the text of the search field is, and how far it is moved to the
    /// left so that the caret can be seen.
    pub fn search_area(&self) -> Option<(Rect, f32)> {
        let r = self.layout.rect(Id::Search).filter(|_| !self.layout.search_compact)?;
        Some(
            self.typing_area(&self.search, Rect::new(r.x + 32.0, r.y, (r.w - 66.0).max(10.0), r.h)),
        )
    }

    fn typing_area(&self, field: &Field, area: Rect) -> (Rect, f32) {
        let width = |s: &str| self.gfx.as_ref().map_or(0.0, |g| g.text_width(s, Font::Body));
        let caret = if field.active { width(field.before_caret()) } else { 0.0 };
        (area, (caret - area.w + 2.0).max(0.0))
    }

    /// How many characters have their middle to the left of `x`, which counts
    /// from the start of the text.
    fn characters_before(&self, text: &str, x: f32) -> usize {
        let Some(g) = &self.gfx else { return 0 };
        let mut start = 0.0;
        let before = |c: &char| {
            let w = g.text_width(c.encode_utf8(&mut [0; 4]), Font::Body);
            start += w;
            start - w / 2.0 <= x
        };
        text.chars().take_while(before).count()
    }

    fn click_search(&mut self, x: f32) {
        if !self.search.active {
            self.start_typing();
        }
        self.click_typed(Id::Search, x);
    }

    /// The field something is typed into, and where its text is.
    fn typed_field(&mut self, id: Id) -> Option<(&mut Field, Rect, f32)> {
        let (area, moved) = match id {
            Id::Search => self.search_area()?,
            Id::Path => self.path_area(),
            Id::PersonName => self.name_area()?,
            Id::Side(n) => self.side_area(n.into())?,
            _ => return None,
        };
        let field = match id {
            Id::Search => &mut self.search,
            Id::Path => &mut self.path,
            Id::PersonName => &mut self.who,
            Id::Side(n) => self.export.as_mut()?.sides.get_mut(usize::from(n))?,
            _ => return None,
        };
        field.active.then_some((field, area, moved))
    }

    /// How many of its characters are to the left of `x`.
    fn typed_before(&mut self, id: Id, x: f32) -> Option<usize> {
        let (field, area, moved) = self.typed_field(id)?;
        let text = field.text().to_owned();
        Some(self.characters_before(&text, x - area.x + moved))
    }

    /// Puts the caret there. Moving on with the button held selects.
    fn click_typed(&mut self, id: Id, x: f32) {
        let (Some(count), select) = (self.typed_before(id, x), self.shift) else { return };
        if let Some((field, ..)) = self.typed_field(id) {
            field.place(count, select);
        }
        self.drag = Some(Drag::Typed(id));
        self.effects.push(Effect::Capture(true));
        self.show_caret();
    }

    fn select_typed(&mut self, id: Id, x: f32) {
        let Some(count) = self.typed_before(id, x) else { return };
        if let Some((field, ..)) = self.typed_field(id) {
            field.place(count, true);
        }
        self.show_caret();
    }

    /// The whole word, if there is a field at this point that is typed in.
    fn pick_typed_word(&mut self, x: f32, y: f32) -> bool {
        let Some(id) = self.layout.hit(x, y) else { return false };
        let Some(count) = self.typed_before(id, x) else { return false };
        if let Some((field, ..)) = self.typed_field(id) {
            field.pick_word(count);
        }
        self.show_caret();
        true
    }

    /// Copies what is selected in the field. Returns whether there is something.
    pub fn copy_typed(&mut self) -> bool {
        let field = match &self.export {
            Some(e) => e.sides.iter().find(|f| f.active),
            None => [&self.path, &self.search, &self.who].into_iter().find(|f| f.active),
        };
        let part = field.map_or("", |f| &f.text()[f.selected()]).to_owned();
        let some = !part.is_empty();
        if some {
            self.effects.push(Effect::CopyText(part, self.s.text_copied));
        }
        some
    }

    fn scroll_gallery(&mut self, to: f32) {
        self.stop_travel();
        self.gallery.target = self.gallery.clamp(to);
        // Not here: a fast wheel gets ahead of what can be drawn.
        self.scrolled = true;
        self.dirty = true;
    }

    /// Scrolls the gallery by almost a screen.
    pub fn page(&mut self, direction: f32) {
        self.scroll_gallery(self.gallery.target + direction * self.layout.canvas.h * 0.85);
    }

    fn drag_gallery(&mut self, top: f32) {
        self.scroll_gallery(self.gallery.scroll_at(top));
        self.gallery.scroll = self.gallery.target;
    }

    /// The gallery follows the pointer along the timeline, but it does not jump to
    /// where that was pressed.
    fn drag_timeline(&mut self, y: f32, pressed: bool) {
        let Some(rail) = self.rail() else { return };
        let to = self.gallery.scroll_for((y - rail.y) / rail.h);
        if pressed {
            self.travel_to(to);
        } else if self.is_travelling() {
            self.bend_travel(to);
        } else {
            self.scroll_gallery(to);
            self.gallery.scroll = self.gallery.target;
        }
    }

    /// The part of the timeline that stands for the pictures.
    pub fn rail(&self) -> Option<Rect> {
        self.layout.timeline.map(|r| r.inset_xy(0.0, 22.0))
    }

    /// The timeline is being dragged.
    pub fn in_time(&self) -> bool {
        matches!(self.drag, Some(Drag::Timeline))
    }

    fn select(&mut self, index: usize) {
        if !self.gallery.files().is_empty() {
            let index = index.min(self.gallery.files().len() - 1);
            self.gallery.selected = Some(index);
            self.stop_travel();
            self.gallery.reveal(index, false);
            let to = self.gallery.target;
            if (to - self.gallery.scroll).abs() > 1.2 * self.layout.canvas.h {
                self.travel_to(to);
            }
            self.load();
        }
    }

    // ---- Several files ----

    pub fn is_chosen(&self, path: &Path) -> bool {
        self.chosen.contains(path)
    }

    pub fn chosen_count(&self) -> usize {
        self.chosen.len()
    }

    /// In the order of the gallery.
    fn chosen_files(&self) -> Vec<PathBuf> {
        let files = self.gallery.files().iter().map(|e| &e.path);
        files.filter(|p| self.chosen.contains(*p)).cloned().collect()
    }

    /// Picks a file, or lets go of it.
    fn choose_file(&mut self, index: usize) {
        let Some(e) = self.gallery.files().get(index) else { return };
        self.anchor = Some(e.path.clone());
        if !self.chosen.remove(&e.path) {
            self.chosen.insert(e.path.clone());
        }
        // Its frame would look like that of a file that is picked.
        self.gallery.selected = None;
    }

    /// Picks everything between two files, in the order of the gallery, along
    /// with what was picked `before`.
    fn choose_between(&mut self, from: usize, to: usize, before: &HashSet<PathBuf>) {
        let files = self.gallery.files();
        let last = files.len().saturating_sub(1);
        let range = from.min(to).min(last)..(from.max(to) + 1).min(files.len());
        self.chosen = before.clone();
        self.chosen.extend(files[range].iter().map(|e| e.path.clone()));
        self.anchor = files.get(to).map(|e| e.path.clone());
        self.gallery.selected = None;
        self.dirty = true;
    }

    /// The pointer moves over the gallery while files are being picked.
    fn choose_to_pointer(&mut self) {
        let Some(at) = self.mouse.and_then(|(x, y)| self.gallery.closest(x, y)) else { return };
        if let Some(Drag::Choose { from, to, before }) = &mut self.drag
            && *to != at
        {
            *to = at;
            let (from, before) = (*from, before.clone());
            self.choose_between(from, at, &before);
        }
    }

    /// Scrolls while the pointer is at the edge with files being picked.
    fn choose_beyond(&mut self, dt: f32) -> bool {
        let (Some(Drag::Choose { .. }), Some((_, y))) = (&self.drag, self.mouse) else {
            return false;
        };
        let area = self.layout.canvas;
        let past = (y - area.bottom() + CHOOSE_EDGE).max(0.0) - (area.y + CHOOSE_EDGE - y).max(0.0);
        if past != 0.0 {
            let speed = past.clamp(-3.0 * CHOOSE_EDGE, 3.0 * CHOOSE_EDGE) * 16.0;
            self.scroll_gallery(self.gallery.target + speed * dt);
            self.gallery.scroll = self.gallery.target;
        }
        self.choose_to_pointer();
        past != 0.0
    }

    /// What a command for this file is about: all that were picked, if it is
    /// one of them.
    fn together_with(&self, path: PathBuf) -> Vec<PathBuf> {
        if self.browsing && self.chosen.contains(&path) { self.chosen_files() } else { vec![path] }
    }

    /// The files that go along if the pointer moves on from where it was pressed.
    fn grabbed(&self) -> Option<Vec<PathBuf>> {
        let (x, y) = self.pressed_at;
        match self.pressed? {
            _ if self.editor.is_some() => None,
            Id::Canvas if self.browsing => {
                let Some(Item::Picture(i)) = self.pressed_item else { return None };
                Some(self.together_with(self.gallery.files().get(i)?.path.clone()))
            }
            Id::Canvas => {
                let shown = self.view.image_rect(&self.stage()?);
                Some(vec![self.current.clone().filter(|_| shown.contains(x, y))?])
            }
            Id::Film => Some(vec![self.files[self.film_index_at(x, y)?].path.clone()]),
            _ => None,
        }
    }

    fn item_at(&self, x: f32, y: f32) -> Option<Item> {
        let folder = self.gallery.folder_at(x, y).map(|i| people::item_of(self, i));
        folder.or_else(|| self.gallery.picture_at(x, y).map(Item::Picture)).or_else(|| {
            let mut headings = self.gallery.headings().filter(|(h, ..)| **h == Heading::Alike);
            let at = headings.find(|(_, all, r)| self.best_button(all, *r).contains(x, y))?;
            Some(Item::KeepBest(at.1.start))
        })
    }

    /// The button beside the heading of pictures that are nearly the same, above the
    /// last one of the first row.
    pub fn best_button(&self, files: &Range<usize>, heading: Rect) -> Rect {
        let text = self.gfx.as_ref().map_or(100.0, |g| g.text_width(self.s.keep_best, Font::Note));
        let w = text + 24.0;
        let right = files.clone().map(|i| self.gallery.cell(i).right()).fold(0.0, f32::max);
        let right = right.max(heading.x + 200.0 + w).min(heading.right());
        Rect::new(right - w, heading.y + 13.0, w, 28.0)
    }

    pub fn is_over_keep(&self, start: usize) -> bool {
        let over = self.mouse.filter(|_| self.hover == Some(Id::Canvas));
        over.and_then(|(x, y)| self.item_at(x, y)) == Some(Item::KeepBest(start))
    }

    /// Commands that mean something else while the gallery is shown.
    fn act_in_gallery(&mut self, action: Action) {
        if self.is_mapped() && self.act_on_map(&action) {
            return;
        }
        if !matches!(action, Action::Search | Action::ClearSearch | Action::ZoomStep(_)) {
            self.stop_typing();
        }
        if !self.chosen.is_empty() {
            match action {
                Action::Copy => {
                    return self.effects.push(Effect::CopyFiles(self.chosen_files(), None));
                }
                Action::CopyPath => return self.copy_paths(&self.chosen_files()),
                Action::Delete => return self.delete(self.chosen_files()),
                _ => {}
            }
        }
        let at = self.gallery.selected;
        // The first key press selects what can be seen.
        let first = self.gallery.visible(self.gallery.target).start;
        match action {
            Action::Gallery => self.back_to_picture(),
            Action::Open => {
                if let Some(i) = at {
                    self.open_from_gallery(i);
                }
            }
            Action::Go(d) => self.select(at.map_or(first, |i| i.saturating_add_signed(d))),
            Action::Row(d) => self.select(at.map_or(first, |i| self.gallery.row_from(i, d > 0))),
            Action::First => self.select(0),
            Action::Last => self.select(usize::MAX),
            Action::ZoomStep(k) => {
                let k = if k > 1.0 { GALLERY_ZOOM } else { 1.0 / GALLERY_ZOOM };
                self.zoom_gallery(self.look.size * k, None);
            }
            Action::Fit => self.zoom_gallery(SIZE, None),
            Action::SortMenu => self.sort_menu(),
            Action::GroupMenu => self.group_menu(),
            Action::LookMenu => self.look_menu(),
            Action::FormatMenu => self.format_menu(),
            Action::SortBy(sort) => self.change_how(true, |how| {
                // Newest and largest first, but names from A on.
                if how.sort != sort {
                    how.descending = sort != Sort::Name;
                }
                how.sort = sort;
            }),
            Action::Descending(on) => self.change_how(true, |how| how.descending = on),
            Action::GroupBy(group) => self.change_how(true, |how| how.group = group),
            Action::River(on) => {
                self.shift_gallery(None);
                self.look.river = on;
                self.arrange_gallery(None);
                self.load();
                self.load_sizes();
            }
            Action::Format(n) => {
                if let Some((ext, _)) = self.gallery.list.formats.get(n).cloned() {
                    let on = !self.how.shows(&ext);
                    self.change_formats(|how| how.show(&ext, on));
                }
            }
            Action::Small => {
                let on = !self.how.shows(SMALL);
                // Files that are icons by their format go along. These can still be
                // switched on their own afterwards.
                self.change_formats(|how| {
                    how.show(SMALL, on);
                    how.show(folder::ICON, on);
                });
            }
            Action::Kind { videos } => {
                let on = !self.shows_all(videos);
                self.change_formats(|how| {
                    folder::extensions(videos).into_iter().for_each(|e| how.show(e, on));
                });
            }
            Action::Subfolders => self.open_gallery(self.gallery.place.next_depth()),
            Action::Search => {
                self.set_only(Only::Everything);
                self.start_typing();
                self.search.edit(Edit::SelectAll);
            }
            Action::ClearSearch => {
                self.search.clear();
                self.search.active = true;
                self.search_again();
            }
            Action::EditPath => self.start_path(),
            Action::Offer(i) => self.take_offer(i),
            Action::Up => {
                if let Some(n) = self.crumbs.len().checked_sub(2) {
                    let place = self.crumbs[n].place.clone();
                    self.open_gallery(place);
                }
            }
            _ => {}
        }
    }

    /// Whether every picture format found here is shown, or every video format.
    /// Icons belong to neither kind: they are switched on their own.
    fn is_kind(ext: &str, videos: bool) -> bool {
        folder::is_video_ext(ext) == videos && !folder::is_icon_ext(ext)
    }

    fn shows_all(&self, videos: bool) -> bool {
        let mut of_kind = self.gallery.list.formats.iter().filter(|f| Self::is_kind(&f.0, videos));
        of_kind.all(|f| self.how.shows(&f.0))
    }

    pub fn show(&mut self, path: PathBuf) {
        self.end_export();
        self.end_printing();
        if self.current.as_ref() == Some(&path) {
            return;
        }
        let edited = self.editor.take().is_some();
        (self.played, self.follows) = (None, false);
        let (was_video, buttons) = (self.is_video(), self.unsaved() || self.can_rescue());
        self.leave_board();
        self.current = Some(path.clone());
        if self.errors.contains_key(&path) {
            self.learn_basics();
        }
        self.forget_reading();
        if self.panel != Some(Panel::Info) {
            self.text_scroll = 0.0;
        }
        if self.panel == Some(Panel::Text) {
            self.panel = None;
            self.relayout();
        }
        self.drag = None;
        self.menu = None;
        self.cast_current();
        self.view = View::default();
        if let Some(stage) = self.stage() {
            self.view.reset(&stage);
        }
        if let (Some(film), Some(i)) = (self.layout.film, self.index()) {
            self.film_target = self.strip.center(film, i);
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.effects.push(Effect::Title(name));
        self.start_animation();
        self.start_video();
        if edited || was_video || self.is_video() || buttons || self.unsaved() || self.can_rescue()
        {
            // Not every file has the same buttons.
            self.relayout();
        }
        self.load();
        self.dirty = true;
    }

    // ---- Videos ----

    /// Plays the current file from the start, if it is a video.
    fn start_video(&mut self) {
        if let Some(path) = self.current.as_ref().filter(|_| self.is_video()) {
            let own = self.volumes.iter().find(|(p, _)| p == path);
            self.volume = own.map_or(self.default_volume, |(_, v)| *v);
            self.begin_gain();
        }
        (self.begun, self.waited) = (None, true);
        (self.only_sound, self.live) = (false, Live::default());
        if let Some(mut old) = self.video.take()
            && self.current.as_ref() != Some(&old.path)
            && !self.errors.contains_key(&old.path)
        {
            // One may come back to it.
            old.rest();
            self.pictures.remove(&old.path);
            self.prepared.push(old);
        }
        let failed = self.current.as_ref().is_some_and(|p| self.errors.contains_key(p));
        let still = self.browsing || self.welcome.is_some() || self.prefs.is_some();
        let play = self.is_video() && self.can_play && !failed && !still;
        let ready = self.prepared.iter().position(|p| self.current.as_ref() == Some(&p.path));
        if let Some(i) = ready.filter(|_| play) {
            let mut player = self.prepared.swap_remove(i);
            player.set_volume(self.volume, self.is_silent(), self.gain);
            player.play(self.autoplay);
            self.waited = false;
            self.effects.push(Effect::StopTimer(Timer::Play));
            self.on_player(player.path.clone(), Ok(player));
        } else if play {
            self.effects.push(Effect::SetTimer(Timer::Play, PLAY_DELAY));
        } else {
            self.effects.push(Effect::StopTimer(Timer::Play));
        }
        self.effects.push(Effect::SetTimer(Timer::Prepare, PREPARE_DELAY));
    }

    /// Opens the videos before and after the current file, so that they begin
    /// at once, and closes those that are farther away.
    fn prepare_videos(&mut self) {
        if !self.can_play || self.browsing || self.minimized {
            return self.forget_prepared();
        }
        let Some(i) = self.index() else { return };
        let near = [Some(i + 1), i.checked_sub(1)].into_iter().flatten();
        let near: Vec<PathBuf> = near
            .filter_map(|i| self.files.get(i))
            .filter(|e| folder::is_video(&e.path) && !e.is_in_cloud())
            .map(|e| e.path.clone())
            .collect();
        let all = std::mem::take(&mut self.prepared);
        let (keep, far): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| near.contains(&p.path));
        self.prepared = keep;
        far.into_iter().for_each(Player::retire);
        for path in near {
            let ready = self.prepared.iter().any(|p| p.path == path);
            if !ready && !self.errors.contains_key(&path) && self.preparing.insert(path.clone()) {
                self.effects.push(Effect::Prepare(path));
            }
        }
    }

    /// Lets go of the files, so that other programs can move or delete them.
    pub fn forget_prepared(&mut self) {
        self.prepared.drain(..).for_each(Player::retire);
        if self.current.as_ref().is_some_and(|p| self.preparing.contains(p)) {
            // The one on screen was waiting for its player: it gets another.
            self.effects.push(Effect::SetTimer(Timer::Play, PLAY_DELAY));
        }
        self.preparing.clear();
        self.effects.push(Effect::StopTimer(Timer::Prepare));
    }

    pub fn on_prepared(&mut self, path: PathBuf, player: windows::core::Result<Player>) {
        if !self.preparing.remove(&path) {
            // Nobody waits for it any more.
            return player.map_or((), Player::retire);
        }
        if self.current.as_ref() == Some(&path) {
            // One has been faster.
            if self.video.is_none() && self.can_play && !self.browsing {
                let player = player.map(|mut p| {
                    p.set_volume(self.volume, self.is_silent(), self.gain);
                    p.play(self.starts());
                    p
                });
                self.effects.push(Effect::StopTimer(Timer::Play));
                self.on_player(path, player);
            } else if let Ok(p) = player {
                p.retire();
            }
            return;
        }
        // What is wrong with it will be told when it is opened again.
        let Ok(p) = player else { return };
        let here = self.index().unwrap_or(usize::MAX - 1);
        let near = |i: usize| i.abs_diff(here) == 1;
        if !self.browsing && self.files.iter().position(|e| e.path == path).is_some_and(near) {
            self.prepared.push(p);
        } else {
            p.retire();
        }
    }

    /// How much of the video is to be seen in place of its thumbnail, 0 to 1.
    pub fn blend(&self) -> f32 {
        self.begun.map_or(1.0, |t| (t.elapsed().as_secs_f32() / BLEND.as_secs_f32()).min(1.0))
    }

    /// The device for drawing has been settled, with or without graphics card.
    pub fn allow_video(&mut self) {
        self.can_play = true;
        // These may belong to another device.
        self.forget_prepared();
        self.start_video();
    }

    /// Goes on after an attempt to delete the file.
    pub fn resume_video(&mut self) {
        if self.video.is_none() {
            self.start_video();
        }
    }

    pub fn on_player(&mut self, path: PathBuf, player: windows::core::Result<Player>) {
        if self.current.as_ref() != Some(&path) || self.browsing {
            return;
        }
        match player {
            Ok(p) => {
                p.set_volume(self.volume, self.is_silent(), self.gain);
                self.video = Some(p);
            }
            Err(e) => self.video_failed(path, e.message().to_string()),
        }
        self.dirty = true;
    }

    fn video_failed(&mut self, path: PathBuf, reason: String) {
        self.video = None;
        self.pictures.remove(&path);
        if let Some(harm) = rescue::harm(&path) {
            self.harmed.insert(path.clone(), harm);
        }
        self.errors.insert(path, reason);
        self.learn_basics();
        self.relayout();
    }

    /// What is wrong with the video on screen, if it is not just of an unknown kind.
    pub fn harm(&self) -> Option<Harm> {
        self.harmed.get(self.current.as_ref()?).copied()
    }

    /// Finds out what there is to say about a file without a picture.
    fn learn_basics(&mut self) {
        let Some(path) = self.current.clone() else { return };
        let meta = std::fs::metadata(&path).ok();
        let bytes = meta.as_ref().map_or(0, |m| m.len());
        self.basics = Some((path, bytes, meta.and_then(|m| m.modified().ok())));
    }

    /// Fetches the next frame; returns whether more will follow.
    fn step_video(&mut self) -> bool {
        let (Some(v), Some(g), Some(path)) = (&mut self.video, &self.gfx, &self.current) else {
            return false;
        };
        let path = path.clone();
        let made = v.update(g);
        if v.failed() || made.is_err() {
            self.video_failed(path, String::new());
            return false;
        }
        let playing = v.is_playing();
        let waiting = v.may_show() && !self.pictures.contains_key(&path);
        let only_sound = v.only_sound();
        v.repeat(self.repeat == Repeat::One && !self.slideshow);
        let before = std::mem::replace(&mut self.played, playing.then(|| v.time()));
        let ended = before.is_some() && !playing && v.is_ended();
        // It has begun again by itself, which the TV does not know.
        let again = before.zip(self.played).is_some_and(|(a, b)| b + 1.0 < a) && !v.is_seeking();
        let moving =
            playing || waiting || v.is_seeking() || self.begun.is_some_and(|t| t.elapsed() < BLEND);
        if let Ok(Some((texture, size))) = made {
            let first = !self.pictures.contains_key(&path);
            let meta = std::fs::metadata(&path).ok();
            let picture = Picture {
                size,
                orientation: Orientation::default(),
                edge: None,
                tones: None,
                format: folder::video_format(&path),
                bytes: meta.as_ref().map_or(0, |m| m.len()),
                modified: meta.and_then(|m| m.modified().ok()),
                texture,
                detail: 1.0,
                full: true,
                animation: None,
            };
            self.pictures.insert(path, picture);
            if first && let Some(stage) = self.stage() {
                self.view.reset(&stage);
            }
            // Without a wait there was no thumbnail either.
            self.begun = self.waited.then(Instant::now);
            // Now there is something to control.
            self.relayout();
        }
        if only_sound && !self.only_sound {
            self.only_sound = true;
            self.learn_basics();
            self.relayout();
        }
        if playing && self.awake.is_none_or(|t| t.elapsed() > AWAKE) {
            self.awake = Some(Instant::now());
            self.effects.push(Effect::KeepAwake);
        }
        if again && self.repeat == Repeat::One {
            self.cast_seek();
            self.cast_play();
        }
        if ended && self.repeat == Repeat::All && !self.slideshow && self.drag.is_none() {
            self.play_next();
            return true;
        }
        moving && !self.browsing
    }

    /// Goes on with the next video of the folder, or once more with the only one.
    fn play_next(&mut self) {
        let Some(here) = self.index().filter(|_| !self.browsing) else { return };
        let n = self.files.len();
        let videos = (1..=n).map(|d| (here + d) % n);
        let next = videos.into_iter().find(|i| folder::is_video(&self.files[*i].path));
        if let Some(next) = next.filter(|i| *i != here) {
            self.show(self.files[next].path.clone());
            self.follows = true;
        }
        if let Some(v) = &mut self.video {
            v.play(true);
            self.cast_play();
        }
    }

    /// Whether the current video begins as soon as it can.
    pub fn starts(&self) -> bool {
        self.autoplay || self.follows
    }

    /// Whether the controls of the video are to be seen. They go when the pointer
    /// rests, wherever that is, or leaves the video.
    pub fn video_controls(&self) -> bool {
        let held = matches!(self.drag, Some(Drag::Seek { .. } | Drag::Volume | Drag::Slider));
        let menu = self.menu.is_some() && self.layout.tray.is_some();
        self.video.is_some() && (self.controls || held || menu)
    }

    /// Whether the bar that floats on the picture is to be seen. It goes like the
    /// controls of a video, but on a photo it stays as long as it is pointed at.
    pub fn tray_visible(&self) -> bool {
        let used = match self.video {
            Some(_) => self.video_controls(),
            None => self.controls || self.menu.is_some() || self.over_controls(),
        };
        self.layout.tray.is_some() && (used || self.error().is_some())
    }

    /// The bars that float on the picture.
    fn bars_at(&self, x: f32, y: f32) -> bool {
        let bars = [self.layout.tray, self.layout.rect(Id::VideoBar)];
        bars.iter().flatten().any(|bar| bar.contains(x, y))
    }

    /// Whether the pointer brings the controls of the video there.
    fn on_video(&self, x: f32, y: f32) -> bool {
        let area = self.layout.canvas;
        let shown = match (self.picture(), self.stage()) {
            (Some(_), Some(stage)) if !self.fullscreen => self.view.image_rect(&stage).meet(area),
            _ => area,
        };
        shown.contains(x, y) || self.bars_at(x, y)
    }

    fn leave_controls(&mut self) {
        if self.controls && !self.leaving {
            self.leaving = true;
            self.effects.push(Effect::SetTimer(Timer::Controls, LEAVE_TIME));
        }
    }

    /// The pointer is on something that floats on the picture and stays there.
    fn over_controls(&self) -> bool {
        let Some(r) = self.hover.filter(|id| *id != Id::Canvas).and_then(|id| self.layout.rect(id))
        else {
            return false;
        };
        let (x, y) = r.center();
        self.bars_at(x, y)
    }

    /// Shows the floating bar for a moment, so that one knows it is there.
    fn show_tray(&mut self) {
        if self.layout.tray.is_some() {
            self.show_controls();
        }
    }

    fn set_volume(&mut self, volume: f32, muted: bool) {
        let volume = volume.clamp(0.0, 1.0);
        if let Some(path) = self.current.clone().filter(|_| volume != self.volume) {
            // The video keeps it, unless it is the usual one again.
            self.volumes.retain(|(p, _)| *p != path);
            if (volume - self.default_volume).abs() > 0.01 {
                self.volumes.insert(0, (path, volume));
                self.volumes.truncate(MAX_VOLUMES);
            }
        }
        (self.volume, self.muted) = (volume, muted);
        self.tell_volume();
        self.show_controls();
    }

    fn tell_volume(&self) {
        if let Some(v) = &self.video {
            v.set_volume(self.volume, self.is_silent(), self.gain);
        }
    }

    /// Changes what videos without a volume of their own begin with.
    fn default_volume_to(&mut self, x: f32) {
        let Some(row) = self.layout.rect(Id::DefaultVolume) else { return };
        let r = ui::volume_track(row);
        self.default_volume = ((x - r.x) / r.w).clamp(0.0, 1.0);
        let own = |path: &PathBuf| self.volumes.iter().any(|(p, _)| p == path);
        if self.current.as_ref().is_some_and(|p| !own(p)) {
            self.volume = self.default_volume;
            self.tell_volume();
        }
        self.dirty = true;
    }

    /// The video waits for somebody to start it.
    pub fn waits_for_start(&self) -> bool {
        // Whoever looks for a certain moment wants to see it.
        !self.autoplay
            && !matches!(self.drag, Some(Drag::Seek { .. }))
            && (self.picture().is_some() || self.only_sound)
            && self.video.as_ref().is_some_and(|v| v.is_fresh())
    }

    fn show_controls(&mut self) {
        (self.controls, self.leaving) = (true, false);
        self.effects.push(Effect::SetTimer(Timer::Controls, CONTROLS_TIME));
        self.dirty = true;
    }

    fn seek_to(&mut self, x: f32) {
        if let (Some(r), Some(v)) = (self.layout.rect(Id::Seek), &mut self.video) {
            let t = ((x - r.x) / r.w).clamp(0.0, 1.0);
            v.seek(f64::from(t) * v.duration());
        }
        self.dirty = true;
    }

    fn volume_to(&mut self, x: f32) {
        if let Some(r) = self.layout.rect(Id::Volume) {
            self.set_volume((x - r.x - 10.0) / (r.w - 20.0), false);
        }
    }

    fn end_drag(&mut self) -> bool {
        let drag = self.drag.take();
        if let Some(Drag::Draw { .. }) = drag {
            self.end_stroke();
        }
        if let Some(Drag::Edit(hold)) = drag {
            self.release_in_editor(hold);
        }
        if let Some(Drag::Choose { from, to: usize::MAX, before }) = &drag {
            // Only a click: from the one that was picked last.
            let last = self.anchor.as_ref().and_then(|p| self.gallery.index_of(p));
            self.choose_between(last.unwrap_or(*from), *from, before);
        }
        if let Some(Drag::Text { from, moved: false }) = drag {
            self.copy_block_at(from);
        }
        if let Some(Drag::Seek { playing }) = drag {
            if let Some(v) = self.video.as_mut().filter(|_| playing) {
                v.play(true);
            }
            self.cast_seek();
        }
        if let Some(Drag::Map { when, pace, moved, .. }) = drag {
            self.release_map(pace, when, moved);
        }
        if let Some(Drag::FilmGrip { moved: false, .. }) = drag {
            // Only a click: up as far as possible, or back.
            let usual = self.film_height() > ui::FILM_H + 2.0;
            let to = if usual { ui::FILM_H } else { *ui::FILM_HS.end() };
            self.resize_film(to, self.layout.film.map_or(0.0, |f| f.center().0));
        }
        drag.is_some()
    }

    fn queue(&mut self, job: Job, urgent: bool) {
        if urgent {
            self.loader.urgent(job.clone());
        } else if !self.pending.contains(&job) {
            self.loader.later(job.clone());
        }
        self.pending.insert(job);
    }

    /// Requests what the current position needs and forgets what it does not.
    fn load(&mut self) {
        if self.browsing {
            return self.load_gallery();
        }
        let Some(current) = self.current.clone() else { return };
        let mut near = vec![current.clone()];
        if let Some(i) = self.index() {
            for d in 1..=PREFETCH {
                near.extend(self.files.get(i + d).map(|e| e.path.clone()));
                near.extend(i.checked_sub(d).map(|j| self.files[j].path.clone()));
            }
        }
        let film: HashSet<PathBuf> = self.film_paths().into_iter().collect();
        for job in self.loader.cancel(|p| near.iter().any(|n| n == p) || film.contains(p)) {
            self.forget_request(&job);
        }
        self.pictures.retain(|p, _| near.contains(p));
        self.errors.retain(|p, _| near.contains(p));
        // Full resolution is large; keep it for the picture on screen only.
        self.pictures.retain(|p, pic| *p == current || !pic.full || pic.detail_is_cheap());

        for path in near {
            let known = self.pictures.contains_key(&path) || self.errors.contains_key(&path);
            if known || folder::is_video(&path) {
                continue;
            }
            let job = Job::Preview(path.clone());
            let now = path == current;
            if !self.pending.contains(&job) || (now && !self.being_decoded(&job)) {
                self.queue(job, now);
            }
        }
        let photo = !folder::is_video(&current);
        let unheard = !photo && self.even && !self.loud.contains_key(&current);
        if unheard && !Entry::new(current.clone()).is_in_cloud() {
            self.queue(Job::Loudness(current.clone()), false);
        }
        self.look_for_codes();
        self.look_for_faces();
        if photo
            && self.panel == Some(Panel::Info)
            && self.exif.as_ref().is_none_or(|e| e.0 != current)
        {
            self.queue(Job::Exif(current), true);
        }
        self.load_thumbs();
    }

    /// What is visible comes first, then a screen of thumbnails around it.
    fn load_gallery(&mut self) {
        self.scrolled = false;
        if self.is_mapped() {
            return self.load_map();
        }
        let g = &self.gallery;
        let seen = g.visible(g.target);
        // On the way to somewhere else, what lies around is not worth it.
        let passing = (g.target - g.scroll).abs() > g.page();
        let near = if passing { seen.clone() } else { g.nearby(g.target) };
        let order = seen.clone().chain(seen.end..near.end).chain(near.start..seen.start);
        let wanted: Vec<PathBuf> = order.map(|i| g.files()[i].path.clone()).collect();
        // Everything still waiting is asked for again, in the order it is needed now.
        for job in self.loader.cancel(|_| false) {
            self.forget_request(&job);
        }
        self.limit_thumbs(&wanted);
        self.request_thumbs(wanted);
        self.sharpen_gallery();
        self.load_moving();
        self.load_portraits();
    }

    // ---- GIFs in the gallery and the filmstrip ----

    /// The GIFs that can be seen, or are about to be, and where they are. Those of
    /// the filmstrip play only if videos do as well.
    fn gifs(&self, coming: bool) -> Vec<(PathBuf, Rect)> {
        let is_gif = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
        let mut out = Vec::new();
        if self.browsing {
            let g = &self.gallery;
            for i in g.visible(if coming { g.target } else { g.scroll }) {
                let path = &g.files()[i].path;
                if is_gif(path) {
                    out.push((path.clone(), g.cell(i)));
                }
            }
        } else if let Some(film) = self.layout.film.filter(|_| self.autoplay) {
            let scroll = if coming { self.film_target } else { self.film_scroll };
            for i in self.strip.visible(film, scroll) {
                // The files may have changed a moment ago.
                let path = self.files.get(i).map(|e| &e.path).filter(|p| is_gif(p));
                out.extend(path.map(|p| (p.clone(), self.strip.cell(film, scroll, i))));
            }
        }
        out
    }

    /// Has them decoded, a few at a time, and forgets distant ones.
    fn load_moving(&mut self) {
        let seen = self.gifs(true);
        if self.browsing {
            let g = &self.gallery;
            let near = g.nearby(g.target).map(|i| g.files()[i].path.as_path());
            let near: HashSet<&Path> = near.collect();
            self.moving.retain(|p, _| near.contains(p.as_path()));
        }
        let mut total: usize = self.moving.values().map(|m| m.bytes()).sum();
        if total > MAX_MOVING {
            self.moving.retain(|p, _| seen.iter().any(|(s, _)| s == p));
            total = self.moving.values().map(|m| m.bytes()).sum();
        }
        let mut busy = self.pending.iter().filter(|j| matches!(j, Job::Moving(..))).count();
        for (path, cell) in seen {
            if busy >= MOVING_THREADS || total > MAX_MOVING {
                break;
            }
            let sharp = cell.w.max(cell.h) * self.scale * 0.75 <= THUMBS[0] as f32;
            let side = if sharp { THUMBS[0] } else { THUMBS[1] };
            let known = self.moving.get(&path).is_some_and(|m| m.side >= side);
            let job = Job::Moving(path, side);
            if !known && !self.pending.contains(&job) {
                busy += 1;
                self.queue(job, false);
            }
        }
        self.move_on();
    }

    /// Shows the frames that are due and waits for the next one.
    fn move_on(&mut self) {
        self.effects.push(Effect::StopTimer(Timer::Moving));
        let seen = self.gifs(false);
        let Some(gfx) = self.gfx.as_ref().filter(|_| !self.minimized) else { return };
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for (path, _) in seen {
            let Some(m) = self.moving.get_mut(&path) else { continue };
            if m.frames.is_empty() {
                continue;
            }
            if m.bitmap.is_none() || m.due <= now {
                if m.bitmap.is_some() {
                    m.at = (m.at + 1) % m.frames.len();
                }
                let f = &m.frames[m.at];
                // One that was out of sight goes on where it stopped.
                let late = now.saturating_duration_since(m.due) > f.delay;
                m.due = if m.bitmap.is_none() || late { now } else { m.due } + f.delay;
                m.bitmap = gfx.bitmap(&f.pixels, None).ok();
                self.dirty = true;
            }
            next = Some(next.map_or(m.due, |n| n.min(m.due)));
        }
        if let Some(next) = next {
            let wait = next.saturating_duration_since(now).max(Duration::from_millis(10));
            self.effects.push(Effect::SetTimer(Timer::Moving, wait));
        }
    }

    pub fn set_minimized(&mut self, on: bool) {
        if std::mem::replace(&mut self.minimized, on) != on {
            self.move_on();
        }
    }

    fn sharpen_gallery(&mut self) {
        let g = &self.gallery;
        let seen = g.visible(g.target).map(|i| (g.files()[i].path.clone(), g.cell(i)));
        self.sharpen_tiles(seen.collect());
    }

    fn sharpen_film(&mut self) {
        let Some(film) = self.layout.film else { return };
        let seen = self.strip.visible(film, self.film_target);
        let cell = |i| self.strip.cell(film, self.film_target, i);
        let tiles = seen.filter_map(|i| Some((self.files.get(i)?.path.clone(), cell(i))));
        self.sharpen_tiles(tiles.collect());
    }

    /// Asks for larger thumbnails where the ready ones would look soft.
    fn sharpen_tiles(&mut self, tiles: Vec<(PathBuf, Rect)>) {
        let mut wanted = Vec::new();
        for (path, cell) in tiles {
            let Some(t) = self.thumbs.get(&path) else { continue };
            let Some((w, h)) = t.texture.as_ref().map(|t| t.size()) else { continue };
            // What does not fit into the cell is cut off.
            let longest = w.max(h) * (cell.w / w.max(1.0)).max(cell.h / h.max(1.0));
            let needed = longest * self.scale * 0.85;
            let mut sides = [TINY].into_iter().chain(THUMBS);
            let side = sides.find(|s| *s as f32 >= needed).unwrap_or(THUMBS[2]);
            // Windows had nothing larger the last time.
            let small = (w.max(h) as i32) < t.have * 9 / 10;
            if side > t.asked && !small {
                wanted.push((path, side));
            }
        }
        for (path, side) in wanted {
            self.request_thumb(path, side);
        }
    }

    fn forget_request(&mut self, job: &Job) {
        self.pending.remove(job);
        if let Job::Thumb(p, _) = job
            && let Some(t) = self.thumbs.get_mut(p)
        {
            t.asked = t.have;
            if t.have == 0 {
                self.thumbs.remove(p);
            }
        }
    }

    fn limit_thumbs(&mut self, wanted: &[PathBuf]) {
        if self.thumbs.values().map(|t| t.bytes()).sum::<usize>() > MAX_THUMBS {
            let keep: HashSet<&PathBuf> = wanted.iter().collect();
            // All at once would take long enough to be noticed.
            let mut left = FORGOTTEN;
            self.thumbs.retain(|p, _| {
                let stay = left == 0 || keep.contains(p);
                left -= usize::from(!stay);
                stay
            });
        }
    }

    /// Whether a worker has taken the job already, so asking again would do it twice.
    fn being_decoded(&self, job: &Job) -> bool {
        self.pending.contains(job) && !self.loader.is_waiting(job)
    }

    fn film_paths(&self) -> Vec<PathBuf> {
        let Some(film) = self.layout.film else { return Vec::new() };
        let seen = self.strip.visible(film, self.film_target);
        // The files may have changed a moment ago.
        self.files.get(seen).unwrap_or_default().iter().map(|e| e.path.clone()).collect()
    }

    fn load_thumbs(&mut self) {
        let mut wanted = self.film_paths();
        // Shown until the first frame is there.
        wanted.extend(self.current.clone().filter(|_| self.is_video()));
        self.limit_thumbs(&wanted);
        self.request_thumbs(wanted);
        self.sharpen_film();
        self.sharpen_poster();
        self.load_moving();
    }

    fn sharpen_poster(&mut self) {
        let Some(path) = self.current.clone().filter(|_| self.is_video()) else { return };
        if self.thumbs.get(&path).is_some_and(|t| t.texture.is_some() && t.asked < THUMBS[2]) {
            self.request_thumb(path, THUMBS[2]);
        }
    }

    fn request_thumbs(&mut self, wanted: Vec<PathBuf>) {
        // Thousands of tiny ones fit on the screen.
        let tiny = self.browsing && self.look.size * self.scale < TINY as f32 * 0.8;
        let side = if tiny { TINY } else { THUMBS[0] };
        for path in wanted {
            if !self.thumbs.contains_key(&path) {
                self.request_thumb(path, side);
            }
        }
    }

    fn request_thumb(&mut self, path: PathBuf, side: i32) {
        self.thumbs.entry(path.clone()).or_default().asked = side;
        self.queue(Job::Thumb(path, side), false);
    }

    /// Loads the full resolution once the preview would look soft.
    fn sharpen(&mut self) {
        let (Some(path), Some(pic)) = (self.current.clone(), self.picture()) else { return };
        let needed = self.view.target_scale() * self.scale;
        if !pic.full && needed > pic.detail * 1.02 {
            let job = Job::Full(path);
            if !self.pending.contains(&job) {
                self.queue(job, true);
            }
        }
    }

    pub fn on_loaded(&mut self) {
        if self.saving {
            return;
        }
        let (mut sized, mut moving) = (false, false);
        for done in self.loader.take() {
            match done {
                Done::Image { path, full, result } => {
                    self.pending.remove(&if full {
                        Job::Full(path.clone())
                    } else {
                        Job::Preview(path.clone())
                    });
                    self.on_image(path, result);
                }
                thumb @ Done::Thumb { .. } => {
                    self.arrived.push_back(thumb);
                    continue;
                }
                Done::Moving(path, side, frames) => {
                    self.pending.remove(&Job::Moving(path.clone(), side));
                    let m = Moving { side, frames, at: 0, due: Instant::now(), bitmap: None };
                    self.moving.insert(path, m);
                    moving = true;
                }
                Done::Sizes(list, found) => sized |= self.on_sizes(list, found),
                Done::Seen(scan) => self.on_seen(scan),
                Done::Folder(file, list, aspects) => {
                    let wanted = !self.browsing
                        && self.source.is_none()
                        && self.current.as_ref().is_some_and(|c| c.parent() == file.parent());
                    self.pending.remove(&Job::Folder(file));
                    if wanted {
                        self.on_folder(list, aspects);
                    }
                }
                Done::Gallery { query, known, list, aspects, old } => {
                    if old {
                        if self.gallery.loaded || query.place != self.gallery.place {
                            continue;
                        }
                    } else {
                        self.pending.remove(&Job::Gallery(query.clone()));
                    }
                    self.on_gallery(query, known, *list, aspects);
                }
                Done::Inside(dir, folders) => {
                    self.pending.remove(&Job::Inside(dir.clone()));
                    self.on_inside(dir, folders);
                }
                Done::Small(query, count) => {
                    self.pending.remove(&Job::Small(query.clone()));
                    if query == self.small_query() {
                        self.small = Some((query, count));
                        self.format_menu_again();
                    }
                }
                Done::Exif(path, exif) => {
                    self.pending.remove(&Job::Exif(path.clone()));
                    if self.current.as_ref() == Some(&path) {
                        self.exif = Some((path, exif));
                    }
                }
                Done::Encode(plan, sample) => self.on_encoded(plan, sample),
                Done::Rescue(path, found) => self.on_rescued(path, found),
                Done::Studio(made) => self.on_studio(made),
                Done::Tile(got) => self.on_tile(got),
                Done::Fetch(brain, progress) => self.on_fetch(brain, progress),
                Done::Update(news) => self.on_update(news),
                Done::Copy(path, turns, pixels) => {
                    self.pending.remove(&Job::Copy(path.clone(), turns));
                    match pixels {
                        Some(p) => self.effects.push(Effect::CopyFiles(vec![path], Some(p))),
                        None => self.notify(self.s.failed),
                    }
                }
                Done::CopyDrawn(plan, pixels) => {
                    self.pending.remove(&Job::CopyDrawn(plan));
                    match pixels {
                        Some(p) => self.effects.push(Effect::CopyFiles(Vec::new(), Some(p))),
                        None => self.notify(self.s.failed),
                    }
                }
                Done::Codes(path, turns, codes) => self.on_codes(path, turns, codes),
                Done::SiteIcon(host, icon) => {
                    self.pending.remove(&Job::SiteIcon(host.clone()));
                    let g = self.gfx.as_ref();
                    let icon = icon.and_then(|p| g?.upload(p, None).ok());
                    self.sites.insert(host, icon);
                }
                Done::Portrait(job, face) => {
                    self.pending.remove(&job);
                    if let Job::Portrait(id, ..) = *job {
                        let g = self.gfx.as_ref();
                        let face = face.and_then(|p| g?.upload(p, None).ok());
                        self.portraits.insert(id, face);
                    }
                }
                Done::Named => self.on_named(),
                Done::Who(path, who) => self.on_sights(path, who),
                Done::Loudness(path, loud) => self.on_loudness(path, loud),
                Done::Find(job, page) => self.on_found(*job, page),
                Done::Device(device) => self.on_device(device),
                Done::Looked => self.on_looked(),
                Done::Printing(news) => self.on_printing(news),
                Done::Cast(number, news) => self.on_cast_news(number, news),
            }
            self.dirty = true;
        }
        self.look_for_codes();
        self.look_for_faces();
        if moving {
            self.load_moving();
        }
        // Otherwise the next frame does it.
        let soon = self.unpacked.is_some_and(|t| t.elapsed() < 2 * UNPACKING);
        if soon && !sized {
            self.dirty |= !self.arrived.is_empty();
        } else {
            self.unpack_thumbs(sized);
        }
    }

    /// Makes textures of the thumbnails that have arrived, as many as fit into a
    /// frame. `sized` says that new proportions are known.
    fn unpack_thumbs(&mut self, mut sized: bool) {
        let begun = Instant::now();
        let (mut thumbs, mut fresh) = (false, Vec::new());
        while begun.elapsed() < UNPACKING
            && let Some(done) = self.arrived.pop_front()
        {
            let Done::Thumb { path, side, pixels, edge, length } = done else { continue };
            self.pending.remove(&Job::Thumb(path.clone(), side));
            let known = pixels.is_some();
            let texture = pixels.and_then(|p| self.gfx.as_ref()?.upload(p, None).ok());
            let new = texture.is_some().then(|| path.clone());
            let t = self.thumbs.entry(path).or_default();
            fresh.extend(new.filter(|_| t.texture.is_none()));
            if known {
                t.edge = edge;
            }
            t.asked = t.asked.max(side);
            t.length = length.or(t.length);
            if side >= t.have {
                t.have = side;
                t.texture = texture.or(t.texture.take());
            }
            thumbs = true;
        }
        fresh.iter().for_each(|p| self.freshen(p));
        self.unpacked = Some(begun);
        self.dirty |= thumbs || sized;
        if thumbs || sized {
            sized |= self.adopt_aspects();
        }
        if self.browsing && sized {
            self.arrange_gallery(None);
            self.load();
        } else if sized {
            self.refill_strip();
            self.load_thumbs();
        } else if self.browsing && thumbs {
            self.sharpen_gallery();
        } else if thumbs {
            self.sharpen_film();
            self.sharpen_poster();
        }
    }

    fn on_image(&mut self, path: PathBuf, result: Result<Decoded, String>) {
        let is_current = self.current.as_ref() == Some(&path);
        let first = !self.pictures.contains_key(&path);
        let Some(gfx) = &self.gfx else { return };
        let made = result.and_then(|mut d| {
            if let Some(f) = d.frames.first() {
                d.pixels = f.pixels.clone();
            }
            let detail = d.pixels.w as f32 / d.size.0.max(1) as f32;
            let full = d.is_full();
            let edge = Some(d.pixels.edge_brightness());
            let tones = d.pixels.tones();
            let texture = gfx.upload(d.pixels, d.profile).map_err(|e| e.message().to_string())?;
            Ok(Picture {
                detail,
                full,
                edge,
                tones,
                size: d.size,
                orientation: d.orientation,
                format: d.format,
                bytes: d.bytes,
                modified: d.modified,
                texture,
                animation: (d.frames.len() > 1).then_some(Animation { frames: d.frames, at: 0 }),
            })
        });
        match made {
            Ok(p) => {
                self.errors.remove(&path);
                self.pictures.insert(path, p);
            }
            Err(e) if first => {
                self.errors.insert(path, e);
                if is_current {
                    self.learn_basics();
                    // Offers to rescue what is left.
                    self.relayout();
                }
            }
            // The preview stays if only the full resolution failed.
            Err(_) => {}
        }
        if is_current {
            if first {
                if let Some(stage) = self.stage() {
                    self.view.reset(&stage);
                }
                self.start_animation();
            }
            self.sharpen();
        }
    }

    fn on_folder(&mut self, mut list: Vec<Entry>, mut aspects: Vec<f32>) {
        let old_index = self.index().unwrap_or(0);
        let Some(current) = self.current.clone() else { return };
        let same = |e: &Entry| {
            e.path.as_os_str().eq_ignore_ascii_case(current.as_os_str()) || e.path == current
        };
        let found = list.iter().position(same);
        match found {
            // Keep the spelling we were opened with: caches are keyed by it.
            Some(i) => list[i].path = current.clone(),
            // Opened under an unusual extension: still show it.
            None if current.exists() => {
                list.insert(0, Entry::new(current.clone()));
                aspects.insert(0, sizes::UNKNOWN);
            }
            None => {}
        }
        // Reload what other programs have changed in the meantime.
        let old = std::mem::take(&mut self.files);
        self.forget_changed(&old, &list);
        self.files = old;
        if list == self.files {
            self.load();
            return;
        }
        self.lit.clear();
        self.files = list;
        self.aspects = aspects;
        self.adopt_aspects();
        if found.is_none() && !current.exists() {
            let place = self.its_gallery();
            self.current = None;
            if self.files.is_empty() {
                return self.open_gallery(place);
            }
            if let Some(e) = self.files.get(old_index.min(self.files.len().saturating_sub(1))) {
                let path = e.path.clone();
                self.show(path);
            }
        }
        self.relayout();
        self.load();
        self.load_film_sizes();
        self.effects.push(Effect::SetTimer(Timer::Prepare, PREPARE_DELAY));
    }

    /// The window was activated: other programs may have changed the folder.
    /// Lists that are being made lack what has just appeared.
    fn forget_lists(&mut self) {
        self.pending.retain(|j| !matches!(j, Job::Folder(_) | Job::Gallery(_)));
    }

    pub fn refresh(&mut self) {
        let job = match &self.current {
            _ if self.browsing => self.gallery_job(self.gallery.place.clone(), None),
            Some(p) => match &self.source {
                Some(place) => self.gallery_job(place.clone(), None),
                None => Job::Folder(p.clone()),
            },
            None => return,
        };
        self.effects.push(Effect::SetTimer(Timer::Prepare, PREPARE_DELAY));
        self.queue(job, false);
    }

    /// Continues on another renderer, taking along the pictures whose pixels
    /// are still known and loading the others again.
    pub fn set_renderer(&mut self, g: Gfx) {
        self.flow.forget();
        g.scale_text(f32::from(self.text_scale) / 100.0);
        g.use_face(self.face);
        g.use_icons(self.pack.clone());
        self.faces = g.faces();
        self.redo_export();
        for (path, mut p) in std::mem::take(&mut self.pictures) {
            if let Some(t) = g.adopt(p.texture) {
                p.texture = t;
                self.pictures.insert(path, p);
            }
        }
        // Moving all of them would take longer than a frame. The others are soon
        // there again.
        let visible: HashSet<PathBuf> = match self.browsing {
            true => {
                let seen = self.gallery.visible(self.gallery.scroll);
                self.gallery.files()[seen].iter().map(|e| e.path.clone()).collect()
            }
            false => self.film_paths().into_iter().chain(self.current.clone()).collect(),
        };
        self.thumbs.retain(|p, t| t.texture.is_none() || visible.contains(p));
        for (path, t) in std::mem::take(&mut self.thumbs) {
            let had = t.texture.is_some();
            let texture = t.texture.and_then(|t| g.adopt(t));
            // Lost ones are not listed: they are requested again below.
            if texture.is_some() || !had {
                self.thumbs.insert(path, Thumb { texture, ..t });
            }
        }
        self.moving.values_mut().for_each(|m| m.bitmap = None);
        for p in &mut self.programs {
            p.icon = p.icon.take().and_then(|t| g.adopt(t));
        }
        for icon in self.sites.values_mut().chain(self.portraits.values_mut()) {
            *icon = icon.take().and_then(|t| g.adopt(t));
        }
        self.gfx = Some(g);
        self.redo_rescued();
        self.redo_samples();
        self.redo_map();
        self.redo_editor();
        self.redo_proof();
        // Its frames belong to the renderer that is gone.
        self.forget_prepared();
        self.start_video();
        self.load();
        self.dirty = true;
    }

    // ---- Timers and animation ----

    fn start_animation(&mut self) {
        let delay = self.current.as_ref().and_then(|p| self.pictures.get(p)).and_then(|p| {
            let a = p.animation.as_ref()?;
            Some(a.frames[a.at].delay)
        });
        self.effects.push(match delay {
            Some(d) => Effect::SetTimer(Timer::Animation, d),
            None => Effect::StopTimer(Timer::Animation),
        });
    }

    pub fn on_timer(&mut self, t: Timer) {
        // All timers fire once; those that repeat are set again.
        self.effects.push(Effect::StopTimer(t));
        self.dirty = true;
        match t {
            Timer::Animation => {
                let current = self.current.clone().unwrap_or_default();
                if let (Some(p), Some(gfx)) = (self.pictures.get_mut(&current), &self.gfx)
                    && let Some(a) = &mut p.animation
                {
                    a.at = (a.at + 1) % a.frames.len();
                    if let Ok(b) = gfx.bitmap(&a.frames[a.at].pixels, None) {
                        p.texture.bitmap = b;
                    }
                }
                self.start_animation();
            }
            Timer::Slide
                if self.slideshow && self.video.as_ref().is_some_and(|v| v.is_playing()) =>
            {
                // Let it finish.
                let soon = Duration::from_millis(400);
                self.effects.push(Effect::SetTimer(Timer::Slide, soon));
            }
            Timer::Slide if self.slideshow => {
                let next = self.index().map_or(0, |i| (i + 1) % self.files.len().max(1));
                if let Some(e) = self.files.get(next) {
                    let path = e.path.clone();
                    self.keep_view(DISSOLVE, None);
                    self.show(path);
                }
                self.effects.push(Effect::SetTimer(Timer::Slide, self.slide_time()));
            }
            Timer::Slide => {}
            Timer::Tip => {
                self.tip = self.hover;
                if let Some(m) = &mut self.menu {
                    m.tip = m.selected.is_some_and(|i| i < m.buttons);
                }
                self.follow_pointer_in_menus();
            }
            Timer::Controls => {
                (self.controls, self.leaving) = (false, false);
                if self.video.is_some() && self.over_controls() {
                    self.tip = None;
                }
            }
            Timer::Toast => self.drop_toast(),
            Timer::Play => {
                // If it is on its way already, it plays when it arrives.
                let wanted = |p: &PathBuf| !self.browsing && !self.preparing.contains(p);
                if let Some(path) = self.current.clone().filter(wanted) {
                    self.effects.push(Effect::Play(path));
                }
            }
            Timer::Menu => self.leave_menu(),
            Timer::Name => {
                let free = self.menu.is_none() && self.pressed.is_none() && self.browsing;
                self.named = self.pointed_at().filter(|_| free);
            }
            Timer::Prepare => {
                self.prepare_videos();
                self.listen_near();
            }
            Timer::Slow => self.slow = true,
            Timer::News => {
                (self.news, self.flow.news) = (None, None);
                self.relayout();
            }
            Timer::Moving => self.move_on(),
            Timer::Spin => self.turn(),
            Timer::Map => self.ask_for_tiles_again(),
            Timer::Update => self.on_update_timer(),
            Timer::Caret if self.typing() => {
                self.caret = !self.caret;
                self.effects.push(Effect::SetTimer(Timer::Caret, BLINK));
            }
            Timer::Caret => {}
        }
    }

    fn slide_time(&self) -> Duration {
        Duration::from_secs(self.slide.into())
    }

    /// The pointer rests on an item that leads to another menu.
    fn follow_pointer_in_menus(&mut self) {
        let Some((x, y)) = self.mouse else { return };
        let there = |m: &mut Menu| m.at(x, y).is_some_and(|i| m.leads_on(i));
        let Some(menu) = self.menu.take_if(there) else { return };
        if let Some(i) = menu.at(x, y) {
            self.choose(menu, i);
        }
    }

    /// The pointer has been away from a menu for a moment: back to the one that
    /// opened it, and on to the next if it points at an item that leads there.
    fn leave_menu(&mut self) {
        let Some(menu) = self.menu.take_if(|m| m.leaving && m.parent.is_some()) else { return };
        let Some(mut parent) = menu.parent.map(|p| *p) else { return };
        let at = self.mouse.and_then(|(x, y)| parent.at(x, y));
        parent.selected = at;
        match at.filter(|i| parent.leads_on(*i)) {
            Some(i) => self.choose(parent, i),
            None => {
                if at.is_some_and(|i| i < parent.buttons) {
                    self.effects.push(Effect::SetTimer(Timer::Tip, TIP_DELAY));
                }
                self.menu = Some(parent);
            }
        }
    }

    /// Lights the item below the pointer in the menu that opened this one. Where
    /// the pointer only passes on its way over, nothing closes yet.
    fn point_beside_menu(&mut self) {
        let Some(menu) = &mut self.menu else { return };
        let Some(parent) = &mut menu.parent else { return };
        let at = self.mouse.filter(|(x, y)| !menu.rect.contains(*x, *y));
        let inside = self.mouse.is_some() && at.is_none();
        let on = at.and_then(|(x, y)| parent.at(x, y));
        let lit = Some(on.unwrap_or(menu.from));
        self.dirty |= parent.selected != lit;
        parent.selected = lit;
        let away = !inside && on != Some(menu.from);
        if away != menu.leaving {
            menu.leaving = away;
            self.effects.push(match away {
                true => Effect::SetTimer(Timer::Menu, MENU_DELAY),
                false => Effect::StopTimer(Timer::Menu),
            });
        }
    }

    /// Advances all animations; returns whether another frame is needed.
    pub fn step(&mut self) -> bool {
        let now = Instant::now();
        // The first frame after a pause advances by one typical frame.
        let dt = self.last_frame.map_or(1.0 / 60.0, |t| (now - t).as_secs_f32().min(0.05));
        self.step_by(dt)
    }

    /// The same if this many seconds have passed since the last frame.
    pub fn step_by(&mut self, dt: f32) -> bool {
        // Nothing takes any time if nothing is to move.
        let real = dt;
        let dt = if self.is_still() { 1.0 } else { dt };
        let mut moving = self.view.step(dt);
        moving |= self.step_video();
        moving |= self.step_gain(real);
        moving |= self.choose_beyond(real);
        moving |= self.step_live(real);
        moving |= self.step_laser();
        moving |= self.step_editor(dt);
        moving |= self.step_welcome(dt);
        moving |= self.step_prefs(dt);
        moving |= self.step_map(dt);
        if self.scrolled && self.browsing {
            self.load();
        }
        if !self.arrived.is_empty() && !self.saving {
            self.unpack_thumbs(false);
            moving |= !self.arrived.is_empty();
        }
        moving |= self.export.as_mut().is_some_and(|e| e.view.step(dt));

        let k = 1.0 - (-dt * 18.0).exp();
        let d = self.film_target - self.film_scroll;
        if self.rides_to(self.film_target) {
            // It has a pace of its own.
        } else if d.abs() > 0.3 {
            self.film_scroll += d * k;
            moving = true;
        } else {
            self.film_scroll = self.film_target;
        }
        let g = &mut self.gallery;
        let mut d = g.target - g.scroll;
        // A long way is not worth watching: only its end is.
        let far = 3.0 * self.layout.canvas.h.max(1.0);
        if d.abs() > far {
            d = d.signum() * far / 3.0;
            g.scroll = g.target - d;
        }
        if d.abs() > 0.3 {
            g.scroll += d * k;
            moving = true;
        } else {
            g.scroll = g.target;
        }
        moving |= self.step_flow(dt);

        if let Some(id) = self.hover {
            self.glow.entry(id).or_insert(0.0);
        }
        let hover = self.hover;
        self.glow.retain(|id, v| {
            // It lights up at once, and lingers for a moment.
            let (to, pace) = if hover == Some(*id) { (1.0, 24.0) } else { (0.0, 11.0) };
            *v += (to - *v) * (1.0 - (-dt * pace).exp());
            if (to - *v).abs() < 0.02 {
                *v = to;
            } else {
                moving = true;
            }
            *v > 0.0 || to > 0.0
        });
        if let Some((.., spread)) = &mut self.ripple {
            *spread += dt / RIPPLE;
            moving = true;
        }
        self.ripple.take_if(|r| r.2 >= 1.0);
        let over = self.lit_at();
        if let Some(i) = over {
            self.lit.entry(i).or_insert(0.0);
        }
        let k = 1.0 - (-dt * 20.0).exp();
        self.lit.retain(|i, v| {
            let to = if over == Some(*i) { 1.0 } else { 0.0 };
            *v += (to - *v) * k;
            if (to - *v).abs() < 0.02 {
                *v = to;
            } else {
                moving = true;
            }
            *v > 0.0 || to > 0.0
        });
        self.last_frame = moving.then(Instant::now);
        moving
    }

    // ---- Pointer ----

    /// The picture in the gallery or the filmstrip under the pointer.
    fn pointed_at(&self) -> Option<usize> {
        match (self.browsing, self.hover) {
            (true, Some(Id::Canvas)) => self.mouse.and_then(|(x, y)| self.gallery.picture_at(x, y)),
            (false, Some(Id::Film)) => self.mouse.and_then(|(x, y)| self.film_index_at(x, y)),
            (false, _) => self.film_target(),
            _ => None,
        }
    }

    /// The picture or the person that lights up under the pointer.
    pub fn lit_at(&self) -> Option<usize> {
        if self.is_mapped() {
            let (x, y) = self.mouse.filter(|_| self.hover == Some(Id::Canvas))?;
            return self.pin_at(x, y);
        }
        if !matches!(self.only, Only::People(_)) || !self.browsing {
            return self.pointed_at();
        }
        let (x, y) = self.mouse.filter(|_| self.hover == Some(Id::Canvas))?;
        self.gallery.folder_at(x, y)
    }

    pub fn lit(&self, index: usize) -> f32 {
        self.lit.get(&index).copied().unwrap_or(0.0)
    }

    fn set_hover(&mut self, id: Option<Id>) {
        if self.hover == id {
            return;
        }
        self.hover = id;
        self.hold_toast();
        self.tip = None;
        self.effects.push(match id {
            Some(_) => Effect::SetTimer(Timer::Tip, TIP_DELAY),
            None => Effect::StopTimer(Timer::Tip),
        });
        self.dirty = true;
    }

    /// The pointer is over a caption button, which Windows tracks separately.
    pub fn on_caption_hover(&mut self, id: Option<Id>) {
        self.mouse = None;
        self.set_hover(id);
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        let moved = self.mouse != Some((x, y));
        self.mouse = Some((x, y));
        let floating = self.video.is_some() || self.layout.tray.is_some();
        if (self.fullscreen || floating) && moved {
            if self.video.is_some() && self.drag.is_none() && !self.on_video(x, y) {
                self.leave_controls();
            } else {
                self.show_controls();
            }
        }
        match &mut self.drag {
            Some(Drag::Picture { from }) => {
                let (dx, dy) = (x - from.0, y - from.1);
                *from = (x, y);
                if let Some(stage) = self.stage() {
                    self.view.drag(&stage, dx, dy);
                }
                self.dirty = true;
                return;
            }
            Some(Drag::Map { .. }) => return self.drag_map((x, y)),
            Some(Drag::Draw { .. }) => return self.draw_to((x, y)),
            Some(Drag::Edit(_)) => return self.move_in_editor((x, y)),
            Some(Drag::Thickness) => return self.thickness_to(x),
            Some(Drag::Hue) => return self.hue_to(x),
            Some(Drag::Slider) => return self.slide_to(x),
            Some(Drag::FilmBar { grip }) => {
                let left = x - *grip;
                return self.drag_film(left);
            }
            Some(Drag::GalleryBar { grip }) => {
                let top = y - *grip;
                return self.drag_gallery(top);
            }
            Some(Drag::Timeline) => return self.drag_timeline(y, false),
            Some(Drag::Seek { .. }) => return self.seek_to(x),
            Some(Drag::Volume) => return self.volume_to(x),
            Some(Drag::Typed(id)) => {
                let id = *id;
                return self.select_typed(id, x);
            }
            Some(Drag::Text { from, moved }) => {
                let (px, py) = self.pressed_at;
                *moved |= (x - px).hypot(y - py) > DRAG_START;
                if *moved {
                    let from = *from;
                    self.pick_to(from, x, y);
                }
                return;
            }
            Some(Drag::Choose { from, .. }) => {
                // A shaking hand is not meant to pick anything yet.
                let from = *from;
                let (px, py) = self.pressed_at;
                if (x - px).hypot(y - py) > DRAG_START || self.gallery.closest(x, y) != Some(from) {
                    self.choose_to_pointer();
                }
                return;
            }
            Some(Drag::DefaultVolume) => return self.default_volume_to(x),
            Some(Drag::IconSide) => return self.icon_side_to(x),
            Some(Drag::Quality) => return self.quality_to(x),
            Some(Drag::Preview { from }) => {
                let (dx, dy) = (x - from.0, y - from.1);
                *from = (x, y);
                return self.drag_preview(dx, dy);
            }
            Some(Drag::PanelEdge { grip }) => {
                let left = x - *grip;
                return self.resize_panel(left);
            }
            Some(Drag::FilmGrip { from, moved }) => {
                let (h, held) = *from;
                *moved |= (y - held).abs() > 2.0;
                if *moved {
                    let middle = self.layout.film.map_or(0.0, |f| f.center().0);
                    self.resize_film(h + held - y, middle);
                }
                return;
            }
            None => {}
        }
        let (px, py) = self.pressed_at;
        if (x - px).hypot(y - py) > DRAG_START
            && let Some(files) = self.grabbed()
        {
            // Windows keeps the news of the button for itself from now on.
            self.pressed = None;
            self.pressed_item = None;
            self.effects.extend([Effect::Capture(false), Effect::DragOut(files)]);
            return;
        }
        self.track_code(x, y);
        self.track_face(x, y);
        let in_menu = self.menu.as_ref().is_some_and(|m| m.covers(x, y));
        self.set_hover(if in_menu { None } else { self.hit(x, y) });
        if let Some(menu) = &mut self.menu {
            let at = menu.at(x, y);
            if at != menu.selected {
                (menu.selected, menu.tip) = (at, false);
                let wait = if at.is_some_and(|i| i < menu.buttons) {
                    Some(TIP_DELAY)
                } else {
                    at.filter(|i| menu.leads_on(*i)).map(|_| MENU_DELAY)
                };
                self.effects.extend(wait.map(|t| Effect::SetTimer(Timer::Tip, t)));
                self.dirty = true;
            }
        }
        self.point_beside_menu();
        if self.browsing && moved {
            // Once a name is there, others follow at once.
            let at = self.pointed_at();
            if self.named.is_none() || at.is_none() {
                self.named = None;
                self.effects.push(match at {
                    Some(_) => Effect::SetTimer(Timer::Name, NAME_DELAY),
                    None => Effect::StopTimer(Timer::Name),
                });
            } else {
                self.named = at;
            }
        }
        // Highlights inside these depend on the exact position.
        if matches!(self.hover, Some(Id::Film | Id::Panel | Id::Canvas | Id::Timeline)) {
            self.dirty = true;
        }
    }

    /// The name of a file is no longer what one is interested in.
    fn forget_name(&mut self) {
        self.named = None;
        self.effects.push(Effect::StopTimer(Timer::Name));
    }

    pub fn on_mouse_leave(&mut self) {
        self.forget_name();
        (self.mouse, self.code_over, self.face_over) = (None, None, None);
        self.set_hover(None);
        self.point_beside_menu();
        if self.video.is_some() {
            self.leave_controls();
        }
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32) {
        self.forget_name();
        self.tip = None;
        self.focus = None;
        self.dirty = true;
        let in_menu = self.menu.as_ref().is_some_and(|m| m.covers(x, y));
        if self.path.active && !in_menu && self.hit(x, y) == Some(Id::Path) {
            return self.click_path(x);
        }
        if let Some(menu) = &self.menu
            && menu.at(x, y).is_some_and(|i| is_slider(&menu.items[i]))
        {
            // The menu stays, to see what one does.
            self.drag = Some(Drag::Slider);
            self.effects.push(Effect::Capture(true));
            return self.slide_to(x);
        }
        if let Some(menu) = self.menu.take() {
            if let Some(i) = menu.at(x, y) {
                return self.choose(menu, i);
            }
            if let Some(i) = menu.other_in_parent(x, y)
                && let Some(parent) = menu.parent
            {
                return self.choose(*parent, i);
            }
            if menu.covers(x, y) && !menu.rect.contains(x, y) {
                // The item it was opened from.
                return self.menu = Some(menu);
            }
            // Clicking the button again only closes its menu.
            if menu.rect.contains(x, y) || self.layout.hit(x, y) == Some(menu.owner) {
                return;
            }
        }
        let hit = self.hit(x, y);
        if self.video.is_some() && self.bars_at(x, y) && !self.video_controls() {
            // Nobody means a button that cannot be seen, except to go on playing.
            self.show_controls();
            if hit != Some(Id::Play) {
                return;
            }
        }
        if !matches!(hit, Some(Id::Search | Id::SearchClear | Id::Path | Id::PersonName)) {
            self.stop_typing();
        }
        if !matches!(hit, Some(Id::Side(_))) {
            self.leave_sides();
        }
        self.pressed = hit;
        self.pressed_at = (x, y);
        let button = hit.filter(|id| !matches!(id, Id::Canvas | Id::Film | Id::Timeline));
        self.ripple = button.map(|id| (id, (x, y), 0.0));
        self.effects.push(Effect::Capture(true));
        if self.editor.is_some() && !self.layout.blocked() {
            return self.press_in_editor(hit, (x, y));
        }
        match hit {
            Some(Id::Canvas) if self.is_mapped() => self.press_map((x, y)),
            Some(Id::Canvas) if self.browsing => {
                self.pressed_item = self.item_at(x, y);
                if let Some(Item::Picture(from)) = self.pressed_item.filter(|_| self.shift) {
                    let before = self.chosen.clone();
                    self.drag = Some(Drag::Choose { from, to: usize::MAX, before });
                    self.anchor.take_if(|_| self.chosen.is_empty());
                }
            }
            Some(Id::Search) => self.click_search(x),
            Some(Id::Path) => self.click_path(x),
            Some(Id::PersonName) => self.click_name(x),
            Some(Id::GalleryBar) => {
                if let Some((_, thumb)) = self.gallery.bar() {
                    let held = thumb.contains(x, y);
                    let grip = if held { y - thumb.y } else { thumb.h / 2.0 };
                    self.drag = Some(Drag::GalleryBar { grip });
                    self.drag_gallery(y - grip);
                }
            }
            Some(Id::Timeline) => {
                self.drag = Some(Drag::Timeline);
                self.drag_timeline(y, true);
            }
            Some(Id::Seek) => {
                self.forget_text();
                if let Some(v) = &mut self.video {
                    self.drag = Some(Drag::Seek { playing: v.is_playing() });
                    v.play(false);
                    self.seek_to(x);
                }
            }
            Some(Id::Side(side)) => self.click_side(usize::from(side), x),
            Some(Id::Quality) => self.grab_quality(x),
            Some(Id::IconSide) => {
                self.drag = Some(Drag::IconSide);
                self.icon_side_to(x);
            }
            Some(Id::DefaultVolume) => {
                self.drag = Some(Drag::DefaultVolume);
                self.default_volume_to(x);
            }
            Some(Id::Preview) => self.grab_preview((x, y)),
            Some(Id::PanelEdge) => {
                if let Some(p) = self.layout.panel {
                    self.drag = Some(Drag::PanelEdge { grip: x - p.x });
                }
            }
            Some(Id::FilmGrip) => {
                let from = (self.film_height(), y);
                self.drag = Some(Drag::FilmGrip { from, moved: false });
            }
            Some(Id::Volume) => {
                self.drag = Some(Drag::Volume);
                self.volume_to(x);
            }
            // With Ctrl, the picture itself can still be moved.
            Some(Id::Canvas) if self.board.open && self.can_draw() && !self.ctrl => {
                self.start_stroke((x, y));
            }
            Some(Id::Thickness) => {
                self.drag = Some(Drag::Thickness);
                self.thickness_to(x);
            }
            Some(Id::Hue) => {
                self.drag = Some(Drag::Hue);
                self.hue_to(x);
            }
            Some(Id::Canvas) => {
                if self.press_text(x, y) {
                    // Letting go must not start the video.
                    self.pressed = None;
                } else if self.stage().is_some_and(|s| self.view.can_drag(&s)) {
                    self.drag = Some(Drag::Picture { from: (x, y) });
                }
            }
            Some(Id::Slider) => {
                self.drag = Some(Drag::Slider);
                self.slide_to(x);
            }
            Some(Id::FilmBar) => {
                if let Some(bar) = self.layout.film_bar {
                    let thumb = self.strip.thumb(bar, self.film_scroll);
                    // Beside the thumb: bring its middle here.
                    let held = thumb.contains(x, y);
                    let grip = if held { x - thumb.x } else { thumb.w / 2.0 };
                    self.drag = Some(Drag::FilmBar { grip });
                    self.drag_film(x - grip);
                }
            }
            _ => {}
        }
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) {
        self.effects.push(Effect::Capture(false));
        self.dirty = true;
        let pressed = self.pressed.take();
        if self.end_drag() || pressed.is_none() || self.hit(x, y) != pressed {
            return;
        }
        match pressed {
            Some(Id::ToastClose) => self.drop_toast(),
            Some(Id::Canvas) if self.browsing => {
                let pressed = self.pressed_item.take();
                match self.item_at(x, y).filter(|i| pressed == Some(*i)) {
                    Some(Item::Folder(i)) => {
                        let dir = self.gallery.folders()[i].clone();
                        // How far down it shows what is inside stays the same.
                        self.open_gallery(self.gallery.place.same_depth(dir));
                    }
                    Some(Item::Person(i)) => self.show_person(i),
                    Some(Item::Picture(i)) if self.ctrl => self.choose_file(i),
                    Some(Item::Picture(i)) => self.open_from_gallery(i),
                    Some(Item::KeepBest(first)) => self.keep_best(first),
                    None => self.chosen.clear(),
                }
            }
            Some(Id::Canvas) if self.editor.is_some() => {}
            Some(Id::Canvas) if self.video.is_some() => self.act(Action::PlayPause),
            Some(Id::Film) => {
                if let Some(i) = self.film_index_at(x, y) {
                    let path = self.files[i].path.clone();
                    self.show(path);
                }
            }
            Some(Id::Panel) if self.panel == Some(Panel::Info) => {
                if let Some(does) = self.fact_at(x, y) {
                    self.follow_fact(does);
                }
            }
            Some(Id::Panel) => {
                if let Some(i) = self.block_in_panel(x, y) {
                    self.copy_block(i);
                }
            }
            Some(id) => {
                if let Some(a) = self.button_action(id) {
                    self.pulse(id);
                    self.act(a);
                }
            }
            None => {}
        }
    }

    pub fn on_capture_lost(&mut self) {
        self.end_drag();
        self.pressed = None;
        self.dirty = true;
    }

    pub fn on_double_click(&mut self, x: f32, y: f32) {
        if self.editor.is_some() && !self.layout.blocked() && self.menu.is_none() {
            let hit = self.layout.hit(x, y);
            if !self.double_click_in_editor(hit, (x, y)) {
                self.on_mouse_down(x, y);
            }
            return;
        }
        if self.pick_typed_word(x, y) {
            return;
        }
        let on_map = self.is_mapped() && self.hit(x, y) == Some(Id::Canvas);
        if on_map && self.menu.is_none() && self.pin_at(x, y).is_none() {
            return self.zoom_map(1.0, Some((x, y)));
        }
        // The second press of a quick series on a button is an ordinary press.
        let on_canvas = self.layout.hit(x, y) == Some(Id::Canvas);
        if self.menu.is_some() || self.browsing || !on_canvas || self.board.open {
            return self.on_mouse_down(x, y);
        }
        if self.opened.is_some_and(|t| t.elapsed() < DOUBLE_CLICK) {
            return;
        }
        if self.code_card().is_some_and(|(_, r)| r.contains(x, y))
            || self.face_card().is_some_and(|(_, r)| r.contains(x, y))
            || self.pick_word(x, y)
        {
            return;
        }
        if self.video.is_some() {
            // The first click has paused it.
            self.act(Action::PlayPause);
            return self.act(Action::Fullscreen);
        }
        let Some(stage) = self.stage() else { return };
        if self.view.fit {
            // To actual size, or closer if the picture is shown at that size already.
            let actual = 1.0 / self.scale;
            let to =
                if stage.fit_scale() < actual * 0.95 { actual } else { stage.fit_scale() * 2.0 };
            self.view.zoom_at(&stage, to, (x, y));
        } else {
            self.view.zoom_to_fit(&stage);
        }
        self.sharpen();
        self.dirty = true;
    }

    /// `ticks` is positive away from the user; touchpads send fractions.
    pub fn on_wheel(&mut self, x: f32, y: f32, ticks: f32, shift: bool, ctrl: bool) {
        if let Some(menu) = self.menu.as_mut().filter(|m| m.rect.contains(x, y)) {
            menu.scroll_to(menu.scroll - ticks * MENU_ROW * 2.0);
            menu.selected = menu.at(x, y);
            self.dirty = true;
            return;
        }
        self.menu = None;
        self.dirty = true;
        self.forget_name();
        if let Some(e) = &self.export {
            match self.hit(x, y) {
                Some(Id::Quality) => self.set_quality(f32::from(e.quality) + ticks * 5.0),
                // As for the picture outside.
                Some(Id::Preview | Id::PreviewFit) if ctrl == self.wheel_leafs => {
                    self.zoom_preview(ticks, (x, y));
                }
                _ => {}
            }
            return;
        }
        if self.printing.is_some() {
            return self.wheel_in_printing(self.hit(x, y), ticks);
        }
        if self.question.is_some() {
            return;
        }
        if self.editor.is_some() {
            return self.wheel_in_editor(self.layout.hit(x, y), (x, y), ticks, ctrl);
        }
        if self.layout.settings.is_some_and(|area| area.contains(x, y)) {
            return self.scroll_settings(ticks);
        }
        if self.prefs.is_some() || self.welcome.is_some() {
            return;
        }
        match self.layout.hit(x, y) {
            Some(Id::Film | Id::FilmBar | Id::FilmPrev | Id::FilmNext) if ctrl => {
                self.zoom_film(ticks, x);
            }
            Some(Id::Film | Id::FilmBar | Id::FilmPrev | Id::FilmNext) => {
                self.scroll_film(self.film_target - ticks * 160.0);
            }
            Some(
                Id::Panel | Id::PanelClose | Id::PanelCopy | Id::PanelMarkdown | Id::PanelEdge,
            ) => {
                self.text_scroll = (self.text_scroll - ticks * 60.0).clamp(0.0, self.text_room());
            }
            Some(Id::Volume | Id::Mute) => self.act(Action::Louder(ticks * 0.05)),
            Some(Id::Canvas) if self.is_mapped() => {
                self.zoom_map(f64::from(ticks) * 0.5, Some((x, y)));
            }
            _ if self.is_mapped() => {}
            _ if self.browsing && ctrl => {
                self.zoom_gallery(self.look.size * GALLERY_ZOOM.powf(ticks), Some((x, y)));
            }
            _ if self.browsing => self.scroll_gallery(self.gallery.target - ticks * 150.0),
            // Whoever reads what is on the picture does not want another one.
            _ if (shift || ctrl != self.wheel_leafs) && self.panel != Some(Panel::Text) => {
                if self.wheel_rest * ticks < 0.0 {
                    self.wheel_rest = 0.0;
                }
                self.wheel_rest += ticks;
                let steps = self.wheel_rest.trunc();
                self.wheel_rest -= steps;
                if steps != 0.0 {
                    self.act(Action::Go(-steps as isize));
                }
            }
            hit => {
                let Some(stage) = self.stage() else { return };
                let over_picture = matches!(hit, Some(Id::Canvas | Id::Prev | Id::Next));
                let at = if over_picture { (x, y) } else { stage.viewport.center() };
                self.view.zoom_by(&stage, 1.25f32.powf(ticks), at);
                self.sharpen();
            }
        }
    }

    /// Where the zoom can be set by hand: on a bar, or in the menu of the zoom.
    pub fn slider(&self) -> Option<Rect> {
        let row = |m: &Menu| Some(m.row(m.items.iter().position(is_slider)?));
        self.layout.rect(Id::Slider).or_else(|| row(self.menu.as_ref()?))
    }

    /// Up to which size a picture is an icon, set in the settings.
    fn icon_side_to(&mut self, x: f32) {
        let Some(row) = self.layout.rect(Id::IconSide) else { return };
        let r = ui::volume_track(row);
        self.set_small_side(small_side_at((x - r.x) / r.w));
    }

    fn set_small_side(&mut self, side: u32) {
        if side != self.how.small_side {
            if self.how.shows(SMALL) || !self.browsing {
                self.how.small_side = side;
                self.forget_lists();
            } else {
                self.change_how(false, |how| how.small_side = side);
            }
            self.dirty = true;
        }
    }

    fn switch_even(&mut self) {
        self.even = !self.even;
        self.begin_gain();
        self.tell_volume();
        self.listen_near();
    }

    /// The numbers in it have changed.
    fn format_menu_again(&mut self) {
        let Some(m) = self.menu.take_if(|m| m.owner == Id::Formats) else { return };
        self.format_menu();
        if let Some(new) = &mut self.menu {
            new.selected = m.selected.filter(|i| *i < new.items.len());
            new.scroll_to(m.scroll);
        }
    }

    /// The zoom is being set by hand.
    pub fn slides(&self) -> bool {
        matches!(self.drag, Some(Drag::Slider))
    }

    fn slide_to(&mut self, x: f32) {
        let (Some(r), Some(stage)) = (self.slider(), self.stage()) else { return };
        let t = (x - r.x - 10.0) / (r.w - 20.0);
        let scale = view::scale_from_slider(stage.scale_range(), t);
        self.view.zoom_at(&stage, scale, stage.viewport.center());
        self.sharpen();
        self.dirty = true;
    }

    /// What is at this point. The filmstrip's arrows only count while there is
    /// something left to scroll to.
    fn hit(&self, x: f32, y: f32) -> Option<Id> {
        if let Some([card, close]) = self.toast_card(None).filter(|[card, _]| card.contains(x, y)) {
            let over = close.contains(x, y) && card.contains(x, y);
            return Some(if over { Id::ToastClose } else { Id::Toast });
        }
        let hit = self.layout.hit(x, y);
        let (before, after) = self.film_room();
        match hit {
            Some(Id::FilmPrev) if before < 1.0 => Some(Id::Film),
            Some(Id::FilmNext) if after < 1.0 => Some(Id::Film),
            Some(Id::PreviewFit) if self.export.as_ref().is_some_and(|e| e.view.fit) => {
                Some(Id::Preview)
            }
            Some(Id::Draw) if !self.draw_visible() => Some(Id::Canvas),
            Some(Id::Canvas | Id::Prev | Id::Next)
                if self.code_card().is_some_and(|(_, r)| r.contains(x, y)) =>
            {
                Some(Id::CodeCard)
            }
            Some(Id::Canvas | Id::Prev | Id::Next)
                if self.face_card().is_some_and(|(_, r)| r.contains(x, y)) =>
            {
                Some(Id::FaceCard)
            }
            _ => hit,
        }
    }

    pub fn film_room(&self) -> (f32, f32) {
        let film = self.layout.film;
        film.map_or((0.0, 0.0), |f| self.strip.room(f, self.film_scroll))
    }

    fn scroll_film(&mut self, to: f32) {
        let Some(film) = self.layout.film else { return };
        self.film_target = self.strip.clamp(film, to);
        // Also drops the requests for thumbnails that have gone past.
        self.load();
        self.dirty = true;
    }

    /// Moves the scroll bar's thumb; the strip follows without easing.
    fn drag_film(&mut self, left: f32) {
        let Some(bar) = self.layout.film_bar else { return };
        self.scroll_film(self.strip.scroll_at(bar, left));
        self.film_scroll = self.film_target;
    }

    pub fn film_index_at(&self, x: f32, y: f32) -> Option<usize> {
        let film = self.layout.film?;
        let mut seen = self.strip.visible(film, self.film_scroll);
        seen.find(|i| self.strip.cell(film, self.film_scroll, *i).contains(x, y))
    }

    // ---- The panel ----

    /// Something would happen on a click in the panel.
    pub fn points_at_fact(&self) -> bool {
        self.panel == Some(Panel::Info)
            && self.mouse.is_some_and(|(x, y)| self.fact_at(x, y).is_some())
    }

    pub fn text_room(&self) -> f32 {
        match (&self.text, self.panel, self.layout.panel) {
            (_, Some(Panel::Info), Some(p)) => (self.info(self.gfx.as_ref()).height - p.h).max(0.0),
            (TextScan::Done(_), Some(Panel::Text), Some(p)) => self.passages_room(p.h),
            _ => 0.0,
        }
    }

    /// Another frame of the video will be shown: what was read is not there.
    fn forget_text(&mut self) {
        if self.is_video() && !matches!(self.text, TextScan::None) {
            self.forget_reading();
            if self.panel == Some(Panel::Text) {
                self.panel = None;
            }
            self.relayout();
        }
    }

    #[cfg(test)]
    pub fn is_moving(&self, path: &Path) -> bool {
        self.moving.get(path).is_some_and(|m| m.bitmap.is_some())
    }

    #[cfg(test)]
    pub fn set_silent(&mut self) {
        self.muted = true;
    }

    /// Whether every visible thumbnail has arrived.
    pub fn thumbs_ready(&self) -> bool {
        !self.pending.iter().any(|j| matches!(j, Job::Thumb(..)))
    }

    // ---- Commands ----

    pub fn button_action(&self, id: Id) -> Option<Action> {
        Some(match id {
            Id::Edit => Action::Edit,
            Id::Rotate => Action::Rotate(1),
            Id::Delete => Action::Delete,
            Id::Print => Action::Print,
            Id::Share => Action::Share,
            Id::More => Action::MoreMenu,
            Id::OpenWith => Action::OpenWithMenu,
            Id::Bug => Action::Issues,
            Id::Keep => Action::Keep { copy: false },
            Id::KeepMenu => Action::KeepMenu,
            Id::Rescue => Action::Rescue,
            Id::Draw => Action::Draw,
            Id::EditClose => Action::EditClose,
            Id::EditUndo => Action::Undo,
            Id::EditRedo => Action::Redo,
            Id::Past(n) => Action::Past(n),
            Id::Compare => Action::Compare,
            Id::EditPanel => Action::EditPanel,
            Id::Room(room) => Action::Room(room),
            Id::Cell(n) => Action::Cell(n),
            Id::Get => Action::Get,
            Id::Later => Action::Later,
            Id::NoticeStop => Action::NoticeStop,
            Id::QuickDraw => Action::QuickDraw,
            Id::Stored => Action::DeleteStored,
            Id::Model(n) => Action::Model(n),
            Id::Want(n) => Action::Want(n),
            Id::Even => Action::Even,
            Id::SiteIcons => Action::SiteIcons,
            Id::MapOn => Action::MapOn,
            Id::MapIn => Action::ZoomStep(2.0),
            Id::MapOut => Action::ZoomStep(0.5),
            Id::MapAll => Action::Fit,
            Id::MapCredit => Action::MapCredit,
            Id::CodeCard => Action::OpenCode,
            Id::FaceCard => Action::OpenFace,
            Id::AllPeople => Action::AllPeople,
            Id::FaceNames => Action::FaceNames,
            Id::ForGood => Action::ForGood,
            Id::PanelMarkdown => Action::CopyMarkdown,
            Id::Tool(tool) => Action::Take(tool),
            Id::Extra(extra) => Action::Extra(extra),
            Id::Ink(n) => Action::Ink(n),
            Id::Cast => Action::CastMenu,
            Id::Minimize => Action::Minimize,
            Id::Maximize => Action::Maximize,
            Id::Close => Action::Close,
            Id::Gallery => Action::Gallery,
            Id::Home => Action::Home,
            Id::Up => Action::Up,
            Id::Subfolders => Action::Subfolders,
            Id::SearchClear => Action::ClearSearch,
            Id::Clever => Action::Clever,
            Id::FindText => Action::FindText,
            Id::Tab(tab) => Action::Tab(tab),
            Id::Spare => Action::Spare,
            Id::Busy => Action::Busy,
            Id::Scan(pace) => Action::Scan(pace),
            Id::HideOther => Action::HideOther,
            Id::Wheel => Action::Wheel,
            Id::Shades => Action::Shades,
            Id::Rounded => Action::Rounded,
            Id::Bars(b) => Action::Bars(b),
            Id::TrayToggle => Action::TrayToggle,
            Id::Autoplay => Action::Autoplay,
            Id::AskDelete => Action::AskDelete,
            Id::Yes => Action::Answer(true),
            Id::No => Action::Answer(false),
            Id::Around if self.question.is_some() => Action::Answer(false),
            Id::NotAgain => Action::NotAgain,
            Id::PreviewFit => Action::Export(Step::WholePreview),
            Id::Exclude => Action::Exclude,
            Id::Include(n) => Action::Include(n),
            Id::Credit => Action::Credit,
            Id::Terms => Action::Terms,
            Id::Face(n) => Action::Face(n),
            Id::Consent => Action::Consent,
            Id::Welcome => Action::Welcome,
            Id::Topic(topic) => Action::Topic(topic),
            Id::PrefsBack => Action::Settings,
            Id::Motion(motion) => Action::Motion(motion),
            Id::Slide(seconds) => Action::Slide(seconds),
            Id::Updates(updates) => Action::Updates(updates),
            Id::CheckNow => Action::CheckNow,
            Id::Renew => Action::Renew,
            Id::Enlarge => Action::Enlarge,
            Id::Endless => Action::Endless,
            Id::Reset => Action::Reset,
            Id::SetUp => Action::SetUp,
            Id::Usual => Action::Usual,
            Id::Backward => Action::Backward,
            Id::Onward => Action::Onward,
            Id::Ahead(n) => Action::Ahead(n),
            Id::Install => Action::Install,
            Id::Launch => Action::Launch,
            Id::Uninstall => Action::Uninstall,
            Id::Mark => Action::Mark,
            Id::MakeDefault => Action::MakeDefault,
            Id::Formats => Action::FormatMenu,
            Id::Sort => Action::SortMenu,
            Id::Group => Action::GroupMenu,
            Id::Look => Action::LookMenu,
            Id::Play => Action::PlayPause,
            Id::Repeat => Action::Repeat,
            Id::Mute => Action::Mute,
            Id::Format(f) => Action::Export(Step::Format(f)),
            Id::Percent(p) => Action::Export(Step::Percent(p)),
            Id::KeepExif => Action::Export(Step::Exif),
            Id::Save => Action::Export(Step::Save { copy: false }),
            Id::SaveMenu => Action::Export(Step::Menu),
            Id::Printing(press) => Action::Printing(PrintStep::Press(press)),
            Id::Cancel | Id::Around => Action::Export(Step::Cancel),
            // The last one is where one is already.
            Id::Crumb(n) if usize::from(n) + 1 == self.crumbs.len() => Action::EditPath,
            Id::Crumb(n) => Action::Crumb(n),
            Id::Filmstrip => Action::Filmstrip,
            Id::Slideshow => Action::Slideshow,
            Id::Info => Action::Info,
            Id::Ocr => Action::Ocr,
            // The button offers whichever of the two is not in effect.
            Id::Fit if self.view.fit => Action::ZoomTo(1.0),
            Id::Fit => Action::Fit,
            Id::ZoomLabel => Action::ZoomMenu,
            Id::ZoomOut => Action::ZoomStep(1.0 / 1.25),
            Id::ZoomIn => Action::ZoomStep(1.25),
            Id::Fullscreen => Action::Fullscreen,
            Id::Prev => Action::Go(-1),
            Id::Next => Action::Go(1),
            Id::OpenFile => Action::OpenFile,
            Id::PanelClose => Action::ClosePanel,
            Id::PanelCopy => Action::CopyAllText,
            Id::Scheme(scheme) => Action::Scheme(scheme),
            Id::Backdrop(b) => Action::Backdrop(b),
            Id::Language(l) => Action::Language(l),
            Id::UiScale(p) => Action::UiScale(p),
            Id::TextScale(p) => Action::TextScale(p),
            Id::FilmPrev => Action::FilmPage(-1.0),
            Id::FilmNext => Action::FilmPage(1.0),
            Id::Slider | Id::Canvas | Id::Film | Id::FilmBar | Id::GalleryBar | Id::Panel => {
                return None;
            }
            Id::Timeline
            | Id::Choice(_)
            | Id::Board
            | Id::Beside
            | Id::Thickness
            | Id::Hue
            | Id::Dialog
            | Id::Quality
            | Id::Side(_)
            | Id::Tray
            | Id::Ruler
            | Id::Notice
            | Id::Toast
            | Id::ToastClose
            | Id::VideoBar
            | Id::Seek
            | Id::Volume
            | Id::DefaultVolume
            | Id::IconSide
            | Id::FilmGrip
            | Id::PanelEdge
            | Id::Preview
            | Id::Search
            | Id::PersonName
            | Id::Path => {
                return None;
            }
        })
    }

    /// Back and forward on the side of the mouse: from a picture to the gallery
    /// it is in, then to where one has come from, and to the picture again. The people,
    /// and the pictures of one of them, are steps on that way.
    pub fn on_side_button(&mut self, back: bool) {
        self.menu = None;
        if self.welcome.is_some() {
            return self.act(if back { Action::Backward } else { Action::Onward });
        }
        if self.prefs.is_some() {
            if back {
                self.act(Action::Escape);
            }
            return;
        }
        if self.editor.is_some() {
            return self.act(if back { Action::Undo } else { Action::Redo });
        }
        let steps = self.browsing && self.question.is_none() && self.export.is_none();
        if steps && if back { self.go_above() } else { self.go_ahead() } {
            return;
        }
        match (self.browsing, back) {
            (true, true) if steps => self.step_home(),
            (true, false) if steps && self.step_onward() => {}
            (false, true) | (true, false) => self.act(Action::Gallery),
            (true, true) => {}
            (false, false) => {}
        }
    }

    pub fn act(&mut self, action: Action) {
        self.dirty = true;
        if self.export.is_some() {
            match action {
                Action::Export(step) => return self.act_in_export(step),
                Action::Minimize | Action::Maximize | Action::Close | Action::Escape => {}
                _ => return,
            }
        }
        if self.printing.is_some() {
            match action {
                Action::Printing(step) => return self.act_in_printing(step),
                Action::Escape => return self.escape(),
                Action::Minimize | Action::Maximize | Action::Close => {}
                _ => return,
            }
        }
        if let Some(q) = &mut self.question {
            match action {
                Action::NotAgain => return q.not_again = !q.not_again,
                Action::Want(n) => return q.want(n),
                Action::HideOther => return self.effects.push(Effect::AskFolder),
                Action::Answer(yes) => return self.answer(yes),
                // Whatever the question is about, nothing gets lost that way.
                Action::Escape => return self.answer(false),
                Action::Minimize | Action::Maximize | Action::Close => {}
                _ => return,
            }
        }
        if self.welcome.is_some() && self.act_in_welcome(action) {
            return;
        }
        if self.welcome.is_none() && self.act_in_prefs(action) {
            return;
        }
        if self.editor.is_some() && self.welcome.is_none() {
            return self.act_in_editor(action);
        }
        // First the commands that make sense without a picture.
        match action {
            Action::NoticeStop => return self.stop_waiting(),
            Action::QuickDraw => {
                self.quick_draw = !self.quick_draw;
                return self.relayout();
            }
            Action::DeleteStored => return self.delete_stored(),
            Action::Model(n) => {
                if let Some(brain) = Brain::ALL.get(usize::from(n)) {
                    self.switch_model(*brain);
                }
                return;
            }
            Action::OpenCode => return self.open_code(),
            Action::OpenFace => return self.open_face(),
            Action::AllPeople => {
                self.go_above();
                return;
            }
            Action::MapOn => return self.switch_map(),
            Action::MapCredit => {
                return self.effects.push(Effect::OpenLink(MAP_TERMS.to_owned()));
            }
            Action::OpenPin(n) => return self.open_pin(n),
            Action::NearPin(n) => return self.approach_pin(n),
            Action::ShowPerson(id) => return self.show_person_with(id),
            Action::HidePerson(id, hidden) => return self.hide_person(id, hidden),
            Action::FaceNames => {
                self.face_names = !self.face_names;
                return self.look_for_faces();
            }
            Action::ForGood => return self.for_good = !self.for_good,
            Action::SiteIcons => return self.site_icons = !self.site_icons,
            Action::Even => return self.switch_even(),
            Action::Motion(motion) => return self.set_motion(motion),
            Action::Slide(seconds) => return self.slide = seconds,
            Action::Updates(updates) => return self.set_updates(updates),
            Action::CheckNow => return self.check_now(),
            Action::Renew => return self.go_on_with_update(),
            Action::Endless => return self.endless = !self.endless,
            Action::Enlarge => {
                self.enlarge = !self.enlarge;
                return self.relayout();
            }
            // Only in the settings.
            Action::Topic(_) | Action::Reset => return,
            Action::ApplyEdits => {
                if let Some(path) = self.target.take() {
                    self.ask_to_apply(self.applicable(&self.together_with(path)));
                }
                return;
            }
            Action::OpenFile => return self.effects.push(Effect::ShowOpenDialog),
            Action::Minimize => return self.effects.push(Effect::Minimize),
            Action::Maximize => return self.effects.push(Effect::ToggleMaximize),
            Action::Close => return self.effects.push(Effect::Close),
            Action::Escape => return self.escape(),
            Action::MoreMenu => return self.more_menu(),
            Action::Scheme(scheme) => return self.set_scheme(scheme),
            Action::Backdrop(b) => return self.effects.push(Effect::Backdrop(b)),
            Action::Language(language) => return self.set_language(language),
            Action::UiScale(percent) => return self.set_ui_scale(percent),
            Action::TextScale(percent) => return self.set_text_scale(percent),
            Action::Settings => return self.open_prefs(),
            Action::Wheel => return self.wheel_leafs = !self.wheel_leafs,
            Action::Shades => return self.shades = !self.shades,
            Action::Rounded => return self.rounded = !self.rounded,
            Action::Bars(bars) => {
                self.tray_hidden = false;
                self.bars = bars;
                self.relayout();
                self.load();
                return self.show_tray();
            }
            Action::Autoplay => {
                self.autoplay = !self.autoplay;
                // Those in the filmstrip start or stop with the videos.
                return self.load_moving();
            }
            Action::AskDelete => return self.ask_delete = !self.ask_delete,
            Action::Answer(_) | Action::NotAgain | Action::Want(_) => return,
            // In a field it would mean something else.
            Action::Undo | Action::Redo if self.typing() => return,
            // While drawing, nobody thinks of files that were deleted.
            Action::Undo if !self.browsing && (self.step_back(true) || self.board.open) => return,
            Action::Redo => {
                if !self.browsing {
                    self.step_back(false);
                }
                return;
            }
            Action::Undo => return self.undo(),
            Action::HideOther => return,
            Action::Clever => return self.switch_clever(),
            Action::FindText => return self.switch_find_text(),
            Action::Alike => return self.show_like(),
            Action::Tab(Tab::Photos) => return self.set_only(Only::Everything),
            Action::Tab(Tab::Alike) => return self.show_alike(Only::Alike),
            Action::Tab(Tab::People) => return self.show_people(),
            Action::Tab(Tab::Map) => return self.show_map(),
            Action::Spare if self.only == Only::People(false) => {
                return self.set_only(Only::People(true));
            }
            Action::Spare => return self.choose_spare(),
            Action::Busy => return self.show_scan(),
            Action::Scan(pace) => return self.set_pace(pace),
            Action::Exclude => return self.effects.push(Effect::AskFolder),
            Action::Include(n) => {
                if usize::from(n) < self.excluded.len() {
                    self.excluded.remove(usize::from(n));
                    self.list_again();
                }
                return;
            }
            Action::On(deed) => return self.act_on(deed),
            Action::Export(_) => return,
            Action::Credit => return self.effects.push(Effect::OpenLink(ICONS_BY.to_owned())),
            Action::Terms => return self.effects.push(Effect::OpenLink(ICON_TERMS.to_owned())),
            Action::Face(face) => return self.set_face(face),
            Action::Consent => return self.switch_icons(),
            Action::Welcome => return self.start_welcome(),
            Action::SetUp | Action::Usual | Action::Backward => return,
            Action::Onward | Action::Ahead(_) => return,
            Action::Install => return self.start_setup(Task::Install, false),
            Action::MakeDefault => return self.effects.push(Effect::MakeDefault),
            Action::Launch | Action::Uninstall | Action::Mark => return,
            Action::Issues => return self.effects.push(Effect::OpenLink(ISSUES.to_owned())),
            Action::ClosePanel => {
                self.panel = None;
                self.forget_reading();
                return self.relayout();
            }
            Action::Home => {
                // Also the way back to everything.
                let everything = self.only == Only::Everything;
                if self.browsing && everything && self.gallery.place == Place::Home {
                    // One is there already.
                    self.gallery.selected = None;
                    return self.travel_to(0.0);
                }
                if self.browsing && self.gallery.place == Place::Home {
                    return self.set_only(Only::Everything);
                }
                self.gallery.loaded &= everything;
                self.only = Only::Everything;
                return self.open_gallery(Place::Home);
            }
            Action::Crumb(n) => {
                if let Some(c) = self.crumbs.get(usize::from(n)) {
                    let place = c.place.clone();
                    self.open_gallery(place);
                }
                return;
            }
            _ if self.browsing => return self.act_in_gallery(action),
            _ => {}
        }
        let Some(path) = self.current.clone() else { return };
        let video = self.is_video();
        match action {
            Action::Print | Action::Wallpaper if video => {}
            Action::CopyPicked => self.copy_shown_text(),
            Action::Copy if self.layer().is_none() && self.copy_picked() => {}
            Action::Copy if video => self.effects.push(Effect::CopyFiles(vec![path], None)),
            Action::PlayPause => {
                self.forget_text();
                if let Some(v) = &mut self.video {
                    v.play(!v.is_playing());
                    self.cast_play();
                    self.show_controls();
                }
            }
            Action::Skip(d) => {
                self.forget_text();
                if let Some(v) = &mut self.video {
                    v.seek(v.time() + f64::from(d));
                    self.cast_seek();
                    self.show_controls();
                }
            }
            Action::Repeat if !video => {}
            Action::Repeat => {
                self.repeat = self.repeat.next();
                self.show_controls();
                self.notify(self.repeat_text());
            }
            Action::Mute => self.set_volume(self.volume, !self.muted),
            Action::Louder(d) => self.set_volume(self.volume + d, false),
            Action::Draw => self.toggle_board(),
            Action::Take(tool) => self.take_tool(tool),
            Action::Extra(extra) => self.show_extra(extra),
            Action::Ink(n) => {
                if let Some(ink) = INKS.get(usize::from(n)) {
                    self.take_ink(*ink);
                }
            }
            Action::Keep { copy } => self.keep(copy),
            Action::KeepMenu => self.keep_menu(),
            Action::Rescue => self.rescue(),
            Action::Gallery => self.open_gallery(self.its_gallery()),
            // Only the gallery knows these.
            Action::Up | Action::Row(_) | Action::Open => {}
            Action::SortMenu | Action::GroupMenu | Action::LookMenu | Action::FormatMenu => {}
            Action::SortBy(_) | Action::Descending(_) | Action::GroupBy(_) => {}
            Action::Subfolders | Action::Search | Action::ClearSearch => {}
            Action::EditPath | Action::Offer(_) => {}
            Action::River(_) | Action::Format(_) | Action::Kind { .. } | Action::Small => {}
            // Something of its own for videos is still to come.
            Action::Edit if video => self.effects.push(Effect::Edit(path)),
            Action::Edit => self.start_editor(),
            Action::Revert => self.revert(),
            Action::EditClose | Action::EditPanel | Action::Compare | Action::Past(_) => {}
            Action::Room(_) | Action::Cell(_) | Action::SetAspect(_) => {}
            Action::Borrow | Action::StopBorrowing | Action::CopyEdits => {}
            Action::Get | Action::Later => {}
            Action::Print => self.start_printing(),
            Action::Share => self.effects.push(Effect::Share(path)),
            Action::Reveal => self.effects.push(Effect::Reveal(path)),
            Action::Wallpaper => self.effects.push(Effect::Wallpaper(path)),
            Action::Properties => self.effects.push(Effect::Properties(path)),
            Action::SaveAs => self.start_export(false),
            Action::Resize => self.start_export(true),
            Action::Delete => self.delete(vec![path]),
            Action::ChooseApp => self.effects.push(Effect::OpenWithDialog(path)),
            Action::OpenWithMenu => self.effects.push(Effect::ListHandlers(path)),
            Action::OpenWith(i) => {
                if let Some(p) = self.programs.get(i) {
                    self.effects.push(Effect::OpenWith(p.open.clone(), path));
                }
            }
            Action::SearchMenu | Action::FindWith(_) if !self.can_search() => {}
            Action::SearchMenu => self.search_menu(),
            Action::FindWith(engine) => self.find_with(engine),
            Action::CastMenu | Action::LookAgain => self.cast_menu(),
            Action::CastTo(i) => self.cast_to(i),
            Action::StopCasting => self.stop_casting(),
            Action::WirelessDisplay => self.wireless_display(),
            Action::CopyPath => self.copy_paths(&[path]),
            Action::Copy if self.layer().is_some() => self.copy_drawn(),
            Action::Copy => {
                let turns = self.turns.get(&path).copied().unwrap_or(0);
                self.queue(Job::Copy(path, turns), true);
            }
            Action::CopyAllText if self.panel == Some(Panel::Info) => {
                self.effects.push(Effect::CopyText(self.info_text(), self.s.copied));
            }
            Action::CopyAllText => self.copy_all_text(false),
            Action::CopyMarkdown => self.copy_all_text(true),
            Action::Rotate(n) => {
                *self.turns.entry(path).or_insert(0) += n;
                let turns = self.turns.values_mut();
                turns.for_each(|t| *t %= 4);
                self.forget_reading();
                if self.panel == Some(Panel::Text) {
                    self.panel = None;
                }
                let was = self.photo_place();
                self.view.fit = true;
                self.cast_current();
                self.relayout();
                self.view.arrive();
                self.spin(was);
            }
            // One file alone has neither, and what only has sound has no text.
            Action::Filmstrip if self.files.len() == 1 => {}
            Action::Slideshow if !self.has_slides() => {}
            Action::Ocr if self.only_sound => {}
            Action::Filmstrip => {
                self.filmstrip = !self.filmstrip;
                self.relayout();
                self.load_thumbs();
                self.load_film_sizes();
            }
            Action::Info => {
                self.panel = (self.panel != Some(Panel::Info)).then_some(Panel::Info);
                self.forget_reading();
                self.text_scroll = 0.0;
                self.relayout();
                self.load();
            }
            Action::FilmPage(n) => {
                if let Some(film) = self.layout.film {
                    // Keeps a little of what was visible, for orientation.
                    self.ride_film(self.film_target + n * (film.w - 2.0 * self.strip.cell_w()));
                }
            }
            Action::Ocr => self.read_picture(),
            Action::PickAll => self.pick_all(),
            Action::Slideshow => {
                self.slideshow = !self.slideshow;
                if self.slideshow {
                    self.effects.push(Effect::SetTimer(Timer::Slide, self.slide_time()));
                }
                if self.slideshow != self.fullscreen {
                    self.effects.push(Effect::ToggleFullscreen);
                }
            }
            Action::Fullscreen => {
                self.slideshow = false;
                self.effects.push(Effect::ToggleFullscreen);
            }
            Action::Fit | Action::ZoomTo(_) | Action::ZoomStep(_) => {
                let Some(stage) = self.stage() else { return };
                let mid = stage.viewport.center();
                match action {
                    Action::ZoomTo(z) => self.view.zoom_at(&stage, z / self.scale, mid),
                    Action::ZoomStep(k) => self.view.zoom_by(&stage, k, mid),
                    _ => self.view.zoom_to_fit(&stage),
                }
                self.sharpen();
            }
            Action::Go(d) => {
                let Some(i) = self.index() else { return };
                let count = self.files.len();
                let next = match self.endless && count > 0 {
                    true => Some((i as isize + d).rem_euclid(count as isize) as usize),
                    false => i.checked_add_signed(d),
                };
                if let Some(e) = next.and_then(|j| self.files.get(j)) {
                    let path = e.path.clone();
                    self.show(path);
                }
            }
            Action::First | Action::Last => {
                let e =
                    if action == Action::First { self.files.first() } else { self.files.last() };
                if let Some(path) = e.map(|e| e.path.clone()) {
                    self.show(path);
                }
            }
            Action::ZoomMenu => self.zoom_menu(),
            Action::ZoomSlider => {}
            Action::TrayToggle => {
                if self.layout.tray.is_some() {
                    self.tray_hidden = !self.tray_hidden;
                    self.relayout();
                    self.show_tray();
                }
            }
            Action::OpenFile
            | Action::Minimize
            | Action::Maximize
            | Action::Close
            | Action::MoreMenu
            | Action::Settings
            | Action::Topic(_)
            | Action::Motion(_)
            | Action::Slide(_)
            | Action::Updates(_)
            | Action::CheckNow
            | Action::Renew
            | Action::Enlarge
            | Action::Endless
            | Action::Reset
            | Action::Home
            | Action::Crumb(_)
            | Action::Scheme(_)
            | Action::Backdrop(_)
            | Action::Language(_)
            | Action::UiScale(_)
            | Action::TextScale(_)
            | Action::Wheel
            | Action::Shades
            | Action::Rounded
            | Action::Bars(_)
            | Action::Autoplay
            | Action::AskDelete
            | Action::Answer(_)
            | Action::NotAgain
            | Action::Undo
            | Action::Redo
            | Action::Exclude
            | Action::Include(_)
            | Action::Credit
            | Action::Terms
            | Action::Face(_)
            | Action::Consent
            | Action::Welcome
            | Action::SetUp
            | Action::Usual
            | Action::Backward
            | Action::Onward
            | Action::Ahead(_)
            | Action::Install
            | Action::Launch
            | Action::Uninstall
            | Action::Mark
            | Action::MakeDefault
            | Action::Issues
            | Action::On(_)
            | Action::NoticeStop
            | Action::QuickDraw
            | Action::DeleteStored
            | Action::Model(_)
            | Action::Clever
            | Action::FindText
            | Action::Alike
            | Action::Tab(_)
            | Action::Spare
            | Action::Busy
            | Action::Scan(_)
            | Action::HideOther
            | Action::OpenCode
            | Action::OpenFace
            | Action::AllPeople
            | Action::ShowPerson(_)
            | Action::HidePerson(..)
            | Action::FaceNames
            | Action::ForGood
            | Action::SiteIcons
            | Action::MapOn
            | Action::MapCredit
            | Action::OpenPin(_)
            | Action::NearPin(_)
            | Action::Even
            | Action::Want(_)
            | Action::ApplyEdits
            | Action::Export(_)
            | Action::Printing(_)
            | Action::ClosePanel
            | Action::Escape => unreachable!("handled above"),
        }
    }

    fn escape(&mut self) {
        if let Some(menu) = self.menu.take() {
            self.menu = menu.parent.map(|p| *p);
        } else if self.export.is_some() {
            self.end_export();
        } else if self.printing.is_some() {
            self.end_printing();
        } else if self.board.open && !self.browsing {
            if self.board.extra.take().is_none() {
                if self.ask_to_discard() {
                    return;
                }
                self.board.open = false;
            }
            self.relayout();
        } else if self.fullscreen {
            self.slideshow = false;
            self.effects.push(Effect::ToggleFullscreen);
        } else if self.browsing && !self.chosen.is_empty() {
            self.chosen.clear();
        } else if self.panel.is_some() {
            self.act(Action::ClosePanel);
        } else if self.browsing && self.back_label().is_some() {
            self.go_above();
        } else if self.browsing && self.only != Only::Everything {
            self.set_only(Only::Everything);
        } else if self.browsing {
            self.back_to_picture();
        } else if !self.view.fit {
            self.act(Action::Fit);
        } else {
            self.ask_to_discard();
        }
    }

    /// There is a picture that others could look for: neither a damaged one nor
    /// a video that only has sound.
    fn can_search(&self) -> bool {
        !self.only_sound && self.error().is_none() && !self.is_rescued()
    }

    fn repeat_text(&self) -> &'static str {
        match self.repeat {
            Repeat::Off => self.s.repeat_off,
            Repeat::One => self.s.repeat_one,
            Repeat::All => self.s.repeat_all,
        }
    }

    /// The current file has left the folder: show the one that took its place.
    pub fn on_deleted(&mut self, path: &Path) {
        if self.browsing {
            // The others close the gap.
            self.shift_gallery(self.gallery.index_of(path));
        }
        self.gallery.remove(path);
        self.chosen.remove(path);
        self.count();
        self.notify(self.s.recycled);
        let Some(i) = self.files.iter().position(|e| e.path == path) else {
            if self.browsing {
                self.arrange_gallery(None);
                self.load();
            }
            return;
        };
        let place = self.its_gallery();
        self.files.remove(i);
        if i < self.aspects.len() {
            self.aspects.remove(i);
        }
        self.pictures.remove(path);
        self.thumbs.remove(path);
        self.forget_drawing(path);
        if self.current.as_deref() == Some(path) {
            self.current = None;
            match self.files.get(i.min(self.files.len().saturating_sub(1))) {
                Some(e) => {
                    let path = e.path.clone();
                    self.show(path);
                }
                None => self.open_gallery(place),
            }
        }
        if self.browsing
            && let Some(c) = self.crumbs.last()
        {
            self.effects.push(Effect::Title(c.label.clone()));
        }
        self.relayout();
        self.load();
    }

    /// Leaves a folder with everything inside out of every gallery.
    pub fn exclude(&mut self, dir: PathBuf) {
        // Maybe only for the question on screen, which has not been answered yet.
        let Some(dir) = self.offer_to_hide(dir) else { return };
        if self.leave_out(dir) {
            self.list_again();
        }
        self.notify(self.s.folder_hidden);
    }

    /// Returns whether that changes anything.
    fn leave_out(&mut self, dir: PathBuf) -> bool {
        let new = !self.excluded.iter().any(|e| within(&dir, e));
        if new {
            self.excluded.retain(|e| !within(e, &dir));
            self.recent.retain(|r| !within(r, &dir));
            self.excluded.push(dir);
        }
        new
    }

    /// The excluded folders have changed.
    fn list_again(&mut self) {
        // At once: this is about what others should not see.
        self.effects.push(Effect::SaveSettings);
        self.show_list_again();
    }

    /// Another window has changed them.
    pub fn set_excluded(&mut self, excluded: Vec<PathBuf>) {
        self.excluded = excluded;
        self.show_list_again();
    }

    fn show_list_again(&mut self) {
        self.relayout();
        if self.gallery.loaded || self.browsing {
            let job = self.gallery_job(self.gallery.place.clone(), self.gallery.known.clone());
            self.queue(job, true);
        }
    }

    /// The right button of the mouse: a menu for the picture, or for the
    /// thumbnail there, in the gallery or the filmstrip, or for a folder in the
    /// gallery.
    pub fn on_right_click(&mut self, x: f32, y: f32) {
        if self.editor.is_some() || self.welcome.is_some() || self.prefs.is_some() {
            return;
        }
        self.forget_name();
        self.menu = None;
        self.tip = None;
        self.dirty = true;
        if self.is_mapped() && self.hit(x, y) == Some(Id::Canvas) {
            if let Some(n) = self.pin_at(x, y) {
                self.pin_menu(n, (x, y));
            }
            return;
        }
        let (mut owner, mut folder) = (Id::Canvas, false);
        let path = match self.hit(x, y) {
            Some(Id::Canvas | Id::Prev | Id::Next) if !self.browsing => {
                return self.picture_menu(x, y);
            }
            Some(Id::Film) => {
                owner = Id::Film;
                self.film_index_at(x, y).map(|i| &self.files[i].path)
            }
            Some(Id::Canvas) if self.browsing => match self.item_at(x, y) {
                Some(Item::Person(i)) => return self.person_menu(i, (x, y)),
                Some(Item::Folder(i)) => {
                    folder = true;
                    Some(&self.gallery.folders()[i])
                }
                Some(Item::Picture(i)) => Some(&self.gallery.files()[i].path),
                _ => None,
            },
            _ => return,
        };
        let Some(path) = path.cloned() else { return };
        let several = self.together_with(path.clone()).len() > 1;
        self.target = Some(path);
        self.stop_typing();
        let s = self.s;
        let item = |icon: Icon, label: &str, deed, line_above| MenuItem {
            icon: Some(icon),
            label: label.to_owned(),
            keys: String::new(),
            action: Action::On(deed),
            line_above,
            checked: None,
        };
        let mut items = vec![
            item(Symbol::Open.into(), s.open, Deed::Open, false),
            item(Symbol::Reveal.into(), s.reveal, Deed::Reveal, false),
        ];
        if several {
            items = vec![
                item(Symbol::Copy.into(), s.copy, Deed::Copy, false),
                item(Symbol::Link.into(), s.copy_path, Deed::CopyPath, false),
                item(Symbol::Delete.into(), s.delete, Deed::Delete, true),
            ];
        } else if folder {
            items.push(item(Symbol::Link.into(), s.copy_path, Deed::CopyPath, true));
            items.push(item('\u{ED1A}'.into(), s.hide_folder, Deed::Hide, true));
        } else {
            items.extend([
                item(Symbol::Copy.into(), s.copy, Deed::Copy, true),
                item(Symbol::Link.into(), s.copy_path, Deed::CopyPath, false),
                item(Symbol::Similar.into(), s.find_alike, Deed::Alike, false),
                item(Symbol::Info.into(), s.properties, Deed::Properties, false),
                item(Symbol::Delete.into(), s.delete, Deed::Delete, true),
            ]);
        }
        let files = self.target.clone().map(|p| self.applicable(&self.together_with(p)));
        if let Some(n @ 1..) = files.map(|f| f.len()).filter(|_| !folder) {
            let label = format!("{} ({n})", s.apply_edits);
            items.push(MenuItem {
                action: Action::ApplyEdits,
                ..item(Symbol::Edit.into(), &label, Deed::Open, true)
            });
        }
        self.place_menu(owner, items, 0, (x, y));
    }

    /// The menu of the picture on screen: buttons for what is needed most, then
    /// everything else.
    fn picture_menu(&mut self, x: f32, y: f32) {
        if self.current.is_none() {
            return;
        }
        let s = self.s;
        let item = |icon: Symbol, label: &str, keys: &str, action, line_above| MenuItem {
            icon: Some(icon.into()),
            label: label.to_owned(),
            keys: keys.to_owned(),
            action,
            line_above,
            checked: None,
        };
        let mut items = vec![
            item(Symbol::Edit, s.edit, "E", Action::Edit, false),
            item(Symbol::Copy, s.copy, "Ctrl+C", Action::Copy, false),
            item(Symbol::Link, s.copy_path, "Ctrl+Shift+C", Action::CopyPath, false),
            item(Symbol::Delete, s.delete, "Del", Action::Delete, false),
        ];
        let photo = !self.is_video();
        if photo && self.picture().is_some() {
            items.push(item(Symbol::SaveAs, s.save_as, "Ctrl+S", Action::SaveAs, true));
            items.push(item(Symbol::Resize, s.resize, "", Action::Resize, false));
            if self.has_original() {
                items.push(item(Symbol::Reset, s.revert, "", Action::Revert, false));
            }
        }
        items.push(item(Symbol::OpenWith, s.open_with, "", Action::OpenWithMenu, true));
        items.push(item(Symbol::Reveal, s.reveal, "", Action::Reveal, false));
        if self.can_search() {
            items.push(item(Symbol::VisualSearch, s.visual_search, "", Action::SearchMenu, false));
            items.push(item(Symbol::Similar, s.find_alike, "", Action::Alike, false));
        }
        if photo {
            let action = Action::Wallpaper;
            items.push(item(Symbol::Wallpaper, s.wallpaper, "Ctrl+B", action, false));
        }
        items.push(item(Symbol::Info, s.properties, "Alt+Enter", Action::Properties, true));
        items.push(item(Symbol::Settings, s.settings, "Ctrl+,", Action::Settings, false));
        self.place_menu(Id::Canvas, items, 4, (x, y));
    }

    /// Opens a menu beside a point, on the side where there is room.
    fn place_menu(&mut self, owner: Id, items: Vec<MenuItem>, buttons: usize, (x, y): (f32, f32)) {
        let Some((w, all)) = self.menu_size(&items, buttons) else { return };
        let height = all.min(self.height() - 16.0);
        let left = if x + w > self.width() - 8.0 { x - w } else { x };
        let top = if y + height > self.height() - 8.0 { y - height } else { y };
        let rect = Rect::new(left.max(8.0), top.max(8.0), w, height);
        self.show_menu(owner, rect, items, buttons, all);
    }

    /// Opens a menu beside the one whose item leads to it, or else at a button.
    fn open_beside(&mut self, button: Id, items: Vec<MenuItem>) {
        let Some(mut parent) = self.beside.take() else {
            let button = self.layout.rect(button).map_or(Id::More, |_| button);
            return self.open_menu(button, items);
        };
        let Some((w, all)) = self.menu_size(&items, 0) else { return };
        let height = all.min(self.height() - 16.0);
        let (r, row) = (parent.rect, parent.row(parent.selected.unwrap_or(0)));
        // They overlap a little: that way the pointer cannot get lost between them.
        let right = r.right() - 5.0;
        let x = if right + w > self.width() - 8.0 { r.x + 5.0 - w } else { right };
        let y = (row.y - MENU_PAD).min(self.height() - 8.0 - height).max(8.0);
        parent.tip = false;
        let rect = Rect::new(x.max(8.0), y, w, height);
        self.show_menu(parent.owner, rect, items, 0, all);
        if let Some(m) = &mut self.menu {
            m.from = parent.selected.unwrap_or(0);
            m.parent = Some(Box::new(parent));
        }
    }

    fn show_menu(
        &mut self,
        owner: Id,
        rect: Rect,
        items: Vec<MenuItem>,
        buttons: usize,
        height: f32,
    ) {
        let (selected, tip, parent, scroll) = (None, false, None, 0.0);
        let (from, leaving) = (0, false);
        self.tip = None;
        self.menu = Some(Menu {
            owner,
            rect,
            buttons,
            tip,
            items,
            selected,
            parent,
            from,
            leaving,
            height,
            scroll,
        });
        self.dirty = true;
    }

    /// Something from that menu.
    fn act_on(&mut self, deed: Deed) {
        let Some(path) = self.target.take() else { return };
        match deed {
            Deed::Open if self.browsing && self.gallery.folders().contains(&path) => {
                self.open_gallery(self.gallery.place.same_depth(path));
            }
            Deed::Hide => self.exclude(path),
            Deed::Alike => self.show_alike(Only::Like(path)),
            Deed::Open if self.browsing => {
                if let Some(i) = self.gallery.files().iter().position(|e| e.path == path) {
                    self.open_from_gallery(i);
                }
            }
            Deed::Open => self.show(path),
            Deed::Reveal => self.effects.push(Effect::Reveal(path)),
            Deed::Copy if folder::is_video(&path) || self.together_with(path.clone()).len() > 1 => {
                self.effects.push(Effect::CopyFiles(self.together_with(path), None));
            }
            Deed::Copy => {
                let turns = self.turns.get(&path).copied().unwrap_or(0);
                self.queue(Job::Copy(path, turns), true);
            }
            Deed::CopyPath => self.copy_paths(&self.together_with(path)),
            Deed::Properties => self.effects.push(Effect::Properties(path)),
            Deed::Delete => self.delete(self.together_with(path)),
        }
    }

    /// One on each line.
    fn copy_paths(&mut self, paths: &[PathBuf]) {
        let quoted: Vec<_> = paths.iter().map(|p| format!("\"{}\"", p.display())).collect();
        self.effects.push(Effect::CopyText(quoted.join("\r\n"), self.s.path_copied));
    }

    /// The thumbnail in the filmstrip whose menu is open.
    pub fn film_target(&self) -> Option<usize> {
        self.menu.as_ref().filter(|m| m.owner == Id::Film)?;
        let target = self.target.as_ref()?;
        self.files.iter().position(|e| e.path == *target)
    }

    // ---- Menus ----

    /// Width of a menu, and height of all its items together.
    fn menu_size(&self, items: &[MenuItem], buttons: usize) -> Option<(f32, f32)> {
        let gfx = self.gfx.as_ref()?;
        let items = &items[buttons..];
        let width = items
            .iter()
            .map(|i| {
                let keys = if i.keys.is_empty() && !i.action.leads_on() { 0.0 } else { 28.0 };
                gfx.text_width(&i.label, Font::Body) + gfx.text_width(&i.keys, Font::Caption) + keys
            })
            .fold(0.0, f32::max)
            + if items.iter().any(|i| i.icon.is_some() || i.checked.is_some()) {
                62.0
            } else {
                36.0
            };
        let lines = items.iter().filter(|i| i.line_above).count() as f32;
        let all = items.len() as f32 * MENU_ROW + lines * MENU_LINE + 2.0 * MENU_PAD;
        let all = if buttons > 0 { all + MENU_BUTTON } else { all };
        Some((width.clamp(120.0, self.width() - 16.0), all))
    }

    fn open_menu(&mut self, owner: Id, items: Vec<MenuItem>) {
        let l = &self.layout;
        let (Some(anchor), Some(plate)) = (l.rect(owner), l.plate(owner)) else { return };
        let Some((width, all)) = self.menu_size(&items, 0) else { return };
        let height = all.min(self.height() - 16.0);
        // As wide as the field it belongs to.
        let width = if owner == Id::Path { anchor.w } else { width };
        let w = width.clamp(120.0, self.width() - 16.0);
        // Under the button in the title bar, above it in the status bar.
        let below = anchor.y < self.height() / 2.0;
        let y = if below { plate.bottom() + 6.0 } else { plate.y - 6.0 - height };
        let from_right = anchor.center().0 > self.width() / 2.0;
        let x = if from_right { anchor.right() - w } else { anchor.x };
        let x = x.clamp(8.0, (self.width() - w - 8.0).max(8.0));
        let y = y.clamp(8.0, (self.height() - height - 8.0).max(8.0));
        self.show_menu(owner, Rect::new(x, y, w, height), items, 0, all);
    }

    fn more_menu(&mut self) {
        let s = self.s;
        let item = |icon: Icon, label: &str, keys: &str, action, line_above| MenuItem {
            icon: Some(icon),
            label: label.to_owned(),
            keys: keys.to_owned(),
            action,
            line_above,
            checked: None,
        };
        let mut items =
            vec![item(Symbol::Open.into(), s.open_file, "Ctrl+O", Action::OpenFile, false)];
        if self.current.is_some() && !self.browsing {
            // Whatever has no button at the moment.
            let mut first = true;
            for (id, icon, label, keys, action) in [
                (Id::OpenWith, Symbol::OpenWith, s.open_with, "", Action::OpenWithMenu),
                (Id::Cast, Symbol::Cast, s.cast, "", Action::CastMenu),
                (Id::Rotate, Symbol::Rotate, s.rotate, "R", Action::Rotate(1)),
                (Id::Print, Symbol::Print, s.print, "Ctrl+P", Action::Print),
                (Id::Share, Symbol::Share, s.share, "", Action::Share),
                (Id::Info, Symbol::Info, s.info, "I", Action::Info),
                (Id::Ocr, Symbol::ScanText, s.ocr, "O", Action::Ocr),
                (Id::Filmstrip, Symbol::Filmstrip, s.filmstrip, "T", Action::Filmstrip),
                (Id::Slideshow, Symbol::Slideshow, s.slideshow, "F5", Action::Slideshow),
            ] {
                let useless = match id {
                    Id::Print => self.is_video(),
                    Id::Ocr => self.only_sound,
                    Id::Filmstrip => self.files.len() == 1,
                    Id::Slideshow => !self.has_slides(),
                    _ => false,
                };
                if self.layout.rect(id).is_none() && !useless {
                    items.push(item(icon.into(), label, keys, action, first));
                    first = false;
                }
            }
            items.extend([
                item(Symbol::Copy.into(), s.copy, "Ctrl+C", Action::Copy, true),
                item(Symbol::Link.into(), s.copy_path, "Ctrl+Shift+C", Action::CopyPath, false),
                item(Symbol::Reveal.into(), s.reveal, "Ctrl+E", Action::Reveal, false),
                item(Symbol::Info.into(), s.properties, "Alt+Enter", Action::Properties, false),
            ]);
            // Begins with a line, whichever of them there are.
            let from = items.len();
            if self.can_search() {
                let icon = Symbol::VisualSearch.into();
                items.push(item(icon, s.visual_search, "", Action::SearchMenu, false));
            }
            if !self.is_video() && self.picture().is_some() {
                let icon = Symbol::SaveAs.into();
                items.push(item(icon, s.save_as, "Ctrl+S", Action::SaveAs, false));
                items.push(item(Symbol::Resize.into(), s.resize, "", Action::Resize, false));
                if self.has_original() {
                    items.push(item(Symbol::Reset.into(), s.revert, "", Action::Revert, false));
                }
            }
            if !self.is_video() {
                let icon = Symbol::Wallpaper.into();
                items.push(item(icon, s.wallpaper, "Ctrl+B", Action::Wallpaper, false));
            }
            if let Some(first) = items.get_mut(from) {
                first.line_above = true;
            }
        }
        items.push(item(Symbol::Settings.into(), s.settings, "Ctrl+,", Action::Settings, true));
        if self.layout.rect(Id::Bug).is_none() {
            items.push(item(Symbol::Bug.into(), s.report, "", Action::Issues, false));
        }
        self.open_menu(Id::More, items);
    }

    fn zoom_menu(&mut self) {
        let item = |label: String, keys: &str, action| MenuItem {
            icon: None,
            label,
            keys: keys.to_owned(),
            action,
            line_above: false,
            checked: None,
        };
        let mut items = vec![item(self.s.fit.to_owned(), "Ctrl+0", Action::Fit)];
        for z in [0.25f32, 0.5, 1.0, 2.0, 4.0, 8.0] {
            let keys = if z == 1.0 { "Ctrl+1" } else { "" };
            items.push(item(format!("{} %", (z * 100.0) as u32), keys, Action::ZoomTo(z)));
        }
        items[1].line_above = true;
        if self.layout.rect(Id::Slider).is_none() {
            items[0].line_above = true;
            items.insert(0, item(String::new(), "", Action::ZoomSlider));
        }
        self.open_menu(Id::ZoomLabel, items);
    }

    /// Icon of a program in the "Open with" menu.
    pub fn program_icon(&self, index: usize) -> Option<&ID2D1Bitmap1> {
        Some(&self.programs.get(index)?.icon.as_ref()?.bitmap)
    }

    pub fn show_handlers(&mut self, mut handlers: Vec<shell::Handler>) {
        handlers.truncate(10);
        let mut items: Vec<MenuItem> = handlers
            .iter()
            .enumerate()
            .map(|(i, h)| MenuItem {
                // Shown if the program has no icon of its own.
                icon: Some('\u{ECAA}'.into()),
                label: h.name.clone(),
                keys: String::new(),
                action: Action::OpenWith(i),
                line_above: false,
                checked: None,
            })
            .collect();
        items.push(MenuItem {
            icon: Some(Symbol::OpenWith.into()),
            label: self.s.choose_app.to_owned(),
            keys: String::new(),
            action: Action::ChooseApp,
            line_above: !items.is_empty(),
            checked: None,
        });
        let upload = |p| self.gfx.as_ref()?.upload(p, None).ok();
        let programs =
            handlers.into_iter().map(|h| Program { icon: h.icon.and_then(upload), open: h.open });
        self.programs = programs.collect();
        self.open_beside(Id::OpenWith, items);
    }

    // The menus above the gallery.

    fn sort_menu(&mut self) {
        let (s, how) = (self.s, &self.how);
        let mut items: Vec<MenuItem> = [
            (s.by_modified, Sort::Modified),
            (s.by_created, Sort::Created),
            (s.by_name, Sort::Name),
            (s.by_size, Sort::Size),
        ]
        .map(|(label, sort)| MenuItem::choice(label, Action::SortBy(sort), how.sort == sort))
        .into();
        for (label, on) in [(s.ascending, false), (s.descending, true)] {
            items.push(MenuItem::choice(label, Action::Descending(on), how.descending == on));
        }
        items[4].line_above = true;
        self.open_menu(Id::Sort, items);
    }

    fn group_menu(&mut self) {
        let (s, group) = (self.s, self.how.group);
        let items = [
            (s.group_none, Group::None),
            (s.group_day, Group::Day),
            (s.group_month, Group::Month),
            (s.group_year, Group::Year),
            (s.group_format, Group::Format),
        ];
        let items = items.map(|(label, g)| MenuItem::choice(label, Action::GroupBy(g), group == g));
        self.open_menu(Id::Group, items.into());
    }

    fn look_menu(&mut self) {
        let (s, river) = (self.s, self.look.river);
        let step = |icon: Symbol, label: &str, keys: &str, k| MenuItem {
            icon: Some(icon.into()),
            label: label.to_owned(),
            keys: keys.to_owned(),
            action: Action::ZoomStep(k),
            line_above: k > 1.0,
            checked: None,
        };
        let items = vec![
            MenuItem::choice(s.river, Action::River(true), river),
            MenuItem::choice(s.squares, Action::River(false), !river),
            step(Symbol::ZoomIn, s.larger, "Ctrl +", 2.0),
            step(Symbol::ZoomOut, s.smaller, "Ctrl −", 0.5),
        ];
        self.open_menu(Id::Look, items);
    }

    /// Asks for the number of icons here. What is shown makes no difference to it.
    fn small_query(&self) -> Query {
        let how = How { small_side: self.how.small_side, ..How::default() };
        Query {
            place: self.gallery.place.clone(),
            how,
            only: Only::Everything,
            by: Senses::default(),
            excluded: self.excluded.clone(),
            known: self.gallery.known.clone(),
        }
    }

    fn format_menu(&mut self) {
        let formats = &self.gallery.list.formats;
        let mut items = Vec::new();
        for (label, videos) in [(self.s.all_pictures, false), (self.s.all_videos, true)] {
            let all = formats.iter().filter(|f| Self::is_kind(&f.0, videos));
            let count: usize = all.map(|f| f.1).sum();
            if count > 0 {
                let on = self.shows_all(videos);
                let item = MenuItem::choice(label, Action::Kind { videos }, on);
                items.push(MenuItem { keys: count.to_string(), ..item });
            }
        }
        let kinds = items.len();
        if formats.iter().any(|f| Self::is_kind(&f.0, false)) {
            let own = formats.iter().find(|f| folder::is_icon_ext(&f.0)).map_or(0, |f| f.1);
            let item = MenuItem::choice(self.s.icons, Action::Small, self.how.shows(SMALL));
            let small = self.small.as_ref().filter(|(q, _)| *q == self.small_query());
            let keys = small.map_or(String::new(), |(_, n)| (n + own).to_string());
            items.push(MenuItem { keys, ..item });
        }
        for (n, (ext, count)) in formats.iter().enumerate() {
            let label = if ext.is_empty() { "—".to_owned() } else { ext.to_uppercase() };
            let item = MenuItem::choice(&label, Action::Format(n), self.how.shows(ext));
            items.push(MenuItem { keys: count.to_string(), line_above: n == 0, ..item });
        }
        if kinds > 0 {
            self.open_menu(Id::Formats, items);
            let query = self.small_query();
            if self.small.as_ref().is_none_or(|(q, _)| *q != query) {
                self.queue(Job::Small(query), true);
            }
        }
    }

    /// Does what a menu item says. Some menus stay for the next choice.
    fn choose(&mut self, mut menu: Menu, index: usize) {
        let action = menu.items[index].action;
        let (owner, scroll) = (menu.owner, menu.scroll);
        self.beside = if action.leads_on() {
            menu.selected = Some(index);
            Some(menu)
        } else {
            // The same menu opens again.
            menu.parent.filter(|_| action == Action::LookAgain).map(|p| *p)
        };
        self.act(action);
        if !matches!(
            action,
            Action::Format(_) | Action::Kind { .. } | Action::Small | Action::ZoomStep(_)
        ) {
            return;
        }
        self.act(match owner {
            Id::Formats => Action::FormatMenu,
            _ => Action::LookMenu,
        });
        if let Some(m) = &mut self.menu {
            m.selected = Some(index);
            m.scroll_to(scroll);
        }
    }

    /// Arrow keys and Enter while a menu is open. Returns whether the key was used.
    pub fn menu_key(&mut self, step: isize, enter: bool) -> bool {
        let Some(menu) = &mut self.menu else { return false };
        self.dirty = true;
        if enter {
            if let (Some(i), Some(menu)) = (menu.selected, self.menu.take()) {
                self.choose(menu, i);
            }
            self.menu.take_if(|m| m.selected.is_none() && m.parent.is_none());
            return true;
        }
        let n = menu.items.len() as isize;
        let from = menu.selected.map_or(if step > 0 { -1 } else { n }, |i| i as isize);
        let to = (from + step).rem_euclid(n) as usize;
        menu.selected = Some(to);
        let (row, all) = (menu.row(to), menu.rect.inset(MENU_PAD));
        let hidden = (row.y - all.y).min(0.0) + (row.bottom() - all.bottom()).max(0.0);
        menu.scroll_to(menu.scroll + hidden);
        true
    }

    // ---- Texts ----

    pub fn tip_text(&self, id: Id) -> Option<String> {
        let s = self.s;
        let (name, keys) = match id {
            // This one carries a label unless the window is narrow.
            Id::Edit if self.layout.compact => (s.edit, "E"),
            Id::OpenWith => (s.open_with, ""),
            Id::Bug if self.prefs.is_none() => (s.report, ""),
            Id::PrefsBack => (s.backward, "Esc"),
            Id::Topic(t) if self.layout.prefs.as_ref().is_some_and(|p| p.narrow) => {
                (self.topic_texts(t).0, "")
            }
            Id::Keep if !self.layout.keep_label => (s.save, ""),
            Id::KeepMenu => (s.more_ways, ""),
            Id::EditClose => (s.leave_editor, "Esc"),
            Id::EditUndo => (s.undo, "Ctrl+Z"),
            Id::EditRedo => (s.redo, "Ctrl+Y"),
            Id::Compare => (s.compare, ""),
            Id::EditPanel => (s.edit_panel, ""),
            Id::Room(room) if self.editor.as_ref().is_none_or(|e| e.room != room) => {
                (self.room_name(room), "")
            }
            Id::NoticeStop if self.notice().is_some_and(|n| n.goes_on) => (s.hide_card, ""),
            Id::NoticeStop if self.layout.rect(Id::Renew).is_some() => (s.later, ""),
            Id::NoticeStop => (s.cancel, ""),
            Id::Stored => (s.delete_stored, ""),
            Id::PanelMarkdown => (s.copy_markdown, ""),
            Id::Draw if self.board.open => (s.stop_drawing, "B"),
            Id::Draw => (s.draw, "B"),
            Id::Tool(Tool::Brush) => (s.brush, ""),
            Id::Tool(Tool::Marker) => (s.marker, ""),
            Id::Tool(Tool::Laser) => (s.laser, ""),
            Id::Tool(Tool::Eraser) => (s.eraser, ""),
            Id::Extra(Extra::Thickness) => (s.thickness, ""),
            Id::Extra(Extra::Colors) => (s.color, ""),
            Id::Cast => (s.cast, ""),
            Id::FilmGrip if self.drag.is_none() => (s.film_height, ""),
            Id::PreviewFit => (s.fit, ""),
            Id::Rotate => (s.rotate, "R"),
            Id::Delete => (s.delete, "Del"),
            Id::Print => (s.print, "Ctrl+P"),
            Id::Share => (s.share, ""),
            Id::More => (s.more, ""),
            Id::Gallery => (s.gallery, "G"),
            Id::Home => (s.all_photos, ""),
            Id::Up => (s.up, "Backspace"),
            Id::Path => (s.path_tip, "Ctrl+L"),
            Id::Subfolders => match self.gallery.place {
                Place::Near(_) => (s.subfolders_one_tip, ""),
                Place::Tree(_) => (s.subfolders_all_tip, ""),
                _ => (s.subfolders_tip, ""),
            },
            Id::Search if self.layout.search_compact => (s.search, "Ctrl+F"),
            Id::SearchClear => (s.clear_search, "Esc"),
            Id::Busy => (self.scan_title(), ""),
            Id::AllPeople if self.layout.tabs_compact => (self.back_label()?, ""),
            Id::MapIn => (s.zoom_in, "+"),
            Id::MapOut => (s.zoom_out, "-"),
            Id::MapAll => (s.show_all_pins, ""),
            Id::Tab(Tab::Map) if self.layout.tabs_compact => (s.tab_map, ""),
            Id::Tab(Tab::Photos) if self.layout.tabs_compact => (s.tab_photos, ""),
            Id::Tab(Tab::People) if self.layout.tabs_compact => (s.tab_people, ""),
            Id::Tab(Tab::Alike) if self.layout.tabs_compact => (s.tab_alike, ""),
            Id::Clever if self.is_clever() => (s.clever_on, ""),
            Id::Clever => (s.clever_off, ""),
            Id::Formats => (s.formats, ""),
            Id::Sort => (s.sort, ""),
            Id::Group => (s.group, ""),
            Id::Look => (s.view, ""),
            Id::Play if self.video.as_ref().is_some_and(|v| v.is_playing()) => (s.pause, "Space"),
            Id::Play => (s.play, "Space"),
            Id::Repeat => (self.repeat_text(), "L"),
            Id::Mute if self.muted => (s.unmute, "M"),
            Id::Mute => (s.mute, "M"),
            Id::Filmstrip => (s.filmstrip, "T"),
            Id::Slideshow if self.slideshow => (s.stop_slideshow, "F5"),
            Id::Slideshow => (s.slideshow, "F5"),
            Id::Info => (s.info, "I"),
            Id::Ocr => (s.ocr, "O"),
            Id::Fit if self.view.fit => (s.actual_size, "Ctrl+1"),
            Id::Fit => (s.fit, "Ctrl+0"),
            Id::ZoomLabel => (s.zoom, ""),
            Id::ZoomIn => (s.zoom_in, "+"),
            Id::ZoomOut => (s.zoom_out, "−"),
            Id::TrayToggle if self.tray_hidden => (s.show_bar, "H"),
            Id::TrayToggle => (s.hide_bar, "H"),
            Id::Fullscreen if self.fullscreen => (s.exit_fullscreen, "Esc"),
            Id::Fullscreen => (s.fullscreen, "F11"),
            Id::Prev => (s.previous, "←"),
            Id::Next => (s.next, "→"),
            Id::PanelClose => (s.close, "Esc"),
            Id::SaveMenu => (s.more_ways, ""),
            Id::Printing(ui::Press::Setup) => (s.printer_setup, ""),
            Id::Printing(ui::Press::Quality(0)) => (s.print_fast, ""),
            Id::Printing(ui::Press::Margin(0)) => (s.print_borderless, ""),
            Id::Printing(ui::Press::Lie(false)) => (s.paper_upright, ""),
            Id::Printing(ui::Press::Lie(true)) => (s.paper_wide, ""),
            Id::Include(_) => (s.show_again, ""),
            Id::PanelCopy => (s.copy, ""),
            _ => return None,
        };
        Some(if keys.is_empty() { name.to_owned() } else { format!("{name} ({keys})") })
    }

    /// Accepts the first usable file of a drop.
    pub fn on_drop(&mut self, files: Vec<PathBuf>) {
        if let Some(p) = files.into_iter().find(|p| p.is_dir() || folder::is_media(p)) {
            self.open(p);
        }
    }

    pub fn set_backdrop(&mut self, b: Backdrop) {
        self.backdrop = b;
        self.theme.mica = b != Backdrop::Plain;
        self.dirty = true;
    }

    pub(super) fn set_scheme(&mut self, scheme: Scheme) {
        if self.scheme != scheme {
            self.keep_view(TURN, None);
            self.scheme = scheme;
            self.set_theme();
            self.effects.push(Effect::Frame { dark: self.theme.dark });
            self.effects.push(Effect::SaveSettings);
        }
    }

    /// Takes on the colours of Windows, or those that were chosen instead.
    pub fn set_theme(&mut self) {
        let dark = self.scheme.dark().unwrap_or_else(shell::dark_mode);
        self.theme = Theme { dark, accent: shell::accent(dark), ..self.theme };
        self.dirty = true;
    }
}

fn is_slider(item: &MenuItem) -> bool {
    item.action == Action::ZoomSlider
}

/// What belongs to a place on the slider for it, 0 to 1, and the other way round.
fn small_side_at(t: f32) -> u32 {
    let (least, most) = (*SMALL_SIDES.start() as f32, *SMALL_SIDES.end() as f32);
    // Finer steps where they make a difference.
    let side = least * (most / least).powf(t.clamp(0.0, 1.0));
    let step = if side < 64.0 { 4.0 } else { 16.0 };
    ((side / step).round() * step) as u32
}

pub fn small_side_part(side: u32) -> f32 {
    let (least, most) = (*SMALL_SIDES.start() as f32, *SMALL_SIDES.end() as f32);
    (side as f32 / least).ln() / (most / least).ln()
}

impl Action {
    /// Opens another menu beside the one it is in.
    pub fn leads_on(self) -> bool {
        matches!(self, Self::OpenWithMenu | Self::SearchMenu | Self::CastMenu)
    }
}

impl MenuItem {
    fn choice(label: &str, action: Action, checked: bool) -> Self {
        Self {
            icon: None,
            label: label.to_owned(),
            keys: String::new(),
            action,
            line_above: false,
            checked: Some(checked),
        }
    }
}

impl Picture {
    /// Small enough that keeping it at full resolution does not matter.
    fn detail_is_cheap(&self) -> bool {
        self.size.0 as u64 * self.size.1 as u64 <= 12_000_000
    }
}
