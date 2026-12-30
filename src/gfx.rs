//! Direct2D on a DirectComposition swap chain.
//!
//! The swap chain has an alpha channel: wherever nothing is drawn, the Mica
//! backdrop that DWM paints behind the window shows through.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::Arc;

use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{BOOL, HSTRING, IUnknown, Interface, PCWSTR, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

use crate::decode::Pixels;
use crate::drawing::{self, Stroke};
use crate::icons::Pack;
use crate::settings::FACES;
use crate::ui::Rect;

pub type Color = D2D1_COLOR_F;

pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color { r, g, b, a }
}

pub fn rect_f(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

fn rounded(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: rect_f(r), radiusX: radius, radiusY: radius }
}

/// Icons there are pictures for, see [`Pack`]. Without them, and for all others,
/// the font of Windows has the icon. In the order of build.rs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Symbol {
    Edit,
    Rotate,
    Delete,
    Share,
    Previous,
    Next,
    Home,
    More,
    MoreVertical,
    ZoomIn,
    ZoomOut,
    Sound,
    SoundLess,
    SoundLeast,
    Muted,
    OpenWith,
    Close,
    Fullscreen,
    LeaveFullscreen,
    Play,
    ScanText,
    Info,
    Slideshow,
    Filmstrip,
    Print,
    Up,
    SubfoldersOff,
    SubfoldersOne,
    SubfoldersAll,
    Filter,
    Search,
    Grid,
    Group,
    Sort,
    Open,
    Reveal,
    Copy,
    Link,
    Desktop,
    Folder,
    FolderPictures,
    FolderVideos,
    FolderDownloads,
    FolderDocuments,
    FolderMusic,
    FolderUser,
    FolderCloud,
    Drive,
    Usb,
    Done,
    Plus,
    Pause,
    Settings,
    SaveAs,
    Resize,
    Wallpaper,
    VisualSearch,
    DoubleUp,
    Cast,
    Bug,
    Taken,
    Modified,
    Camera,
    Dimensions,
    Google,
    Fit,
    Broken,
    Save,
    Draw,
    Brush,
    Marker,
    Eraser,
    Laser,
    Thickness,
    Palette,
    RepeatAll,
    RepeatOne,
    Crop,
    Light,
    Color,
    Looks,
    Behind,
    Hide,
    Undo,
    Redo,
    Flip,
    Aspect,
    Reset,
    Auto,
    Compare,
    History,
    Face,
    Blocks,
    Blur,
    Black,
    Sparkles,
    Photos,
    Similar,
    Letters,
    Checked,
    People,
    Map,
}

impl Symbol {
    pub const COUNT: usize = Self::Map as usize + 1;

    fn in_font(self) -> char {
        match self {
            Self::Edit => '\u{E70F}',
            Self::Rotate => '\u{E7AD}',
            Self::Delete => '\u{E74D}',
            Self::Share => '\u{E72D}',
            Self::Previous => '\u{E76B}',
            Self::Next => '\u{E76C}',
            Self::Home => '\u{E80F}',
            Self::More | Self::MoreVertical => '\u{E712}',
            Self::ZoomIn => '\u{E8A3}',
            Self::ZoomOut => '\u{E71F}',
            Self::Sound => '\u{E767}',
            Self::SoundLess => '\u{E994}',
            Self::SoundLeast => '\u{E993}',
            Self::Muted => '\u{E74F}',
            Self::OpenWith => '\u{E7AC}',
            Self::Close => '\u{E711}',
            Self::Fullscreen => '\u{E740}',
            Self::LeaveFullscreen => '\u{E73F}',
            Self::Play => '\u{E768}',
            Self::ScanText => '\u{E8FE}',
            Self::Info => '\u{E946}',
            Self::Slideshow => '\u{E786}',
            Self::Filmstrip => '\u{E8B9}',
            Self::Print => '\u{E749}',
            Self::Up => '\u{E74A}',
            Self::SubfoldersOff => '\u{E739}',
            Self::SubfoldersOne => '\u{E73A}',
            Self::SubfoldersAll => '\u{E9D5}',
            Self::Filter => '\u{E71C}',
            Self::Search => '\u{E721}',
            Self::Grid => '\u{E80A}',
            Self::Group => '\u{F168}',
            Self::Sort => '\u{E8CB}',
            Self::Open => '\u{E8E5}',
            Self::Reveal => '\u{E838}',
            Self::Copy => '\u{E8C8}',
            Self::Link => '\u{E71B}',
            Self::Desktop => '\u{E7F4}',
            Self::Folder => '\u{E8B7}',
            Self::FolderPictures => '\u{E8B9}',
            Self::FolderVideos => '\u{E714}',
            Self::FolderDownloads => '\u{E896}',
            Self::FolderDocuments => '\u{E8A5}',
            Self::FolderMusic => '\u{E8D6}',
            Self::FolderUser => '\u{E77B}',
            Self::FolderCloud => '\u{E753}',
            Self::Drive => '\u{EDA2}',
            Self::Usb => '\u{E88E}',
            Self::Done => '\u{E73E}',
            Self::Plus => '\u{E710}',
            Self::Pause => '\u{E769}',
            Self::Settings => '\u{E713}',
            Self::SaveAs => '\u{E792}',
            Self::Resize => '\u{E744}',
            Self::Wallpaper => '\u{E771}',
            Self::VisualSearch => '\u{E721}',
            Self::DoubleUp => '\u{E70E}',
            Self::Cast => '\u{EC15}',
            Self::Bug => '\u{EBE8}',
            Self::Taken | Self::Modified => '\u{E787}',
            Self::Camera => '\u{E722}',
            Self::Dimensions => '\u{E799}',
            Self::Google => '\u{E774}',
            Self::Fit => '\u{E9A6}',
            Self::Broken => '\u{E7BA}',
            Self::Save => '\u{E74E}',
            Self::Draw => '\u{EC87}',
            Self::Brush => '\u{E70F}',
            Self::Marker => '\u{E7E6}',
            Self::Eraser => '\u{E75C}',
            Self::Laser => '\u{E945}',
            Self::Thickness => '\u{EDA8}',
            Self::Palette => '\u{E790}',
            Self::RepeatAll => '\u{E8EE}',
            Self::RepeatOne => '\u{E8ED}',
            Self::Crop => '\u{E7A8}',
            Self::Light => '\u{E706}',
            Self::Color => '\u{E790}',
            Self::Looks => '\u{E81E}',
            Self::Behind => '\u{E77B}',
            Self::Hide => '\u{ED1A}',
            Self::Undo => '\u{E7A7}',
            Self::Redo => '\u{E7A6}',
            Self::Flip => '\u{E8AB}',
            Self::Aspect => '\u{E799}',
            Self::Reset => '\u{E72C}',
            Self::Auto => '\u{E945}',
            Self::Compare => '\u{E89A}',
            Self::History => '\u{E90D}',
            Self::Face => '\u{E76E}',
            Self::Blocks => '\u{E80A}',
            Self::Blur => '\u{EB42}',
            Self::Black => '\u{E73B}',
            Self::Sparkles => '\u{E945}',
            Self::Photos => '\u{E8B9}',
            Self::Similar => '\u{E8C8}',
            Self::Letters => '\u{E8D2}',
            Self::People => '\u{E716}',
            Self::Map => '\u{E707}',
            Self::Checked => '\u{E73A}',
        }
    }
}

/// What a button or an entry of a menu shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Font(char),
    Drawn(Symbol),
    Letter(&'static str),
}

impl From<char> for Icon {
    fn from(c: char) -> Self {
        Self::Font(c)
    }
}

impl From<Symbol> for Icon {
    fn from(s: Symbol) -> Self {
        Self::Drawn(s)
    }
}

/// Where drawing happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The graphics card. Drivers can take 300 ms to get ready.
    Hardware,
    /// Windows' software rasteriser: ready in about a millisecond, and quick
    /// enough to draw the first frames while the driver is still loading.
    Software,
}

