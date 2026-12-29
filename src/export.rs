//! Writes pictures in other formats and sizes, into memory.
//!
//! Runs on worker threads. What comes out is what will be in the file, so its
//! size is known and it can be looked at before anything is saved.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use windows::Win32::Foundation::E_OUTOFMEMORY;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{
    CreateStreamOnHGlobal, IPropertyBag2, PROPBAG2,
};
use windows::Win32::System::Com::{IStream, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, HSTRING, Interface, PWSTR, Result, w};

use crate::decode::{self, Orientation, Pixels};
use crate::drawing::{self, Layer};

/// Longer side of what is shown before saving, and of what is enlarged there.
pub const SHOWN: u32 = 1400;
pub const SHOWN_LARGE: u32 = 6000;
/// Pictures can be enlarged up to this many pixels.
const MOST: f64 = 100e6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Jpeg,
    Png,
    Tiff,
    Bmp,
}

impl Format {
    pub const ALL: [Self; 4] = [Self::Jpeg, Self::Png, Self::Tiff, Self::Bmp];

    pub fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "JPEG",
            Self::Png => "PNG",
            Self::Tiff => "TIFF",
            Self::Bmp => "BMP",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Tiff => "tif",
            Self::Bmp => "bmp",
        }
    }

    /// What a picture in the format of this name is best saved as.
    pub fn suited(name: &str) -> Self {
        match name {
            // Few colours or transparency, as likely as not.
            "GIF" | "ICO" => Self::Png,
            _ => Self::of(name).unwrap_or(Self::Jpeg),
        }
    }

    /// The one that decoding calls by this name, if it can be written.
    pub fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }

    pub fn holds_exif(self) -> bool {
        matches!(self, Self::Jpeg | Self::Tiff)
    }

    pub fn holds_transparency(self) -> bool {
        matches!(self, Self::Png | Self::Tiff)
    }

    fn container(self) -> GUID {
        match self {
            Self::Jpeg => GUID_ContainerFormatJpeg,
            Self::Png => GUID_ContainerFormatPng,
            Self::Tiff => GUID_ContainerFormatTiff,
            Self::Bmp => GUID_ContainerFormatBmp,
        }
    }
}

/// What is to be written.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Plan {
    pub path: PathBuf,
    /// Extra quarter turns.
    pub turns: u8,
    pub format: Format,
    /// Of a JPEG, up to 100.
    pub quality: u8,
    /// Of the upright picture; nothing if it is to stay as large as it is.
    pub size: (u32, u32),
    /// Keep what the camera wrote.
    pub exif: bool,
    /// What was drawn on it.
    pub layer: Option<Layer>,
}

/// The pixels to be written: upright and in the right size.
struct Upright {
    path: PathBuf,
    turns: u8,
    layer: Option<Layer>,
    pixels: Pixels,
    opaque: bool,
    profile: Option<Vec<u8>>,
    dpi: (f64, f64),
    /// The file holds nothing but this picture.
    single: bool,
}

/// These are kept while only the quality changes: that is much quicker.
#[derive(Clone)]
pub struct Ready(Arc<Upright>);

impl Ready {
    pub fn suits(&self, plan: &Plan) -> bool {
        let r = &self.0;
        let same = r.path == plan.path && r.turns == plan.turns && r.layer == plan.layer;
        same && (r.pixels.w, r.pixels.h) == plan.size
    }

    pub fn single(&self) -> bool {
        self.0.single
    }
}

impl PartialEq for Ready {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Ready {}
impl std::hash::Hash for Ready {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}
impl std::fmt::Debug for Ready {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Ready({}, {:?})", self.0.path.display(), (self.0.pixels.w, self.0.pixels.h))
    }
}

/// A finished file, and what it looks like.
pub struct Sample {
    pub data: Arc<Vec<u8>>,
    pub ready: Ready,
    pub pixels: Pixels,
    pub profile: Option<Vec<u8>>,
    /// The longer side it was made for.
    pub shown: u32,
}

