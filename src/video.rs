//! Plays videos with the media engine of Windows. It decodes on the graphics
//! card and plays the sound; the pictures are fetched one by one and drawn
//! like any other picture, so zooming and turning work as usual.
//!
//! Media Foundation is loaded when the first video is opened: it would slow
//! down every start, and some editions of Windows come without it.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, RECT, S_OK, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetProcAddress;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{BSTR, HRESULT, HSTRING, Interface, PCSTR, PCWSTR, Result, implement, s, w};

use crate::decode::Pixels;
use crate::gfx::{Gfx, Texture};
use crate::shell;
use crate::sound::{BANDS, Bands, Listener};

/// Posted when something about the video has changed.
pub const WM_VIDEO: u32 = WM_APP + 3;
/// Posted with a player that was opened in the background.
pub const WM_PREPARED: u32 = WM_APP + 4;

/// The functions needed from `mfplat.dll`.
struct Platform {
    attributes: CreateAttributes,
    manager: CreateManager,
    file: CreateFile,
    kind: CreateKind,
}

type Address = unsafe extern "system" fn() -> isize;
type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type CreateAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
type CreateManager = unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT;
type CreateFile = unsafe extern "system" fn(i32, i32, i32, PCWSTR, *mut *mut c_void) -> HRESULT;

type CreateKind = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type CreateReader =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;

fn platform() -> Result<Platform> {
    // SAFETY: the signatures are those of the Windows SDK. The library stays
    // loaded, and starting it again only counts.
    unsafe {
        let dll = shell::system_library(w!("mfplat.dll"))?;
        let get =
            |name: PCSTR| GetProcAddress(dll, name).ok_or_else(windows::core::Error::from_thread);
        let startup: Startup = std::mem::transmute::<Address, Startup>(get(s!("MFStartup"))?);
        startup(MF_VERSION, MFSTARTUP_LITE).ok()?;
        Ok(Platform {
            attributes: std::mem::transmute::<Address, CreateAttributes>(get(s!(
                "MFCreateAttributes"
            ))?),
            manager: std::mem::transmute::<Address, CreateManager>(get(s!(
                "MFCreateDXGIDeviceManager"
            ))?),
            file: std::mem::transmute::<Address, CreateFile>(get(s!("MFCreateFile"))?),
            kind: std::mem::transmute::<Address, CreateKind>(get(s!("MFCreateMediaType"))?),
        })
    }
}

/// Calls a function that returns a new object through a pointer.
///
/// # Safety
/// `make` must return an object of type `T` if it succeeds.
unsafe fn created<T: Interface>(make: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<T> {
    let mut out = std::ptr::null_mut();
    make(&mut out).ok()?;
    // SAFETY: promised by the caller.
    Ok(unsafe { T::from_raw(out) })
}

/// Opened as a stream: in a URL, some characters of file names would mean
/// something else.
fn stream(mf: &Platform, path: &Path) -> Result<IMFByteStream> {
    let name = HSTRING::from(path.as_os_str());
    let (read, exists) = (MF_ACCESSMODE_READ.0, MF_OPENMODE_FAIL_IF_NOT_EXIST.0);
    // SAFETY: the function returns this interface, and the name outlives the call.
    unsafe { created(|p| (mf.file)(read, exists, 0, PCWSTR(name.as_ptr()), p)) }
}

/// Decodes a file without playing it. Also returns an empty description of what
/// is to come out.
pub fn reader(path: &Path) -> Result<(IMFSourceReader, IMFMediaType)> {
    let mf = platform()?;
    let stream = stream(&mf, path)?;
    // SAFETY: as in `platform`; the functions return these interfaces.
    unsafe {
        let dll = shell::system_library(w!("mfreadwrite.dll"))?;
        let make = GetProcAddress(dll, s!("MFCreateSourceReaderFromByteStream"))
            .ok_or_else(windows::core::Error::from_thread)?;
        let make = std::mem::transmute::<Address, CreateReader>(make);
        let reader = created(|p| make(stream.as_raw(), std::ptr::null_mut(), p))?;
        Ok((reader, created(|p| (mf.kind)(p))?))
    }
}

#[implement(IMFMediaEngineNotify)]
struct Events(isize);

impl IMFMediaEngineNotify_Impl for Events_Impl {
    fn EventNotify(&self, _: u32, _: usize, _: u32) -> Result<()> {
        // SAFETY: posting to a window that is gone fails harmlessly.
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as _)), WM_VIDEO, WPARAM(0), LPARAM(0)) };
        Ok(())
    }
}

