//! Where pictures were taken, as their cameras have noted it. To put thousands of
//! them on a map, only the first bytes of each are read, and only once.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

use crate::decode;
use crate::folder::Entry;
use crate::map::Spot;
use crate::sizes;

const RECORD: usize = 16;
/// Stands for a picture that does not tell.
const NOWHERE: i32 = i32::MIN;
/// As for `sizes`.
const MAX_BYTES: usize = 8 << 20;

/// What is known about each picture, nothing included.
#[derive(Default)]
pub struct Places {
    known: HashMap<u64, Option<Spot>>,
    file: Option<File>,
}

impl Places {
    pub fn open() -> Self {
        let Some(path) = sizes::file("places.bin") else { return Self::default() };
        let mut data = std::fs::read(&path).unwrap_or_default();
        if data.len() > MAX_BYTES {
            let _ = std::fs::remove_file(&path);
            data.clear();
        }
        let four = |r: &[u8; RECORD], at: usize| {
            i32::from_le_bytes([r[at], r[at + 1], r[at + 2], r[at + 3]])
        };
        let record = |r: &[u8; RECORD]| {
            let [a, b, c, d, e, f, g, h, ..] = *r;
            let spot = Spot { lat: four(r, 8), lon: four(r, 12) };
            let key = u64::from_le_bytes([a, b, c, d, e, f, g, h]);
            (key, Some(spot).filter(|s| s.lat != NOWHERE))
        };
        let known = data.as_chunks::<RECORD>().0.iter().map(record).collect();
        let _ = path.parent().map(std::fs::create_dir_all);
        let file = File::options().append(true).create(true).open(path).ok();
        Self { known, file }
    }

    /// Where these were taken, after looking at those nobody has looked at yet.
    pub fn of(&mut self, files: &[&Entry]) -> Vec<Option<Spot>> {
        let keys: Vec<u64> = files.iter().map(|e| sizes::key(e)).collect();
        let pairs = files.iter().zip(&keys);
        // A picture that is only in the cloud would have to be downloaded.
        let new: Vec<(&Entry, u64)> = pairs
            .filter(|(e, key)| !self.known.contains_key(key) && !e.is_video() && !e.is_in_cloud())
            .map(|(e, key)| (*e, *key))
            .collect();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        // Some take much longer than others.
        let next = std::sync::atomic::AtomicUsize::new(0);
        let look = || {
            // SAFETY: the thread keeps COM for its whole life.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let wic = decode::factory().ok();
            let mut out = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((e, key)) = new.get(i) else { return out };
                let place = first_bytes(e).unwrap_or_else(|| {
                    let place = decode::exif(wic.as_ref()?, &e.path).place?;
                    Spot::new(place.0, place.1)
                });
                out.push((*key, place));
            }
        };
        let found: Vec<(u64, Option<Spot>)> = std::thread::scope(|scope| {
            let all: Vec<_> = (0..threads.min(new.len())).map(|_| scope.spawn(look)).collect();
            all.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
        });
        self.add(&found);
        keys.iter().map(|key| self.known.get(key).copied().flatten()).collect()
    }

    fn add(&mut self, new: &[(u64, Option<Spot>)]) {
        let mut out = Vec::with_capacity(new.len() * RECORD);
        for (key, spot) in new {
            self.known.insert(*key, *spot);
            let Spot { lat, lon } = spot.unwrap_or(Spot { lat: NOWHERE, lon: 0 });
            out.extend(key.to_le_bytes());
            out.extend(lat.to_le_bytes());
            out.extend(lon.to_le_bytes());
        }
        // Losing these only costs looking again.
        if let Some(f) = &mut self.file {
            let _ = f.write_all(&out);
        }
    }
}

/// Reads the place out of a JPEG. Nothing if the file is something else, which takes
/// more effort, unless it is of a kind that does not know about places.
fn first_bytes(e: &Entry) -> Option<Option<Spot>> {
    if matches!(e.extension().as_str(), "gif" | "bmp" | "ico") {
        return Some(None);
    }
    let mut f = BufReader::with_capacity(4096, File::open(&e.path).ok()?);
    let mut start = [0u8; 2];
    f.read_exact(&mut start).ok()?;
    if start != [0xff, 0xd8] {
        return None;
    }
    Some(jpeg(&mut f))
}

/// Walks the segments up to the one that tells.
fn jpeg<R: Read + Seek>(f: &mut R) -> Option<Spot> {
    loop {
        let mut m = [0u8; 2];
        f.read_exact(&mut m).ok()?;
        while m == [0xff, 0xff] {
            f.read_exact(&mut m[1..]).ok()?;
        }
        let mut len = [0u8; 2];
        f.read_exact(&mut len).ok()?;
        let len = u16::from_be_bytes(len).checked_sub(2)?;
        match m {
            // The picture itself begins.
            [0xff, 0xc0..=0xc3 | 0xd9 | 0xda] => return None,
            [0xff, 0xe1] => {
                let mut data = vec![0u8; len.into()];
                f.read_exact(&mut data).ok()?;
                if let Some(place) = data.strip_prefix(b"Exif\0\0").and_then(exif) {
                    return Some(place);
                }
            }
            [0xff, _] => drop(f.seek(SeekFrom::Current(len.into())).ok()?),
            _ => return None,
        }
    }
}

