//! What the gallery with every picture found the last time. Looking through all
//! folders takes a moment, or many after the computer was started, so the
//! gallery first shows this and corrects itself as soon as it knows better.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::catalog::Found;
use crate::folder::{Entry, Folder, Kind};

/// Changes whenever the format does.
const HEAD: &[u8] = b"Mite list 2\n";
/// From 1601, where Windows starts counting, to 1970.
const OFFSET: Duration = Duration::from_secs(11_644_473_600);

fn file() -> Option<PathBuf> {
    // Tests must not touch the user's file.
    let base = std::env::var_os("LOCALAPPDATA").filter(|_| !cfg!(test))?;
    Some(PathBuf::from(base).join(crate::APP_ID).join("gallery.bin"))
}

pub fn load() -> Option<Found> {
    decode(&std::fs::read(file()?).ok()?)
}

pub fn save(found: &Found) {
    let Some(path) = file() else { return };
    let data = encode(found);
    if std::fs::read(&path).is_ok_and(|old| old == data) {
        return;
    }
    // Never leaves half a list behind. Losing it only costs time.
    let new = path.with_extension("new");
    let _ = path.parent().map(std::fs::create_dir_all);
    if std::fs::write(&new, data).is_ok() {
        let _ = std::fs::rename(new, path);
    }
}

/// Paths are stored without what they share with the one before.
fn encode(found: &Found) -> Vec<u8> {
    let mut out = HEAD.to_vec();
    let mut last: Vec<u16> = Vec::new();
    let mut put = |out: &mut Vec<u8>, path: &Path| {
        let path: Vec<u16> = path.as_os_str().encode_wide().collect();
        let same = path.iter().zip(&last).take_while(|(a, b)| a == b).count();
        out.extend((same as u32).to_le_bytes());
        out.extend(((path.len() - same) as u32).to_le_bytes());
        out.extend(path[same..].iter().flat_map(|c| c.to_le_bytes()));
        last = path;
    };
    out.extend((found.folders.len() as u32).to_le_bytes());
    for f in &found.folders {
        put(&mut out, &f.entry.path);
        let (kind, name) = match &f.kind {
            Kind::Drive { name, removable: false } => (1u32, name.as_str()),
            Kind::Drive { name, removable: true } => (2, name.as_str()),
            _ => (0, ""),
        };
        out.extend(kind.to_le_bytes());
        out.extend((name.len() as u32).to_le_bytes());
        out.extend(name.as_bytes());
    }
    out.extend((found.files.len() as u32).to_le_bytes());
    for e in &found.files {
        put(&mut out, &e.path);
        for v in [ticks(e.modified), ticks(e.created), e.bytes] {
            out.extend(v.to_le_bytes());
        }
    }
    out
}

/// `None` if the data is damaged.
fn decode(data: &[u8]) -> Option<Found> {
    let mut r = Reader { data: data.strip_prefix(HEAD)?, last: Vec::new() };
    let n = r.u32()?;
    let folders = (0..n).map(|_| r.folder()).collect::<Option<_>>()?;
    let n = r.u32()?;
    let mut entry = || {
        let path = r.path()?;
        let (modified, created, bytes) = (time(r.u64()?), time(r.u64()?), r.u64()?);
        Some(Entry { path, modified, created, bytes })
    };
    let files = (0..n).map(|_| entry()).collect::<Option<_>>()?;
    r.data.is_empty().then_some(Found { folders, files })
}

struct Reader<'a> {
    data: &'a [u8],
    last: Vec<u16>,
}

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (start, rest) = self.data.split_first_chunk::<N>()?;
        self.data = rest;
        Some(*start)
    }

    fn u32(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.bytes().map(u64::from_le_bytes)
    }

    fn folder(&mut self) -> Option<Folder> {
        let (path, kind, length) = (self.path()?, self.u32()?, self.u32()? as usize);
        let (name, rest) = self.data.split_at_checked(length)?;
        self.data = rest;
        let name = std::str::from_utf8(name).ok()?.to_owned();
        let kind = match kind {
            0 => Kind::Usual,
            _ => Kind::Drive { name, removable: kind == 2 },
        };
        Some(Folder { entry: Entry::new(path), kind })
    }

    fn path(&mut self) -> Option<PathBuf> {
        let (same, new) = (self.u32()? as usize, self.u32()? as usize);
        let (text, rest) = self.data.split_at_checked(new.checked_mul(2)?)?;
        self.data = rest;
        if same > self.last.len() {
            return None;
        }
        self.last.truncate(same);
        self.last.extend(text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)));
        Some(OsString::from_wide(&self.last).into())
    }
}

/// As precise as Windows is, so that nothing seems to have changed. 0 is no time.
fn ticks(t: Option<SystemTime>) -> u64 {
    let start = SystemTime::UNIX_EPOCH - OFFSET;
    let since = t.and_then(|t| t.duration_since(start).ok());
    since.map_or(0, |d| (d.as_nanos() / 100) as u64)
}

fn time(ticks: u64) -> Option<SystemTime> {
    let part = Duration::from_nanos(ticks % 10_000_000 * 100);
    let since = Duration::from_secs(ticks / 10_000_000) + part;
    (ticks > 0).then(|| (SystemTime::UNIX_EPOCH - OFFSET).checked_add(since)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_unchanged() {
        let dir = std::env::current_dir().unwrap().join("src");
        let file = |name: &str| {
            let path = dir.join(name);
            let meta = std::fs::metadata(&path).unwrap();
            let (modified, created) = (meta.modified().ok(), meta.created().ok());
            Entry { path, modified, created, bytes: meta.len() }
        };
        let plain = Entry::new("D:\\Фото\\1.jpg".into());
        let files = vec![file("app.rs"), file("app\\address.rs"), file("main.rs"), plain];
        let found = Found {
            folders: vec![
                Folder::new(dir.clone(), Kind::Usual),
                Folder::new("D:\\".into(), Kind::Drive { name: "Флешка".into(), removable: true }),
            ],
            files,
        };
        let data = encode(&found);
        let back = decode(&data).unwrap();
        assert!(back.files == found.files && back.folders == found.folders);
        // Whatever happened to the file, it is no reason to stumble.
        for end in 0..data.len() {
            assert!(decode(&data[..end]).is_none());
        }
        for i in 0..data.len() {
            let mut other = data.clone();
            other[i] ^= 0xff;
            let _ = decode(&other);
        }
    }
}
