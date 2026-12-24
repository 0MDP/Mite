//! Application state and what every command does to it.
//!
//! Nothing here blocks or shows system UI. Whatever does (dialogs, resizing
//! the window, the Recycle Bin) is queued as an [`Effect`] and carried out by
//! `window.rs` once the state is no longer borrowed: those calls send messages
//! back to our own window while they run.

mod address;

use std::cell::{Cell, OnceCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Shell::IAssocHandler;

use crate::catalog::{Filters, Group, How, Known, Listing, Place, Query, Sort};
use crate::decode::{Decoded, Exif, Frame, Orientation, Pixels};
use crate::field::{Edit, Field};
use crate::folder::{self, Entry};
use crate::gallery::{Gallery, Look, SIZE, SIZES};
use crate::gfx::{Font, Gfx, Icon, Symbol, Texture};
use crate::i18n::Strings;
use crate::loader::{Done, Job, Loader, MOVING_THREADS, THUMBS};
use crate::paint::Theme;
use crate::settings::{Backdrop, Bars, Settings};
use crate::ui::{self, Id, Layout, Rect};
use crate::video::Player;
use crate::view::{self, Stage, View};
use crate::{ocr, shell, sizes};
pub use address::MAX_RECENT;

/// Pictures decoded ahead on either side of the current one.
const PREFETCH: usize = 2;
/// Bytes of thumbnails kept in video memory before distant ones are dropped.
const MAX_THUMBS: usize = 300 << 20;
/// Bytes of GIFs that move in the gallery; any more stay still.
const MAX_MOVING: usize = 384 << 20;
/// The caret of a text field appears and disappears this often.
const BLINK: Duration = Duration::from_millis(530);
/// Zooming the gallery by one step.
const GALLERY_ZOOM: f32 = 1.15;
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
const SLIDE_TIME: Duration = Duration::from_secs(4);
const TOAST_TIME: Duration = Duration::from_millis(1800);
const TIP_DELAY: Duration = Duration::from_millis(550);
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
    /// The next frame of a GIF in the gallery.
    Moving,
    Caret,
    /// Get the videos next to the current file ready.
    Prepare,
}

