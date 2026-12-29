//! Proportions of pictures, read from the first bytes of a file. The gallery
//! needs them before it has seen the pictures, so they are remembered in a
//! small file between runs.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::SystemTime;

use crate::folder::Entry;

/// Not looked at yet.
pub const UNKNOWN: f32 = 0.0;
/// The file does not tell; its thumbnail will.
pub const NONE: f32 = -1.0;

const RECORD: usize = 12;
/// Files change and move; past this size it is time to start over.
const MAX_BYTES: usize = 6 << 20;

/// A number for each file. How loud videos are is kept the same way.
#[derive(Default)]
pub struct Sizes {
    known: HashMap<u64, f32>,
    file: Option<File>,
}

impl Sizes {
    pub fn open(name: &str) -> Self {
        let Some(path) = file(name) else { return Self::default() };
        let mut data = std::fs::read(&path).unwrap_or_default();
        if data.len() > MAX_BYTES {
            let _ = std::fs::remove_file(&path);
            data.clear();
        }
        let record = |r: &[u8; RECORD]| {
            let [a, b, c, d, e, f, g, h, i, j, k, l] = *r;
            (u64::from_le_bytes([a, b, c, d, e, f, g, h]), f32::from_le_bytes([i, j, k, l]))
        };
        let known = data.as_chunks::<RECORD>().0.iter().map(record).collect();
        let _ = path.parent().map(std::fs::create_dir_all);
        let file = File::options().append(true).create(true).open(path).ok();
        Self { known, file }
    }

    pub fn get(&self, e: &Entry) -> f32 {
        self.known.get(&key(e)).copied().unwrap_or(UNKNOWN)
    }

    pub fn add(&mut self, new: &[(&Entry, f32)]) {
        let mut out = Vec::with_capacity(new.len() * RECORD);
        for (e, v) in new {
            let key = key(e);
            self.known.insert(key, *v);
            out.extend(key.to_le_bytes());
            out.extend(v.to_le_bytes());
        }
        // Losing these only costs looking again.
        if let Some(f) = &mut self.file {
            let _ = f.write_all(&out);
        }
    }
}

/// Where such a file is.
pub fn file(name: &str) -> Option<PathBuf> {
    // Tests must not fill the user's file.
    let base = std::env::var_os("LOCALAPPDATA").filter(|_| !cfg!(test))?;
    Some(PathBuf::from(base).join(crate::APP_ID).join(name))
}

/// Changes whenever the file does (FNV-1a).
pub fn key(e: &Entry) -> u64 {
    let time = e.modified.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
    let time = time.map_or(0, |d| d.as_nanos() as u64);
    let path = e.path.as_os_str().as_encoded_bytes().iter().copied();
    let rest = [time, e.bytes].into_iter().flat_map(u64::to_le_bytes);
    path.chain(rest)
        .fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// The proportions of a file, or usual ones until they are known.
pub fn or_usual(aspect: Option<f32>, e: &Entry) -> f32 {
    match aspect {
        Some(a) if a > 0.0 => a.clamp(0.25, 6.0),
        _ if e.is_video() => 16.0 / 9.0,
        _ => 4.0 / 3.0,
    }
}

/// Width divided by height as shown, or `NONE`.
pub fn aspect(e: &Entry) -> f32 {
    if e.is_video() || e.is_in_cloud() {
        return NONE;
    }
    let size = File::open(&e.path).ok().and_then(|f| read(&mut BufReader::with_capacity(4096, f)));
    match size {
        Some((w, h)) if w > 0 && h > 0 => w as f32 / h as f32,
        _ => NONE,
    }
}

/// Its longer side in pixels, or `NONE`.
pub fn side(e: &Entry) -> f32 {
    if e.is_video() || e.is_in_cloud() {
        return NONE;
    }
    let size = File::open(&e.path).ok().and_then(|f| read(&mut BufReader::with_capacity(4096, f)));
    size.map_or(NONE, |(w, h)| w.max(h) as f32)
}

/// How many pixels it has, 0 if the file does not tell.
pub fn pixels(e: &Entry) -> u64 {
    let size = File::open(&e.path).ok().and_then(|f| read(&mut BufReader::with_capacity(4096, f)));
    size.map_or(0, |(w, h)| u64::from(w) * u64::from(h))
}

fn read<R: Read + Seek>(f: &mut R) -> Option<(u32, u32)> {
    let mut b = [0u8; 30];
    f.read_exact(&mut b).ok()?;
    let four = |at: usize| [b[at], b[at + 1], b[at + 2], b[at + 3]];
    let le16 = |at: usize| u32::from(u16::from_le_bytes([b[at], b[at + 1]]));
    let le24 = |at: usize| le16(at) | u32::from(b[at + 2]) << 16;
    let be32 = |at: usize| u32::from_be_bytes(four(at));
    let le32 = |at: usize| u32::from_le_bytes(four(at));
    if b.starts_with(b"\x89PNG") {
        Some((be32(16), be32(20)))
    } else if b.starts_with(b"GIF8") {
        Some((le16(6), le16(8)))
    } else if b.starts_with(b"BM") {
        Some((le32(18), (le32(22) as i32).unsigned_abs()))
    } else if b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        match &b[12..16] {
            b"VP8 " => Some((le16(26) & 0x3fff, le16(28) & 0x3fff)),
            b"VP8L" => {
                let v = le32(21);
                Some(((v & 0x3fff) + 1, (v >> 14 & 0x3fff) + 1))
            }
            b"VP8X" => Some((le24(24) + 1, le24(27) + 1)),
            _ => None,
        }
    } else if b.starts_with(&[0xff, 0xd8]) {
        f.seek(SeekFrom::Start(2)).ok()?;
        jpeg(f)
    } else {
        None
    }
}

