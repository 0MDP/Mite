//! Gets what is left out of damaged pictures.
//!
//! Most of them end too early, because a download or a copy was broken off:
//! then the rows up to there are still good. Others are damaged at the start,
//! but hold a smaller picture that their camera has put inside.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use windows::Win32::Graphics::Imaging::*;
use windows::core::{Interface, Result};

use crate::decode::{self, Orientation, Pixels};

/// Larger files are not read into memory as a whole.
const MOST: u64 = 400 << 20;
/// Rows that are read at once. JPEG keeps up to 16 of them together.
const ROWS: u32 = 16;
/// How many pictures inside a file are tried.
const TRIES: usize = 24;

/// Why no program can play a video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Harm {
    Empty,
    /// The camera had no time to write what belongs at the end.
    Unfinished,
    /// It breaks off, or begins like no video of its kind.
    Other,
}

/// Looks for what is missing in a video that Windows cannot play. Without an answer,
/// it may as well be of a kind that Windows does not know.
pub fn harm(path: &Path) -> Option<Harm> {
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    if size == 0 {
        return Some(Harm::Empty);
    }
    let mut head = [0; 12];
    let known = read_at(&mut file, 0, &mut head).is_some();
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let begins = match ext.as_str() {
        "mp4" | "m4v" | "mov" | "3gp" | "3g2" => return harm_of_boxes(&mut file, size),
        "mkv" | "webm" => head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
        "avi" => head.starts_with(b"RIFF") && &head[8..] == b"AVI ",
        "wmv" | "asf" => head.starts_with(&[0x30, 0x26, 0xb2, 0x75]),
        _ => return None,
    };
    (!known || !begins).then_some(Harm::Other)
}

fn read_at(file: &mut std::fs::File, at: u64, to: &mut [u8]) -> Option<()> {
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(to).ok()
}

/// These files are a row of boxes, each with its length and name. The one called `moov`
/// says where in the file every single frame is.
fn harm_of_boxes(file: &mut std::fs::File, size: u64) -> Option<Harm> {
    let (mut at, mut index) = (0, false);
    // Recordings in many parts have many of them.
    for _ in 0..100_000 {
        if at >= size {
            break;
        }
        let mut head = [0; 16];
        if read_at(file, at, &mut head[..8]).is_none() {
            return Some(Harm::Other);
        }
        let name = &head[4..8];
        if !name.iter().all(|b| b.is_ascii_graphic() || *b == b' ' || *b == 0xa9) {
            return Some(Harm::Other);
        }
        index |= name == b"moov";
        let long = match u32::from_be_bytes(*head.first_chunk()?) {
            // To the end of the file.
            0 => size - at,
            1 => {
                read_at(file, at + 8, &mut head[8..])?;
                u64::from_be_bytes(*head.last_chunk()?)
            }
            n => n.into(),
        };
        if long < 8 {
            return Some(Harm::Other);
        }
        at = at.saturating_add(long);
    }
    match index {
        false => Some(Harm::Unfinished),
        true => (at > size).then_some(Harm::Other),
    }
}

pub struct Rescued {
    pub pixels: Pixels,
    pub orientation: Orientation,
    pub profile: Option<Vec<u8>>,
    pub format: &'static str,
    /// How much of the picture is there, 0 to 1.
    pub part: f32,
}

impl Rescued {
    /// How much there is to see: a whole thumbnail is worth less than half of
    /// the picture itself.
    fn worth(&self) -> f32 {
        self.pixels.w as f32 * self.pixels.h as f32 * self.part
    }
}

