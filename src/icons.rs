//! The icons by Icons8. They are in a file of their own beside the application:
//! whoever does not agree to their licence can do without them, and that file is
//! deleted then. The font of Windows has other ones.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::fetch::{self, Source};

// What the file has to be like: `STAMP`, `BYTES` and `SHA256`. Made by build.rs.
include!(concat!(env!("OUT_DIR"), "/pack.rs"));

pub const FILE: &str = "mite.icons";

/// Where a file of a release can be found. Not every server can be reached from
/// everywhere, so others pass on what GitHub has.
pub fn mirrors(tag: &str, file: &str) -> Vec<String> {
    let servers = ["", "https://ghfast.top/", "https://gh-proxy.com/"];
    let url = format!("https://github.com/0MDP/Mite/releases/download/{tag}/{file}");
    servers.map(|s| format!("{s}{url}")).to_vec()
}

/// How opaque each pixel of all icons is. After a sign and a stamp follow the width
/// and the height of each, then their pixels.
pub struct Pack {
    data: Vec<u8>,
    /// Width, height, and where the pixels begin.
    icons: Vec<(u32, u32, usize)>,
}

impl Pack {
    /// Only the file this version was built with will do.
    fn read(data: Vec<u8>, count: usize) -> Option<Self> {
        if data.len() != BYTES || !data.starts_with(b"MITE") || data[4..12] != STAMP {
            return None;
        }
        let mut at = 12 + count * 4;
        let icon = |s: &[u8]| {
            let [w, h] = [[s[0], s[1]], [s[2], s[3]]].map(u16::from_le_bytes).map(u32::from);
            let begin = at;
            at += (w * h) as usize;
            (w, h, begin)
        };
        let icons: Vec<_> = data.get(12..12 + count * 4)?.chunks(4).map(icon).collect();
        (at == data.len()).then_some(Self { data, icons })
    }

    /// Width, height and pixels, if there is a picture for it.
    pub fn mask(&self, index: usize) -> Option<(u32, u32, &[u8])> {
        let (w, h, at) = *self.icons.get(index)?;
        (w > 0).then(|| (w, h, &self.data[at..at + (w * h) as usize]))
    }
}

/// Where the file may be.
fn places() -> Vec<PathBuf> {
    if cfg!(test) {
        return vec![Path::new(env!("OUT_DIR")).join(FILE)];
    }
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(FILE)));
    let own = fetch::folder().map(|dir| dir.join(FILE));
    beside.into_iter().chain(own).collect()
}

/// The icons, if they are there. `count` is how many there should be.
pub fn load(count: usize) -> Option<Rc<Pack>> {
    let read = |path: PathBuf| Pack::read(std::fs::read(path).ok()?, count);
    places().into_iter().find_map(read).map(Rc::new)
}

/// Deletes them. Tells whether they are gone.
pub fn delete() -> bool {
    // Other tests need them.
    let all = if cfg!(test) { Vec::new() } else { places() };
    all.iter().for_each(|path| drop(std::fs::remove_file(path)));
    !all.iter().any(|path| path.exists())
}

/// Where to get them again: with the version they belong to.
pub fn source() -> Source {
    Source {
        name: FILE.to_owned(),
        bytes: BYTES as u64,
        sha256: SHA256.to_owned(),
        mirrors: mirrors(concat!("v", env!("CARGO_PKG_VERSION")), FILE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Symbol;

    #[test]
    fn every_icon_is_in_the_file() {
        let pack = load(Symbol::COUNT).unwrap();
        for n in 0..Symbol::COUNT {
            let (w, h, pixels) = pack.mask(n).unwrap();
            assert!(pixels.iter().any(|a| *a > 60), "icon {n}: {w} x {h}");
        }
        assert!(pack.mask(Symbol::COUNT).is_none());
    }

    #[test]
    fn other_files_are_not_taken_for_it() {
        let data = std::fs::read(&places()[0]).unwrap();
        assert!(Pack::read(data[..data.len() - 1].to_vec(), Symbol::COUNT).is_none());
        let mut other = data.clone();
        other[5] ^= 1;
        assert!(Pack::read(other, Symbol::COUNT).is_none());
        assert!(Pack::read(data, Symbol::COUNT).is_some());
    }

    /// The build script counts it itself; the download is checked by Windows.
    #[test]
    fn sum_is_right() {
        let dir = std::env::temp_dir().join(format!("mite-icons-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(FILE);
        std::fs::copy(&places()[0], &file).unwrap();
        assert_eq!(fetch::sum(&file).unwrap(), SHA256);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