/// Walks the segments up to the one with the size, noting the orientation.
fn jpeg<R: Read + Seek>(f: &mut R) -> Option<(u32, u32)> {
    let mut sideways = false;
    loop {
        let mut m = [0u8; 2];
        f.read_exact(&mut m).ok()?;
        while m == [0xff, 0xff] {
            f.read_exact(&mut m[1..]).ok()?;
        }
        if m[0] != 0xff {
            return None;
        }
        let mut len = [0u8; 2];
        f.read_exact(&mut len).ok()?;
        let len = u16::from_be_bytes(len).checked_sub(2)?;
        match m[1] {
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                let mut s = [0u8; 5];
                f.read_exact(&mut s).ok()?;
                let h = u32::from(u16::from_be_bytes([s[1], s[2]]));
                let w = u32::from(u16::from_be_bytes([s[3], s[4]]));
                return Some(if sideways { (h, w) } else { (w, h) });
            }
            0xe1 => {
                let mut data = vec![0u8; len.into()];
                f.read_exact(&mut data).ok()?;
                sideways |= orientation(&data).is_some_and(|o| (5..=8).contains(&o));
            }
            0xd9 | 0xda => return None,
            _ => {
                f.seek(SeekFrom::Current(len.into())).ok()?;
            }
        }
    }
}

/// The orientation tag of an EXIF segment.
fn orientation(segment: &[u8]) -> Option<u16> {
    let t = segment.strip_prefix(b"Exif\0\0")?;
    let little = t.starts_with(b"II");
    let u16_at = |at: usize| {
        let v: [u8; 2] = t.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(v) } else { u16::from_be_bytes(v) })
    };
    let u32_at = |at: usize| {
        let v: [u8; 4] = t.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if little { u32::from_le_bytes(v) } else { u32::from_be_bytes(v) })
    };
    let start = u32_at(4)? as usize;
    (0..usize::from(u16_at(start)?))
        .map(|n| start + 2 + n * 12)
        .find(|at| u16_at(*at) == Some(0x0112))
        .and_then(|at| u16_at(at + 8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn size(data: &[u8]) -> Option<(u32, u32)> {
        let mut data = data.to_vec();
        data.resize(data.len().max(64), 0);
        read(&mut Cursor::new(data))
    }

    #[test]
    fn png_and_gif() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 1, 0, 0, 0, 0, 9]);
        assert_eq!(size(&png), Some((256, 9)));
        assert_eq!(size(b"GIF89a\x02\x01\x05\x00"), Some((258, 5)));
        assert_eq!(size(b"nothing"), None);
    }

    #[test]
    fn jpeg_turned_by_its_camera() {
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06".to_vec();
        exif.extend([0; 6]);
        let mut data = vec![0xff, 0xd8, 0xff, 0xe1, 0, exif.len() as u8 + 2];
        data.extend(&exif);
        data.extend([0xff, 0xc0, 0, 17, 8, 0, 100, 1, 0, 3]);
        assert_eq!(size(&data), Some((100, 256)));
    }

    #[test]
    fn damaged_files_end_somewhere() {
        assert_eq!(size(&[0xff, 0xd8, 0xff, 0xe1, 0, 0]), None);
        assert_eq!(size(&[0xff, 0xd8, 0xff, 0xe1, 0xff, 0xff]), None);
        assert_eq!(orientation(b"Exif\0\0II\x2a\0\xff\xff\xff\xff"), None);
    }
}