/// The size with one side given, in the proportions of `from` and within limits.
pub fn sized(from: (u32, u32), side: usize, length: u32) -> (u32, u32) {
    let (w, h) = (f64::from(from.0.max(1)), f64::from(from.1.max(1)));
    let k = f64::from(length) / if side == 0 { w } else { h };
    // The formats end at 65535, but larger ones may stay as they are.
    let most = (MOST / (w * h)).sqrt().min(65_000.0 / w.max(h)).max(1.0);
    let k = k.min(most);
    let one = |v: f64| ((v * k).round() as u32).max(1);
    (one(w), one(h))
}

/// Beside `path` with another extension, under a name that is not taken.
pub fn free_name(path: &Path, format: Format) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let names = (1u32..).map(|n| match n {
        1 => format!("{stem}.{}", format.extension()),
        _ => format!("{stem} ({n}).{}", format.extension()),
    });
    let mut free = names.map(|n| path.with_file_name(n)).filter(|p| !p.exists());
    free.next().unwrap_or_default()
}

pub fn encode(
    f: &IWICImagingFactory,
    plan: &Plan,
    ready: Option<Ready>,
    shown: u32,
) -> std::result::Result<Sample, String> {
    let run = || {
        let ready = match ready.filter(|r| r.suits(plan)) {
            Some(r) => r,
            None => Ready(Arc::new(load(f, plan)?)),
        };
        let data = write(f, plan, &ready.0)?;
        let (pixels, profile) = decode::from_memory(f, &data, shown)?;
        Ok(Sample { data: Arc::new(data), ready, pixels, profile, shown })
    };
    run().map_err(|e: windows::core::Error| e.message())
}

/// The picture with everything that is on it, not yet as a file.
pub fn flat(f: &IWICImagingFactory, plan: &Plan) -> Result<Pixels> {
    load(f, plan).map(|from| from.pixels)
}

/// The same, not larger than [`SHOWN`], and with the profile its colours need.
pub fn proof(f: &IWICImagingFactory, plan: &Plan) -> Result<(Pixels, Option<Vec<u8>>)> {
    let (w, h) = plan.size;
    let side = usize::from(h > w);
    let size = if w.max(h) > SHOWN { sized(plan.size, side, SHOWN) } else { plan.size };
    load(f, &Plan { size, ..plan.clone() }).map(|from| (from.pixels, from.profile))
}

/// Pixels as a JPEG, for somebody who does not get the file itself.
pub fn jpeg(
    f: &IWICImagingFactory,
    pixels: Pixels,
    profile: Option<Vec<u8>>,
    quality: u8,
) -> Result<Vec<u8>> {
    let path = PathBuf::new();
    let size = (pixels.w, pixels.h);
    let plan = Plan {
        path: path.clone(),
        turns: 0,
        format: Format::Jpeg,
        quality,
        size,
        exif: false,
        layer: None,
    };
    let from = Upright {
        path,
        turns: 0,
        layer: None,
        opaque: is_opaque(&pixels),
        pixels,
        profile,
        dpi: (96.0, 96.0),
        single: true,
    };
    write(f, &plan, &from)
}

fn is_opaque(p: &Pixels) -> bool {
    p.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255)
}

