//! Finding pictures: next to the one that was opened, or all of them.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use windows::Win32::UI::Shell::StrCmpLogicalW;
use windows::core::PCWSTR;

/// Everything Windows can decode, either itself or through the free codec
/// extensions from the Microsoft Store (HEIF, AV1, JPEG XL, raw).
const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "dib", "tif", "tiff", "webp", "ico", "heic",
    "heif", "hif", "avif", "jxl", "jxr", "wdp", "dds", "dng", "cr2", "cr3", "nef", "arw", "orf",
    "rw2", "raf", "pef", "srw",
];

/// Videos Windows can play, with their names. More codecs come from the Store.
const VIDEOS: &[(&str, &str)] = &[
    ("mp4", "MP4"),
    ("m4v", "M4V"),
    ("mov", "MOV"),
    ("mkv", "MKV"),
    ("webm", "WebM"),
    ("avi", "AVI"),
    ("wmv", "WMV"),
    ("asf", "ASF"),
    ("mpg", "MPEG"),
    ("mpeg", "MPEG"),
    ("3gp", "3GP"),
    ("3g2", "3G2"),
    ("mts", "MTS"),
    ("m2ts", "M2TS"),
];

/// A picture or a video.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
    pub bytes: u64,
}

impl Entry {
    pub fn new(path: PathBuf) -> Self {
        Self { path, modified: None, created: None, bytes: 0 }
    }

    /// With what the disk knows about it.
    pub fn read(path: PathBuf) -> Self {
        match std::fs::metadata(&path) {
            Ok(m) => Self::with(path, &m),
            Err(_) => Self::new(path),
        }
    }

    fn with(path: PathBuf, m: &std::fs::Metadata) -> Self {
        Self { path, modified: m.modified().ok(), created: m.created().ok(), bytes: m.len() }
    }

    /// In lower case, without the dot.
    pub fn extension(&self) -> String {
        self.path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
    }

    pub fn is_video(&self) -> bool {
        is_video(&self.path)
    }

    /// Reading such a file would download it first.
    pub fn is_in_cloud(&self) -> bool {
        use std::os::windows::fs::MetadataExt;
        const OFFLINE_OR_RECALL: u32 = 0x1000 | 0x40_0000;
        std::fs::metadata(&self.path).is_ok_and(|m| m.file_attributes() & OFFLINE_OR_RECALL != 0)
    }

    /// The name, for `natural`.
    pub fn sort_key(&self) -> Vec<u16> {
        wide(self.path.file_name().unwrap_or_default())
    }
}

fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

pub fn is_video_ext(ext: &str) -> bool {
    VIDEOS.iter().any(|(k, _)| ext.eq_ignore_ascii_case(k))
}

pub const ICON: &str = "ico";

/// Icons are pictures too, but hardly ever the ones somebody is looking for.
pub fn is_icon_ext(ext: &str) -> bool {
    ext.eq_ignore_ascii_case(ICON)
}

pub fn is_video(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(is_video_ext)
}

pub fn is_media(path: &Path) -> bool {
    is_picture(path) || is_video(path)
}

/// All known extensions of pictures, except icons, or of videos.
pub fn extensions(videos: bool) -> Vec<&'static str> {
    if videos {
        VIDEOS.iter().map(|(e, _)| *e).collect()
    } else {
        EXTENSIONS.iter().copied().filter(|e| !is_icon_ext(e)).collect()
    }
}

/// Name of a video's format.
pub fn video_format(path: &Path) -> &'static str {
    let ext = path.extension().unwrap_or_default();
    VIDEOS.iter().find(|(k, _)| ext.eq_ignore_ascii_case(k)).map_or("", |(_, name)| name)
}

/// Pattern list for the "Open file" dialog.
pub fn dialog_pattern() -> String {
    let all = EXTENSIONS.iter().copied().chain(VIDEOS.iter().map(|(e, _)| *e));
    all.map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";")
}

/// Lists the pictures and videos of a folder in the order File Explorer sorts names.
pub fn list(dir: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(Vec<u16>, Entry)> = read
        .flatten()
        .filter(|e| is_media(Path::new(&e.file_name())))
        .filter_map(|e| {
            // On Windows this comes from the directory listing itself: no extra disk access.
            let meta = e.metadata().ok()?;
            if meta.is_dir() {
                return None;
            }
            let key = wide(&e.file_name());
            Some((key, Entry::with(e.path(), &meta)))
        })
        .collect();
    found.sort_by(|a, b| natural(&a.0, &b.0));
    found.into_iter().map(|(_, e)| e).collect()
}