impl Timer {
    pub const ALL: [Self; 10] = [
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
    Recycle(PathBuf),
    Edit(PathBuf),
    Print(PathBuf),
    Share(PathBuf),
    Reveal(PathBuf),
    Wallpaper(PathBuf),
    Properties(PathBuf),
    ListHandlers(PathBuf),
    OpenWith(IAssocHandler, PathBuf),
    OpenWithDialog(PathBuf),
    Backdrop(Backdrop),
    CopyText(String, &'static str),
    /// Give the text on the clipboard to `type_text`.
    Paste,
    /// Of a video, only the file.
    CopyPicture(PathBuf, Option<Pixels>),
    /// Open a page in the browser.
    OpenLink(&'static str),
    /// Open a video and give it to `on_player`.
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
    OpenFile,
    Copy,
    CopyPath,
    CopyAllText,
    Reveal,
    Wallpaper,
    Properties,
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
    /// Opens the page of those who drew the icons.
    Credit,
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
    Louder(f32),
    Filmstrip,
    Slideshow,
    Info,
    Ocr,
    Settings,
    Backdrop(Backdrop),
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
    animation: Option<Animation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Info,
    Text,
    Settings,
}

pub enum TextScan {
    None,
    Running,
    Done(Vec<ocr::Line>),
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Open,
    Reveal,
    Copy,
    CopyPath,
    Properties,
    Delete,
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
    pub items: Vec<MenuItem>,
    pub selected: Option<usize>,
    /// Height of all items together, and how far they are scrolled.
    height: f32,
    scroll: f32,
}

/// Their licence asks for a link in the application.
pub const ICONS_BY: &str = "https://icons8.com";

pub const MENU_ROW: f32 = 36.0;
pub const MENU_PAD: f32 = 5.0;
pub const MENU_LINE: f32 = 9.0;

impl Menu {
    pub fn row(&self, index: usize) -> Rect {
        let lines = self.items[..=index].iter().filter(|i| i.line_above).count() as f32;
        Rect::new(
            self.rect.x + MENU_PAD,
            self.rect.y + MENU_PAD + index as f32 * MENU_ROW + lines * MENU_LINE - self.scroll,
            self.rect.w - 2.0 * MENU_PAD,
            MENU_ROW,
        )
    }

    fn scroll_to(&mut self, scroll: f32) {
        self.scroll = scroll.clamp(0.0, (self.height - self.rect.h).max(0.0));
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.rect.contains(x, y) {
            return None;
        }
        (0..self.items.len()).find(|i| self.row(*i).contains(x, y))
    }
}

enum Drag {
    Picture {
        from: (f32, f32),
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

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Folder(usize),
    Picture(usize),
}

pub struct App {
    pub gfx: Option<Gfx>,
    pub loader: Loader,
    pub s: &'static Strings,
    pub theme: Theme,
    pub backdrop: Backdrop,
    /// Client size in pixels, and pixels per layout unit.
    pub size: (u32, u32),
    pub scale: f32,
    pub layout: Layout,

    pub files: Vec<Entry>,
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
    /// Holds the path only while it is typed.
    pub path: Field,
    /// Folders listed below the path, and where one went by typing before.
    offers: Vec<PathBuf>,
    recent: Vec<PathBuf>,
    /// The folders inside the one that was typed last.
    inside: Option<(PathBuf, Vec<PathBuf>)>,
    usual: OnceCell<Vec<address::Usual>>,
    /// The caret is in its visible half second.
    pub caret: bool,
    /// Numbers of photos, videos and hidden files in the gallery.
    pub counts: (usize, usize, usize),
    /// Show the start of the next list that arrives.
    rewind: bool,
    /// Loading the gallery takes a while.
    pub slow: bool,
    /// Tells answers about an old list from those about the current one.
    list_id: u64,
    /// The gallery `files` come from, if not simply from the folder.
    source: Option<Place>,
    pressed_item: Option<Item>,
    opened: Option<Instant>,
    pictures: HashMap<PathBuf, Picture>,
    errors: HashMap<PathBuf, String>,
    pending: HashSet<Job>,
    thumbs: HashMap<PathBuf, Thumb>,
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
    awake: Option<Instant>,

    pub wheel_leafs: bool,
    /// Shadows and light behind the pictures.
    pub shades: bool,
    /// Round corners of the picture.
    pub rounded: bool,
    pub bars: Bars,
    /// Until it is brought back, or the program ends.
    pub tray_hidden: bool,
    pub settings_scroll: f32,
    filters: Filters,
    /// How strongly pictures in the gallery are lit by the pointer.
    lit: HashMap<usize, f32>,
    /// Parts of a step of the wheel that touchpads have sent so far.
    wheel_rest: f32,
    pub view: View,
    pub filmstrip: bool,
    pub film_scroll: f32,
    film_target: f32,
    pub panel: Option<Panel>,
    pub exif: Option<(PathBuf, Exif)>,
    pub text: TextScan,
    pub text_scroll: f32,
    pub menu: Option<Menu>,
    programs: Vec<Program>,

    pub mouse: Option<(f32, f32)>,
    pub hover: Option<Id>,
    pub pressed: Option<Id>,
    /// Hover highlight per control, 0 to 1, eased.
    pub glow: HashMap<Id, f32>,
    pub tip: Option<Id>,
    drag: Option<Drag>,
    pub toast: Option<String>,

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
            backdrop: settings.backdrop,
            size: (0, 0),
            scale: 1.0,
            layout: Layout::default(),
            files: Vec::new(),
            current: None,
            at: Cell::new(0),
            gallery: Gallery::new(Place::Home),
            browsing: true,
            crumbs: Vec::new(),
            how: settings.how,
            look: settings.look,
            search: Field::default(),
            path: Field::default(),
            offers: Vec::new(),
            recent: settings.recent,
            inside: None,
            usual: OnceCell::new(),
            caret: false,
            counts: (0, 0, 0),
            rewind: false,
            slow: false,
            list_id: 0,
            source: None,
            pressed_item: None,
            opened: None,
            pictures: HashMap::new(),
            errors: HashMap::new(),
            pending: HashSet::new(),
            thumbs: HashMap::new(),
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
            awake: None,
            wheel_leafs: settings.wheel_leafs,
            shades: settings.glow,
            rounded: settings.rounded,
            bars: settings.bars,
            tray_hidden: false,
            settings_scroll: 0.0,
            filters: settings.filters,
            lit: HashMap::new(),
            wheel_rest: 0.0,
            view: View::default(),
            filmstrip: settings.filmstrip,
            film_scroll: 0.0,
            film_target: 0.0,
            panel: None,
            exif: None,
            text: TextScan::None,
            text_scroll: 0.0,
            menu: None,
            programs: Vec::new(),
            mouse: None,
            hover: None,
            pressed: None,
            glow: HashMap::new(),
            tip: None,
            drag: None,
            toast: None,
            fullscreen: false,
            maximized: false,
            minimized: false,
            controls: false,
            leaving: false,
            target: None,
            slideshow: false,
            last_frame: None,
            dirty: true,
            effects: Vec::new(),
        }
    }

    /// What is remembered until the next start, apart from the window's place.
    pub fn settings(&self) -> Settings {
        Settings {
            window: None,
            maximized: false,
            filmstrip: self.filmstrip,
            backdrop: self.backdrop,
            how: self.how.clone(),
            look: self.look,
            volume: self.volume,
            muted: self.muted,
            wheel_leafs: self.wheel_leafs,
            glow: self.shades,
            rounded: self.rounded,
            bars: self.bars,
            filters: self.filters.clone(),
            recent: self.recent.clone(),
        }
    }

    // ---- Geometry ----

    pub fn width(&self) -> f32 {
        self.size.0 as f32 / self.scale
    }

    pub fn height(&self) -> f32 {
        self.size.1 as f32 / self.scale
    }

    pub fn relayout(&mut self) {
        let film_before = self.layout.film;
        let label = |text: &str, extra: f32| {
            self.gfx.as_ref().map_or(80.0, |g| g.text_width(text, Font::Body)) + extra
        };
        self.layout = ui::layout(&ui::Input {
            w: self.width(),
            h: self.height(),
            has_image: self.current.is_some() && !self.browsing,
            count: self.files.len(),
            filmstrip: self.filmstrip && self.files.len() > 1,
            panel: self.panel.is_some(),
            settings: self.panel == Some(Panel::Settings),
            settings_scroll: self.settings_scroll,
            fullscreen: self.fullscreen,
            floating: self.bars == Bars::Floating,
            tray_hidden: self.tray_hidden,
            gallery: self.browsing,
            timeline: self.gallery.list.marks.len() > 1,
            video: self.is_video(),
            player: self.video.is_some() && self.picture().is_some(),
            empty: self.gallery.loaded && self.gallery.is_empty() && self.how.search.is_empty(),
            // As wide in every state, so that it stays under the pointer.
            subfolders_w: self.gallery.place.dir().map(|_| {
                let s = self.s;
                let labels = [s.subfolders, s.subfolders_one, s.subfolders_all];
                labels.map(|l| label(l, 48.0)).into_iter().fold(0.0, f32::max)
            }),
            searching: self.search.active || !self.search.text().is_empty(),
            search_text: !self.search.text().is_empty(),
            edit_w: label(self.s.edit, 48.0),
            open_file_w: label(self.s.open_file, 56.0),
        });
        self.settings_scroll = self.settings_scroll.min(self.layout.settings_room);
        self.dirty = true;
        if self.browsing {
            return self.arrange_gallery(None);
        }
        if let Some(stage) = self.stage() {
            self.view.relayout(&stage);
        }
        if let Some(film) = self.layout.film {
            let index = self.index().unwrap_or(0);
            self.film_target = ui::film_center_scroll(film, self.files.len(), index);
            if film_before != Some(film) {
                self.film_scroll = self.film_target;
            }
        }
    }

    fn arrange_gallery(&mut self, hold: Option<usize>) {
        self.gallery.arrange(self.layout.canvas, self.look, hold);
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
        Some(Stage { image: (w as f32, h as f32), viewport: self.layout.canvas, dpi: self.scale })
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
        let path = std::path::absolute(&path).unwrap_or(path);
        if path.is_dir() {
            return self.open_gallery(Place::Folder(path));
        }
        self.files.clear();
        self.source = None;
        self.end_search();
        self.leave_gallery();
        self.queue(Job::Folder(path.clone()), false);
        self.show(path);
        self.relayout();
        self.show_tray();
    }

    // ---- Gallery ----

    pub fn open_gallery(&mut self, place: Place) {
        if self.fullscreen {
            self.slideshow = false;
            self.effects.push(Effect::ToggleFullscreen);
        }
        if self.panel != Some(Panel::Settings) {
            self.panel = None;
        }
        self.stop_typing();
        self.text = TextScan::None;
        self.menu = None;
        self.drag = None;
        self.browsing = true;
        self.forget_prepared();
        self.effects.push(Effect::StopTimer(Timer::Animation));
        if let Some(v) = &mut self.video {
            v.play(false);
        }
        if self.gallery.place.dir() != place.dir() {
            self.end_search();
        }
        if self.gallery.place != place || !self.gallery.loaded {
            self.gallery = Gallery::new(place.clone());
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
        self.relayout();
        self.find_current();
        self.load();
        self.load_sizes();
    }

    fn gallery_job(&self, place: Place, known: Option<Known>) -> Job {
        Job::Gallery(Query { place, how: self.how.clone(), known })
    }

    /// Selects the picture one came from.
    fn find_current(&mut self) {
        let current = self.current.as_ref();
        self.gallery.selected = current.and_then(|p| self.gallery.index_of(p));
        if let Some(i) = self.gallery.selected {
            self.gallery.reveal(i, true);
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
        self.moving.clear();
        self.effects.push(Effect::StopTimer(Timer::Moving));
        self.stop_typing();
        self.menu = None;
        self.drag = None;
    }

    /// Goes back to the picture the gallery was opened from.
    fn back_to_picture(&mut self) {
        let Some(path) = &self.current else { return };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.effects.push(Effect::Title(name));
        self.leave_gallery();
        self.relayout();
        self.show_tray();
        self.start_animation();
        match &mut self.video {
            Some(v) => v.play(true),
            None => self.start_video(),
        }
        self.effects.push(Effect::SetTimer(Timer::Prepare, PREPARE_DELAY));
        self.load();
        self.refresh();
    }

    fn open_from_gallery(&mut self, index: usize) {
        let Some(path) = self.gallery.files().get(index).map(|e| e.path.clone()) else { return };
        self.gallery.selected = Some(index);
        self.files = self.gallery.files().to_vec();
        self.at.set(index);
        self.source = Some(self.gallery.place.clone());
        self.opened = Some(Instant::now());
        if self.current.as_ref() == Some(&path) {
            return self.back_to_picture();
        }
        self.leave_gallery();
        self.show(path);
        self.relayout();
        self.show_tray();
        self.load_thumbs();
    }

    fn on_gallery(&mut self, query: Query, known: Known, list: Listing, aspects: Vec<f32>) {
        // The order was changed again in the meantime: another answer will come.
        if query.how != self.how {
            return;
        }
        if !self.browsing && self.source.as_ref() == Some(&query.place) {
            self.on_folder(list.files.clone());
        }
        if self.gallery.place != query.place {
            return;
        }
        let same = self.gallery.list == list;
        let first = !self.gallery.loaded;
        self.gallery.known = Some(known);
        self.gallery.loaded = true;
        if same && !first {
            return;
        }
        let selected =
            self.gallery.selected.and_then(|i| Some(self.gallery.files().get(i)?.path.clone()));
        self.lit.clear();
        let old = std::mem::take(&mut self.gallery.list);
        self.forget_changed(&old.files, &list.files);
        self.gallery.list = list;
        self.gallery.aspects = aspects;
        self.gallery.selected = selected.and_then(|p| self.gallery.index_of(&p));
        if std::mem::take(&mut self.rewind) {
            (self.gallery.scroll, self.gallery.target) = (0.0, 0.0);
        }
        self.count();
        self.adopt_aspects();
        if self.browsing {
            self.relayout();
            if first {
                self.find_current();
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
        let g = &mut self.gallery;
        let mut changed = false;
        for (e, a) in g.list.files.iter().zip(&mut g.aspects).filter(|(_, a)| **a <= 0.0) {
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
        for (i, v) in found {
            if let Some(a) = self.gallery.aspects.get_mut(i).filter(|a| **a <= 0.0) {
                *a = v;
            }
        }
        true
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
    fn zoom_gallery(&mut self, size: f32, at: Option<(f32, f32)>) {
        self.look.size = size.clamp(*SIZES.start(), *SIZES.end());
        let hold = at.and_then(|(x, y)| self.gallery.picture_at(x, y));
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
        self.search.active || self.path.active
    }

    fn start_typing(&mut self) {
        self.stop_typing();
        self.search.active = true;
        self.menu = None;
        self.show_caret();
        self.relayout();
    }

    fn stop_typing(&mut self) {
        if self.path.active {
            self.end_path();
            if self.browsing {
                self.relayout();
            }
        }
        if std::mem::take(&mut self.search.active) {
            self.search.all = false;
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
        if self.path.active && self.browsing {
            self.path.insert(s);
            self.show_caret();
            self.offer();
        } else if self.search.active && self.browsing {
            self.search.insert(s);
            self.search_again();
        }
    }

    pub fn edit_text(&mut self, edit: Edit) {
        if self.path.active {
            self.path.edit(edit);
            self.show_caret();
            self.offer();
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
    fn characters_before(&self, field: &Field, x: f32) -> usize {
        let Some(g) = &self.gfx else { return 0 };
        let mut start = 0.0;
        let before = |c: &char| {
            let w = g.text_width(c.encode_utf8(&mut [0; 4]), Font::Body);
            start += w;
            start - w / 2.0 <= x
        };
        field.text().chars().take_while(before).count()
    }

    fn click_search(&mut self, x: f32) {
        if !self.search.active {
            self.start_typing();
        }
        self.show_caret();
        let Some((area, moved)) = self.search_area() else { return };
        self.search.place(self.characters_before(&self.search, x - area.x + moved));
    }

    fn scroll_gallery(&mut self, to: f32) {
        self.gallery.target = self.gallery.clamp(to);
        self.load();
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

    fn drag_timeline(&mut self, y: f32) {
        let Some(rail) = self.rail() else { return };
        self.scroll_gallery(self.gallery.scroll_for((y - rail.y) / rail.h));
        self.gallery.scroll = self.gallery.target;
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
            self.gallery.reveal(index, false);
            self.load();
        }
    }

    fn item_at(&self, x: f32, y: f32) -> Option<Item> {
        let folder = self.gallery.folder_at(x, y).map(Item::Folder);
        folder.or_else(|| self.gallery.picture_at(x, y).map(Item::Picture))
    }

    /// Commands that mean something else while the gallery is shown.
    fn act_in_gallery(&mut self, action: Action) {
        if !matches!(action, Action::Search | Action::ClearSearch | Action::ZoomStep(_)) {
            self.stop_typing();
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
            Action::Kind { videos } => {
                let on = !self.shows_all(videos);
                self.change_formats(|how| {
                    folder::extensions(videos).into_iter().for_each(|e| how.show(e, on));
                });
            }
            Action::Subfolders => self.open_gallery(self.gallery.place.next_depth()),
            Action::Search => {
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

    fn show(&mut self, path: PathBuf) {
        if self.current.as_ref() == Some(&path) {
            return;
        }
        self.current = Some(path.clone());
        self.text = TextScan::None;
        self.text_scroll = 0.0;
        if self.panel == Some(Panel::Text) {
            self.panel = None;
            self.relayout();
        }
        self.drag = None;
        self.menu = None;
        self.view = View::default();
        if let Some(stage) = self.stage() {
            self.view.reset(&stage);
        }
        if let (Some(film), Some(i)) = (self.layout.film, self.index()) {
            self.film_target = ui::film_center_scroll(film, self.files.len(), i);
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.effects.push(Effect::Title(name));
        self.start_animation();
        self.start_video();
        if self.layout.rect(Id::Ocr).is_some() == self.is_video()
            || self.layout.rect(Id::VideoBar).is_some()
        {
            // Videos have other buttons.
            self.relayout();
        }
        self.load();
        self.dirty = true;
    }

    // ---- Videos ----

    /// Plays the current file from the start, if it is a video.
    fn start_video(&mut self) {
        (self.begun, self.waited) = (None, true);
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
        let play = self.is_video() && self.can_play && !failed && !self.browsing;
        let ready = self.prepared.iter().position(|p| self.current.as_ref() == Some(&p.path));
        if let Some(i) = ready.filter(|_| play) {
            let mut player = self.prepared.swap_remove(i);
            player.set_volume(self.volume, self.muted);
            player.play(true);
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
                    p.set_volume(self.volume, self.muted);
                    p.play(true);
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
                p.set_volume(self.volume, self.muted);
                self.video = Some(p);
            }
            Err(e) => self.video_failed(path, e.message().to_string()),
        }
        self.dirty = true;
    }

    fn video_failed(&mut self, path: PathBuf, reason: String) {
        self.video = None;
        self.pictures.remove(&path);
        self.errors.insert(path, reason);
        self.relayout();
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
        let moving = playing || v.is_seeking() || self.begun.is_some_and(|t| t.elapsed() < BLEND);
        if let Ok(Some((texture, size))) = made {
            let first = !self.pictures.contains_key(&path);
            let meta = std::fs::metadata(&path).ok();
            let picture = Picture {
                size,
                orientation: Orientation::default(),
                edge: None,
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
        if playing && self.awake.is_none_or(|t| t.elapsed() > AWAKE) {
            self.awake = Some(Instant::now());
            self.effects.push(Effect::KeepAwake);
        }
        moving && !self.browsing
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
        (self.volume, self.muted) = (volume.clamp(0.0, 1.0), muted);
        if let Some(v) = &self.video {
            v.set_volume(self.volume, self.muted);
        }
        self.show_controls();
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
        if let (Some(Drag::Seek { playing: true }), Some(v)) = (&drag, &mut self.video) {
            v.play(true);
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
        let g = &self.gallery;
        let (seen, near) = (g.visible(g.target), g.nearby(g.target));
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
    }

    // ---- GIFs in the gallery ----

    /// Has the visible GIFs decoded, a few at a time, and forgets distant ones.
    fn load_moving(&mut self) {
        let g = &self.gallery;
        let is_gif = |i: &usize| {
            g.files()[*i].path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
        };
        let seen: Vec<usize> = g.visible(g.target).filter(is_gif).collect();
        let near: HashSet<&Path> =
            g.nearby(g.target).filter(is_gif).map(|i| g.files()[i].path.as_path()).collect();
        self.moving.retain(|p, _| near.contains(p.as_path()));
        let mut total: usize = self.moving.values().map(|m| m.bytes()).sum();
        if total > MAX_MOVING {
            let seen: HashSet<&Path> = seen.iter().map(|i| g.files()[*i].path.as_path()).collect();
            self.moving.retain(|p, _| seen.contains(p.as_path()));
            total = self.moving.values().map(|m| m.bytes()).sum();
        }
        let mut busy = self.pending.iter().filter(|j| matches!(j, Job::Moving(..))).count();
        let mut wanted = Vec::new();
        for i in seen {
            if busy >= MOVING_THREADS || total > MAX_MOVING {
                break;
            }
            let (cell, path) = (g.cell(i), &g.files()[i].path);
            let sharp = cell.w.max(cell.h) * self.scale * 0.75 <= THUMBS[0] as f32;
            let side = if sharp { THUMBS[0] } else { THUMBS[1] };
            let job = Job::Moving(path.clone(), side);
            if self.moving.get(path).is_none_or(|m| m.side < side) && !self.pending.contains(&job) {
                busy += 1;
                wanted.push(job);
            }
        }
        for job in wanted {
            self.queue(job, false);
        }
        self.move_on();
    }

    /// Shows the frames that are due and waits for the next one.
    fn move_on(&mut self) {
        self.effects.push(Effect::StopTimer(Timer::Moving));
        let Some(gfx) = self.gfx.as_ref().filter(|_| self.browsing && !self.minimized) else {
            return;
        };
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for i in self.gallery.visible(self.gallery.scroll) {
            let Some(m) = self.moving.get_mut(&self.gallery.files()[i].path) else { continue };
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

    /// Asks for larger thumbnails where the ready ones would look soft.
    fn sharpen_gallery(&mut self) {
        let g = &self.gallery;
        let mut wanted = Vec::new();
        for i in g.visible(g.target) {
            let path = &g.files()[i].path;
            let Some(t) = self.thumbs.get(path) else { continue };
            let Some((w, h)) = t.texture.as_ref().map(|t| t.size()) else { continue };
            let (cell, a) = (g.cell(i), w / h.max(1.0));
            // Squares cut off what does not fit.
            let longest =
                if self.look.river { cell.w.max(cell.h) } else { cell.w * a.max(1.0 / a) };
            let needed = longest * self.scale * 0.85;
            let side = THUMBS.into_iter().find(|s| *s as f32 >= needed).unwrap_or(THUMBS[2]);
            // Windows had nothing larger the last time.
            let small = (w.max(h) as i32) < t.have * 9 / 10;
            if side > t.asked && !small {
                wanted.push((path.clone(), side));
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
            self.thumbs.retain(|p, _| keep.contains(p));
        }
    }

    /// Whether a worker has taken the job already, so asking again would do it twice.
    fn being_decoded(&self, job: &Job) -> bool {
        self.pending.contains(job) && !self.loader.is_waiting(job)
    }

    fn film_paths(&self) -> Vec<PathBuf> {
        let Some(film) = self.layout.film else { return Vec::new() };
        ui::film_visible(film, self.files.len(), self.film_target)
            .map(|i| self.files[i].path.clone())
            .collect()
    }

    fn load_thumbs(&mut self) {
        let mut wanted = self.film_paths();
        // Shown until the first frame is there.
        wanted.extend(self.current.clone().filter(|_| self.is_video()));
        self.limit_thumbs(&wanted);
        self.request_thumbs(wanted);
        self.sharpen_poster();
    }

    fn sharpen_poster(&mut self) {
        let Some(path) = self.current.clone().filter(|_| self.is_video()) else { return };
        if self.thumbs.get(&path).is_some_and(|t| t.texture.is_some() && t.asked < THUMBS[2]) {
            self.request_thumb(path, THUMBS[2]);
        }
    }

    fn request_thumbs(&mut self, wanted: Vec<PathBuf>) {
        for path in wanted {
            if !self.thumbs.contains_key(&path) {
                self.request_thumb(path, THUMBS[0]);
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
        let (mut thumbs, mut sized, mut moving) = (false, false, false);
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
                Done::Thumb { path, side, pixels, length } => {
                    self.pending.remove(&Job::Thumb(path.clone(), side));
                    let edge = pixels.as_ref().map(|p| p.edge_brightness());
                    let texture = pixels.and_then(|p| self.gfx.as_ref()?.upload(p, None).ok());
                    let t = self.thumbs.entry(path).or_default();
                    t.edge = edge.unwrap_or(t.edge);
                    t.asked = t.asked.max(side);
                    t.length = length.or(t.length);
                    if side >= t.have {
                        t.have = side;
                        t.texture = texture.or(t.texture.take());
                    }
                    thumbs = true;
                }
                Done::Moving(path, side, frames) => {
                    self.pending.remove(&Job::Moving(path.clone(), side));
                    if self.browsing {
                        let m = Moving { side, frames, at: 0, due: Instant::now(), bitmap: None };
                        self.moving.insert(path, m);
                        moving = true;
                    }
                }
                Done::Sizes(list, found) => sized |= self.on_sizes(list, found),
                Done::Folder(file, list) => {
                    let wanted = !self.browsing
                        && self.source.is_none()
                        && self.current.as_ref().is_some_and(|c| c.parent() == file.parent());
                    self.pending.remove(&Job::Folder(file));
                    if wanted {
                        self.on_folder(list);
                    }
                }
                Done::Gallery { query, known, list, aspects } => {
                    self.pending.remove(&Job::Gallery(query.clone()));
                    self.on_gallery(query, known, list, aspects);
                }
                Done::Inside(dir, folders) => {
                    self.pending.remove(&Job::Inside(dir.clone()));
                    self.on_inside(dir, folders);
                }
                Done::Exif(path, exif) => {
                    self.pending.remove(&Job::Exif(path.clone()));
                    if self.current.as_ref() == Some(&path) {
                        self.exif = Some((path, exif));
                    }
                }
                Done::Copy(path, turns, pixels) => {
                    self.pending.remove(&Job::Copy(path.clone(), turns));
                    match pixels {
                        Some(p) => self.effects.push(Effect::CopyPicture(path, Some(p))),
                        None => self.notify(self.s.failed),
                    }
                }
                Done::Ocr(path, turns, lines) => {
                    self.pending.remove(&Job::Ocr(path.clone(), turns));
                    let now = self.turns.get(&path).copied().unwrap_or(0);
                    let wanted = self.panel == Some(Panel::Text);
                    if wanted && self.current.as_ref() == Some(&path) && now == turns {
                        self.text = lines.map_or(TextScan::Failed, TextScan::Done);
                    }
                }
            }
            self.dirty = true;
        }
        if moving && self.browsing {
            self.load_moving();
        }
        if thumbs || sized {
            sized |= self.adopt_aspects();
        }
        if self.browsing && sized {
            self.arrange_gallery(None);
            self.load();
        } else if self.browsing && thumbs {
            self.sharpen_gallery();
        } else if thumbs {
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
            let texture = gfx.upload(d.pixels, d.profile).map_err(|e| e.message().to_string())?;
            Ok(Picture {
                detail,
                full,
                edge,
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

    fn on_folder(&mut self, mut list: Vec<Entry>) {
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
        self.files = list;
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
        self.effects.push(Effect::SetTimer(Timer::Prepare, PREPARE_DELAY));
    }

    /// The window was activated: other programs may have changed the folder.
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
        for (path, mut p) in std::mem::take(&mut self.pictures) {
            if let Some(t) = g.adopt(p.texture) {
                p.texture = t;
                self.pictures.insert(path, p);
            }
        }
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
        self.gfx = Some(g);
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
                    self.show(path);
                }
                self.effects.push(Effect::SetTimer(Timer::Slide, SLIDE_TIME));
            }
            Timer::Slide => {}
            Timer::Tip => self.tip = self.hover,
            Timer::Controls => {
                (self.controls, self.leaving) = (false, false);
                if self.video.is_some() && self.over_controls() {
                    self.tip = None;
                }
            }
            Timer::Toast => self.toast = None,
            Timer::Play => {
                // If it is on its way already, it plays when it arrives.
                let wanted = |p: &PathBuf| !self.browsing && !self.preparing.contains(p);
                if let Some(path) = self.current.clone().filter(wanted) {
                    self.effects.push(Effect::Play(path));
                }
            }
            Timer::Prepare => self.prepare_videos(),
            Timer::Slow => self.slow = true,
            Timer::Moving => self.move_on(),
            Timer::Caret if self.typing() => {
                self.caret = !self.caret;
                self.effects.push(Effect::SetTimer(Timer::Caret, BLINK));
            }
            Timer::Caret => {}
        }
    }

    pub fn notify(&mut self, text: &str) {
        self.toast = Some(text.to_owned());
        self.effects.push(Effect::SetTimer(Timer::Toast, TOAST_TIME));
        self.dirty = true;
    }

    /// Advances all animations; returns whether another frame is needed.
    pub fn step(&mut self) -> bool {
        let now = Instant::now();
        // The first frame after a pause advances by one typical frame.
        let dt = self.last_frame.map_or(1.0 / 60.0, |t| (now - t).as_secs_f32().min(0.05));
        let mut moving = self.view.step(dt);
        moving |= self.step_video();

        let k = 1.0 - (-dt * 18.0).exp();
        let d = self.film_target - self.film_scroll;
        if d.abs() > 0.3 {
            self.film_scroll += d * k;
            moving = true;
        } else {
            self.film_scroll = self.film_target;
        }
        let g = &mut self.gallery;
        let mut d = g.target - g.scroll;
        // A long way is not worth watching: only its end is.
        let far = 3.0 * self.layout.canvas.h;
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

        if let Some(id) = self.hover {
            self.glow.entry(id).or_insert(0.0);
        }
        let (hover, k) = (self.hover, 1.0 - (-dt * 26.0).exp());
        self.glow.retain(|id, v| {
            let to = if hover == Some(*id) { 1.0 } else { 0.0 };
            *v += (to - *v) * k;
            if (to - *v).abs() < 0.02 {
                *v = to;
            } else {
                moving = true;
            }
            *v > 0.0 || to > 0.0
        });
        if let Some(i) = self.pointed_at() {
            self.lit.entry(i).or_insert(0.0);
        }
        let (over, k) = (self.pointed_at(), 1.0 - (-dt * 20.0).exp());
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
        self.last_frame = moving.then_some(now);
        moving
    }

    // ---- Pointer ----

    /// The picture in the gallery under the pointer.
    fn pointed_at(&self) -> Option<usize> {
        let (x, y) = self.mouse.filter(|_| self.browsing && self.hover == Some(Id::Canvas))?;
        self.gallery.picture_at(x, y)
    }

    pub fn lit(&self, index: usize) -> f32 {
        self.lit.get(&index).copied().unwrap_or(0.0)
    }

    fn set_hover(&mut self, id: Option<Id>) {
        if self.hover == id {
            return;
        }
        self.hover = id;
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
            Some(Drag::Slider) => return self.slide_to(x),
            Some(Drag::FilmBar { grip }) => {
                let left = x - *grip;
                return self.drag_film(left);
            }
            Some(Drag::GalleryBar { grip }) => {
                let top = y - *grip;
                return self.drag_gallery(top);
            }
            Some(Drag::Timeline) => return self.drag_timeline(y),
            Some(Drag::Seek { .. }) => return self.seek_to(x),
            Some(Drag::Volume) => return self.volume_to(x),
            None => {}
        }
        if let Some(menu) = &mut self.menu {
            let at = menu.at(x, y);
            if at != menu.selected {
                menu.selected = at;
                self.dirty = true;
            }
            let inside = menu.rect.contains(x, y);
            let hover = if inside { None } else { self.hit(x, y) };
            return self.set_hover(hover);
        }
        self.set_hover(self.hit(x, y));
        // Highlights inside these depend on the exact position.
        if matches!(self.hover, Some(Id::Film | Id::Panel | Id::Canvas | Id::Timeline)) {
            self.dirty = true;
        }
    }

    pub fn on_mouse_leave(&mut self) {
        self.mouse = None;
        self.set_hover(None);
        if self.video.is_some() {
            self.leave_controls();
        }
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32) {
        self.tip = None;
        self.dirty = true;
        let in_menu = self.menu.as_ref().is_some_and(|m| m.rect.contains(x, y));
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
        if !matches!(hit, Some(Id::Search | Id::SearchClear | Id::Path)) {
            self.stop_typing();
        }
        self.pressed = hit;
        self.effects.push(Effect::Capture(true));
        match hit {
            Some(Id::Canvas) if self.browsing => self.pressed_item = self.item_at(x, y),
            Some(Id::Search) => self.click_search(x),
            Some(Id::Path) => self.click_path(x),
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
                self.drag_timeline(y);
            }
            Some(Id::Seek) => {
                if let Some(v) = &mut self.video {
                    self.drag = Some(Drag::Seek { playing: v.is_playing() });
                    v.play(false);
                    self.seek_to(x);
                }
            }
            Some(Id::Volume) => {
                self.drag = Some(Drag::Volume);
                self.volume_to(x);
            }
            Some(Id::Canvas) => {
                if let Some(i) = self.text_line_at(x, y) {
                    self.copy_line(i);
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
                    let thumb = ui::film_thumb(bar, self.files.len(), self.film_scroll);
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
            Some(Id::Canvas) if self.browsing => {
                let pressed = self.pressed_item.take();
                match self.item_at(x, y).filter(|i| pressed == Some(*i)) {
                    Some(Item::Folder(i)) => {
                        let dir = self.gallery.folders()[i].clone();
                        // How far down it shows what is inside stays the same.
                        self.open_gallery(self.gallery.place.same_depth(dir));
                    }
                    Some(Item::Picture(i)) => self.open_from_gallery(i),
                    None => {}
                }
            }
            Some(Id::Canvas) if self.video.is_some() => self.act(Action::PlayPause),
            Some(Id::Film) => {
                if let Some(i) = self.film_index_at(x, y) {
                    let path = self.files[i].path.clone();
                    self.show(path);
                }
            }
            Some(Id::Panel) => {
                if let Some(i) = self.panel_line_at(x, y) {
                    self.copy_line(i);
                }
            }
            Some(id) => {
                if let Some(a) = self.button_action(id) {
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
        // The second press of a quick series on a button is an ordinary press.
        let on_canvas = self.layout.hit(x, y) == Some(Id::Canvas);
        if self.menu.is_some() || self.browsing || !on_canvas {
            return self.on_mouse_down(x, y);
        }
        if self.opened.is_some_and(|t| t.elapsed() < DOUBLE_CLICK) {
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
        if self.layout.settings.is_some_and(|area| area.contains(x, y)) {
            self.settings_scroll = (self.settings_scroll - ticks * 60.0).max(0.0);
            return self.relayout();
        }
        match self.layout.hit(x, y) {
            Some(Id::Film | Id::FilmBar | Id::FilmPrev | Id::FilmNext) => {
                self.scroll_film(self.film_target - ticks * 160.0);
            }
            Some(Id::Panel | Id::PanelClose | Id::PanelCopy) => {
                self.text_scroll = (self.text_scroll - ticks * 60.0).clamp(0.0, self.text_room());
            }
            Some(Id::Volume | Id::Mute) => self.act(Action::Louder(ticks * 0.05)),
            _ if self.browsing && ctrl => {
                self.zoom_gallery(self.look.size * GALLERY_ZOOM.powf(ticks), Some((x, y)));
            }
            _ if self.browsing => self.scroll_gallery(self.gallery.target - ticks * 150.0),
            _ if shift || ctrl != self.wheel_leafs => {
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
        let hit = self.layout.hit(x, y);
        let (before, after) = self.film_room();
        match hit {
            Some(Id::FilmPrev) if before < 1.0 => Some(Id::Film),
            Some(Id::FilmNext) if after < 1.0 => Some(Id::Film),
            _ => hit,
        }
    }

    pub fn film_room(&self) -> (f32, f32) {
        let film = self.layout.film;
        film.map_or((0.0, 0.0), |f| ui::film_room(f, self.files.len(), self.film_scroll))
    }

    fn scroll_film(&mut self, to: f32) {
        let Some(film) = self.layout.film else { return };
        self.film_target = ui::film_clamp(film, self.files.len(), to);
        // Also drops the requests for thumbnails that have gone past.
        self.load();
        self.dirty = true;
    }

    /// Moves the scroll bar's thumb; the strip follows without easing.
    fn drag_film(&mut self, left: f32) {
        let Some(bar) = self.layout.film_bar else { return };
        self.scroll_film(ui::film_scroll_at(bar, self.files.len(), left));
        self.film_scroll = self.film_target;
    }

    pub fn film_index_at(&self, x: f32, y: f32) -> Option<usize> {
        let film = self.layout.film?;
        ui::film_visible(film, self.files.len(), self.film_scroll)
            .find(|i| ui::film_cell(film, self.film_scroll, *i).contains(x, y))
    }

    // ---- Recognised text ----

    /// Position of a recognised line on the canvas.
    pub fn text_rect(&self, line: &ocr::Line) -> Option<Rect> {
        let r = self.view.image_rect(&self.stage()?);
        let a = line.at;
        Some(Rect::new(r.x + a.x * r.w, r.y + a.y * r.h, a.w * r.w, a.h * r.h).inset(-3.0))
    }

    pub fn text_line_at(&self, x: f32, y: f32) -> Option<usize> {
        let TextScan::Done(lines) = &self.text else { return None };
        lines.iter().position(|l| self.text_rect(l).is_some_and(|r| r.contains(x, y)))
    }

    /// Row of a recognised line in the side panel.
    pub fn panel_row(&self, index: usize) -> Rect {
        let p = self.layout.panel.unwrap_or_default();
        let y = p.y + 76.0 + index as f32 * 30.0 - self.text_scroll;
        Rect::new(p.x + 10.0, y, p.w - 20.0, 30.0)
    }

    pub fn panel_line_at(&self, x: f32, y: f32) -> Option<usize> {
        let TextScan::Done(lines) = &self.text else { return None };
        if self.panel != Some(Panel::Text) || y < self.layout.panel?.y + 76.0 {
            return None;
        }
        (0..lines.len()).find(|i| self.panel_row(*i).contains(x, y))
    }

    fn text_room(&self) -> f32 {
        match (&self.text, self.panel, self.layout.panel) {
            (TextScan::Done(lines), Some(Panel::Text), Some(p)) => {
                (lines.len() as f32 * 30.0 + 88.0 - p.h).max(0.0)
            }
            _ => 0.0,
        }
    }

    fn copy_line(&mut self, index: usize) {
        if let TextScan::Done(lines) = &self.text {
            let text = lines[index].text.clone();
            self.effects.push(Effect::CopyText(text, self.s.text_copied));
        }
    }

    #[cfg(test)]
    pub fn set_silent(&mut self) {
        self.muted = true;
    }

    /// Whether every visible thumbnail has arrived.
    #[cfg(test)]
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
            Id::Minimize => Action::Minimize,
            Id::Maximize => Action::Maximize,
            Id::Close => Action::Close,
            Id::Gallery => Action::Gallery,
            Id::Home => Action::Home,
            Id::Up => Action::Up,
            Id::Subfolders => Action::Subfolders,
            Id::SearchClear => Action::ClearSearch,
            Id::Wheel => Action::Wheel,
            Id::Shades => Action::Shades,
            Id::Rounded => Action::Rounded,
            Id::Bars(b) => Action::Bars(b),
            Id::TrayToggle => Action::TrayToggle,
            Id::Credit => Action::Credit,
            Id::Formats => Action::FormatMenu,
            Id::Sort => Action::SortMenu,
            Id::Group => Action::GroupMenu,
            Id::Look => Action::LookMenu,
            Id::Play => Action::PlayPause,
            Id::Mute => Action::Mute,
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
            Id::Backdrop(b) => Action::Backdrop(b),
            Id::FilmPrev => Action::FilmPage(-1.0),
            Id::FilmNext => Action::FilmPage(1.0),
            Id::Slider | Id::Canvas | Id::Film | Id::FilmBar | Id::GalleryBar | Id::Panel => {
                return None;
            }
            Id::Timeline
            | Id::Tray
            | Id::VideoBar
            | Id::Seek
            | Id::Volume
            | Id::Search
            | Id::Path => {
                return None;
            }
        })
    }

    pub fn act(&mut self, action: Action) {
        self.dirty = true;
        // First the commands that make sense without a picture.
        match action {
            Action::OpenFile => return self.effects.push(Effect::ShowOpenDialog),
            Action::Minimize => return self.effects.push(Effect::Minimize),
            Action::Maximize => return self.effects.push(Effect::ToggleMaximize),
            Action::Close => return self.effects.push(Effect::Close),
            Action::Escape => return self.escape(),
            Action::MoreMenu => return self.more_menu(),
            Action::Backdrop(b) => return self.effects.push(Effect::Backdrop(b)),
            Action::Settings => {
                self.panel = (self.panel != Some(Panel::Settings)).then_some(Panel::Settings);
                self.text = TextScan::None;
                self.settings_scroll = 0.0;
                return self.relayout();
            }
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
            Action::On(deed) => return self.act_on(deed),
            Action::Credit => return self.effects.push(Effect::OpenLink(ICONS_BY)),
            Action::ClosePanel => {
                self.panel = None;
                self.text = TextScan::None;
                return self.relayout();
            }
            Action::Home => return self.open_gallery(Place::Home),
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
            Action::Print | Action::Wallpaper | Action::Ocr if video => {}
            Action::Copy if video => self.effects.push(Effect::CopyPicture(path, None)),
            Action::PlayPause => {
                if let Some(v) = &mut self.video {
                    v.play(!v.is_playing());
                    self.show_controls();
                }
            }
            Action::Skip(d) => {
                if let Some(v) = &mut self.video {
                    v.seek(v.time() + f64::from(d));
                    self.show_controls();
                }
            }
            Action::Mute => self.set_volume(self.volume, !self.muted),
            Action::Louder(d) => self.set_volume(self.volume + d, false),
            Action::Gallery => self.open_gallery(self.its_gallery()),
            // Only the gallery knows these.
            Action::Up | Action::Row(_) | Action::Open => {}
            Action::SortMenu | Action::GroupMenu | Action::LookMenu | Action::FormatMenu => {}
            Action::SortBy(_) | Action::Descending(_) | Action::GroupBy(_) => {}
            Action::Subfolders | Action::Search | Action::ClearSearch => {}
            Action::EditPath | Action::Offer(_) => {}
            Action::River(_) | Action::Format(_) | Action::Kind { .. } => {}
            Action::Edit => self.effects.push(Effect::Edit(path)),
            Action::Print => self.effects.push(Effect::Print(path)),
            Action::Share => self.effects.push(Effect::Share(path)),
            Action::Reveal => self.effects.push(Effect::Reveal(path)),
            Action::Wallpaper => self.effects.push(Effect::Wallpaper(path)),
            Action::Properties => self.effects.push(Effect::Properties(path)),
            Action::Delete => self.delete(path),
            Action::ChooseApp => self.effects.push(Effect::OpenWithDialog(path)),
            Action::OpenWithMenu => self.effects.push(Effect::ListHandlers(path)),
            Action::OpenWith(i) => {
                if let Some(p) = self.programs.get(i) {
                    self.effects.push(Effect::OpenWith(p.open.clone(), path));
                }
            }
            Action::CopyPath => self.copy_path(&path),
            Action::Copy => {
                let turns = self.turns.get(&path).copied().unwrap_or(0);
                self.queue(Job::Copy(path, turns), true);
            }
            Action::CopyAllText => {
                if let TextScan::Done(lines) = &self.text
                    && !lines.is_empty()
                {
                    let all: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
                    let text = all.join("\r\n");
                    self.effects.push(Effect::CopyText(text, self.s.text_copied));
                }
            }
            Action::Rotate(n) => {
                *self.turns.entry(path).or_insert(0) += n;
                let turns = self.turns.values_mut();
                turns.for_each(|t| *t %= 4);
                self.text = TextScan::None;
                if self.panel == Some(Panel::Text) {
                    self.panel = None;
                }
                self.view.fit = true;
                self.relayout();
            }
            Action::Filmstrip => {
                self.filmstrip = !self.filmstrip;
                self.relayout();
                self.load_thumbs();
            }
            Action::Info => {
                self.panel = (self.panel != Some(Panel::Info)).then_some(Panel::Info);
                self.text = TextScan::None;
                self.relayout();
                self.load();
            }
            Action::FilmPage(n) => {
                if let Some(film) = self.layout.film {
                    // Keeps a little of what was visible, for orientation.
                    self.scroll_film(self.film_target + n * (film.w - 2.0 * ui::CELL_W));
                }
            }
            Action::Ocr if self.panel == Some(Panel::Text) => self.act(Action::ClosePanel),
            Action::Ocr => {
                self.panel = Some(Panel::Text);
                self.text = TextScan::Running;
                self.text_scroll = 0.0;
                let turns = self.turns.get(&path).copied().unwrap_or(0);
                self.queue(Job::Ocr(path, turns), true);
                self.relayout();
            }
            Action::Slideshow => {
                self.slideshow = !self.slideshow;
                if self.slideshow {
                    self.effects.push(Effect::SetTimer(Timer::Slide, SLIDE_TIME));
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
                if let Some(e) = i.checked_add_signed(d).and_then(|j| self.files.get(j)) {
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
            | Action::Home
            | Action::Crumb(_)
            | Action::Backdrop(_)
            | Action::Wheel
            | Action::Shades
            | Action::Rounded
            | Action::Bars(_)
            | Action::Credit
            | Action::On(_)
            | Action::ClosePanel
            | Action::Escape => unreachable!("handled above"),
        }
    }

    fn escape(&mut self) {
        if self.menu.take().is_some() {
        } else if self.fullscreen {
            self.slideshow = false;
            self.effects.push(Effect::ToggleFullscreen);
        } else if self.panel.is_some() {
            self.act(Action::ClosePanel);
        } else if self.browsing {
            self.back_to_picture();
        } else if !self.view.fit {
            self.act(Action::Fit);
        }
    }

    /// The current file has left the folder: show the one that took its place.
    pub fn on_deleted(&mut self, path: &Path) {
        self.gallery.remove(path);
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
        self.pictures.remove(path);
        self.thumbs.remove(path);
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

    /// The right button of the mouse: a menu for the thumbnail there, in the
    /// gallery or the filmstrip.
    pub fn on_right_click(&mut self, x: f32, y: f32) {
        self.menu = None;
        self.tip = None;
        self.dirty = true;
        let (owner, file) = match self.hit(x, y) {
            Some(Id::Film) => (Id::Film, self.film_index_at(x, y).map(|i| &self.files[i])),
            Some(Id::Canvas) if self.browsing => {
                let at = self.gallery.picture_at(x, y);
                (Id::Canvas, at.map(|i| &self.gallery.files()[i]))
            }
            _ => return,
        };
        let Some(path) = file.map(|e| e.path.clone()) else { return };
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
        let items = vec![
            item('\u{E8E5}'.into(), s.open, Deed::Open, false),
            item('\u{E838}'.into(), s.reveal, Deed::Reveal, false),
            item('\u{E8C8}'.into(), s.copy, Deed::Copy, true),
            item('\u{E71B}'.into(), s.copy_path, Deed::CopyPath, false),
            item('\u{E7C3}'.into(), s.properties, Deed::Properties, false),
            item(Symbol::Delete.into(), s.delete, Deed::Delete, true),
        ];
        let Some((w, all)) = self.menu_size(&items) else { return };
        let height = all.min(self.height() - 16.0);
        // Beside the pointer, on the side where there is room.
        let left = if x + w > self.width() - 8.0 { x - w } else { x };
        let top = if y + height > self.height() - 8.0 { y - height } else { y };
        let rect = Rect::new(left.max(8.0), top.max(8.0), w, height);
        self.menu = Some(Menu { owner, rect, items, selected: None, height: all, scroll: 0.0 });
    }

    /// Something from that menu.
    fn act_on(&mut self, deed: Deed) {
        let Some(path) = self.target.take() else { return };
        match deed {
            Deed::Open if self.browsing => {
                if let Some(i) = self.gallery.files().iter().position(|e| e.path == path) {
                    self.open_from_gallery(i);
                }
            }
            Deed::Open => self.show(path),
            Deed::Reveal => self.effects.push(Effect::Reveal(path)),
            Deed::Copy if folder::is_video(&path) => {
                self.effects.push(Effect::CopyPicture(path, None));
            }
            Deed::Copy => {
                let turns = self.turns.get(&path).copied().unwrap_or(0);
                self.queue(Job::Copy(path, turns), true);
            }
            Deed::CopyPath => self.copy_path(&path),
            Deed::Properties => self.effects.push(Effect::Properties(path)),
            Deed::Delete => self.delete(path),
        }
    }

    fn copy_path(&mut self, path: &Path) {
        let text = format!("\"{}\"", path.display());
        self.effects.push(Effect::CopyText(text, self.s.path_copied));
    }

    fn delete(&mut self, path: PathBuf) {
        // Lets go of the file.
        self.video = self.video.take().filter(|v| v.path != path);
        self.prepared.retain(|p| p.path != path);
        self.preparing.remove(&path);
        self.effects.push(Effect::Recycle(path));
    }

    /// The thumbnail in the filmstrip whose menu is open.
    pub fn film_target(&self) -> Option<usize> {
        self.menu.as_ref().filter(|m| m.owner == Id::Film)?;
        let target = self.target.as_ref()?;
        self.files.iter().position(|e| e.path == *target)
    }

    // ---- Menus ----

    /// Width of a menu, and height of all its items together.
    fn menu_size(&self, items: &[MenuItem]) -> Option<(f32, f32)> {
        let gfx = self.gfx.as_ref()?;
        let width = items
            .iter()
            .map(|i| {
                let keys = if i.keys.is_empty() { 0.0 } else { 28.0 };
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
        Some((width.clamp(120.0, self.width() - 16.0), all))
    }

    fn open_menu(&mut self, owner: Id, items: Vec<MenuItem>) {
        let l = &self.layout;
        let (Some(anchor), Some(plate)) = (l.rect(owner), l.plate(owner)) else { return };
        let Some((width, all)) = self.menu_size(&items) else { return };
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
        self.tip = None;
        let rect = Rect::new(x, y, w, height);
        self.menu = Some(Menu { owner, rect, items, selected: None, height: all, scroll: 0.0 });
        self.dirty = true;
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
            vec![item('\u{E8E5}'.into(), s.open_file, "Ctrl+O", Action::OpenFile, false)];
        if self.current.is_some() && !self.browsing {
            // Whatever has no button at the moment.
            let mut first = true;
            for (id, icon, label, keys, action) in [
                (Id::OpenWith, Symbol::OpenWith, s.open_with, "", Action::OpenWithMenu),
                (Id::Rotate, Symbol::Rotate, s.rotate, "R", Action::Rotate(1)),
                (Id::Print, Symbol::Print, s.print, "Ctrl+P", Action::Print),
                (Id::Share, Symbol::Share, s.share, "", Action::Share),
                (Id::Info, Symbol::Info, s.info, "I", Action::Info),
                (Id::Ocr, Symbol::ScanText, s.ocr, "O", Action::Ocr),
                (Id::Filmstrip, Symbol::Filmstrip, s.filmstrip, "T", Action::Filmstrip),
                (Id::Slideshow, Symbol::Slideshow, s.slideshow, "F5", Action::Slideshow),
            ] {
                let useless = self.is_video() && matches!(id, Id::Print | Id::Ocr);
                if self.layout.rect(id).is_none() && !useless {
                    items.push(item(icon.into(), label, keys, action, first));
                    first = false;
                }
            }
            items.extend([
                item('\u{E8C8}'.into(), s.copy, "Ctrl+C", Action::Copy, true),
                item('\u{E71B}'.into(), s.copy_path, "Ctrl+Shift+C", Action::CopyPath, false),
                item('\u{E838}'.into(), s.reveal, "Ctrl+E", Action::Reveal, false),
                item('\u{E7C3}'.into(), s.properties, "Alt+Enter", Action::Properties, false),
            ]);
            if !self.is_video() {
                items.push(item(
                    '\u{E771}'.into(),
                    s.wallpaper,
                    "Ctrl+B",
                    Action::Wallpaper,
                    false,
                ));
            }
        }
        items.push(item('\u{E713}'.into(), s.settings, "Ctrl+,", Action::Settings, true));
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
        let button = self.layout.rect(Id::OpenWith).map_or(Id::More, |_| Id::OpenWith);
        self.open_menu(button, items);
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
        for (n, (ext, count)) in formats.iter().enumerate() {
            let label = if ext.is_empty() { "—".to_owned() } else { ext.to_uppercase() };
            let item = MenuItem::choice(&label, Action::Format(n), self.how.shows(ext));
            items.push(MenuItem { keys: count.to_string(), line_above: n == 0, ..item });
        }
        if kinds > 0 {
            self.open_menu(Id::Formats, items);
        }
    }

    /// Does what a menu item says. Some menus stay for the next choice.
    fn choose(&mut self, menu: Menu, index: usize) {
        let action = menu.items[index].action;
        self.act(action);
        if !matches!(action, Action::Format(_) | Action::Kind { .. } | Action::ZoomStep(_)) {
            return;
        }
        self.act(match menu.owner {
            Id::Formats => Action::FormatMenu,
            _ => Action::LookMenu,
        });
        if let Some(m) = &mut self.menu {
            m.selected = Some(index);
            m.scroll_to(menu.scroll);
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
            self.menu = self.menu.take().filter(|m| m.selected.is_some());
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
            Id::Formats => (s.formats, ""),
            Id::Sort => (s.sort, ""),
            Id::Group => (s.group, ""),
            Id::Look => (s.view, ""),
            Id::Play if self.video.as_ref().is_some_and(|v| v.is_playing()) => (s.pause, "Space"),
            Id::Play => (s.play, "Space"),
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
            Id::PanelCopy if self.panel == Some(Panel::Text) => (s.copy, ""),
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

    pub fn set_theme(&mut self) {
        let dark = shell::dark_mode();
        self.theme = Theme { dark, accent: shell::accent(dark), ..self.theme };
        self.dirty = true;
    }
}

fn is_slider(item: &MenuItem) -> bool {
    item.action == Action::ZoomSlider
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