fn load(f: &IWICImagingFactory, plan: &Plan) -> Result<Upright> {
    let layer = plan.layer.as_ref().map(|l| &l.0);
    if let Some(base) = layer.and_then(|l| l.base.as_ref()) {
        let size = (base.pixels.w, base.pixels.h);
        let how = base.orientation.rotated(plan.turns);
        let src = decode::source(f, &base.pixels)?;
        let mut pixels = decode::resized(f, &src, how.apply_size(plan.size))?.oriented(how);
        drawing::draw_on(f, &mut pixels, &layer.unwrap().strokes, size, how)?;
        return Ok(Upright {
            path: plan.path.clone(),
            turns: plan.turns,
            layer: plan.layer.clone(),
            opaque: is_opaque(&pixels),
            pixels,
            profile: base.profile.clone(),
            dpi: (96.0, 96.0),
            // Never takes the place of the file it was found in.
            single: false,
        });
    }
    let recipe = layer.and_then(|l| l.recipe.as_ref());
    let d = decode::open(f, &plan.path)?;
    // SAFETY: plain COM calls on live objects.
    let (container, count) = unsafe { (d.GetContainerFormat()?, d.GetFrameCount()?) };
    let frame = decode::main_frame(&d, &container)?;
    let src: IWICBitmapSource = frame.cast()?;
    let how: Orientation = decode::orientation(&frame, &container).rotated(plan.turns);
    let whole = decode::size_of(&src)?;
    // What is edited is only made smaller in the end.
    let want = if recipe.is_some() { whole } else { how.apply_size(plan.size) };
    if u32::try_from(u64::from(want.0) * u64::from(want.1) * 4).is_err() {
        return Err(E_OUTOFMEMORY.into());
    }
    let mut pixels = decode::resized(f, &src, want)?.oriented(how);
    if let Some(layer) = layer {
        drawing::draw_on(f, &mut pixels, &layer.strokes, whole, how)?;
    }
    if let Some(recipe) = recipe {
        pixels = recipe.finished(f, pixels)?;
        if plan.size != (0, 0) && plan.size != (pixels.w, pixels.h) {
            pixels = decode::resized(f, &decode::source(f, &pixels)?, plan.size)?;
        }
    }
    let (mut x, mut y) = (0.0, 0.0);
    // SAFETY: both pointers are valid for the call.
    let known = unsafe { src.GetResolution(&mut x, &mut y) }.is_ok() && x > 1.0 && y > 1.0;
    Ok(Upright {
        path: plan.path.clone(),
        turns: plan.turns,
        layer: plan.layer.clone(),
        opaque: is_opaque(&pixels),
        pixels,
        profile: decode::profile(f, &frame),
        dpi: if known { how.apply_size((x, y)) } else { (96.0, 96.0) },
        single: count == 1,
    })
}

