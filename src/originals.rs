//! Keeps the originals of pictures that were changed, so that one can go back
//! to them however often one has saved.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The oldest ones go when there is more than this.
const MOST: u64 = 2 << 30;

/// One line of the list: what a picture was like when we saved it, and where its
/// original is.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    file: String,
    size: u64,
    time: u64,
    path: PathBuf,
}

fn folder() -> Option<PathBuf> {
    if cfg!(test) {
        // Those of whoever runs the tests are none of their business.
        return std::env::var_os("MITE_ORIGINALS").map(PathBuf::from);
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join(crate::APP_ID).join("originals"))
}

/// Size and time of a file, which change when somebody else changes it.
fn state(path: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(path).ok()?;
    let time = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((m.len(), time.as_millis() as u64))
}

struct Store(PathBuf);

impl Store {
    fn list(&self) -> Vec<Kept> {
        let text = std::fs::read_to_string(self.0.join("list.txt")).unwrap_or_default();
        let one = |l: &str| {
            let mut parts = l.splitn(4, '|');
            let file = parts.next()?.to_owned();
            // Nothing outside of this folder.
            let plain = !file.is_empty() && !file.contains(['/', '\\', ':']) && file != "..";
            let (size, time) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
            let path = parts.next()?.into();
            plain.then_some(Kept { file, size, time, path })
        };
        text.lines().filter_map(one).collect()
    }

    fn write(&self, list: &[Kept]) -> std::io::Result<()> {
        let mut out = String::new();
        for k in list {
            // A path that is not proper Unicode cannot be found again.
            if let Some(path) = k.path.to_str() {
                out += &format!("{}|{}|{}|{path}\n", k.file, k.size, k.time);
            }
        }
        let new = self.0.join("list.tmp");
        std::fs::write(&new, out)?;
        std::fs::rename(new, self.0.join("list.txt"))
    }

    /// The original, if the file is as we have left it.
    fn find(&self, path: &Path) -> Option<PathBuf> {
        let kept = self.list().into_iter().find(|k| k.path == path)?;
        let file = self.0.join(&kept.file);
        (state(path) == Some((kept.size, kept.time)) && file.exists()).then_some(file)
    }

    /// Before a file is replaced. What is returned is for `saved`.
    fn keep(&self, path: &Path) -> std::io::Result<PathBuf> {
        if let Some(first) = self.find(path) {
            return Ok(first);
        }
        std::fs::create_dir_all(&self.0)?;
        let ext = path.extension().unwrap_or_default().to_string_lossy();
        let free = |n: &u64| {
            let start = format!("{n}.");
            let names = std::fs::read_dir(&self.0).into_iter().flatten().flatten();
            !names.into_iter().any(|e| e.file_name().to_string_lossy().starts_with(&start))
        };
        let number = (1u64..).find(free).unwrap_or(0);
        let to = self.0.join(format!("{number}.{ext}"));
        std::fs::copy(path, &to)?;
        Ok(to)
    }

    fn saved(&self, path: &Path, original: &Path, most: u64) -> std::io::Result<()> {
        let mut list = self.list();
        let file = original.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // One of a version before that has nothing to do with this one.
        list.retain(|k| {
            let old = k.path == path;
            if old && k.file != file {
                let _ = std::fs::remove_file(self.0.join(&k.file));
            }
            !old
        });
        if let Some((size, time)) = state(path) {
            list.push(Kept { file, size, time, path: path.to_owned() });
        }
        let size = |k: &Kept| std::fs::metadata(self.0.join(&k.file)).map_or(0, |m| m.len());
        let mut all: u64 = list.iter().map(size).sum();
        while all > most && list.len() > 1 {
            let oldest = list.remove(0);
            all -= size(&oldest);
            let _ = std::fs::remove_file(self.0.join(oldest.file));
        }
        self.write(&list)
    }

    fn forget(&self, path: &Path) {
        let mut list = self.list();
        for k in list.extract_if(.., |k| k.path == path) {
            let _ = std::fs::remove_file(self.0.join(k.file));
        }
        let _ = self.write(&list);
    }
}

/// Where the original of this picture is, if it was changed by us.
pub fn find(path: &Path) -> Option<PathBuf> {
    Store(folder()?).find(path)
}

pub fn keep(path: &Path) -> Option<PathBuf> {
    Store(folder()?).keep(path).ok()
}

pub fn saved(path: &Path, original: &Path) {
    if let Some(dir) = folder() {
        let _ = Store(dir).saved(path, original, MOST);
    }
}

/// The original is back in its place.
pub fn forget(path: &Path) {
    if let Some(dir) = folder() {
        Store(dir).forget(path);
    }
}

pub fn size() -> u64 {
    let files = folder().and_then(|dir| std::fs::read_dir(dir).ok());
    let size = |e: std::fs::DirEntry| e.metadata().map_or(0, |m| m.len());
    let all: u64 = files.into_iter().flatten().flatten().map(size).sum();
    // The list alone is nothing to delete.
    let list = folder().and_then(|d| std::fs::metadata(d.join("list.txt")).ok());
    all.saturating_sub(list.map_or(0, |m| m.len()))
}

pub fn clear() {
    if let Some(store) = folder().map(Store) {
        for k in store.list() {
            let _ = std::fs::remove_file(store.0.join(k.file));
        }
        let _ = store.write(&[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_one_is_kept() {
        let dir = std::env::temp_dir().join(format!("mite-originals-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store(dir.join("kept"));
        let (a, b) = (dir.join("a.jpg"), dir.join("b.jpg"));
        std::fs::write(&a, "first").unwrap();
        std::fs::write(&b, "other").unwrap();
        assert_eq!(store.find(&a), None);
        for text in ["second one", "the third one"] {
            let original = store.keep(&a).unwrap();
            std::fs::write(&a, text).unwrap();
            store.saved(&a, &original, 1000).unwrap();
            assert_eq!(std::fs::read(store.find(&a).unwrap()).unwrap(), b"first");
        }
        // Somebody else has changed it: then that is the original.
        std::fs::write(&a, "from elsewhere").unwrap();
        assert_eq!(store.find(&a), None);
        let original = store.keep(&a).unwrap();
        std::fs::write(&a, "x").unwrap();
        store.saved(&a, &original, 1000).unwrap();
        assert_eq!(std::fs::read(store.find(&a).unwrap()).unwrap(), b"from elsewhere");
        assert_eq!(store.list().len(), 1);

        // The oldest one goes if there is no room.
        let original = store.keep(&b).unwrap();
        std::fs::write(&b, "y").unwrap();
        store.saved(&b, &original, 10).unwrap();
        assert!(store.find(&a).is_none() && store.find(&b).is_some());
        store.forget(&b);
        assert!(store.find(&b).is_none() && store.list().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