pub fn rescue(f: &IWICImagingFactory, path: &Path) -> Option<Rescued> {
    if std::fs::metadata(path).ok()?.len() > MOST {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    let found = starts(&data).into_iter().take(TRIES);
    let tried = found.filter_map(|at| rows(f, path, &data[at..]).ok().flatten());
    let mut best = tried.max_by(|a, b| a.worth().total_cmp(&b.worth()))?;
    // Nothing larger can be shown.
    best.pixels = decode::shrunk(f, &best.pixels, decode::MAX_SIDE).ok()?;
    Some(best)
}

/// Where pictures may begin: at the start, and wherever something looks like
/// the first bytes of a JPEG or PNG.
fn starts(data: &[u8]) -> Vec<usize> {
    const JPEG: &[u8] = &[0xff, 0xd8, 0xff];
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    let inner = (1..data.len().saturating_sub(16)).filter(|&i| {
        matches!(data[i], 0xff | 0x89)
            && (data[i..].starts_with(JPEG) || data[i..].starts_with(PNG))
    });
    std::iter::once(0).filter(|_| !data.is_empty()).chain(inner).collect()
}

/// Reads as many rows as there are. The rest stays transparent.
fn rows(f: &IWICImagingFactory, path: &Path, data: &[u8]) -> Result<Option<Rescued>> {
    // SAFETY: plain COM calls on live objects. The stream only reads, and is
    // gone before the data is; every call gets a buffer of the size it is told.
    unsafe {
        let stream = f.CreateStream()?;
        stream.InitializeFromMemory(data)?;
        let d =
            f.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let (container, frame) = (d.GetContainerFormat()?, d.GetFrame(0)?);
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 200_000_000 {
            return Ok(None);
        }
        let source: IWICBitmapSource = frame.cast()?;
        let source = decode::convert(f, &source, &GUID_WICPixelFormat32bppPBGRA)?;
        let line = w as usize * 4;
        let mut all = vec![0u8; line * h as usize];
        let mut y = 0;
        while y < h {
            let rows = ROWS.min(h - y);
            let area = WICRect { X: 0, Y: y as i32, Width: w as i32, Height: rows as i32 };
            let to = &mut all[y as usize * line..(y + rows) as usize * line];
            if source.CopyPixels(&area, w * 4, to).is_err() {
                to.fill(0);
                break;
            }
            y += rows;
        }
        let orientation = decode::orientation(&frame, &container);
        let pixels = Pixels { w, h, data: all };
        let part = y.saturating_sub(blank(&pixels, y)) as f32 / h as f32;
        let profile = decode::profile(f, &frame);
        let format = decode::format_name(&container, path);
        Ok((part > 0.01).then_some(Rescued { pixels, orientation, profile, format, part }))
    }
}

/// Decoders may fill up what is missing with a single colour instead of
/// reporting it: how many of the first `rows` rows look like that, at the end.
fn blank(p: &Pixels, rows: u32) -> u32 {
    let line = p.w as usize * 4;
    let end = rows as usize * line;
    let Some(last) = end.checked_sub(4).map(|i| [0, 1, 2, 3].map(|n| p.data[i + n])) else {
        return 0;
    };
    let plain = |row: &&[u8]| row.as_chunks::<4>().0.iter().all(|c| *c == last);
    let count = p.data[..end].chunks_exact(line).rev().take_while(plain).count() as u32;
    // A plain edge is nothing unusual.
    if count > p.h / 12 { count } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    fn noise(w: u32, h: u32) -> Pixels {
        let mut v = 7u32;
        let mut next = || {
            v = v.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (v >> 24) as u8
        };
        let data = (0..w * h).flat_map(|_| [next(), next(), next(), 255]).collect();
        Pixels { w, h, data }
    }

    #[test]
    fn pictures_that_end_too_early() {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let f = decode::factory().unwrap();
        let file = std::env::temp_dir().join(format!("mite-rescue-{}", std::process::id()));
        let whole = export::jpeg(&f, noise(640, 480), None, 90).unwrap();
        std::fs::write(&file, &whole[..whole.len() * 6 / 10]).unwrap();
        let r = rescue(&f, &file).unwrap();
        assert!((0.5..0.7).contains(&r.part), "{}", r.part);

        std::fs::write(&file, &whole).unwrap();
        let plan = export::Plan {
            path: file.clone(),
            turns: 0,
            format: export::Format::Png,
            quality: 0,
            size: (640, 480),
            exif: false,
            layer: None,
        };
        let png = export::encode(&f, &plan, None, 64).unwrap().data;
        std::fs::write(&file, &png[..png.len() * 6 / 10]).unwrap();
        let r = rescue(&f, &file).unwrap();
        assert!((0.5..0.7).contains(&r.part), "{}", r.part);

        // The start is gone, but there is another one inside.
        let mut inside = b"nothing that could be read".to_vec();
        inside.extend(&whole);
        std::fs::write(&file, inside).unwrap();
        let r = rescue(&f, &file).unwrap();
        assert_eq!((r.pixels.w, r.pixels.h, r.part), (640, 480, 1.0));
        std::fs::write(&file, b"just some words, and not a picture at all").unwrap();
        assert!(rescue(&f, &file).is_none());
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn what_is_wrong_with_a_video() {
        let dir = std::env::temp_dir().join(format!("mite-harm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let look = |name: &str, data: &[u8]| {
            let file = dir.join(name);
            std::fs::write(&file, data).unwrap();
            harm(&file)
        };
        let whole = std::fs::read("testdata/clip.mp4").unwrap();
        assert_eq!(look("a.mp4", &whole), None);
        assert_eq!(look("a.mp4", &whole[..whole.len() - 9]), Some(Harm::Other));
        assert_eq!(look("a.mp4", b""), Some(Harm::Empty));
        // What a recorder leaves behind that was not closed: no length, and no index.
        let mut cut = b"\0\0\0\x18ftypmp42\0\0\0\0mp41isom\0\0\0\0mdat".to_vec();
        cut.resize(5000, 7);
        assert_eq!(look("a.mp4", &cut), Some(Harm::Unfinished));
        assert_eq!(look("a.MOV", &[0; 500]), Some(Harm::Other));
        assert_eq!(look("a.mkv", &[0; 500]), Some(Harm::Other));
        assert_eq!(look("a.mkv", &[0x1a, 0x45, 0xdf, 0xa3, 1, 2, 3, 4, 5, 6, 7, 8]), None);
        assert_eq!(look("a.mpg", &[0; 500]), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