fn write(f: &IWICImagingFactory, plan: &Plan, from: &Upright) -> Result<Vec<u8>> {
    let p = &from.pixels;
    let through = !from.opaque && plan.format.holds_transparency();
    let white;
    let data = if from.opaque || through {
        &p.data
    } else {
        // Premultiplied: adding what is missing puts the picture on white.
        let on_white = |p: &[u8; 4]| [0, 1, 2, 3].map(|i| p[i].saturating_add(255 - p[3]));
        white = p.data.as_chunks::<4>().0.iter().flat_map(on_white).collect::<Vec<u8>>();
        &white
    };
    // SAFETY: plain COM calls on live objects; the data matches the size, and
    // strings and options outlive the calls they are used in.
    unsafe {
        let bitmap =
            f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, data)?;
        let mut format =
            if through { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
        let mut source: IWICBitmapSource = bitmap.cast()?;
        let context = |icc: &[u8]| -> Result<IWICColorContext> {
            let c = f.CreateColorContext()?;
            c.InitializeFromMemory(icc)?;
            Ok(c)
        };
        let mut profile = from.profile.as_deref().and_then(|icc| context(icc).ok());
        if plan.format == Format::Bmp
            && let Some(own) = profile.take()
        {
            // Nobody looks for a profile in there.
            let srgb = f.CreateColorContext()?;
            srgb.InitializeFromExifColorSpace(1)?;
            let t = f.CreateColorTransformer()?;
            source = decode::convert(f, &source, &GUID_WICPixelFormat32bppBGRA)?;
            t.Initialize(&source, &own, &srgb, &GUID_WICPixelFormat24bppBGR)?;
            source = t.cast()?;
        }

        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
        let encoder = f.CreateEncoder(&plan.format.container(), std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None::<IPropertyBag2>);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or(E_OUTOFMEMORY)?;
        if let Some(options) = options.as_ref().filter(|_| plan.format == Format::Jpeg) {
            let name = w!("ImageQuality");
            let option = PROPBAG2 { pstrName: PWSTR(name.0 as *mut _), ..Default::default() };
            options.Write(1, &option, &VARIANT::from(f32::from(plan.quality) / 100.0))?;
        }
        frame.Initialize(options.as_ref())?;
        frame.SetSize(p.w, p.h)?;
        frame.SetResolution(from.dpi.0, from.dpi.1)?;
        frame.SetPixelFormat(&mut format)?;
        if let Some(c) = profile {
            let _ = frame.SetColorContexts(&[Some(c)]);
        }
        if plan.exif && plan.format.holds_exif() {
            // Without it, the picture is still worth having.
            let _ = copy_exif(f, plan, &frame);
        }
        frame.WriteSource(&decode::convert(f, &source, &format)?, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        contents(&stream)
    }
}

fn contents(stream: &IStream) -> Result<Vec<u8>> {
    let mut length = 0u64;
    // SAFETY: the buffer is as long as the call is told.
    unsafe {
        stream.Seek(0, STREAM_SEEK_END, Some(&mut length))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut data = vec![0u8; length as usize];
        let mut read = 0u32;
        let size = u32::try_from(length)?;
        stream.Read(data.as_mut_ptr().cast(), size, Some(&mut read)).ok()?;
        data.truncate(read as usize);
        Ok(data)
    }
}

/// Copies what tells about the picture, but not what would be wrong now, like
/// its orientation and size.
fn copy_exif(f: &IWICImagingFactory, plan: &Plan, to: &IWICBitmapFrameEncode) -> Result<()> {
    const MAIN: [u16; 6] = [270, 271, 272, 306, 315, 33432];
    const EXIF: [u16; 25] = [
        33434, 33437, 34850, 34855, 36864, 36867, 36868, 36880, 36881, 37377, 37378, 37379, 37380,
        37381, 37382, 37383, 37384, 37385, 37386, 41986, 41987, 41989, 42034, 42035, 42036,
    ];
    let d = decode::open(f, &plan.path)?;
    // SAFETY: plain COM calls on live objects.
    let (reader, writer, jpeg) = unsafe {
        let jpeg = d.GetContainerFormat()? == GUID_ContainerFormatJpeg;
        (d.GetFrame(0)?.GetMetadataQueryReader()?, to.GetMetadataQueryWriter()?, jpeg)
    };
    let root = |jpeg: bool| if jpeg { "/app1/ifd" } else { "/ifd" };
    let (from, to) = (root(jpeg), root(plan.format == Format::Jpeg));
    let copy = |inside: &str, tag: u16| {
        let name = |root: &str| HSTRING::from(format!("{root}{inside}/{{ushort={tag}}}"));
        if let Some(v) = decode::metadata(&reader, windows::core::PCWSTR(name(from).as_ptr())) {
            // SAFETY: name and value outlive the call.
            let _ = unsafe { writer.SetMetadataByName(&name(to), &v) };
        }
    };
    MAIN.into_iter().for_each(|tag| copy("", tag));
    EXIF.into_iter().for_each(|tag| copy("/exif", tag));
    (0..=31).for_each(|tag| copy("/gps", tag));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    fn factory() -> IWICImagingFactory {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        decode::factory().unwrap()
    }

    /// Red on the left and blue on the right, half of it transparent.
    fn upright(path: &Path, opaque: bool) -> Upright {
        let (w, h) = (80, 40);
        let pixel = |i: u32| match (i % w < w / 2, opaque) {
            (true, _) => [0, 0, 255, 255],
            (false, true) => [255, 0, 0, 255],
            (false, false) => [0, 0, 0, 0],
        };
        let data = (0..w * h).flat_map(pixel).collect();
        Upright {
            path: path.to_owned(),
            turns: 0,
            layer: None,
            pixels: Pixels { w, h, data },
            opaque,
            profile: None,
            dpi: (300.0, 300.0),
            single: true,
        }
    }

    fn near(p: &Pixels, x: u32, expected: [u8; 4]) {
        let at = ((p.h / 2 * p.w + x) * 4) as usize;
        let there = &p.data[at..at + 4];
        assert!(there.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 12), "{there:?}");
    }

    #[test]
    fn every_format_and_back() {
        let f = factory();
        let dir = std::env::temp_dir().join(format!("mite-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for format in Format::ALL {
            for opaque in [true, false] {
                let path = dir.join(format!("{opaque}.{}", format.extension()));
                let mut plan = Plan {
                    path: path.clone(),
                    turns: 0,
                    format,
                    quality: 95,
                    size: (80, 40),
                    exif: true,
                    layer: None,
                };
                std::fs::write(&path, write(&f, &plan, &upright(&path, opaque)).unwrap()).unwrap();
                let d = decode::decode(&f, &path, None).unwrap();
                assert_eq!((d.format, d.size), (format.name(), (80, 40)));
                near(&d.pixels, 20, [0, 0, 255, 255]);
                let right = match (opaque, format.holds_transparency()) {
                    (true, _) => [255, 0, 0, 255],
                    (_, true) => [0; 4],
                    _ => [255; 4],
                };
                near(&d.pixels, 60, right);

                // Turned and smaller, as a picture that was opened.
                (plan.turns, plan.size) = (1, (20, 40));
                let made = encode(&f, &plan, None, SHOWN).unwrap();
                assert_eq!((made.pixels.w, made.pixels.h), (20, 40));
                let p = &made.pixels;
                assert!(p.data[(5 * 20 + 10) * 4 + 2] > 240, "red is above");
                assert!(made.ready.suits(&plan) && made.ready.single());
                plan.size = (21, 42);
                assert!(!made.ready.suits(&plan));
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn camera_data_goes_along() {
        let f = factory();
        let path = std::env::temp_dir().join(format!("mite-exif-copy-{}.jpg", std::process::id()));
        // A JPEG with the name of a camera, a date and an orientation.
        let tiff = {
            let mut t = b"MM\0*\0\0\0\x08\0\x03".to_vec();
            t.extend(b"\x01\x10\0\x02\0\0\0\x08\0\0\0\x32");
            t.extend(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0");
            t.extend(b"\x87\x69\0\x04\0\0\0\x01\0\0\0\x3a");
            t.extend(b"\0\0\0\0Camera \0");
            t.extend(b"\0\x01\x90\x03\0\x02\0\0\0\x14\0\0\0\x4c\0\0\0\0");
            t.extend(b"2024:05:06 07:08:09\0");
            t
        };
        let size = (80, 40);
        let mut plan = Plan {
            path: path.clone(),
            turns: 0,
            format: Format::Jpeg,
            quality: 40,
            size,
            exif: false,
            layer: None,
        };
        let plain = write(&f, &plan, &upright(&path, true)).unwrap();
        let mut file = plain[..2].to_vec();
        file.extend(b"\xff\xe1");
        file.extend((tiff.len() as u16 + 8).to_be_bytes());
        file.extend(b"Exif\0\0");
        file.extend(tiff);
        file.extend(&plain[2..]);
        std::fs::write(&path, file).unwrap();
        assert_eq!(decode::exif(&f, &path).camera.as_deref(), Some("Camera"));

        plan.size = (40, 80);
        for (format, exif) in [(Format::Jpeg, true), (Format::Tiff, true), (Format::Jpeg, false)] {
            (plan.format, plan.exif) = (format, exif);
            let made = encode(&f, &plan, None, SHOWN).unwrap();
            let other = path.with_extension("made");
            std::fs::write(&other, &*made.data).unwrap();
            let (d, e) = (decode::decode(&f, &other, None).unwrap(), decode::exif(&f, &other));
            // The turn has become part of the picture.
            assert_eq!((d.size, d.orientation), ((40, 80), Orientation::default()));
            assert_eq!(e.camera.is_some(), exif, "{format:?}");
            assert_eq!(e.taken, exif.then_some([2024, 5, 6, 7, 8]), "{format:?}");
            std::fs::remove_file(other).unwrap();
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn sizes_keep_proportions() {
        assert_eq!(sized((4000, 3000), 0, 2000), (2000, 1500));
        assert_eq!(sized((4000, 3000), 1, 30), (40, 30));
        assert_eq!(sized((4000, 2), 0, 1), (1, 1));
        let (w, h) = sized((4000, 3000), 0, 99_999);
        assert!(f64::from(w) * f64::from(h) < MOST * 1.01 && w > 11_000);
        // As large as it is, a picture may always stay.
        assert_eq!(sized((20_000, 20_000), 0, 20_000), (20_000, 20_000));
    }
}