/// The state of the engine from which on there is something to show.
const HAS_FRAME: u16 = 2;

/// Where frames go.
enum Screen {
    None,
    /// A texture Direct2D draws from.
    Card(ID3D11Texture2D),
    /// Without a graphics card: main memory, and the bitmap it is copied to.
    Memory(IWICBitmap, ID2D1Bitmap1),
}

pub struct Player {
    pub path: PathBuf,
    engine: IMFMediaEngine,
    device: Option<ID3D11Device>,
    screen: Screen,
    size: (u32, u32),
    /// Where to go once the engine has finished going somewhere else.
    wanted: Option<f64>,
    fresh: bool,
    /// Counts the frames that were shown.
    pub frames: u64,
    listener: Option<Listener>,
    looping: bool,
}

// SAFETY: the objects of Media Foundation and Direct3D may be used from any
// thread. The one bitmap of Direct2D is only made on, and never leaves, the
// thread that draws: `rest` lets go of it.
unsafe impl Send for Player {}

impl Player {
    /// Opens a file and starts playing if `start` is set; otherwise it stays at
    /// the first frame, ready to go. `device` is the graphics card the frames
    /// will be drawn with.
    pub fn new(hwnd: HWND, path: &Path, device: Option<ID3D11Device>, start: bool) -> Result<Self> {
        let mf = platform()?;
        // SAFETY: plain COM calls on live objects; `created` gets the
        // interfaces the functions are documented to return.
        unsafe {
            let attributes: IMFAttributes = created(|p| (mf.attributes)(p, 3))?;
            let events: IMFMediaEngineNotify = Events(hwnd.0 as isize).into();
            attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &events)?;
            let format = DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32;
            attributes.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, format)?;
            if let Some(device) = &device {
                let mut token = 0;
                let manager: IMFDXGIDeviceManager = created(|p| (mf.manager)(&mut token, p))?;
                manager.ResetDevice(device, token)?;
                attributes.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
            }
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let engine = factory.CreateInstance(0, &attributes)?;
            let player = Self {
                path: path.to_owned(),
                engine,
                device,
                screen: Screen::None,
                size: (0, 0),
                wanted: None,
                fresh: !start,
                frames: 0,
                listener: None,
                looping: false,
            };
            let stream = stream(&mf, path)?;
            player.engine.SetAutoPlay(start)?;
            player.engine.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC)?;
            let engine: IMFMediaEngineEx = player.engine.cast()?;
            engine
                .SetSourceFromByteStream(&stream, &BSTR::from(path.to_string_lossy().as_ref()))?;
            Ok(player)
        }
    }

    /// Fetches the next frame if there is one. Returns a texture whenever a new
    /// one has been made; later frames appear in it by themselves.
    pub fn update(&mut self, g: &Gfx) -> Result<Option<(Texture, (u32, u32))>> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            if let Some(t) = self.wanted.filter(|_| !self.engine.IsSeeking().as_bool()) {
                self.wanted = None;
                self.engine.SetCurrentTime(t)?;
            }
            if self.engine.GetReadyState() < HAS_FRAME || !self.engine.HasVideo().as_bool() {
                return Ok(None);
            }
            let (mut w, mut h) = (0, 0);
            self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h))?;
            if w == 0 || h == 0 {
                return Ok(None);
            }
            // Not through the usual method, which hides the answer "no new frame".
            // The size is known long before the first one: until then there is
            // nothing to show but black.
            let mut time = 0;
            let tick = Interface::vtable(&self.engine).OnVideoStreamTick;
            if tick(Interface::as_raw(&self.engine), &mut time) != S_OK {
                return Ok(None);
            }
            self.frames += 1;
            let made = if self.size != (w, h) { Some(self.make_screen(g, w, h)?) } else { None };
            let all = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            match &self.screen {
                Screen::None => {}
                Screen::Card(t) => self.engine.TransferVideoFrame(t, None, &all, None)?,
                Screen::Memory(from, to) => {
                    self.engine.TransferVideoFrame(from, None, &all, None)?;
                    let lock = from.Lock(std::ptr::null(), WICBitmapLockRead.0 as u32)?;
                    let (mut len, mut data) = (0, std::ptr::null_mut());
                    lock.GetDataPointer(&mut len, &mut data)?;
                    to.CopyFromMemory(None, data as *const c_void, lock.GetStride()?)?;
                }
            }
            Ok(made.map(|t| (t, (w, h))))
        }
    }

    fn make_screen(&mut self, g: &Gfx, w: u32, h: u32) -> Result<Texture> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let texture = if let Some(device) = &self.device {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    ..Default::default()
                };
                let mut made = None;
                device.CreateTexture2D(&desc, None, Some(&mut made))?;
                let made: ID3D11Texture2D = made.ok_or_else(windows::core::Error::from_thread)?;
                let texture = g.wrap(&made.cast()?)?;
                self.screen = Screen::Card(made);
                texture
            } else {
                let from = crate::decode::factory()?.CreateBitmap(
                    w,
                    h,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapCacheOnDemand,
                )?;
                let texture = g.blank(w, h)?;
                self.screen = Screen::Memory(from, texture.bitmap.clone());
                texture
            };
            self.size = (w, h);
            Ok(texture)
        }
    }

    /// The frame that is on screen now.
    pub fn frame(&self) -> Result<Pixels> {
        let (w, h) = self.size;
        let line = w as usize * 4;
        let mut data = Vec::with_capacity(line * h as usize);
        // SAFETY: plain COM calls on live objects; every row is read within
        // what is mapped or locked, while it is.
        unsafe {
            let mut take = |from: *const u8, stride: usize| {
                for y in 0..h as usize {
                    data.extend_from_slice(std::slice::from_raw_parts(from.add(y * stride), line));
                }
            };
            match &self.screen {
                Screen::None => return Err(E_FAIL.into()),
                Screen::Card(texture) => {
                    let device = texture.GetDevice()?;
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    texture.GetDesc(&mut desc);
                    desc.Usage = D3D11_USAGE_STAGING;
                    desc.BindFlags = 0;
                    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                    let mut copy = None;
                    device.CreateTexture2D(&desc, None, Some(&mut copy))?;
                    let copy = copy.ok_or_else(windows::core::Error::from_thread)?;
                    let ctx = device.GetImmediateContext()?;
                    ctx.CopyResource(&copy, texture);
                    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                    ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                    take(map.pData as *const u8, map.RowPitch as usize);
                    ctx.Unmap(&copy, 0);
                }
                Screen::Memory(bitmap, _) => {
                    let lock = bitmap.Lock(std::ptr::null(), WICBitmapLockRead.0 as u32)?;
                    let (mut len, mut from) = (0, std::ptr::null_mut());
                    lock.GetDataPointer(&mut len, &mut from)?;
                    take(from, lock.GetStride()? as usize);
                }
            }
        }
        // Their alpha channel means nothing.
        data.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        Ok(Pixels { w, h, data })
    }

    pub fn failed(&self) -> bool {
        // SAFETY: plain COM call on a live object. No error is a null pointer.
        unsafe { self.engine.GetError().is_ok() }
    }

    fn is_paused(&self) -> bool {
        // SAFETY: plain COM call on a live object.
        unsafe { self.engine.IsPaused().as_bool() }
    }

    pub fn is_playing(&self) -> bool {
        !self.is_paused() && !self.is_ended()
    }

    pub fn is_ended(&self) -> bool {
        // SAFETY: as above.
        unsafe { self.engine.IsEnded().as_bool() }
    }

    /// `frame` has something to give.
    pub fn has_frame(&self) -> bool {
        !matches!(self.screen, Screen::None)
    }

    /// Nobody has started it yet.
    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// There is a picture, or there may be one.
    pub fn may_show(&self) -> bool {
        // SAFETY: as above.
        unsafe { self.engine.GetReadyState() < HAS_FRAME || self.engine.HasVideo().as_bool() }
    }

    /// It is known by now that there is only sound.
    pub fn only_sound(&self) -> bool {
        !self.may_show()
    }

    /// Whether `heard` is going to be asked for.
    pub fn listen(&mut self, on: bool) {
        if on != self.listener.is_some() {
            self.listener = on.then(|| Listener::new(&self.path));
        }
    }

    /// How loud which notes are at this moment.
    pub fn heard(&self) -> Bands {
        self.listener.as_ref().map_or([0.0; BANDS], |l| l.at(self.time()))
    }

    /// There is something to listen to, as far as is known.
    pub fn has_sound(&self) -> bool {
        self.listener.as_ref().is_some_and(|l| !l.is_deaf())
    }

    pub fn is_seeking(&self) -> bool {
        // SAFETY: as above.
        self.wanted.is_some() || unsafe { self.engine.IsSeeking().as_bool() }
    }

    /// Seconds since the beginning.
    pub fn time(&self) -> f64 {
        // SAFETY: as above.
        self.wanted.unwrap_or_else(|| unsafe { self.engine.GetCurrentTime() })
    }

    /// Length in seconds, 0 while unknown.
    pub fn duration(&self) -> f64 {
        // SAFETY: as above.
        let d = unsafe { self.engine.GetDuration() };
        if d.is_finite() { d.max(0.0) } else { 0.0 }
    }

    /// Plays or pauses; starts over at the end.
    pub fn play(&mut self, on: bool) {
        self.fresh &= !on;
        if on && self.is_ended() {
            self.wanted = Some(0.0);
        }
        // SAFETY: as above.
        let _ = unsafe { if on { self.engine.Play() } else { self.engine.Pause() } };
    }

    /// Whether it begins again at the end, without a gap.
    pub fn repeat(&mut self, on: bool) {
        if std::mem::replace(&mut self.looping, on) != on {
            // SAFETY: as above.
            let _ = unsafe { self.engine.SetLoop(on) };
        }
    }

    /// Goes back to the first frame and waits there, ready to be played again.
    pub fn rest(&mut self) {
        (self.screen, self.size, self.wanted) = (Screen::None, (0, 0), None);
        self.listener = None;
        self.fresh = true;
        // SAFETY: as above.
        unsafe {
            let _ = self.engine.Pause();
            let _ = self.engine.SetCurrentTime(0.0);
        }
    }

    /// Closing takes a moment, which nobody has to wait for.
    pub fn retire(mut self) {
        self.screen = Screen::None;
        std::thread::spawn(move || drop(self));
    }

    pub fn seek(&mut self, time: f64) {
        self.wanted = Some(time.clamp(0.0, self.duration()));
    }

    /// `gain` is what makes it as loud as other videos. Nothing gets louder than
    /// it is in the file, so that nothing is ever cut off.
    pub fn set_volume(&self, volume: f32, muted: bool, gain: f32) {
        // SAFETY: as above.
        unsafe {
            // Ears hear ratios: half the way should sound half as loud.
            let _ = self.engine.SetVolume(f64::from((volume * volume * gain).min(1.0)));
            let _ = self.engine.SetMuted(muted);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: the engine is not used after this.
        let _ = unsafe { self.engine.Shutdown() };
    }
}
