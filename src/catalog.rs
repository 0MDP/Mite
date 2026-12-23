//! What a gallery lists and in which order. Runs on worker threads: sorting
//! twenty thousand names the way File Explorer does takes a moment.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::folder::{self, Entry};
use crate::shell;

/// What a gallery shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// Every picture of the user.
    Home,
    Folder(PathBuf),
    /// A folder with what is in the folders right inside it.
    Near(PathBuf),
    /// A folder with everything below it.
    Tree(PathBuf),
}

impl Place {
    pub fn dir(&self) -> Option<&Path> {
        match self {
            Self::Home => None,
            Self::Folder(dir) | Self::Near(dir) | Self::Tree(dir) => Some(dir),
        }
    }

    /// Another folder, with as much of what is inside.
    pub fn same_depth(&self, dir: PathBuf) -> Self {
        match self {
            Self::Home | Self::Folder(_) => Self::Folder(dir),
            Self::Near(_) => Self::Near(dir),
            Self::Tree(_) => Self::Tree(dir),
        }
    }

    /// The same folder with more of what is inside, or without any after all.
    pub fn next_depth(&self) -> Self {
        match self.clone() {
            Self::Home => Self::Home,
            Self::Folder(dir) => Self::Near(dir),
            Self::Near(dir) => Self::Tree(dir),
            Self::Tree(dir) => Self::Folder(dir),
        }
    }

    /// What its formats are remembered under. Empty for every picture.
    pub fn key(&self) -> PathBuf {
        self.dir().map(Path::to_owned).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sort {
    Modified,
    Created,
    Name,
    Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    None,
    Day,
    Month,
    Year,
    Format,
}

/// Formats that were switched on or off by hand, by extension.
pub type Formats = BTreeMap<String, bool>;

/// Those of every place where something was switched; see `Place::key`.
pub type Filters = BTreeMap<PathBuf, Formats>;

/// The user's choice of order and contents.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct How {
    pub sort: Sort,
    pub descending: bool,
    pub group: Group,
    /// Only for the place that is shown.
    pub formats: Formats,
    /// Only what has all these words in its name. Not remembered.
    pub search: String,
}

impl Default for How {
    fn default() -> Self {
        Self {
            sort: Sort::Modified,
            descending: true,
            group: Group::Month,
            formats: BTreeMap::new(),
            search: String::new(),
        }
    }
}

impl How {
    /// Videos and icons are only listed once somebody asks for them.
    fn usually_shows(ext: &str) -> bool {
        !folder::is_video_ext(ext) && !folder::is_icon_ext(ext)
    }

    pub fn shows(&self, ext: &str) -> bool {
        self.formats.get(ext).copied().unwrap_or(Self::usually_shows(ext))
    }