pub fn create_device(kind: Kind) -> Result<ID3D11Device> {
    let driver = match kind {
        Kind::Hardware => D3D_DRIVER_TYPE_HARDWARE,
        Kind::Software => D3D_DRIVER_TYPE_WARP,
    };
    let create = |flags| {
        let mut device = None;
        // SAFETY: the out pointer is valid; no software module is passed.
        unsafe {
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                driver,
                HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
        }
        device.ok_or_else(|| windows::core::Error::from(DXGI_ERROR_UNSUPPORTED))
    };
    let plain = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    if kind == Kind::Software {
        return create(plain);
    }
    let device = create(plain | D3D11_CREATE_DEVICE_VIDEO_SUPPORT).or_else(|_| create(plain))?;
    // Videos are decoded with it on threads of Media Foundation.
    // SAFETY: plain COM call on a live object.
    unsafe {
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
    }
    Ok(device)
}

/// Connects a renderer's output to the window. Independent of any graphics
/// device, so that renderers can be exchanged without a visible gap.
pub struct Composition {
    device: IDCompositionDesktopDevice,
    visual: IDCompositionVisual2,
    /// Kept alive: the window shows the visual only as long as this exists.
    _target: IDCompositionTarget,
}

impl Composition {
    pub fn new(hwnd: HWND) -> Result<Self> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let device: IDCompositionDesktopDevice = DCompositionCreateDevice2(None::<&IUnknown>)?;
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let visual = device.CreateVisual()?;
            target.SetRoot(&visual)?;
            Ok(Self { device, visual, _target: target })
        }
    }

    /// Shows what `g` has presented last and will present from now on.
    pub fn show(&self, g: &Gfx) -> Result<()> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            self.visual.SetContent(&g.swap)?;
            self.device.Commit()
        }
    }
}

/// A picture in graphics memory.
pub struct Texture {
    pub bitmap: ID2D1Bitmap1,
    /// Its pixels and profile, kept while drawing in software: the graphics
    /// card will need them in a moment.
    source: Option<(Pixels, Option<Vec<u8>>)>,
}

