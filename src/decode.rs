//! Decoding through the Windows Imaging Component.
//!
//! Runs on worker threads only. Pictures are normally decoded no larger than
//! the screen: JPEG can be reduced while it is being decoded, which is several
//! times faster than decoding 24 megapixels and throwing most of them away.
//! The full resolution is loaded when someone zooms in far enough to need it.

use std::path::Path;
use std::time::{Duration, SystemTime};

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToUInt64Vector};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::WindowsAndMessaging::HICON;
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Result, w};

/// Direct3D cannot hold a texture larger than this.
pub const MAX_SIDE: u32 = 16384;
/// Animations that would take more memory than this are shown as a still.
const MAX_ANIMATION_BYTES: u64 = 384 << 20;

/// An animation in the gallery is made smaller until it needs no more than this.
const MAX_SMALL_BYTES: u64 = 32 << 20;

/// Premultiplied BGRA, 4 bytes per pixel, rows packed.
#[derive(Clone, Default)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// How stored pixels must be turned to be upright: mirror first, then rotate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Orientation {
    pub mirror: bool,
    /// Clockwise quarter turns, 0..4.
    pub turns: u8,
}

impl Orientation {
    pub fn from_exif(v: u16) -> Self {
        let (mirror, turns) = match v {
            2 => (true, 0),
            3 => (false, 2),
            4 => (true, 2),
            5 => (true, 3),
            6 => (false, 1),
            7 => (true, 1),
            8 => (false, 3),
            _ => (false, 0),
        };
        Self { mirror, turns }
    }

    pub fn rotated(self, turns: u8) -> Self {
        Self { turns: (self.turns + turns) % 4, ..self }
    }

    pub fn apply_size<T>(self, (w, h): (T, T)) -> (T, T) {
        if self.turns % 2 == 1 { (h, w) } else { (w, h) }
    }
}

pub struct Frame {
    pub pixels: Pixels,
    pub delay: Duration,
}

pub struct Decoded {
    /// Size of the picture in the file, before rotation.
    pub size: (u32, u32),
    /// At `size`, or smaller when only a preview was asked for.
    pub pixels: Pixels,
    pub orientation: Orientation,
    /// ICC profile, unless the picture is sRGB already.
    pub profile: Option<Vec<u8>>,
    pub format: &'static str,
    /// More than one entry for animations.
    pub frames: Vec<Frame>,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
}

impl Decoded {
    pub fn is_full(&self) -> bool {
        let (w, h) = self.size;
        (self.pixels.w, self.pixels.h) == (w, h) || self.pixels.w.max(self.pixels.h) >= MAX_SIDE
    }
}