/// The place in what a camera has noted, which is laid out like a TIFF file.
fn exif(t: &[u8]) -> Option<Spot> {
    let little = t.starts_with(b"II");
    let short = |at: usize| {
        let v: [u8; 2] = t.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(v) } else { u16::from_be_bytes(v) })
    };
    let long = |at: usize| {
        let v: [u8; 4] = t.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if little { u32::from_le_bytes(v) } else { u32::from_be_bytes(v) })
    };
    // Where the value of a tag is, or where it says that is.
    let find = |list: usize, tag: u16| {
        (0..usize::from(short(list)?))
            .map(|n| list + 2 + n * 12)
            .find(|at| short(*at) == Some(tag))
            .map(|at| at + 8)
    };
    let gps = long(find(long(4)? as usize, 0x8825)?)? as usize;
    let degrees = |value: u16, side: u16, other: u8| {
        let at = long(find(gps, value)?)? as usize;
        let part = |n: usize| {
            let (a, b) = (long(at + n * 8)?, long(at + n * 8 + 4)?);
            Some(if b == 0 { 0.0 } else { f64::from(a) / f64::from(b) })
        };
        let all = part(0)? + part(1)? / 60.0 + part(2)? / 3600.0;
        let is_other = t.get(find(gps, side)?)?.eq_ignore_ascii_case(&other);
        Some(if is_other { -all } else { all })
    };
    Spot::new(degrees(2, 1, b'S')?, degrees(4, 3, b'W')?)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Cursor;

    /// What a camera at this place writes into its pictures, as a whole segment.
    pub fn segment(lat: f64, lon: f64) -> Vec<u8> {
        let mut t = b"MM\0\x2a\0\0\0\x08".to_vec();
        let entry = |tag: u16, kind: u16, count: u32, value: [u8; 4]| {
            let mut e = Vec::new();
            e.extend(tag.to_be_bytes());
            e.extend(kind.to_be_bytes());
            e.extend(count.to_be_bytes());
            e.extend(value);
            e
        };
        t.extend(1u16.to_be_bytes());
        t.extend(entry(0x8825, 4, 1, 26u32.to_be_bytes()));
        t.extend([0; 4]);
        let values = 26 + 2 + 4 * 12 + 4;
        let side = |v: f64, letters: [u8; 2]| [letters[usize::from(v < 0.0)], 0, 0, 0];
        t.extend(4u16.to_be_bytes());
        t.extend(entry(1, 2, 2, side(lat, *b"NS")));
        t.extend(entry(2, 5, 3, (values as u32).to_be_bytes()));
        t.extend(entry(3, 2, 2, side(lon, *b"EW")));
        t.extend(entry(4, 5, 3, (values as u32 + 24).to_be_bytes()));
        t.extend([0; 4]);
        for v in [lat.abs(), lon.abs()] {
            let minutes = v.fract() * 60.0;
            let seconds = (minutes.fract() * 60.0 * 10_000.0).round() as u32;
            for (a, b) in [(v as u32, 1), (minutes as u32, 1), (seconds, 10_000)] {
                t.extend(a.to_be_bytes());
                t.extend(u32::to_be_bytes(b));
            }
        }
        let mut out = vec![0xff, 0xe1];
        out.extend((t.len() as u16 + 8).to_be_bytes());
        out.extend(b"Exif\0\0");
        out.extend(t);
        out
    }

    #[test]
    fn cameras_tell_where_they_are() {
        for (lat, lon) in [(55.7558, 37.6173), (-33.8568, 151.2153), (40.689, -74.0445)] {
            let mut data = vec![0xff, 0xe0, 0, 4, 1, 2];
            data.extend(segment(lat, lon));
            let spot = jpeg(&mut Cursor::new(&data)).unwrap();
            let near = |a: i32, b: f64| (f64::from(a) / 1e7 - b).abs() < 1e-6;
            assert!(near(spot.lat, lat) && near(spot.lon, lon), "{spot:?}");
            // Files that end too early, or lie about where things are.
            for n in 0..data.len() {
                assert_eq!(jpeg(&mut Cursor::new(&data[..n])), None);
                let mut wrong = data.clone();
                wrong[n] = 0xff;
                let _ = jpeg(&mut Cursor::new(&wrong));
            }
        }
        assert_eq!(jpeg(&mut Cursor::new([0xff, 0xda, 0, 2])), None);
    }
}