impl Texture {
    pub fn size(&self) -> (f32, f32) {
        // SAFETY: plain COM call on a live object.
        let s = unsafe { self.bitmap.GetSize() };
        (s.width, s.height)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Font {
    Body,
    Strong,
    Caption,
    /// Like `Caption`, for numbers and abbreviations: centred by the height of
    /// capitals instead of small letters.
    Digits,
    /// Like `Digits`, a little larger.
    Note,
    Title,
    /// Above a group of pictures.
    Section,
    /// The same above what was found.
    Found,
    Headline,
    /// The name of the program, whatever font everything else is in.
    Logo,
    Icon,
    IconCaption,
    IconHuge,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Fonts {
    factory: IDWriteFactory,
    windows_11: bool,
    /// How large texts are, and what that comes to.
    scale: Cell<f32>,
    /// Which of `FACES` they are written in.
    face: Cell<u8>,
    formats: RefCell<Formats>,
    /// To show what others look like: which one, how large, and whether strong.
    samples: RefCell<HashMap<(u8, u8, bool), IDWriteTextFormat>>,
}

type Formats = Vec<(Font, IDWriteTextFormat)>;

impl Fonts {
    pub fn new(windows_11: bool) -> Result<Self> {
        // SAFETY: plain COM call.
        let factory: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let formats = RefCell::new(Self::formats(&factory, windows_11, 1.0, 0)?);
        let (scale, face, samples) = (Cell::new(1.0), Cell::new(0), RefCell::default());
        Ok(Self { factory, windows_11, scale, face, formats, samples })
    }

    /// Whether Windows has this one of `FACES`.
    fn has(&self, face: u8) -> bool {
        let name = HSTRING::from(FACES[usize::from(face)]);
        let (mut all, mut index, mut there) = (None, 0, BOOL(0));
        // SAFETY: plain COM calls; everything that is written to outlives them.
        unsafe {
            let _ = self.factory.GetSystemFontCollection(&mut all, false);
            let Some(all) = all else { return face == 0 };
            let found = all.FindFamilyName(&name, &mut index, &mut there);
            found.is_ok() && there.as_bool()
        }
    }

    fn set_face(&self, face: u8) {
        if self.face.get() != face
            && let Ok(formats) =
                Self::formats(&self.factory, self.windows_11, self.scale.get(), face)
        {
            *self.formats.borrow_mut() = formats;
            self.face.set(face);
        }
    }

    fn sample(&self, face: u8, size: u8, strong: bool) -> Option<IDWriteTextFormat> {
        let key = (face, size, strong);
        if let Some(f) = self.samples.borrow().get(&key) {
            return Some(f.clone());
        }
        let made = Self::formats(&self.factory, self.windows_11, f32::from(size) / 14.0, face);
        let wanted = if strong { Font::Strong } else { Font::Body };
        let (_, f) = made.ok()?.into_iter().find(|(font, _)| *font == wanted)?;
        self.samples.borrow_mut().insert(key, f.clone());
        Some(f)
    }

    /// Makes texts larger or smaller, but not the icons.
    fn set_scale(&self, scale: f32) {
        if self.scale.get() != scale
            && let Ok(formats) =
                Self::formats(&self.factory, self.windows_11, scale, self.face.get())
        {
            *self.formats.borrow_mut() = formats;
            self.scale.set(scale);
        }
    }

    fn formats(
        factory: &IDWriteFactory,
        windows_11: bool,
        scale: f32,
        face: u8,
    ) -> Result<Formats> {
        let (text, icons) = if windows_11 {
            (w!("Segoe UI Variable Text"), w!("Segoe Fluent Icons"))
        } else {
            (w!("Segoe UI"), w!("Segoe MDL2 Assets"))
        };
        let name = HSTRING::from(FACES[usize::from(face)]);
        let text = if face == 0 { text } else { PCWSTR(name.as_ptr()) };
        let normal = DWRITE_FONT_WEIGHT_NORMAL;
        let strong = DWRITE_FONT_WEIGHT_SEMI_BOLD;
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let make = |family: PCWSTR, weight, size| -> Result<IDWriteTextFormat> {
                let f = factory.CreateTextFormat(
                    family,
                    None::<&IDWriteFontCollection>,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let dots = factory.CreateEllipsisTrimmingSign(&f)?;
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                f.SetTrimming(&trim, &dots)?;
                Ok(f)
            };
            // By default the line box is centred, which leaves the letters below
            // the middle and below any icon next to them. Here the middle of the
            // letters is centred: half the height of an "x", or of a capital.
            let label = |weight, size: f32, middle: f32| {
                let size = size * scale;
                let f = make(text, weight, size)?;
                let line = size * 1.36;
                let baseline = line / 2.0 + size * middle;
                f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, baseline)?;
                Ok::<_, windows::core::Error>(f)
            };
            let (small, capital) = (0.25, 0.35);
            let display = if windows_11 { w!("Segoe UI Variable Display") } else { text };
            let logo = make(display, DWRITE_FONT_WEIGHT_BOLD, 74.0)?;
            logo.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, 100.0, 50.0 + 74.0 * capital)?;
            Ok(vec![
                (Font::Body, label(normal, 14.0, small)?),
                (Font::Strong, label(strong, 14.0, small)?),
                (Font::Caption, label(normal, 12.0, small)?),
                (Font::Digits, label(normal, 12.0, capital)?),
                (Font::Title, label(strong, 18.0, small)?),
                (Font::Note, label(normal, 13.5, capital)?),
                (Font::Section, label(strong, 15.5, small)?),
                (Font::Found, label(strong, 19.0, small)?),
                (Font::Headline, label(strong, 30.0, small)?),
                (Font::Logo, logo),
                (Font::Icon, make(icons, normal, 16.0)?),
                (Font::IconCaption, make(icons, normal, 10.0)?),
                (Font::IconHuge, make(icons, normal, 44.0)?),
            ])
        }
    }

    fn get(&self, font: Font) -> IDWriteTextFormat {
        let formats = self.formats.borrow();
        formats.iter().find(|(f, _)| *f == font).expect("every font is created").1.clone()
    }
}

pub struct Gfx {
    pub ctx: ID2D1DeviceContext,
    d2d: ID2D1Factory1,
    swap: IDXGISwapChain1,
    brush: ID2D1SolidColorBrush,
    /// Lines with round ends and corners.
    round: ID2D1StrokeStyle,
    fonts: Rc<Fonts>,
    pub kind: Kind,
    pub device: ID3D11Device,
    /// Scratch space for text, to avoid an allocation per label.
    text: RefCell<Vec<u16>>,
    /// Everything that is written, and where, while somebody wants to know it.
    words: RefCell<Option<Vec<(String, Rect)>>>,
    /// The lines of a drawing, which only change when somebody draws.
    traces: RefCell<HashMap<usize, (Arc<Stroke>, ID2D1PathGeometry)>>,
    /// The icons, unless those of the font are to be used.
    pack: RefCell<Option<Rc<Pack>>>,
    /// Those used so far, in white or black.
    symbols: RefCell<HashMap<(Symbol, [u8; 3]), ID2D1Bitmap1>>,
    size: (u32, u32),
}

impl Gfx {
    pub fn new(kind: Kind, d3d: &ID3D11Device, fonts: Rc<Fonts>) -> Result<Self> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let dxgi: IDXGIDevice1 = d3d.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let ctx =
                d2d.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            // ClearType needs an opaque background; ours is translucent.
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = ctx.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 1.0), None)?;

            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;

            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 8,
                Height: 8,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(d3d, &desc, None::<&IDXGIOutput>)?;
            Ok(Self {
                ctx,
                d2d,
                swap,
                brush,
                round: round.into(),
                fonts,
                kind,
                device: d3d.clone(),
                text: RefCell::default(),
                traces: RefCell::default(),
                words: RefCell::default(),
                pack: RefCell::default(),
                symbols: RefCell::default(),
                size: (0, 0),
            })
        }
    }

    /// Prepares the back buffer and starts a frame.
    pub fn begin(&mut self, size: (u32, u32), dpi: f32) -> Result<()> {
        // SAFETY: no target is set in between frames, so nothing holds on to
        // the buffers while they are resized.
        unsafe {
            if self.size != size {
                self.size = (0, 0);
                let (w, h) = (size.0.max(1), size.1.max(1));
                self.swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                self.size = size;
            }
            let surface: IDXGISurface = self.swap.GetBuffer(0)?;
            let options = D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let props = bitmap_props(options, dpi);
            let target = self.ctx.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.ctx.SetTarget(&target);
            self.ctx.SetDpi(dpi, dpi);
            self.ctx.BeginDraw();
        }
        Ok(())
    }

    /// Finishes the frame. An error means the device was lost.
    pub fn end(&self, wait: bool) -> Result<()> {
        // SAFETY: matches `begin`.
        unsafe {
            let drawn = self.ctx.EndDraw(None, None);
            self.ctx.SetTarget(None::<&ID2D1Image>);
            drawn?;
            self.swap.Present(u32::from(wait), DXGI_PRESENT(0)).ok()
        }
    }

    /// Ends a frame that nobody is to see: the next one takes its place.
    pub fn discard(&self) {
        // SAFETY: matches `begin`.
        unsafe {
            let _ = self.ctx.EndDraw(None, None);
            self.ctx.SetTarget(None::<&ID2D1Image>);
        }
    }

    // The drawing methods below may only be called between `begin` and `end`.

    pub fn clear(&self, c: Color) {
        // SAFETY: plain COM call on a live object.
        unsafe { self.ctx.Clear(Some(&c)) }
    }

    fn paint(&self, c: Color) -> &ID2D1SolidColorBrush {
        // SAFETY: plain COM call on a live object.
        unsafe { self.brush.SetColor(&c) };
        &self.brush
    }

    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        let b = self.paint(c);
        // SAFETY: plain COM calls on live objects.
        unsafe {
            if radius > 0.0 {
                self.ctx.FillRoundedRectangle(&rounded(r, radius), b);
            } else {
                self.ctx.FillRectangle(&rect_f(r), b);
            }
        }
    }

    /// A border inside `r`.
    pub fn stroke(&self, r: Rect, radius: f32, width: f32, c: Color) {
        let shape = rounded(r.inset(width / 2.0), (radius - width / 2.0).max(0.0));
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let none = None::<&ID2D1StrokeStyle>;
            self.ctx.DrawRoundedRectangle(&shape, self.paint(c), width, none);
        }
    }

    pub fn circle(&self, (x, y): (f32, f32), r: f32, c: Color) {
        let e = D2D1_ELLIPSE { point: Vector2 { x, y }, radiusX: r, radiusY: r };
        // SAFETY: plain COM calls on live objects.
        unsafe { self.ctx.FillEllipse(&e, self.paint(c)) }
    }

    pub fn ring(&self, (x, y): (f32, f32), r: f32, width: f32, c: Color) {
        let e = D2D1_ELLIPSE { point: Vector2 { x, y }, radiusX: r, radiusY: r };
        // SAFETY: plain COM calls on live objects.
        unsafe { self.ctx.DrawEllipse(&e, self.paint(c), width, None::<&ID2D1StrokeStyle>) }
    }

    /// Connected lines with soft ends and corners.
    pub fn lines(&self, points: &[(f32, f32)], width: f32, c: Color) {
        self.connected(points, width, c, Some(&self.round));
    }

    fn connected(
        &self,
        points: &[(f32, f32)],
        width: f32,
        c: Color,
        style: Option<&ID2D1StrokeStyle>,
    ) {
        let at = |(x, y): (f32, f32)| Vector2 { x, y };
        let draw = || -> Result<()> {
            // SAFETY: plain COM calls on live objects.
            unsafe {
                let path = self.d2d.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(at(points[0]), D2D1_FIGURE_BEGIN_HOLLOW);
                for p in &points[1..] {
                    sink.AddLine(at(*p));
                }
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                sink.Close()?;
                self.ctx.DrawGeometry(&path, self.paint(c), width, style);
            }
            Ok(())
        };
        // Only fails when memory or the device is gone; `end` reports that.
        let _ = draw();
    }

    /// Connected lines that end where they end, to go on with something else.
    pub fn arc(&self, points: &[(f32, f32)], width: f32, c: Color) {
        self.connected(points, width, c, None);
    }

    /// A shape with four round corners: its edge this wide, or all of it.
    pub fn corners(&self, p: &[(f32, f32); 4], radius: f32, width: Option<f32>, c: Color) {
        // A point on the way from one corner to another.
        let on = |a: (f32, f32), b: (f32, f32)| {
            let k = (radius / (b.0 - a.0).hypot(b.1 - a.1).max(1.0)).min(0.5);
            Vector2 { x: a.0 + (b.0 - a.0) * k, y: a.1 + (b.1 - a.1) * k }
        };
        let draw = || -> Result<()> {
            // SAFETY: plain COM calls on live objects.
            unsafe {
                let path = self.d2d.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(on(p[0], p[1]), D2D1_FIGURE_BEGIN_FILLED);
                for i in 1..=4 {
                    let (before, here, next) = (p[i - 1], p[i % 4], p[(i + 1) % 4]);
                    sink.AddLine(on(here, before));
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: Vector2 { x: here.0, y: here.1 },
                        point2: on(here, next),
                    });
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                match width {
                    Some(w) => self.ctx.DrawGeometry(&path, self.paint(c), w, None),
                    None => self.ctx.FillGeometry(&path, self.paint(c), None),
                }
            }
            Ok(())
        };
        // Only fails when memory or the device is gone; `end` reports that.
        let _ = draw();
    }

    /// Lines of a drawing, in the units of the current transformation.
    pub fn strokes(&self, all: &[Arc<Stroke>], current: Option<&Stroke>) {
        let mut made = self.traces.borrow_mut();
        // Nobody else has these any more.
        made.retain(|_, (s, _)| Arc::strong_count(s) > 1);
        for s in all {
            let path = match made.get(&(Arc::as_ptr(s) as usize)) {
                Some((_, path)) => path.clone(),
                None => {
                    let Ok(path) = drawing::trace(&self.d2d, &s.points) else { continue };
                    made.insert(Arc::as_ptr(s) as usize, (s.clone(), path.clone()));
                    path
                }
            };
            self.trace(&path, s);
        }
        if let Some(s) = current
            && let Ok(path) = drawing::trace(&self.d2d, &s.points)
        {
            self.trace(&path, s);
        }
    }

    fn trace(&self, path: &ID2D1PathGeometry, s: &Stroke) {
        let [red, green, blue, a] = s.color;
        let brush = self.paint(rgba(red, green, blue, a));
        // SAFETY: plain COM call on live objects.
        unsafe { self.ctx.DrawGeometry(path, brush, s.width, &self.round) }
    }

    /// Colour `c` that fades out smoothly.
    fn falloff(&self, c: Color) -> Result<ID2D1GradientStopCollection> {
        const STEPS: usize = 8;
        let stops: [D2D1_GRADIENT_STOP; STEPS + 1] = std::array::from_fn(|i| {
            let t = i as f32 / STEPS as f32;
            let color = Color { a: c.a * (1.0 - t) * (1.0 - t), ..c };
            D2D1_GRADIENT_STOP { position: t, color }
        });
        let target: &ID2D1RenderTarget = &self.ctx;
        // SAFETY: plain COM call on a live object.
        unsafe {
            target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        }
    }

    /// A soft shadow of `r` that reaches `spread` beyond it on every side.
    pub fn shadow(&self, r: Rect, spread: f32, c: Color) {
        let Ok(stops) = self.falloff(c) else { return };
        let (x0, x1) = (r.x - spread, r.right() + spread);
        let (y0, y1) = (r.y - spread, r.bottom() + spread);
        let at = |x: f32, y: f32| Vector2 { x, y };
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let line = self.ctx.CreateLinearGradientBrush(&Default::default(), None, &stops);
            let arc = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                radiusX: spread,
                radiusY: spread,
                ..Default::default()
            };
            let arc = self.ctx.CreateRadialGradientBrush(&arc, None, &stops);
            let (Ok(line), Ok(arc)) = (line, arc) else { return };
            // Smoothed edges would show as lines where the nine parts meet.
            self.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            self.fill(r, 0.0, c);
            for (part, from, to) in [
                (Rect::new(r.x, y0, r.w, spread), at(0.0, r.y), at(0.0, y0)),
                (Rect::new(r.x, r.bottom(), r.w, spread), at(0.0, r.bottom()), at(0.0, y1)),
                (Rect::new(x0, r.y, spread, r.h), at(r.x, 0.0), at(x0, 0.0)),
                (Rect::new(r.right(), r.y, spread, r.h), at(r.right(), 0.0), at(x1, 0.0)),
            ] {
                line.SetStartPoint(from);
                line.SetEndPoint(to);
                self.ctx.FillRectangle(&rect_f(part), &line);
            }
            for (x, y, corner) in [
                (x0, y0, at(r.x, r.y)),
                (r.right(), y0, at(r.right(), r.y)),
                (x0, r.bottom(), at(r.x, r.bottom())),
                (r.right(), r.bottom(), at(r.right(), r.bottom())),
            ] {
                arc.SetCenter(corner);
                self.ctx.FillRectangle(&rect_f(Rect::new(x, y, spread, spread)), &arc);
            }
            self.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    /// One soft shadow or glow behind many rectangles, as if they were a single
    /// shape: it follows their outline and is even where they are close
    /// together. Between different shades it changes softly. Reaches
    /// `SOFT_REACH` beyond them.
    pub fn soft_shades(&self, rects: &[(Rect, Shade)]) {
        let Some((area, mask)) = soft_mask(rects) else { return };
        let Ok(bitmap) = self.bitmap(&mask, None).and_then(|b| b.cast::<ID2D1Bitmap>()) else {
            return;
        };
        // SAFETY: plain COM call on live objects.
        unsafe {
            let mode = D2D1_INTERPOLATION_MODE_LINEAR;
            self.ctx.DrawBitmap(&bitmap, Some(&rect_f(area)), 1.0, mode, None, None);
        }
    }

    /// Blurs what is around `r`, less and less up to the distance `reach`.
    pub fn halo(&self, r: Rect, radius: f32, reach: f32, shade: f32) {
        const STEPS: usize = 10;
        let Ok(brush) = self.blurred(r.inset(-reach - 24.0), 8.0) else { return };
        // Each step covers a little more of what is sharp.
        // SAFETY: plain COM call on a live object.
        unsafe { brush.SetOpacity(0.2) };
        for i in 0..STEPS {
            let d = reach * (1.0 - i as f32 / STEPS as f32);
            let ring = r.inset(-d);
            self.fill_with(ring, radius + d, &brush);
            self.fill(ring, radius + d, rgba(0.0, 0.0, 0.0, shade / STEPS as f32));
        }
    }

    /// The soft shadow of something that floats a little above the rest.
    pub fn lift(&self, r: Rect, radius: f32) {
        for i in (1..=6).rev() {
            let d = i as f32 * 2.0;
            let shadow = Rect::new(r.x - d, r.y - d + 4.0, r.w + 2.0 * d, r.h + 2.0 * d);
            self.fill(shadow, radius + d, rgba(0.0, 0.0, 0.0, 0.028));
        }
    }

    /// A card of frosted glass with a soft shadow: what has been drawn below it
    /// so far, strongly blurred, under `tint`. Must not be used inside `clipped`.
    pub fn frosted(&self, r: Rect, radius: f32, tint: Color) {
        // The blur looks this far around each pixel.
        let blurred = self.blurred(r.inset(-3.0 * 20.0), 20.0);
        self.lift(r, radius);
        let Ok(brush) = blurred else {
            return self.fill(r, radius, Color { a: 1.0, ..tint });
        };
        // Replaces what is there: the window itself is translucent, and drawing
        // it over itself would make it denser.
        // SAFETY: plain COM calls on live objects.
        unsafe {
            self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            self.ctx.FillRoundedRectangle(&rounded(r, radius), &brush);
            self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
        self.fill(r, radius, tint);
    }

    /// Blurs everything drawn so far and darkens it by `shade`, for a window that
    /// lies on top of it.
    pub fn veil(&self, r: Rect, shade: f32) {
        if let Ok(brush) = self.blurred(r, 12.0) {
            // SAFETY: plain COM calls on live objects.
            unsafe {
                // As in `frosted`.
                self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                self.ctx.FillRectangle(&rect_f(r), &brush);
                self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            }
        }
        self.fill(r, 0.0, rgba(0.0, 0.0, 0.0, shade));
    }

    /// Draws a small picture whole, in the middle of `r`.
    pub fn image(&self, bitmap: &ID2D1Bitmap1, r: Rect) {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let s = bitmap.GetSize();
            let k = (r.w / s.width).min(r.h / s.height);
            let ((cx, cy), w, h) = (r.center(), s.width * k, s.height * k);
            let to = rect_f(Rect::new(cx - w / 2.0, cy - h / 2.0, w, h));
            if let Ok(bitmap) = bitmap.cast::<ID2D1Bitmap>() {
                let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                self.ctx.DrawBitmap(&bitmap, Some(&to), 1.0, mode, None, None);
            }
        }
    }

    /// Draws a bitmap into exactly this place, whatever that does to its proportions.
    pub fn stretched(&self, bitmap: &ID2D1Bitmap1, r: Rect, opacity: f32) {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            if let Ok(bitmap) = bitmap.cast::<ID2D1Bitmap>() {
                let (to, mode) = (rect_f(r), D2D1_INTERPOLATION_MODE_LINEAR);
                self.ctx.DrawBitmap(&bitmap, Some(&to), opacity, mode, None, None);
            }
        }
    }

    /// Draws into `r` with an opacity that changes from `from` to `to`, by
    /// `stops`: how far along (0 to 1), and how opaque it is there.
    pub fn faded(
        &self,
        r: Rect,
        from: (f32, f32),
        to: (f32, f32),
        stops: &[(f32, f32)],
        draw: impl FnOnce(),
    ) {
        let black = |a| rgba(0.0, 0.0, 0.0, a);
        let stops: Vec<_> = stops.iter().map(|(at, a)| (*at, black(*a))).collect();
        // SAFETY: pushes and pops are balanced; the mask outlives the layer.
        unsafe {
            let Ok(mask) = self.gradient(from, to, &stops) else { return };
            let mut params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: rect_f(r),
                geometricMask: ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(mask.cast().ok()),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            self.ctx.PushAxisAlignedClip(&rect_f(r), D2D1_ANTIALIAS_MODE_ALIASED);
            self.ctx.PushLayer(&params, None::<&ID2D1Layer>);
            draw();
            self.ctx.PopLayer();
            self.ctx.PopAxisAlignedClip();
            ManuallyDrop::drop(&mut params.opacityBrush);
        }
    }

    /// Draws something that is only partly there; what it consists of does not show
    /// through each other. Must not contain frosted glass.
    pub fn faint(&self, r: Rect, opacity: f32, draw: impl FnOnce()) {
        if opacity >= 1.0 {
            return draw();
        }
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect_f(r),
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: opacity.max(0.0),
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        // SAFETY: push and pop are balanced.
        unsafe {
            self.ctx.PushLayer(&params, None::<&ID2D1Layer>);
            draw();
            self.ctx.PopLayer();
        }
    }

    fn gradient(
        &self,
        from: (f32, f32),
        to: (f32, f32),
        stops: &[(f32, Color)],
    ) -> Result<ID2D1LinearGradientBrush> {
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { x: from.0, y: from.1 },
            endPoint: Vector2 { x: to.0, y: to.1 },
        };
        let stops: Vec<_> = stops
            .iter()
            .map(|(position, color)| D2D1_GRADIENT_STOP { position: *position, color: *color })
            .collect();
        let target: &ID2D1RenderTarget = &self.ctx;
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let stops = target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            self.ctx.CreateLinearGradientBrush(&line, None, &stops)
        }
    }

    /// Fills with what `blurred` or `frosted` made.
    pub fn fill_with(&self, r: Rect, radius: f32, brush: &ID2D1ImageBrush) {
        // SAFETY: plain COM call on live objects.
        unsafe { self.ctx.FillRoundedRectangle(&rounded(r, radius), brush) }
    }

    /// Makes nothing in `r` brighter than a grey of `v`.
    pub fn cap(&self, r: Rect, v: f32) {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_MIN);
            self.ctx.FillRectangle(&rect_f(r), self.paint(rgba(v, v, v, 1.0)));
            self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }

    /// What has been drawn in `r` so far, and where exactly that is. Must not
    /// be used inside `clipped` or `faded`.
    pub fn snapshot(&self, r: Rect) -> Result<(Rect, ID2D1Bitmap1)> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let (mut dpi, mut dpi_y) = (0.0, 0.0);
            self.ctx.GetDpi(&mut dpi, &mut dpi_y);
            let k = dpi / 96.0;
            let from = D2D_RECT_U {
                left: (r.x * k).max(0.0) as u32,
                top: (r.y * k).max(0.0) as u32,
                right: ((r.right() * k).max(0.0) as u32).min(self.size.0),
                bottom: ((r.bottom() * k).max(0.0) as u32).min(self.size.1),
            };
            if from.right <= from.left || from.bottom <= from.top {
                return Err(DXGI_ERROR_INVALID_CALL.into());
            }
            let size = D2D_SIZE_U { width: from.right - from.left, height: from.bottom - from.top };
            let props = bitmap_props(D2D1_BITMAP_OPTIONS_NONE, dpi);
            let copy = self.ctx.CreateBitmap(size, None, 0, &props)?;
            copy.CopyFromRenderTarget(None, &self.ctx, Some(&from))?;
            let (x, y) = (from.left as f32 / k, from.top as f32 / k);
            Ok((Rect::new(x, y, size.width as f32 / k, size.height as f32 / k), copy))
        }
    }

    /// Undoes whatever has been drawn since a snapshot was taken.
    pub fn put_back(&self, (r, bitmap): &(Rect, ID2D1Bitmap1)) {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            if let Ok(bitmap) = bitmap.cast::<ID2D1Bitmap>() {
                let mode = D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
                self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                self.ctx.DrawBitmap(&bitmap, Some(&rect_f(*r)), 1.0, mode, None, None);
                self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            }
        }
    }

    /// Something in between of two states of the same part of the frame: `part` of
    /// the way from the first one to the second one.
    pub fn mix(&self, from: &(Rect, ID2D1Bitmap1), to: &(Rect, ID2D1Bitmap1), part: f32) {
        self.mix_moved(from, to, (0.0, 0.0), part);
    }

    /// The same if the second one has yet to move by this much to its place.
    pub fn mix_moved(
        &self,
        from: &(Rect, ID2D1Bitmap1),
        to: &(Rect, ID2D1Bitmap1),
        (dx, dy): (f32, f32),
        part: f32,
    ) {
        let moved = (dx, dy) != (0.0, 0.0);
        if moved {
            self.put_back(from);
        }
        let at = Rect { x: to.0.x + dx, y: to.0.y + dy, ..to.0 };
        // SAFETY: plain COM calls on live objects; the clip is popped, the blend mode
        // is set back.
        unsafe {
            let near = D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
            let (Ok(a), Ok(b)) = (from.1.cast::<ID2D1Bitmap>(), to.1.cast::<ID2D1Bitmap>()) else {
                return;
            };
            // Its smoothed edges do not cover the first pixels, which would become dark.
            let sure = at.inset(if moved { 1.0 } else { 0.0 });
            self.ctx.PushAxisAlignedClip(&rect_f(sure.meet(from.0)), D2D1_ANTIALIAS_MODE_ALIASED);
            self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            self.ctx.DrawBitmap(&a, Some(&rect_f(from.0)), 1.0 - part, near, None, None);
            self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_ADD);
            let how = if moved { D2D1_INTERPOLATION_MODE_LINEAR } else { near };
            self.ctx.DrawBitmap(&b, Some(&rect_f(at)), part, how, None, None);
            self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            self.ctx.PopAxisAlignedClip();
        }
    }

    /// Replaces what is in `area` by two views, each moved in its own way: `part` of the
    /// second one, and the rest of the first.
    pub fn cross(
        &self,
        area: Rect,
        from: (&ID2D1Bitmap1, Rect),
        to: (&ID2D1Bitmap1, Rect),
        part: f32,
    ) {
        self.clipped(area, 0.0, || {
            self.clear(rgba(0.0, 0.0, 0.0, 0.0));
            // SAFETY: plain COM calls on live objects; the blend mode is set back.
            unsafe {
                self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_ADD);
                for ((bitmap, r), part) in [(from, 1.0 - part), (to, part)] {
                    if part > 0.0 {
                        let how = D2D1_INTERPOLATION_MODE_LINEAR;
                        self.ctx.DrawBitmap(bitmap, Some(&rect_f(r)), part, how, None, None);
                    }
                }
                self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            }
        });
    }

    /// A brush with the blurred contents of the frame in `r`, in place. Goes on
    /// beyond the edges of `r`. Like `snapshot`, not to be used inside layers.
    pub fn blurred(&self, r: Rect, deviation: f32) -> Result<ID2D1ImageBrush> {
        let (area, below) = self.snapshot(r)?;
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let blur = self.ctx.CreateEffect(&CLSID_D2D1GaussianBlur)?;
            blur.SetInput(0, &below, true);
            for (prop, kind, value) in [
                (
                    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
                    D2D1_PROPERTY_TYPE_FLOAT,
                    deviation.to_ne_bytes(),
                ),
                (
                    D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
                    D2D1_PROPERTY_TYPE_ENUM,
                    D2D1_BORDER_MODE_HARD.0.to_ne_bytes(),
                ),
            ] {
                blur.SetValue(prop.0 as u32, kind, &value)?;
            }
            let props = D2D1_IMAGE_BRUSH_PROPERTIES {
                sourceRectangle: rect_f(Rect::new(0.0, 0.0, area.w, area.h)),
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
            };
            let brush = self.ctx.CreateImageBrush(&blur.GetOutput()?, &props, None)?;
            brush.SetTransform(&Matrix3x2::translation(area.x, area.y));
            Ok(brush)
        }
    }

    /// The pixels of the frame that is being drawn.
    #[cfg(test)]
    pub fn capture(&self) -> Pixels {
        let (w, h) = self.size;
        // SAFETY: `Map` gives access to `h` rows of `pitch` bytes until `Unmap`.
        unsafe {
            let size = D2D_SIZE_U { width: w, height: h };
            let options = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let copy = self.ctx.CreateBitmap(size, None, 0, &bitmap_props(options, 96.0)).unwrap();
            copy.CopyFromRenderTarget(None, &self.ctx, None).unwrap();
            let map = copy.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let row = |y| {
                std::slice::from_raw_parts(map.bits.add(y * map.pitch as usize), w as usize * 4)
            };
            let data = (0..h as usize).flat_map(|y| row(y).to_vec()).collect();
            copy.Unmap().unwrap();
            Pixels { w, h, data }
        }
    }

    /// One line of text, centred vertically and shortened with "…" if needed.
    pub fn text(&self, s: &str, font: Font, r: Rect, align: Align, c: Color) {
        self.write(s, &self.fonts.get(font), r, align, c);
    }

    /// The same on the left, with colours that change from its start to its end.
    pub fn text_colored(&self, s: &str, font: Font, r: Rect, stops: &[(f32, Color)]) {
        let end = r.x + self.text_width(s, font);
        self.note(s, r);
        let Ok(brush) = self.gradient((r.x, r.y), (end, r.y), stops) else { return };
        let (buf, format) = (s.encode_utf16().collect::<Vec<_>>(), self.fonts.get(font));
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            self.ctx.DrawText(
                &buf,
                &format,
                &rect_f(Rect { w: 10_000.0, ..r }),
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// The same in another one of `FACES`, to show what it looks like.
    pub fn sample(&self, s: &str, (face, size, strong): (u8, u8, bool), r: Rect, c: Color) {
        if let Some(format) = self.fonts.sample(face, size, strong) {
            self.write(s, &format, r, Align::Center, c);
        }
    }

    fn write(&self, s: &str, format: &IDWriteTextFormat, r: Rect, align: Align, c: Color) {
        if r.w <= 0.0 {
            return;
        }
        self.note(s, r);
        // Clipped at the sides only: a line may be a little lower than its letters.
        let r = r.inset_xy(0.0, -6.0);
        let align = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let mut buf = self.text.borrow_mut();
        buf.clear();
        buf.extend(s.encode_utf16());
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let _ = format.SetTextAlignment(align);
            self.ctx.DrawText(
                &buf,
                format,
                &rect_f(r),
                self.paint(c),
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// From now on, what is written is kept until it is asked for.
    pub fn listen(&self) {
        *self.words.borrow_mut() = Some(Vec::new());
    }

    pub fn heard(&self) -> Option<Vec<(String, Rect)>> {
        self.words.borrow_mut().take()
    }

    /// What `f` writes is only there to be looked at.
    pub fn unheard(&self, f: impl FnOnce()) {
        let kept = self.words.borrow_mut().take();
        f();
        *self.words.borrow_mut() = kept;
    }

    fn note(&self, s: &str, r: Rect) {
        // The icons of a font are letters without a meaning.
        let icon = |c: char| ('\u{E000}'..='\u{F8FF}').contains(&c);
        if let Some(words) = self.words.borrow_mut().as_mut()
            && !s.trim().is_empty()
            && !s.chars().any(icon)
        {
            words.push((s.trim().to_owned(), r));
        }
    }

    pub fn icon(&self, c: char, font: Font, r: Rect, color: Color) {
        self.text(c.encode_utf8(&mut [0; 4]), font, r, Align::Center, color);
    }

    /// From now on with these icons, or with those of the font.
    pub fn use_icons(&self, pack: Option<Rc<Pack>>) {
        *self.pack.borrow_mut() = pack;
        self.symbols.borrow_mut().clear();
    }

    /// `side` is the height; most are as wide as high. Every colour is kept as a
    /// picture of its own, so only `a` may change smoothly.
    pub fn symbol(&self, symbol: Symbol, side: f32, r: Rect, c: Color) {
        let pack = self.pack.borrow();
        let Some((w, h, alpha)) = pack.as_ref().and_then(|p| p.mask(symbol as usize)) else {
            return self.usual_symbol(symbol, side, r, c);
        };
        let tint = [c.b, c.g, c.r].map(|v| (v * 255.0).round() as u8);
        let mut made = self.symbols.borrow_mut();
        let bitmap = made.entry((symbol, tint)).or_insert_with(|| {
            let v = |a: u8, n: usize| (u32::from(a) * u32::from(tint[n]) / 255) as u8;
            let data = alpha.iter().flat_map(|&a| [v(a, 0), v(a, 1), v(a, 2), a]).collect();
            self.bitmap(&Pixels { w, h, data }, None).expect("room for a tiny picture")
        });
        let (cx, cy) = r.center();
        let wide = side * w as f32 / h as f32;
        let to = rect_f(Rect::new(cx - wide / 2.0, cy - side / 2.0, wide, side));
        // SAFETY: plain COM call on live objects.
        unsafe {
            if let Ok(bitmap) = bitmap.cast::<ID2D1Bitmap>() {
                let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                self.ctx.DrawBitmap(&bitmap, Some(&to), c.a, mode, None, None);
            }
        }
    }

    /// The one of the font, whatever icons are used otherwise.
    pub fn usual_symbol(&self, symbol: Symbol, side: f32, r: Rect, c: Color) {
        let at = r.center();
        let draw = || self.icon(symbol.in_font(), Font::Icon, r, c);
        // They are made for this size, and a little smaller than the pictures.
        if (side - 18.0).abs() < 4.0 { draw() } else { self.scaled(side / 18.0, at, draw) }
    }

    /// Makes texts larger or smaller, here and wherever else these fonts are used.
    pub fn scale_text(&self, scale: f32) {
        self.fonts.set_scale(scale);
    }

    /// Which font texts are in, one of `FACES`.
    pub fn use_face(&self, face: u8) {
        self.fonts.set_face(face);
    }

    /// Those of `FACES` that Windows has, a bit for each. The first always works.
    pub fn faces(&self) -> u8 {
        (1..FACES.len() as u8).filter(|f| self.fonts.has(*f)).fold(1, |all, f| all | 1 << f)
    }

    pub fn text_width(&self, s: &str, font: Font) -> f32 {
        let s: Vec<u16> = s.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let layout =
                self.fonts.factory.CreateTextLayout(&s, &self.fonts.get(font), 10_000.0, 100.0);
            let _ = layout.and_then(|l| l.GetMetrics(&mut m));
        }
        m.widthIncludingTrailingWhitespace.ceil()
    }

    /// Draws a bitmap into a rounded rectangle, cropped to fill it.
    pub fn picture_tile(&self, bitmap: &ID2D1Bitmap1, r: Rect, radius: f32) {
        self.faint_tile(bitmap, r, radius, 1.0);
    }

    /// The same with an opacity.
    pub fn faint_tile(&self, bitmap: &ID2D1Bitmap1, r: Rect, radius: f32, opacity: f32) {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let s = bitmap.GetSize();
            let k = (r.w / s.width).max(r.h / s.height);
            let (cx, cy) = r.center();
            let matrix = Matrix3x2 {
                m11: k,
                m12: 0.0,
                m21: 0.0,
                m22: k,
                m31: cx - s.width * k / 2.0,
                m32: cy - s.height * k / 2.0,
            };
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
            };
            if let Ok(brush) = self.ctx.CreateBitmapBrush(bitmap, Some(&props), None) {
                brush.SetTransform(&matrix);
                brush.SetOpacity(opacity);
                self.ctx.FillRoundedRectangle(&rounded(r, radius), &brush);
            }
        }
    }

    pub fn transform(&self, m: &Matrix3x2) {
        // SAFETY: plain COM call on a live object.
        unsafe { self.ctx.SetTransform(m) }
    }

    /// The nearest point where four pixels of the screen meet.
    pub fn snapped(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let mut m = Matrix3x2::identity();
        let (mut dpi, mut same) = (96.0, 96.0);
        // SAFETY: plain COM calls; everything that is written to outlives them.
        unsafe {
            self.ctx.GetTransform(&mut m);
            self.ctx.GetDpi(&mut dpi, &mut same);
        }
        let one = |v: f32, k: f32, off: f32| {
            let all = k * dpi / 96.0;
            ((v * all + off * dpi / 96.0).round() - off * dpi / 96.0) / all
        };
        (one(x, m.m11, m.m31), one(y, m.m22, m.m32))
    }

    /// Draws something smaller or larger; the point `at` stays where it is.
    pub fn scaled(&self, k: f32, at: (f32, f32), draw: impl FnOnce()) {
        let (x, y) = (at.0 * (1.0 - k), at.1 * (1.0 - k));
        self.within(&Matrix3x2 { m11: k, m12: 0.0, m21: 0.0, m22: k, m31: x, m32: y }, draw);
    }

    /// Everything that is drawn is moved, on top of what it is moved by already.
    pub fn within(&self, m: &Matrix3x2, draw: impl FnOnce()) {
        let mut before = Matrix3x2::identity();
        // SAFETY: plain COM call; the matrix outlives it.
        unsafe { self.ctx.GetTransform(&mut before) };
        self.transform(&(*m * before));
        draw();
        self.transform(&before);
    }

    /// Draws something turned by an angle around a point.
    pub fn turned(&self, angle: f32, (x, y): (f32, f32), draw: impl FnOnce()) {
        let (s, c) = angle.sin_cos();
        let (m31, m32) = (x - x * c + y * s, y - x * s - y * c);
        self.within(&Matrix3x2 { m11: c, m12: s, m21: -s, m22: c, m31, m32 }, draw);
    }

    /// Covers a part of the picture, except for rounded rectangles that are turned
    /// around their middle.
    pub fn cover_except(&self, r: Rect, c: Color, holes: &[(Rect, f32)], radius: f32) {
        // SAFETY: push and pop are balanced; the blend mode is set back.
        unsafe {
            let params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: rect_f(r),
                geometricMask: ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            self.ctx.PushLayer(&params, None::<&ID2D1Layer>);
            self.fill(r, 0.0, c);
            self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            for (hole, angle) in holes {
                self.turned(*angle, hole.center(), || {
                    self.fill(*hole, radius, Color { a: 0.0, ..c });
                });
            }
            self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            self.ctx.PopLayer();
        }
    }

    /// Runs `draw` with everything outside the rounded rectangle cut off.
    pub fn clipped(&self, r: Rect, radius: f32, draw: impl FnOnce()) {
        // SAFETY: push and pop are balanced; the geometry outlives the layer.
        unsafe {
            let shape = (radius > 0.0)
                .then(|| self.d2d.CreateRoundedRectangleGeometry(&rounded(r, radius)).ok())
                .flatten();
            let Some(shape) = shape else {
                self.ctx.PushAxisAlignedClip(&rect_f(r), D2D1_ANTIALIAS_MODE_ALIASED);
                draw();
                self.ctx.PopAxisAlignedClip();
                return;
            };
            let mut params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: rect_f(r),
                geometricMask: ManuallyDrop::new(shape.cast().ok()),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            self.ctx.PushLayer(&params, None::<&ID2D1Layer>);
            draw();
            self.ctx.PopLayer();
            ManuallyDrop::drop(&mut params.geometricMask);
        }
    }

    // The methods below may only be called in between frames.

    /// Some of the pixels of a bitmap, unchanged, as a tiny picture.
    pub fn sampled(&self, from: &ID2D1Bitmap1, side: u32) -> Result<Pixels> {
        // SAFETY: plain COM calls on live objects. `Map` gives access to `h` rows
        // of `pitch` bytes until `Unmap`.
        unsafe {
            let s = from.GetSize();
            let k = (side as f32 / s.width.max(s.height)).min(1.0);
            let (w, h) = (((s.width * k) as u32).max(1), ((s.height * k) as u32).max(1));
            let size = D2D_SIZE_U { width: w, height: h };
            let props = bitmap_props(D2D1_BITMAP_OPTIONS_TARGET, 96.0);
            let small = self.ctx.CreateBitmap(size, None, 0, &props)?;
            self.ctx.SetTarget(&small);
            self.ctx.SetDpi(96.0, 96.0);
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            let to = rect_f(Rect::new(0.0, 0.0, w as f32, h as f32));
            let near = D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
            self.ctx.DrawBitmap(&from.cast::<ID2D1Bitmap>()?, Some(&to), 1.0, near, None, None);
            let drawn = self.ctx.EndDraw(None, None);
            self.ctx.SetTarget(None::<&ID2D1Image>);
            drawn?;
            let options = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let copy = self.ctx.CreateBitmap(size, None, 0, &bitmap_props(options, 96.0))?;
            copy.CopyFromBitmap(None, &small.cast::<ID2D1Bitmap>()?, None)?;
            let map = copy.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut data = Vec::with_capacity(w as usize * h as usize * 4);
            for y in 0..h as usize {
                let row = map.bits.add(y * map.pitch as usize);
                data.extend_from_slice(std::slice::from_raw_parts(row, w as usize * 4));
            }
            copy.Unmap()?;
            Ok(Pixels { w, h, data })
        }
    }

    /// Uploads a picture and converts it to sRGB on the GPU if it has a profile.
    pub fn upload(&self, p: Pixels, profile: Option<Vec<u8>>) -> Result<Texture> {
        let bitmap = self.bitmap(&p, profile.as_deref())?;
        let source = (self.kind == Kind::Software).then_some((p, profile));
        Ok(Texture { bitmap, source })
    }

    /// A texture that something else draws into, without transparency.
    pub fn wrap(&self, surface: &IDXGISurface) -> Result<Texture> {
        let props = opaque_props();
        // SAFETY: plain COM call on live objects.
        let bitmap = unsafe { self.ctx.CreateBitmapFromDxgiSurface(surface, Some(&props))? };
        Ok(Texture { bitmap, source: None })
    }

    /// An empty texture without transparency.
    pub fn blank(&self, width: u32, height: u32) -> Result<Texture> {
        let props = opaque_props();
        // SAFETY: plain COM call on a live object.
        let bitmap =
            unsafe { self.ctx.CreateBitmap(D2D_SIZE_U { width, height }, None, 0, &props)? };
        Ok(Texture { bitmap, source: None })
    }

    /// Moves a texture here from the renderer that was used before. `None` if
    /// its pixels are not known any more.
    pub fn adopt(&self, t: Texture) -> Option<Texture> {
        let (pixels, profile) = t.source?;
        self.upload(pixels, profile).ok()
    }

    pub fn bitmap(&self, p: &Pixels, profile: Option<&[u8]>) -> Result<ID2D1Bitmap1> {
        assert_eq!(p.data.len(), p.w as usize * p.h as usize * 4);
        let size = D2D_SIZE_U { width: p.w, height: p.h };
        let props = bitmap_props(D2D1_BITMAP_OPTIONS_NONE, 96.0);
        // SAFETY: `data` holds `h` rows of `w * 4` bytes, as checked above.
        let plain = unsafe {
            self.ctx.CreateBitmap(size, Some(p.data.as_ptr() as *const _), p.w * 4, &props)?
        };
        // A damaged profile is no reason not to show the picture.
        Ok(profile.and_then(|icc| self.to_srgb(&plain, size, icc).ok()).unwrap_or(plain))
    }

    fn to_srgb(&self, src: &ID2D1Bitmap1, size: D2D_SIZE_U, icc: &[u8]) -> Result<ID2D1Bitmap1> {
        // SAFETY: plain COM calls on live objects; the effect takes its own
        // references to the colour contexts.
        unsafe {
            let from = self.ctx.CreateColorContext(D2D1_COLOR_SPACE_CUSTOM, Some(icc))?;
            let to = self.ctx.CreateColorContext(D2D1_COLOR_SPACE_SRGB, None)?;
            let effect = self.ctx.CreateEffect(&CLSID_D2D1ColorManagement)?;
            effect.SetInput(0, src, true);
            for (prop, context) in [
                (D2D1_COLORMANAGEMENT_PROP_SOURCE_COLOR_CONTEXT, &from),
                (D2D1_COLORMANAGEMENT_PROP_DESTINATION_COLOR_CONTEXT, &to),
            ] {
                let pointer = (context.as_raw() as usize).to_ne_bytes();
                effect.SetValue(prop.0 as u32, D2D1_PROPERTY_TYPE_COLOR_CONTEXT, &pointer)?;
            }
            let props = bitmap_props(D2D1_BITMAP_OPTIONS_TARGET, 96.0);
            let out = self.ctx.CreateBitmap(size, None, 0, &props)?;
            self.ctx.SetTarget(&out);
            self.ctx.SetDpi(96.0, 96.0);
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            self.ctx.Clear(None);
            if let Ok(image) = effect.GetOutput() {
                let near = D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
                self.ctx.DrawImage(&image, None, None, near, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            }
            let drawn = self.ctx.EndDraw(None, None);
            self.ctx.SetTarget(None::<&ID2D1Image>);
            drawn.map(|()| out)
        }
    }
}

/// Size of a pixel of `soft_mask`, how far each of its three blurs looks to
/// either side, and how far they reach together.
const SOFT_CELL: f32 = 12.0;
const SOFT_BLUR: usize = 2;
pub const SOFT_REACH: f32 = SOFT_CELL * SOFT_BLUR as f32 * 3.0;

/// What lies behind a picture, 0 to 1 each: darker, lighter, or some of both.
/// Light is weaker where there are no pictures around, because it is much more
/// striking there than between them.
#[derive(Clone, Copy, Debug)]
pub struct Shade {
    pub black: f32,
    pub white: f32,
}

/// Shades the rectangles in a tiny picture and blurs it; enlarged, it is as
/// smooth as a real blur and costs next to nothing.
fn soft_mask(rects: &[(Rect, Shade)]) -> Option<(Rect, Pixels)> {
    let shades = || rects.iter().filter(|(r, _)| r.w > 0.0 && r.h > 0.0);
    let rects = || shades().map(|(r, _)| r);
    rects().next()?;
    let far = f32::INFINITY;
    let min = rects().fold((far, far), |m, r| (m.0.min(r.x), m.1.min(r.y)));
    let max = rects().fold((-far, -far), |m, r| (m.0.max(r.right()), m.1.max(r.bottom())));
    // One more cell on every side stays empty, so that the edge is transparent.
    let edge = SOFT_REACH + SOFT_CELL;
    let (x0, y0) = (min.0 - edge, min.1 - edge);
    let cells = |from: f32, to: f32| ((to + edge - from) / SOFT_CELL).ceil() as usize;
    let (w, h) = (cells(x0, max.0), cells(y0, max.1));

    let (mut black, mut white) = (vec![0f32; w * h], vec![0f32; w * h]);
    let mut covered = vec![0f32; w * h];
    for (r, shade) in shades() {
        // How much of each column and row is covered.
        let cover = |from: f32, to: f32, n: usize| {
            let first = (from / SOFT_CELL) as usize;
            (first..n)
                .map(move |i| {
                    let at = i as f32 * SOFT_CELL;
                    (i, (to.min(at + SOFT_CELL) - from.max(at)) / SOFT_CELL)
                })
                .take_while(|(_, part)| *part > 0.0)
        };
        for (y, part_y) in cover(r.y - y0, r.bottom() - y0, h) {
            for (x, part_x) in cover(r.x - x0, r.right() - x0, w) {
                covered[y * w + x] += part_x * part_y;
                black[y * w + x] += part_x * part_y * shade.black;
                white[y * w + x] += part_x * part_y * shade.white;
            }
        }
    }
    for shade in [&mut black, &mut white, &mut covered] {
        for _ in 0..3 {
            *shade = blur_line(shade, w, h, 1, w);
            *shade = blur_line(shade, h, w, w, 1);
        }
    }
    let byte = |v: f32| (v.min(1.0) * 255.0).round() as u8;
    let mix = |((b, w), covered): ((&f32, &f32), &f32)| {
        let w = w * (0.3 + 0.7 * covered.min(1.0).powi(2));
        [byte(w), byte(w), byte(w), byte(b + w)]
    };
    let data = black.iter().zip(&white).zip(&covered).flat_map(mix).collect();
    let area = Rect::new(x0, y0, w as f32 * SOFT_CELL, h as f32 * SOFT_CELL);
    Some((area, Pixels { w: w as u32, h: h as u32, data }))
}

/// Averages neighbours along lines of `n` values that are `step` apart.
fn blur_line(from: &[f32], n: usize, lines: usize, step: usize, next: usize) -> Vec<f32> {
    let mut to = vec![0.0; from.len()];
    for line in 0..lines {
        for i in 0..n {
            let near = i.saturating_sub(SOFT_BLUR)..(i + SOFT_BLUR + 1).min(n);
            let sum: f32 = near.map(|j| from[line * next + j * step]).sum();
            to[line * next + i * step] = sum / (2 * SOFT_BLUR + 1) as f32;
        }
    }
    to
}

/// For frames of videos, whose alpha channel means nothing.
fn opaque_props() -> D2D1_BITMAP_PROPERTIES1 {
    let mut props = bitmap_props(D2D1_BITMAP_OPTIONS_NONE, 96.0);
    props.pixelFormat.alphaMode = D2D1_ALPHA_MODE_IGNORE;
    props
}

fn bitmap_props(options: D2D1_BITMAP_OPTIONS, dpi: f32) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: options,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_shadows_follow_the_outline() {
        let black = Shade { black: 1.0, white: 0.0 };
        let tile = |x: f32, y: f32| (Rect::new(x, y, 191.0, 191.0), black);
        let rects = [tile(300.0, 300.0), tile(500.0, 300.0), tile(300.0, 500.0)];
        let (area, mask) = soft_mask(&rects).unwrap();
        let at = |x: f32, y: f32| {
            let cell = |v: f32| (v / SOFT_CELL) as usize;
            mask.data[(cell(y - area.y) * mask.w as usize + cell(x - area.x)) * 4 + 3]
        };
        assert!(at(495.0, 400.0) > 210, "even across a gap");
        assert!(at(600.0, 600.0) < 60 && at(400.0, 600.0) > 240, "but not where nothing is");
        assert!((90..165).contains(&at(300.0, 400.0)), "half gone at the edge");
        assert_eq!((at(area.x + 1.0, 400.0), at(400.0, area.y + 1.0)), (0, 0));
        assert!(soft_mask(&[]).is_none());

        // A light one beside a dark one.
        let light = Shade { black: 0.0, white: 0.5 };
        let (area, mask) = soft_mask(&[rects[0], (rects[1].0, light)]).unwrap();
        let at = |x: f32| {
            let cell = |v: f32| (v / SOFT_CELL) as usize;
            let i = (cell(400.0 - area.y) * mask.w as usize + cell(x - area.x)) * 4;
            (mask.data[i], mask.data[i + 3])
        };
        assert!(at(360.0).0 < 10 && at(360.0).1 > 230, "{:?}", at(360.0));
        let (white, all) = at(600.0);
        assert!((100..140).contains(&white) && all - white < 10, "{white} {all}");
    }
}