pub fn factory() -> Result<IWICImagingFactory> {
    // SAFETY: COM is initialised on every thread that gets here.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

pub fn format_name(g: &GUID, path: &Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match *g {
        x if x == GUID_ContainerFormatJpeg => "JPEG",
        x if x == GUID_ContainerFormatPng => "PNG",
        x if x == GUID_ContainerFormatGif => "GIF",
        x if x == GUID_ContainerFormatBmp => "BMP",
        x if x == GUID_ContainerFormatTiff => "TIFF",
        x if x == GUID_ContainerFormatIco => "ICO",
        x if x == GUID_ContainerFormatWebp => "WebP",
        x if x == GUID_ContainerFormatDds => "DDS",
        x if x == GUID_ContainerFormatWmp => "JPEG XR",
        x if x == GUID_ContainerFormatHeif && ext == "avif" => "AVIF",
        x if x == GUID_ContainerFormatHeif => "HEIC",
        _ if ext == "jxl" => "JPEG XL",
        _ => "RAW",
    }
}

pub fn size_of(src: &IWICBitmapSource) -> Result<(u32, u32)> {
    let (mut w, mut h) = (0, 0);
    // SAFETY: both pointers are valid for the call.
    unsafe { src.GetSize(&mut w, &mut h)? };
    Ok((w, h))
}

/// Largest size with the same proportions that fits `bound`; never enlarges.
fn fit((w, h): (u32, u32), bound: (u32, u32)) -> (u32, u32) {
    let k = (bound.0 as f64 / w as f64).min(bound.1 as f64 / h as f64);
    if k >= 1.0 {
        return (w, h);
    }
    let side = |v: u32| ((v as f64 * k).round() as u32).max(1);
    (side(w), side(h))
}

fn read(src: &IWICBitmapSource) -> Result<Pixels> {
    let (w, h) = size_of(src)?;
    let mut data = vec![0u8; w as usize * h as usize * 4];
    // SAFETY: the buffer holds `h` rows of `w * 4` bytes; the source is 32-bit.
    unsafe { src.CopyPixels(std::ptr::null(), w * 4, &mut data)? };
    Ok(Pixels { w, h, data })
}

pub fn convert(
    f: &IWICImagingFactory,
    src: &IWICBitmapSource,
    format: &GUID,
) -> Result<IWICBitmapSource> {
    // SAFETY: plain COM calls on live objects.
    unsafe {
        let c = f.CreateFormatConverter()?;
        c.Initialize(
            src,
            format,
            WICBitmapDitherTypeNone,
            None::<&IWICPalette>,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        c.cast()
    }
}

/// A copy that is no longer than `side`.
pub fn shrunk(f: &IWICImagingFactory, p: &Pixels, side: u32) -> Result<Pixels> {
    if p.w.max(p.h) <= side {
        return Ok(p.clone());
    }
    let (w, h) = fit((p.w, p.h), (side, side));
    read(&scale(f, &source(f, p)?, (w, h))?)
}

/// Pixels as a picture of their own.
pub fn source(f: &IWICImagingFactory, p: &Pixels) -> Result<IWICBitmapSource> {
    // SAFETY: plain COM call on a live object; the data matches the size.
    unsafe {
        let format = &GUID_WICPixelFormat32bppPBGRA;
        f.CreateBitmapFromMemory(p.w, p.h, format, p.w * 4, &p.data)?.cast()
    }
}

pub fn from_icon(f: &IWICImagingFactory, icon: HICON) -> Result<Pixels> {
    // SAFETY: the caller owns the icon, which is only read.
    let src: IWICBitmapSource = unsafe { f.CreateBitmapFromHICON(icon)?.cast()? };
    read(&convert(f, &src, &GUID_WICPixelFormat32bppPBGRA)?)
}

fn scale(
    f: &IWICImagingFactory,
    src: &IWICBitmapSource,
    (w, h): (u32, u32),
) -> Result<IWICBitmapSource> {
    // SAFETY: plain COM calls on live objects.
    unsafe {
        let s = f.CreateBitmapScaler()?;
        let larger = size_of(src)?.0 < w;
        let mode = if larger {
            WICBitmapInterpolationModeHighQualityCubic
        } else {
            WICBitmapInterpolationModeFant
        };
        s.Initialize(src, w, h, mode)?;
        s.cast()
    }
}

pub fn metadata(reader: &IWICMetadataQueryReader, name: PCWSTR) -> Option<PROPVARIANT> {
    let mut v = PROPVARIANT::default();
    // SAFETY: `v` is a valid, initialised PROPVARIANT.
    unsafe { reader.GetMetadataByName(name, &mut v).ok()? };
    Some(v)
}

pub fn open(f: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapDecoder> {
    // SAFETY: the string outlives the call.
    unsafe {
        f.CreateDecoderFromFilename(
            &HSTRING::from(path.as_os_str()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )
    }
}

/// The frame to show: icons hold several sizes, of which the largest is wanted.
pub fn main_frame(d: &IWICBitmapDecoder, container: &GUID) -> Result<IWICBitmapFrameDecode> {
    // SAFETY: plain COM calls on live objects.
    unsafe {
        if *container != GUID_ContainerFormatIco {
            return d.GetFrame(0);
        }
        let mut best = d.GetFrame(0)?;
        for n in 1..d.GetFrameCount()? {
            let frame = d.GetFrame(n)?;
            if size_of(&frame.cast()?)?.0 > size_of(&best.cast()?)?.0 {
                best = frame;
            }
        }
        Ok(best)
    }
}

pub fn orientation(frame: &IWICBitmapFrameDecode, container: &GUID) -> Orientation {
    // The HEIF decoder returns upright pixels already; the EXIF value next to
    // them is informative only and applying it would turn them twice.
    if *container == GUID_ContainerFormatHeif {
        return Orientation::default();
    }
    // SAFETY: plain COM call on a live object.
    let reader = unsafe { frame.GetMetadataQueryReader() };
    reader
        .ok()
        .and_then(|r| metadata(&r, w!("System.Photo.Orientation")))
        .and_then(|v| u16::try_from(&v).ok())
        .map(Orientation::from_exif)
        .unwrap_or_default()
}

/// The embedded RGB profile, if it says anything else than sRGB.
pub fn profile(f: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Option<Vec<u8>> {
    // SAFETY: the slices describe valid memory for each call.
    unsafe {
        let mut contexts = [f.CreateColorContext().ok(), f.CreateColorContext().ok()];
        let mut count = 0;
        frame.GetColorContexts(&mut contexts, &mut count).ok()?;
        for c in contexts.iter().take(count as usize).flatten() {
            if c.GetType().ok()? != WICColorContextProfile {
                continue;
            }
            let mut len = 0;
            let _ = c.GetProfileBytes(&mut [], &mut len);
            if len < 128 {
                continue;
            }
            let mut icc = vec![0u8; len as usize];
            c.GetProfileBytes(&mut icc, &mut len).ok()?;
            if &icc[16..20] == b"RGB " && !names_srgb(&icc) {
                return Some(icc);
            }
        }
        None
    }
}

/// Whether the profile calls itself sRGB, in ASCII or UTF-16.
fn names_srgb(icc: &[u8]) -> bool {
    icc.windows(4).any(|w| w == b"sRGB") || icc.windows(8).any(|w| w == b"\0s\0R\0G\0B")
}

/// The pixels of a picture in another size, or in its own.
pub fn resized(f: &IWICImagingFactory, src: &IWICBitmapSource, want: (u32, u32)) -> Result<Pixels> {
    let bgra = &GUID_WICPixelFormat32bppPBGRA;
    if want == size_of(src)? {
        return read(&convert(f, src, bgra)?);
    }
    // SAFETY: plain COM call on a live object.
    let format = unsafe { src.GetPixelFormat()? };
    let opaque =
        [GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat8bppGray, GUID_WICPixelFormat32bppCMYK]
            .contains(&format);
    if opaque {
        // Scaling the decoder's own output lets JPEG skip most of the work.
        read(&convert(f, &scale(f, src, want)?, bgra)?)
    } else {
        // Transparent edges only average correctly once premultiplied.
        read(&scale(f, &convert(f, src, bgra)?, want)?)
    }
}

/// A picture from the contents of a file, with its longer side at most `side`.
pub fn from_memory(
    f: &IWICImagingFactory,
    data: &[u8],
    side: u32,
) -> Result<(Pixels, Option<Vec<u8>>)> {
    let (frame, _) = first_of(f, data)?;
    let src: IWICBitmapSource = frame.cast()?;
    let size = fit(size_of(&src)?, (side, side));
    Ok((resized(f, &src, size)?, profile(f, &frame)))
}

/// The same for a file, upright. Meanwhile, the file can be replaced or deleted.
pub fn without_lock(f: &IWICImagingFactory, path: &Path, side: u32) -> Result<Pixels> {
    let data = std::fs::read(path)?;
    let (frame, container) = first_of(f, &data)?;
    let src: IWICBitmapSource = frame.cast()?;
    let pixels = resized(f, &src, fit(size_of(&src)?, (side, side)))?;
    Ok(pixels.oriented(orientation(&frame, &container)))
}

/// The frame to show, which must not outlive the data.
fn first_of(f: &IWICImagingFactory, data: &[u8]) -> Result<(IWICBitmapFrameDecode, GUID)> {
    // SAFETY: the stream only reads.
    unsafe {
        let stream = f.CreateStream()?;
        stream.InitializeFromMemory(data)?;
        let d =
            f.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let container = d.GetContainerFormat()?;
        Ok((main_frame(&d, &container)?, container))
    }
}

/// Decodes a picture, no larger than `bound` if one is given.
pub fn decode(
    f: &IWICImagingFactory,
    path: &Path,
    bound: Option<(u32, u32)>,
) -> std::result::Result<Decoded, String> {
    decode_inner(f, path, bound).map_err(|e| e.message())
}

fn decode_inner(f: &IWICImagingFactory, path: &Path, bound: Option<(u32, u32)>) -> Result<Decoded> {
    let meta = std::fs::metadata(path)?;
    let d = open(f, path)?;
    // SAFETY: plain COM calls on live objects.
    let (container, count) = unsafe { (d.GetContainerFormat()?, d.GetFrameCount()?) };
    let frame = main_frame(&d, &container)?;
    let src: IWICBitmapSource = frame.cast()?;
    let mut size = size_of(&src)?;
    let orientation = orientation(&frame, &container);

    let mut frames = Vec::new();
    if container == GUID_ContainerFormatGif && count > 1 {
        frames = animation(f, &d, count, None).unwrap_or_default();
    }
    let pixels = if let Some(first) = frames.first() {
        size = (first.pixels.w, first.pixels.h);
        Pixels { w: size.0, h: size.1, data: Vec::new() }
    } else {
        let bound = bound.map_or((MAX_SIDE, MAX_SIDE), |b| orientation.apply_size(b));
        resized(f, &src, fit(size, bound))?
    };
    Ok(Decoded {
        size,
        pixels,
        orientation,
        profile: profile(f, &frame),
        format: format_name(&container, path),
        frames,
        bytes: meta.len(),
        modified: meta.modified().ok(),
    })
}

/// The frames of an animated GIF with a longer side of at most `side`. `None` if
/// it does not move or cannot be decoded.
pub fn small_animation(f: &IWICImagingFactory, path: &Path, side: u32) -> Option<Vec<Frame>> {
    let d = open(f, path).ok()?;
    // SAFETY: plain COM calls on live objects.
    let (container, count) = unsafe { (d.GetContainerFormat().ok()?, d.GetFrameCount().ok()?) };
    if container != GUID_ContainerFormatGif || count < 2 {
        return None;
    }
    animation(f, &d, count, Some(side))
}

fn shrink(f: &IWICImagingFactory, p: &Pixels, to: (u32, u32)) -> Result<Pixels> {
    // SAFETY: the buffer holds `h` rows of `w * 4` bytes and is copied.
    let src = unsafe {
        f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.data)?
    };
    read(&scale(f, &src.cast()?, to)?)
}

/// Composes the frames of an animated GIF, no larger than `side` if one is
/// given. `None` if it is broken or too large.
fn animation(
    f: &IWICImagingFactory,
    d: &IWICBitmapDecoder,
    count: u32,
    side: Option<u32>,
) -> Option<Vec<Frame>> {
    let num = |r: &IWICMetadataQueryReader, name| {
        metadata(r, name).and_then(|v| u32::try_from(&v).ok()).unwrap_or(0)
    };
    // SAFETY: plain COM calls on live objects.
    unsafe {
        let global = d.GetMetadataQueryReader().ok()?;
        let w = num(&global, w!("/logscrdesc/Width"));
        let h = num(&global, w!("/logscrdesc/Height"));
        let bytes = |(w, h): (u32, u32)| u64::from(w) * u64::from(h) * 4;
        if w == 0 || h == 0 || bytes((w, h)) > MAX_ANIMATION_BYTES {
            return None;
        }
        let size = match side {
            Some(side) => {
                let size = fit((w, h), (side, side));
                // A long one has to do with fewer pixels.
                let k = MAX_SMALL_BYTES as f64 / (bytes(size) * u64::from(count)) as f64;
                let side = f64::from(size.0.max(size.1)) * k.sqrt().min(1.0);
                fit(size, (side as u32, side as u32))
            }
            None => (w, h),
        };
        if side.is_none() && bytes(size) * u64::from(count) > MAX_ANIMATION_BYTES {
            return None;
        }
        let mut canvas = Pixels { w, h, data: vec![0; w as usize * h as usize * 4] };
        let mut frames = Vec::with_capacity(count as usize);
        for n in 0..count {
            let frame = d.GetFrame(n).ok()?;
            let r = frame.GetMetadataQueryReader().ok()?;
            let at = (num(&r, w!("/imgdesc/Left")), num(&r, w!("/imgdesc/Top")));
            // Browsers show frames that claim (almost) no duration for 100 ms.
            let hundredths = match num(&r, w!("/grctlext/Delay")) {
                0 | 1 => 10,
                v => v,
            };
            let disposal = num(&r, w!("/grctlext/Disposal"));
            let part = convert(f, &frame.cast().ok()?, &GUID_WICPixelFormat32bppPBGRA).ok()?;
            let part = read(&part).ok()?;
            let before = (disposal == 3).then(|| canvas.data.clone());
            blend(&mut canvas, &part, at);
            frames.push(Frame {
                pixels: if size == (w, h) {
                    canvas.clone()
                } else {
                    shrink(f, &canvas, size).ok()?
                },
                delay: Duration::from_millis(u64::from(hundredths) * 10),
            });
            match (disposal, before) {
                (2, _) => clear(&mut canvas, (part.w, part.h), at),
                (3, Some(data)) => canvas.data = data,
                _ => {}
            }
        }
        Some(frames)
    }
}

/// Copies the opaque pixels of `part`; GIF knows no partial transparency.
fn blend(canvas: &mut Pixels, part: &Pixels, (x0, y0): (u32, u32)) {
    for y in 0..part.h.min(canvas.h.saturating_sub(y0)) {
        for x in 0..part.w.min(canvas.w.saturating_sub(x0)) {
            let s = ((y * part.w + x) * 4) as usize;
            let t = (((y0 + y) * canvas.w + x0 + x) * 4) as usize;
            if part.data[s + 3] != 0 {
                canvas.data[t..t + 4].copy_from_slice(&part.data[s..s + 4]);
            }
        }
    }
}

fn clear(canvas: &mut Pixels, (w, h): (u32, u32), (x0, y0): (u32, u32)) {
    let end = x0.saturating_add(w).min(canvas.w);
    for y in y0..y0.saturating_add(h).min(canvas.h) {
        let row = (y * canvas.w * 4) as usize;
        if x0 < end {
            canvas.data[row + x0 as usize * 4..row + end as usize * 4].fill(0);
        }
    }
}

/// Number of steps from dark to bright in `Tones`.
pub const TONES: usize = 256;
/// How often red, green and blue are how bright in a picture, up to 1.
pub type Tones = [[f32; TONES]; 3];

impl Pixels {
    pub fn tones(&self) -> Option<Tones> {
        let all = self.data.as_chunks::<4>().0;
        // Some of them are enough. The odd step does not follow the columns.
        let step = (all.len() / 60_000) | 1;
        let mut out = [[0.0f32; TONES]; 3];
        for p in all.iter().step_by(step).filter(|p| p[3] > 200) {
            for (channel, v) in out.iter_mut().zip([p[2], p[1], p[0]]) {
                channel[usize::from(v)] += 1.0;
            }
        }
        // Plain black and white would dwarf everything else.
        let inner = out.iter().flat_map(|c| &c[1..TONES - 1]).copied().fold(0.0, f32::max);
        let most =
            if inner > 0.0 { inner } else { out.iter().flatten().copied().fold(0.0, f32::max) };
        out.iter_mut().flatten().for_each(|v| *v = (*v / most.max(1.0)).min(1.0));
        (most > 0.0).then_some(out)
    }

    /// How bright the picture is along its edges, 0 to 1.
    pub fn edge_brightness(&self) -> f32 {
        let (w, h) = (self.w as usize, self.h as usize);
        if w == 0 || h == 0 || self.data.len() < w * h * 4 {
            return 0.0;
        }
        let light = |x: usize, y: usize| {
            let p = &self.data[(y * w + x) * 4..][..3];
            (0.11 * f32::from(p[0]) + 0.59 * f32::from(p[1]) + 0.30 * f32::from(p[2])) / 255.0
        };
        // Some sixty points on every side are plenty.
        const POINTS: usize = 60;
        let along = |n: usize| (0..POINTS).map(move |i| i * (n - 1) / (POINTS - 1));
        let sum: f32 = along(w).map(|x| light(x, 0) + light(x, h - 1)).sum::<f32>()
            + along(h).map(|y| light(0, y) + light(w - 1, y)).sum::<f32>();
        sum / (4 * POINTS) as f32
    }

    /// Without the transparent margins around an icon; stays a square.
    pub fn trimmed(self) -> Self {
        let (w, h) = (self.w as usize, self.h as usize);
        let empty = |x: usize, y: usize| self.data[(y * w + x) * 4 + 3] < 8;
        let ring = |d: usize| {
            (d..w - d).all(|x| empty(x, d) && empty(x, h - 1 - d))
                && (d..h - d).all(|y| empty(d, y) && empty(w - 1 - d, y))
        };
        let margin = (0..w.min(h) / 3).take_while(|d| ring(*d)).count();
        if margin == 0 {
            return self;
        }
        let row = |y: usize| &self.data[(y * w + margin) * 4..(y * w + w - margin) * 4];
        let data = (margin..h - margin).flat_map(|y| row(y).iter().copied()).collect();
        Self { w: (w - 2 * margin) as u32, h: (h - 2 * margin) as u32, data }
    }

    /// Returns the picture turned upright, for uses outside our own renderer.
    pub fn oriented(self, o: Orientation) -> Self {
        if o == Orientation::default() {
            return self;
        }
        let (w, h) = o.apply_size((self.w, self.h));
        let mut data = vec![0u8; self.data.len()];
        for y in 0..self.h {
            for x in 0..self.w {
                let mx = if o.mirror { self.w - 1 - x } else { x };
                let (tx, ty) = match o.turns {
                    0 => (mx, y),
                    1 => (self.h - 1 - y, mx),
                    2 => (self.w - 1 - mx, self.h - 1 - y),
                    _ => (y, self.w - 1 - mx),
                };
                let s = (y as usize * self.w as usize + x as usize) * 4;
                let t = (ty as usize * w as usize + tx as usize) * 4;
                data[t..t + 4].copy_from_slice(&self.data[s..s + 4]);
            }
        }
        Self { w, h, data }
    }
}

/// What the camera wrote into the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Exif {
    /// Year, month, day, hour, minute.
    pub taken: Option<[u16; 5]>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub aperture: Option<f64>,
    /// Seconds.
    pub exposure: Option<f64>,
    pub iso: Option<u32>,
    pub focal: Option<f64>,
    /// What that would be on 35 mm film.
    pub focal_35: Option<f64>,
    /// Exposure compensation.
    pub bias: Option<f64>,
    pub flash: Option<bool>,
    /// Latitude and longitude.
    pub place: Option<(f64, f64)>,
}

pub fn exif(f: &IWICImagingFactory, path: &Path) -> Exif {
    let reader = open(f, path)
        // SAFETY: plain COM calls on live objects.
        .and_then(|d| unsafe { d.GetFrame(0)?.GetMetadataQueryReader() });
    let Ok(r) = reader else { return Exif::default() };
    let text = |name| {
        let s = metadata(&r, name)?.to_string();
        let s = s.trim().trim_end_matches('\0').trim().to_owned();
        (!s.is_empty()).then_some(s)
    };
    let real = |name| {
        metadata(&r, name)
            .and_then(|v| f64::try_from(&v).ok())
            .filter(|v| v.is_finite() && *v > 0.0)
    };
    // Degrees, minutes and seconds, and the direction in which they count. The
    // former are pairs of numbers, to be divided by each other.
    let angle = |[in_jpeg, elsewhere]: [PCWSTR; 2], sides: [PCWSTR; 2], negative, most: f64| {
        let v = metadata(&r, in_jpeg).or_else(|| metadata(&r, elsewhere))?;
        let (mut parts, mut n) = ([0u64; 3], 0);
        // SAFETY: the count is that of `parts`, and all pointers are valid.
        unsafe { PropVariantToUInt64Vector(&v, &mut parts, &mut n).ok()? };
        let one = |v: u64| match (v as u32, (v >> 32) as u32) {
            (0, _) => 0.0,
            (a, b) => f64::from(a) / f64::from(b),
        };
        let v = one(parts[0]) + one(parts[1]) / 60.0 + one(parts[2]) / 3600.0;
        let side = sides.into_iter().find_map(text)?;
        let v = if side.starts_with(negative) { -v } else { v };
        (v.is_finite() && v.abs() <= most).then_some(v)
    };
    let latitude = angle(
        [w!("/app1/ifd/gps/{ushort=2}"), w!("/ifd/gps/{ushort=2}")],
        [w!("/app1/ifd/gps/{ushort=1}"), w!("/ifd/gps/{ushort=1}")],
        'S',
        90.0,
    );
    let longitude = angle(
        [w!("/app1/ifd/gps/{ushort=4}"), w!("/ifd/gps/{ushort=4}")],
        [w!("/app1/ifd/gps/{ushort=3}"), w!("/ifd/gps/{ushort=3}")],
        'W',
        180.0,
    );
    let maker = text(w!("System.Photo.CameraManufacturer"));
    let model = text(w!("System.Photo.CameraModel"));
    Exif {
        taken: [
            w!("/app1/ifd/exif/{ushort=36867}"),
            w!("/ifd/exif/{ushort=36867}"),
            w!("/ifd/{ushort=36867}"),
        ]
        .into_iter()
        .find_map(|n| parse_date(&text(n)?)),
        camera: match (maker, model) {
            (Some(a), Some(b)) => Some(camera_name(&a, &b)),
            (a, b) => a.or(b),
        },
        lens: text(w!("System.Photo.LensModel")),
        aperture: real(w!("System.Photo.FNumber")),
        exposure: real(w!("System.Photo.ExposureTime")),
        iso: metadata(&r, w!("System.Photo.ISOSpeed")).and_then(|v| u32::try_from(&v).ok()),
        focal: real(w!("System.Photo.FocalLength")),
        focal_35: real(w!("System.Photo.FocalLengthInFilm")),
        bias: metadata(&r, w!("System.Photo.ExposureBias"))
            .and_then(|v| f64::try_from(&v).ok())
            .filter(|v| v.is_finite()),
        // The lowest bit says whether it fired, the others why.
        flash: metadata(&r, w!("System.Photo.Flash"))
            .and_then(|v| u32::try_from(&v).ok())
            .map(|v| v & 1 == 1),
        // Zero twice is in the sea, and what is written if nothing is known.
        place: latitude.zip(longitude).filter(|p| *p != (0.0, 0.0)),
    }
}

/// "Canon" + "Canon EOS R5" is "Canon EOS R5", not "Canon Canon EOS R5".
fn camera_name(maker: &str, model: &str) -> String {
    let brand = maker.split_whitespace().next().unwrap_or("");
    if model.to_lowercase().starts_with(&brand.to_lowercase()) {
        model.to_owned()
    } else {
        format!("{maker} {model}")
    }
}

/// EXIF writes dates as "2026:12:22 01:20:13".
fn parse_date(s: &str) -> Option<[u16; 5]> {
    let mut parts = s.split([':', ' ', '-', 'T']).map(|p| p.parse::<u16>().ok());
    let mut out = [0; 5];
    for v in &mut out {
        *v = parts.next()??;
    }
    let [y, m, d, h, min] = out;
    (y > 1800 && (1..=12).contains(&m) && (1..=31).contains(&d) && h < 24 && min < 60)
        .then_some(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A JPEG file with what a camera and its GPS receiver would write.
    pub fn photo(f: &IWICImagingFactory, p: Pixels) -> Vec<u8> {
        const TEXT: u16 = 2;
        const SHORT: u16 = 3;
        const LONG: u16 = 4;
        const RATIO: u16 = 5;
        const SIGNED_RATIO: u16 = 10;
        let ratios = |all: &[(u32, u32)]| -> Vec<u8> {
            all.iter().flat_map(|(a, b)| [a.to_le_bytes(), b.to_le_bytes()].concat()).collect()
        };
        let short = |v: u16| v.to_le_bytes().to_vec();
        type Tag = (u16, u16, u32, Vec<u8>);
        // The directory, and behind it what does not fit into its entries.
        let directory = |at: usize, tags: &[Tag]| {
            let mut data = at + 2 + tags.len() * 12 + 4;
            let (mut out, mut behind) = (short(tags.len() as u16), Vec::new());
            for (tag, kind, count, value) in tags {
                out.extend([tag.to_le_bytes(), kind.to_le_bytes()].concat());
                out.extend(count.to_le_bytes());
                let mut value = value.clone();
                if value.len() > 4 {
                    out.extend((data as u32).to_le_bytes());
                    data += value.len();
                    behind.extend(value);
                } else {
                    value.resize(4, 0);
                    out.extend(value);
                }
            }
            out.extend([0; 4]);
            out.extend(behind);
            out
        };
        let (camera, date) = (b"Canon EOS R5\0".to_vec(), b"2025:05:12 14:05:30\0".to_vec());
        let main = |exif: usize, gps: usize| {
            directory(
                8,
                &[
                    (0x010f, TEXT, 6, b"Canon\0".to_vec()),
                    (0x0110, TEXT, camera.len() as u32, camera.clone()),
                    (0x8769, LONG, 1, (exif as u32).to_le_bytes().to_vec()),
                    (0x8825, LONG, 1, (gps as u32).to_le_bytes().to_vec()),
                ],
            )
        };
        let exif_at = 8 + main(0, 0).len();
        let exif = directory(
            exif_at,
            &[
                (0x829a, RATIO, 1, ratios(&[(1, 250)])),
                (0x829d, RATIO, 1, ratios(&[(28, 10)])),
                (0x8827, SHORT, 1, short(400)),
                (0x9003, TEXT, date.len() as u32, date),
                (0x9204, SIGNED_RATIO, 1, ratios(&[(7, 10)])),
                (0x9209, SHORT, 1, short(1)),
                (0x920a, RATIO, 1, ratios(&[(50, 1)])),
                (0xa405, SHORT, 1, short(75)),
            ],
        );
        let gps_at = exif_at + exif.len();
        let gps = directory(
            gps_at,
            &[
                (1, TEXT, 2, b"N\0".to_vec()),
                (2, RATIO, 3, ratios(&[(55, 1), (45, 1), (18, 1)])),
                (3, TEXT, 2, b"W\0".to_vec()),
                (4, RATIO, 3, ratios(&[(37, 1), (30, 1), (0, 1)])),
            ],
        );
        let tiff = [b"II*\0\x08\0\0\0".to_vec(), main(exif_at, gps_at), exif, gps].concat();
        let jpeg = crate::export::jpeg(f, p, None, 90).unwrap();
        let length = (tiff.len() as u16 + 8).to_be_bytes();
        [&jpeg[..2], &[0xff, 0xe1], &length, b"Exif\0\0", &tiff, &jpeg[2..]].concat()
    }

    #[test]
    fn what_a_camera_writes() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let f = factory().unwrap();
        let path = std::env::temp_dir().join(format!("mite-exif-{}.jpg", std::process::id()));
        std::fs::write(&path, photo(&f, sample())).unwrap();
        let e = exif(&f, &path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(e.camera.as_deref(), Some("Canon EOS R5"));
        assert_eq!(e.taken, Some([2025, 5, 12, 14, 5]));
        assert_eq!(
            (e.iso, e.flash, e.focal, e.focal_35),
            (Some(400), Some(true), Some(50.0), Some(75.0))
        );
        assert!((e.bias.unwrap() - 0.7).abs() < 1e-6 && (e.aperture.unwrap() - 2.8).abs() < 1e-6);
        let (lat, lon) = e.place.unwrap();
        assert!((lat - 55.755).abs() < 1e-6 && (lon + 37.5).abs() < 1e-6, "{lat} {lon}");
    }

    #[test]
    fn dark_and_bright() {
        let p = Pixels { w: 4, h: 1, data: [[0, 0, 128, 255]; 4].concat() };
        let [red, green, _] = p.tones().unwrap();
        assert_eq!((red[128], red[0], green[0]), (1.0, 0.0, 1.0));
        assert!(Pixels::default().tones().is_none());
    }

    /// 2x3 picture whose pixels carry their own index.
    fn sample() -> Pixels {
        Pixels { w: 2, h: 3, data: (0..6u8).flat_map(|n| [n; 4]).collect() }
    }

    fn ids(p: &Pixels) -> Vec<u8> {
        p.data.chunks(4).map(|c| c[0]).collect()
    }

    #[test]
    fn every_exif_orientation_comes_out_upright() {
        // Stored rows: 0 1 / 2 3 / 4 5
        let expect: [(u16, u32, [u8; 6]); 8] = [
            (1, 2, [0, 1, 2, 3, 4, 5]),
            (2, 2, [1, 0, 3, 2, 5, 4]),
            (3, 2, [5, 4, 3, 2, 1, 0]),
            (4, 2, [4, 5, 2, 3, 0, 1]),
            (5, 3, [0, 2, 4, 1, 3, 5]),
            (6, 3, [4, 2, 0, 5, 3, 1]),
            (7, 3, [5, 3, 1, 4, 2, 0]),
            (8, 3, [1, 3, 5, 0, 2, 4]),
        ];
        for (exif, w, want) in expect {
            let p = sample().oriented(Orientation::from_exif(exif));
            assert_eq!((p.w, ids(&p)), (w, want.to_vec()), "orientation {exif}");
        }
    }

    #[test]
    fn bright_edges() {
        let mut p = Pixels { w: 9, h: 7, data: vec![255; 9 * 7 * 4] };
        assert!(p.edge_brightness() > 0.99);
        // What is inside does not count.
        p.data[(3 * 9 + 4) * 4..][..4].fill(0);
        assert!(p.edge_brightness() > 0.99);
        p.data.fill(0);
        assert_eq!(p.edge_brightness(), 0.0);
        assert_eq!(Pixels::default().edge_brightness(), 0.0);
    }

    #[test]
    fn previews_keep_proportions_and_never_grow() {
        assert_eq!(fit((6000, 4000), (1920, 1080)), (1620, 1080));
        assert_eq!(fit((100, 50), (1920, 1080)), (100, 50));
        assert_eq!(fit((100_000, 1), (1000, 1000)), (1000, 1));
    }

    #[test]
    fn camera_names_do_not_repeat_the_brand() {
        assert_eq!(camera_name("Canon", "Canon EOS R5"), "Canon EOS R5");
        assert_eq!(camera_name("NIKON CORPORATION", "NIKON Z 6"), "NIKON Z 6");
        assert_eq!(camera_name("Apple", "iPhone 17"), "Apple iPhone 17");
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("2026:12:22 01:20:13"), Some([2026, 12, 22, 1, 20]));
        assert_eq!(parse_date("0000:00:00 00:00:00"), None);
        assert_eq!(parse_date("yesterday"), None);
    }

    #[test]
    fn gif_frames_stay_inside_the_canvas() {
        let mut canvas = Pixels { w: 2, h: 2, data: vec![0; 16] };
        let part = Pixels { w: 2, h: 2, data: vec![255; 16] };
        blend(&mut canvas, &part, (1, 1));
        assert_eq!(ids(&canvas), [0, 0, 0, 255]);
        clear(&mut canvas, (9, 9), (1, 1));
        assert_eq!(ids(&canvas), [0; 4]);
    }
}