    pub fn show(&mut self, ext: &str, on: bool) {
        if on != Self::usually_shows(ext) {
            self.formats.insert(ext.to_owned(), on);
        } else {
            self.formats.remove(ext);
        }
    }
}

/// Everything found at a place, before anything is left out.
pub struct Found {
    pub folders: Vec<PathBuf>,
    pub files: Vec<Entry>,
}

/// Shared, and only compared by identity.
#[derive(Clone)]
pub struct Known(pub Arc<Found>);

impl PartialEq for Known {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Known {}
impl Hash for Known {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (Arc::as_ptr(&self.0) as usize).hash(state);
    }
}
impl std::fmt::Debug for Known {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Known({})", self.0.files.len())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Query {
    pub place: Place,
    pub how: How,
    /// Spares looking at the disk again if only `how` has changed.
    pub known: Option<Known>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Heading {
    Day([u16; 3]),
    Month([u16; 2]),
    Year(u16),
    Format(String),
    NoDate,
}

/// What to show, in order.
#[derive(Default, PartialEq)]
pub struct Listing {
    pub folders: Vec<PathBuf>,
    pub files: Vec<Entry>,
    /// Headings with the number of files below them; none if not grouped.
    pub groups: Vec<(Heading, usize)>,
    /// First file of every month, if the files are ordered by time.
    pub marks: Vec<([u16; 2], usize)>,
    /// Extensions at this place with their numbers, the most frequent first.
    pub formats: Vec<(String, usize)>,
}

pub fn find(place: &Place) -> Found {
    match place {
        Place::Home => {
            let roots = shell::picture_roots();
            let files = folder::all(roots.clone());
            // Without any pictures there is a hint instead of folders.
            let folders = if files.is_empty() { Vec::new() } else { roots };
            Found { folders, files }
        }
        Place::Folder(dir) => Found { folders: folder::subfolders(dir), files: folder::list(dir) },
        Place::Near(dir) => {
            // The folders offered are those whose contents are not shown yet.
            let (mut folders, mut files) = (Vec::new(), folder::list(dir));
            for inner in folder::subfolders(dir) {
                files.append(&mut folder::list(&inner));
                folders.append(&mut folder::subfolders(&inner));
            }
            Found { folders, files }
        }
        Place::Tree(dir) => Found { folders: Vec::new(), files: folder::all(vec![dir.clone()]) },
    }
}

pub fn arrange(found: &Found, how: &How) -> Listing {
    let mut formats: BTreeMap<String, usize> = BTreeMap::new();
    for e in &found.files {
        *formats.entry(e.extension()).or_default() += 1;
    }
    let mut formats: Vec<_> = formats.into_iter().collect();
    formats.sort_by_key(|(_, n)| Reverse(*n));

    let date_of = |e: &Entry| if how.sort == Sort::Created { e.created } else { e.modified };
    let words: Vec<String> = how.search.split_whitespace().map(str::to_lowercase).collect();
    let matches = |path: &Path| {
        if words.is_empty() {
            return true;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        words.iter().all(|w| name.contains(w))
    };
    let folders = found.folders.iter().filter(|p| matches(p)).cloned().collect();
    let mut files: Vec<&Entry> =
        found.files.iter().filter(|e| how.shows(&e.extension()) && matches(&e.path)).collect();
    match how.sort {
        Sort::Modified | Sort::Created => files.sort_by_key(|e| date_of(e)),
        Sort::Size => files.sort_by_key(|e| e.bytes),
        Sort::Name => {
            let mut keyed: Vec<_> = files.into_iter().map(|e| (e.sort_key(), e)).collect();
            keyed.sort_by(|a, b| folder::natural(&a.0, &b.0));
            files = keyed.into_iter().map(|(_, e)| e).collect();
        }
    }
    if how.descending {
        files.reverse();
    }

    let by_date = matches!(how.sort, Sort::Modified | Sort::Created);
    let mut dated: Vec<(Option<[u16; 3]>, &Entry)> = files
        .into_iter()
        .map(|e| (date_of(e).and_then(shell::local_time).map(|[y, m, d, ..]| [y, m, d]), e))
        .collect();
    let part = |d: Option<[u16; 3]>| {
        d.map(|[y, m, d]| match how.group {
            Group::Day => [y, m, d],
            Group::Month => [y, m, 0],
            _ => [y, 0, 0],
        })
    };
    let dates = matches!(how.group, Group::Day | Group::Month | Group::Year);
    let newest_first = !by_date || how.descending;
    if dates {
        // Files without a date come last either way.
        dated.sort_by(|(a, _), (b, _)| match (part(*a), part(*b)) {
            (Some(a), Some(b)) if newest_first => b.cmp(&a),
            (Some(a), Some(b)) => a.cmp(&b),
            (a, b) => a.is_none().cmp(&b.is_none()),
        });
    } else if how.group == Group::Format {
        dated.sort_by_cached_key(|(_, e)| e.extension());
    }

    let mut groups: Vec<(Heading, usize)> = Vec::new();
    if how.group != Group::None {
        for (d, e) in &dated {
            let heading = match (how.group, *d) {
                (Group::Format, _) => Heading::Format(e.extension()),
                (_, None) => Heading::NoDate,
                (Group::Day, Some(d)) => Heading::Day(d),
                (Group::Month, Some([y, m, _])) => Heading::Month([y, m]),
                (_, Some([y, ..])) => Heading::Year(y),
            };
            match groups.last_mut() {
                Some((last, n)) if *last == heading => *n += 1,
                _ => groups.push((heading, 1)),
            }
        }
    }

    let mut marks: Vec<([u16; 2], usize)> = Vec::new();
    if dates || (how.group == Group::None && by_date) {
        // Within a year, any order but the one by date mixes up the months.
        let months = by_date || how.group != Group::Year;
        for (i, (d, _)) in dated.iter().enumerate() {
            let Some([y, m, _]) = *d else { continue };
            let mark = [y, if months { m } else { 0 }];
            if marks.last().is_none_or(|(last, _)| *last != mark) {
                marks.push((mark, i));
            }
        }
    }
    let files = dated.into_iter().map(|(_, e)| e.clone()).collect();
    Listing { folders, files, groups, marks, formats }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn entry(name: &str, day: u64, bytes: u64) -> Entry {
        let time = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(day * 86_400 + 43_200));
        Entry { modified: time, bytes, ..Entry::new(name.into()) }
    }

    fn found() -> Found {
        let files = vec![
            entry("b10.jpg", 40, 5),
            entry("b2.JPG", 400, 9),
            entry("a.png", 41, 1),
            entry("clip.mp4", 401, 99),
            entry("c.gif", 1, 7),
        ];
        Found { folders: Vec::new(), files }
    }

    fn names(l: &Listing) -> Vec<String> {
        l.files.iter().map(|e| e.path.display().to_string()).collect()
    }

    #[test]
    fn videos_are_left_out_until_asked_for() {
        let mut how = How::default();
        let l = arrange(&found(), &how);
        assert_eq!(names(&l), ["b2.JPG", "a.png", "b10.jpg", "c.gif"]);
        assert_eq!(l.formats.iter().map(|f| f.1).sum::<usize>(), 5, "but they are counted");
        assert_eq!(l.formats[0], ("jpg".to_owned(), 2));
        how.show("mp4", true);
        how.show("jpg", false);
        assert_eq!(names(&arrange(&found(), &how)), ["clip.mp4", "a.png", "c.gif"]);
        how.show("mp4", false);
        how.show("jpg", true);
        assert_eq!(how, How::default(), "only differences are remembered");
    }

    #[test]
    fn searches_names_only() {
        let found = Found { folders: vec!["C:/b2".into(), "C:/x".into()], ..found() };
        let search = |s: &str| {
            let l = arrange(&found, &How { search: s.to_owned(), ..How::default() });
            (l.folders.len(), names(&l))
        };
        assert_eq!(search(" JPG b "), (0, vec!["b2.JPG".to_owned(), "b10.jpg".to_owned()]));
        assert_eq!(search("B2"), (1, vec!["b2.JPG".to_owned()]));
        assert_eq!(search("  ").1.len(), 4);
        assert_eq!(search("c:"), (0, vec![]));
    }

    #[test]
    fn sorts_and_groups() {
        let how = |sort, descending, group| How { sort, descending, group, ..How::default() };
        let l = arrange(&found(), &how(Sort::Name, false, Group::None));
        assert_eq!(names(&l), ["a.png", "b2.JPG", "b10.jpg", "c.gif"]);
        assert!(l.groups.is_empty() && l.marks.is_empty());

        let l = arrange(&found(), &how(Sort::Size, true, Group::Year));
        assert_eq!(names(&l), ["b2.JPG", "c.gif", "b10.jpg", "a.png"]);
        assert_eq!(l.groups, [(Heading::Year(1971), 1), (Heading::Year(1970), 3)]);
        assert_eq!(l.marks, [([1971, 0], 0), ([1970, 0], 1)]);

        let l = arrange(&found(), &how(Sort::Modified, false, Group::Month));
        assert_eq!(l.groups.iter().map(|g| g.1).collect::<Vec<_>>(), [1, 2, 1]);
        assert_eq!(l.marks, [([1970, 1], 0), ([1970, 2], 1), ([1971, 2], 3)]);

        let l = arrange(&found(), &how(Sort::Name, false, Group::Format));
        assert_eq!(names(&l), ["c.gif", "b2.JPG", "b10.jpg", "a.png"]);
    }
}