/// A folder that a gallery leads to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Folder {
    pub entry: Entry,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// One of those everybody has, which keep their places.
    Usual,
    Drive {
        name: String,
        removable: bool,
    },
    /// Stands above the others.
    Suggested,
    Plain,
}

impl Folder {
    pub fn new(path: PathBuf, kind: Kind) -> Self {
        let meta = std::fs::metadata(&path).ok().filter(|_| kind == Kind::Suggested);
        let entry = meta.map(|m| Entry::with(path.clone(), &m));
        Self { entry: entry.unwrap_or_else(|| Entry::new(path)), kind }
    }
}

/// The folders inside a folder, except hidden ones, sorted like its pictures.
pub fn subfolders(dir: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(Vec<u16>, Entry)> = read
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(|m| m.is_dir() && !is_hidden(m))?;
            Some((wide(&e.file_name()), Entry::with(e.path(), &meta)))
        })
        .collect();
    found.sort_by(|a, b| natural(&a.0, &b.0));
    found.into_iter().map(|(_, p)| p).collect()
}

fn is_hidden(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    m.file_attributes() & HIDDEN_OR_SYSTEM != 0
}

/// Every picture and video below these folders. Leaves out what is not
/// meant to be looked at: hidden folders and the insides of software projects.
pub fn all(roots: Vec<PathBuf>) -> Vec<Entry> {
    let mut found = Vec::new();
    // The folders asked for are searched whatever lies in them.
    let mut open: Vec<_> = roots.into_iter().map(|r| (r, true)).collect();
    while let Some((dir, root)) = open.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        let (before, mut inner) = (found.len(), Vec::new());
        let mut project = false;
        for e in read.flatten() {
            let name = e.file_name();
            project |= name == ".git" || name == "package.json" || name == "Cargo.toml";
            let Ok(meta) = e.metadata() else { continue };
            if is_hidden(&meta) {
                continue;
            }
            // Links are neither: following them could go round in circles.
            if meta.is_dir() {
                if !name.as_encoded_bytes().starts_with(b".") && name != "node_modules" {
                    inner.push((e.path(), false));
                }
            } else if meta.is_file() && is_media(Path::new(&name)) {
                found.push(Entry::with(e.path(), &meta));
            }
        }
        if project && !root {
            found.truncate(before);
        } else {
            open.append(&mut inner);
        }
    }
    // One root may be inside another.
    found.sort_unstable_by(|a, b| a.path.as_os_str().cmp(b.path.as_os_str()));
    found.dedup_by(|a, b| a.path.as_os_str() == b.path.as_os_str());
    found
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain([0]).collect()
}

/// "img2" before "img10". Both strings must be null-terminated.
pub fn natural(a: &[u16], b: &[u16]) -> std::cmp::Ordering {
    debug_assert!(a.last() == Some(&0) && b.last() == Some(&0));
    // SAFETY: both slices end with a null and outlive the call.
    unsafe { StrCmpLogicalW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr())) }.cmp(&0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_pictures_by_extension() {
        assert!(is_picture(Path::new("C:\\a\\Photo.JPG")));
        assert!(is_picture(Path::new("x.heic")));
        assert!(!is_picture(Path::new("notes.txt")));
        assert!(!is_picture(Path::new("jpg")));
        assert!(is_media(Path::new("clip.MKV")) && !is_picture(Path::new("clip.MKV")));
        assert_eq!(video_format(Path::new("clip.WebM")), "WebM");
    }

    #[test]
    fn finds_everything_but_projects() {
        let dir = std::env::temp_dir().join(format!("mite-all-{}", std::process::id()));
        for sub in ["trip/day 2", "project/icons", ".cache"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        let files = [
            "a.png",
            "trip/b.jpg",
            "trip/day 2/c.png",
            "project/d.png",
            "project/icons/e.png",
            "project/package.json",
            ".cache/f.png",
            "g.txt",
        ];
        for f in files {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        // Naming a folder twice does not list it twice.
        let found = all(vec![dir.clone(), dir.join("trip")]);
        let folders = subfolders(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let mut names: Vec<_> =
            found.iter().map(|e| e.path.file_name().unwrap().to_string_lossy()).collect();
        names.sort();
        assert_eq!(names, ["a.png", "b.jpg", "c.png"]);
        assert_eq!(folders.len(), 3);
    }

    #[test]
    fn lists_in_natural_order() {
        let dir = std::env::temp_dir().join(format!("mite-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder.png")).unwrap();
        for n in ["img10.png", "img2.png", "IMG1.png", "readme.txt"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let names: Vec<_> = list(&dir)
            .iter()
            .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names, ["IMG1.png", "img2.png", "img10.png"]);
    }
}
