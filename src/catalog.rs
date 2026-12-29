//! What a gallery lists and in which order. Runs on worker threads: sorting
//! twenty thousand names the way File Explorer does takes a moment.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::folder::{self, Entry, Folder, Kind};
use crate::map::Spot;
use crate::people::{self, Person};
use crate::seeker::Senses;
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

/// Stands among the extensions for pictures so small that they are icons, whatever
/// their format. No file name can have this in it.
pub const SMALL: &str = "*small";
/// How large they may be on both sides, in pixels.
pub const SMALL_SIDES: std::ops::RangeInclusive<u32> = 16..=512;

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
    /// Up to this many pixels on both sides, a picture is an icon.
    pub small_side: u32,
    /// Only what has all these words in its name, shows what they say, or has them
    /// written on it. Not remembered.
    pub search: String,
}

impl Default for How {
    fn default() -> Self {
        Self {
            sort: Sort::Modified,
            descending: true,
            group: Group::Month,
            formats: BTreeMap::new(),
            small_side: 128,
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
    pub folders: Vec<Folder>,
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

/// Pictures that lie together on the map, and what that place is called, if it has
/// a name. Compared by identity.
#[derive(Clone)]
pub struct These(pub Arc<(String, Vec<PathBuf>)>);

impl PartialEq for These {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for These {}
impl Hash for These {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (Arc::as_ptr(&self.0) as usize).hash(state);
    }
}
impl std::fmt::Debug for These {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "These({}, {})", self.0.0, self.0.1.len())
    }
}

/// Which of the pictures at a place are wanted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Only {
    #[default]
    Everything,
    /// Those that are nearly the same as another one.
    Alike,
    /// Those that show something like this one.
    Like(PathBuf),
    /// Everybody who is on them, instead of the pictures, or only those who are hidden.
    People(bool),
    /// Those with the person this face belongs to.
    Person(people::Id),
    /// Those that tell where they were taken, on a map.
    Map,
    /// Those from one place on it.
    Around(These),
}

impl Only {
    /// Where one gets by going back.
    pub fn above(&self) -> Option<Self> {
        match self {
            Self::Everything => None,
            Self::Person(_) | Self::People(true) => Some(Self::People(false)),
            Self::Around(_) => Some(Self::Map),
            Self::People(false) | Self::Alike | Self::Like(_) | Self::Map => Some(Self::Everything),
        }
    }

    pub fn is_above(&self, other: &Self) -> bool {
        other.above().is_some_and(|above| above == *self || self.is_above(&above))
    }
}

/// What was found out by looking at the pictures, not only at their names.
#[derive(Default)]
pub struct Hits {
    /// What is searched for is written on these.
    pub written: Vec<PathBuf>,
    /// Something close to it is.
    pub nearly: Vec<PathBuf>,
    /// These show it.
    pub seen: Vec<PathBuf>,
    /// Pictures that are nearly the same, the best one of each set first.
    pub sets: Vec<Vec<PathBuf>>,
    /// Somebody of whom these are has the name that is searched for.
    pub called: Vec<(String, Vec<PathBuf>)>,
    /// Everybody, or only the one who is wanted.
    pub people: Vec<Person>,
    /// So many more are hidden.
    pub unseen: usize,
    /// Where they were taken.
    pub spots: HashMap<PathBuf, Spot>,
    /// How many do not tell.
    pub placeless: usize,
    /// Pictures to leave out because they are too small.
    pub small: HashSet<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Query {
    pub place: Place,
    pub how: How,
    pub only: Only,
    /// Where to look for what is searched for, besides the names.
    pub by: Senses,
    /// Folders that are not to be shown.
    pub excluded: Vec<PathBuf>,
    /// Spares looking at the disk again if only `how` has changed.
    pub known: Option<Known>,
}

impl Query {
    /// The folders to leave out here. Whoever goes into one of them wants to see it.
    fn hides(&self) -> Vec<&Path> {
        let here = |dir: &Path| self.place.dir().is_some_and(|place| within(place, dir));
        self.excluded.iter().map(PathBuf::as_path).filter(|dir| !here(dir)).collect()
    }

    pub fn arrange(&self, found: &Found, hits: &Hits) -> Listing {
        match &self.only {
            Only::Everything => arrange(found, &self.how, &self.hides(), hits),
            Only::Alike => {
                let sets = hits.sets.iter().map(|set| (Heading::Alike, &set[..]));
                self.pick(found, hits, sets.collect())
            }
            Only::Like(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.pick(found, hits, vec![(Heading::Like(name), &hits.seen[..])])
            }
            Only::People(_) => {
                let (people, unseen) = (hits.people.clone(), hits.unseen);
                Listing { people, unseen, ..self.pick(found, hits, Vec::new()) }
            }
            Only::Person(_) => {
                let person = hits.people.first().cloned().map(Box::new);
                let on: HashSet<&Path> =
                    person.iter().flat_map(|p| &p.files).map(PathBuf::as_path).collect();
                let theirs = self.some(found, hits, |path| on.contains(path));
                Listing { person, ..theirs }
            }
            Only::Map => {
                let list = self.some(found, hits, |path| hits.spots.contains_key(path));
                let spots = list.files.iter().map(|e| hits.spots[&*e.path]).collect();
                Listing { spots, placeless: hits.placeless, ..list }
            }
            Only::Around(These(these)) => {
                let there: HashSet<&Path> = these.1.iter().map(PathBuf::as_path).collect();
                self.some(found, hits, |path| there.contains(path))
            }
        }
    }

    /// Only some of the files, ordered like all of them.
    fn some(&self, found: &Found, hits: &Hits, wanted: impl Fn(&Path) -> bool) -> Listing {
        let files = found.files.iter().filter(|e| wanted(&e.path)).cloned().collect();
        let hits = Hits { small: hits.small.clone(), ..Hits::default() };
        arrange(&Found { folders: Vec::new(), files }, &self.how, &self.hides(), &hits)
    }

    /// Only these files, below these headings.
    fn pick(&self, found: &Found, hits: &Hits, parts: Vec<(Heading, &[PathBuf])>) -> Listing {
        let hits = Hits { small: hits.small.clone(), ..Hits::default() };
        let all = arrange(found, &self.how, &self.hides(), &hits);
        let there: HashMap<&Path, &Entry> = all.files.iter().map(|e| (&*e.path, e)).collect();
        let (mut files, mut groups) = (Vec::new(), Vec::new());
        for (heading, paths) in parts {
            let some: Vec<Entry> =
                paths.iter().filter_map(|p| there.get(p.as_path()).copied().cloned()).collect();
            // Nothing is like itself.
            if some.len() > 1 {
                groups.push((heading, some.len()));
                files.extend(some);
            }
        }
        Listing { files, groups, formats: all.formats, hidden: all.hidden, ..Listing::default() }
    }

    /// All files that are not in one of the excluded folders.
    pub fn files<'a>(&self, found: &'a Found) -> impl Iterator<Item = &'a Entry> {
        let hides: Vec<PathBuf> = self.hides().into_iter().map(Path::to_owned).collect();
        found.files.iter().filter(move |e| !hides.iter().any(|dir| within(&e.path, dir)))
    }
}

/// Whether something is a certain folder, or inside it.
pub fn within(path: &Path, dir: &Path) -> bool {
    let (path, dir) = (path.as_os_str().as_encoded_bytes(), dir.as_os_str().as_encoded_bytes());
    let Some((start, rest)) = path.split_at_checked(dir.len()) else { return false };
    let ends = rest.is_empty() || rest[0] == b'\\' || dir.ends_with(b"\\");
    ends && start.eq_ignore_ascii_case(dir)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Heading {
    Day([u16; 3]),
    Month([u16; 2]),
    Year(u16),
    Format(String),
    NoDate,
    /// What was searched for is in their names.
    Named,
    /// It is written on them.
    Written,
    /// Something close to it is.
    Nearly,
    /// It can be seen on them.
    Seen,
    /// They are nearly the same.
    Alike,
    /// They show something like the picture with this name.
    Like(String),
    /// Somebody with this name is on them.
    Called(String),
}

/// What to show, in order.
#[derive(Default, PartialEq)]
pub struct Listing {
    pub folders: Vec<PathBuf>,
    /// What kind of folder each of them is.
    pub kinds: Vec<Kind>,
    pub files: Vec<Entry>,
    /// Headings with the number of files below them; none if not grouped.
    pub groups: Vec<(Heading, usize)>,
    /// First file of every month, if the files are ordered by time.
    pub marks: Vec<([u16; 2], usize)>,
    /// Extensions at this place with their numbers, the most frequent first.
    pub formats: Vec<(String, usize)>,
    /// How many of the excluded folders would have been seen.
    pub hidden: usize,
    /// In place of files.
    pub people: Vec<Person>,
    /// So many more people are hidden.
    pub unseen: usize,
    /// Where each of the files was taken, if they are to be put on a map.
    pub spots: Vec<Spot>,
    /// How many could not be put there.
    pub placeless: usize,
    /// Who is on all of the files.
    pub person: Option<Box<Person>>,
}

pub fn find(place: &Place) -> Found {
    match place {
        Place::Home => {
            let roots = shell::picture_roots();
            let files = folder::all(roots.clone());
            // Without any pictures there is a hint instead of folders.
            let mut folders = Vec::new();
            if !files.is_empty() {
                folders.extend(roots.into_iter().map(|dir| Folder::new(dir, Kind::Usual)));
                folders.extend(shell::ready_drives().into_iter().map(|d| {
                    let kind = Kind::Drive { name: d.name, removable: d.removable };
                    Folder::new(d.root, kind)
                }));
            }
            Found { folders, files }
        }
        Place::Folder(dir) => {
            let mut folders = plain(folder::subfolders(dir));
            if shell::is_own_folder(dir) {
                suggest(&mut folders, &shell::usual_in_own());
            }
            Found { folders, files: folder::list(dir) }
        }
        Place::Near(dir) => {
            // The folders offered are those whose contents are not shown yet.
            let (mut folders, mut files) = (Vec::new(), folder::list(dir));
            for inner in folder::subfolders(dir) {
                files.append(&mut folder::list(&inner.path));
                folders.append(&mut folder::subfolders(&inner.path));
            }
            Found { folders: plain(folders), files }
        }
        Place::Tree(dir) => Found { folders: Vec::new(), files: folder::all(vec![dir.clone()]) },
    }
}

fn plain(folders: Vec<Entry>) -> Vec<Folder> {
    folders.into_iter().map(|entry| Folder { entry, kind: Kind::Plain }).collect()
}

/// Lifts the usual folders and those that changed last out of all the others.
/// The user's own folder is full of ones that programs have made.
fn suggest(folders: &mut Vec<Folder>, usual: &[PathBuf]) {
    /// Changed lately.
    const NEWEST: usize = 2;
    for dir in usual {
        match folders.iter_mut().find(|f| f.entry.path == *dir) {
            Some(f) => f.kind = Kind::Suggested,
            // Kept somewhere else, but still one of the user's.
            None => folders.push(Folder::new(dir.clone(), Kind::Suggested)),
        }
    }
    let own = |f: &&mut Folder| {
        let name = f.entry.path.file_name().unwrap_or_default();
        f.kind == Kind::Plain && !name.as_encoded_bytes().starts_with(b".")
    };
    let mut others: Vec<&mut Folder> = folders.iter_mut().filter(own).collect();
    others.sort_by_key(|f| Reverse(f.entry.modified));
    others.into_iter().take(NEWEST).for_each(|f| f.kind = Kind::Suggested);
}

/// Those of the same kind together, and among themselves in the order of the
/// files. The usual ones and the drives stay as they are.
fn sort_folders(folders: &mut Vec<&Folder>, how: &How) {
    let rank = |f: &Folder| match f.kind {
        Kind::Usual => 0,
        Kind::Drive { .. } => 1,
        Kind::Suggested => 2,
        Kind::Plain => 3,
    };
    let mut keyed: Vec<_> = folders.drain(..).map(|f| (rank(f), f.entry.sort_key(), f)).collect();
    keyed.sort_by(|(rank_a, name_a, a), (rank_b, name_b, b)| {
        let in_order = |order: Ordering| if how.descending { order.reverse() } else { order };
        rank_a.cmp(rank_b).then_with(|| {
            let (name, a, b) = (folder::natural(name_a, name_b), &a.entry, &b.entry);
            match how.sort {
                _ if *rank_a < 2 => Ordering::Equal,
                Sort::Modified => in_order(a.modified.cmp(&b.modified)).then(name),
                Sort::Created => in_order(a.created.cmp(&b.created)).then(name),
                Sort::Name => in_order(name),
                // Nobody knows how much is in them.
                Sort::Size => name,
            }
        })
    });
    folders.extend(keyed.into_iter().map(|(.., f)| f));
}

fn date_of(e: &Entry, how: &How) -> Option<SystemTime> {
    if how.sort == Sort::Created { e.created } else { e.modified }
}

fn sort_files(files: &mut Vec<&Entry>, how: &How) {
    match how.sort {
        Sort::Modified | Sort::Created => files.sort_by_key(|e| date_of(e, how)),
        Sort::Size => files.sort_by_key(|e| e.bytes),
        Sort::Name => {
            let mut keyed: Vec<_> = files.drain(..).map(|e| (e.sort_key(), e)).collect();
            keyed.sort_by(|a, b| folder::natural(&a.0, &b.0));
            files.extend(keyed.into_iter().map(|(_, e)| e));
        }
    }
    if how.descending {
        files.reverse();
    }
}

fn arrange(found: &Found, how: &How, hides: &[&Path], hits: &Hits) -> Listing {
    let mut hidden = vec![false; hides.len()];
    let mut shown = |path: &Path| {
        let at = hides.iter().position(|dir| within(path, dir));
        at.iter().for_each(|i| hidden[*i] = true);
        at.is_none()
    };
    let there: Vec<&Entry> = found.files.iter().filter(|e| shown(&e.path)).collect();
    let mut folders: Vec<&Folder> = found.folders.iter().collect();
    folders.retain(|f| shown(&f.entry.path));
    let hidden = hidden.into_iter().filter(|h| *h).count();

    let mut formats: BTreeMap<String, usize> = BTreeMap::new();
    for e in &there {
        *formats.entry(e.extension()).or_default() += 1;
    }
    let mut formats: Vec<_> = formats.into_iter().collect();
    formats.sort_by_key(|(_, n)| Reverse(*n));

    let words: Vec<String> = how.search.split_whitespace().map(str::to_lowercase).collect();
    let matches = |path: &Path| {
        if words.is_empty() {
            return true;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        words.iter().all(|w| name.contains(w))
    };
    folders.retain(|f| matches(&f.entry.path));
    sort_folders(&mut folders, how);
    let kinds = folders.iter().map(|f| f.kind.clone()).collect();
    let folders = folders.into_iter().map(|f| f.entry.path.clone()).collect();
    let shows = |e: &Entry| how.shows(&e.extension()) && !hits.small.contains(&*e.path);
    let mut more: Vec<(Heading, Vec<&Entry>)> = Vec::new();
    let called = hits.called.iter().map(|(name, on)| (Heading::Called(name.clone()), on));
    let reasons = called.chain([
        (Heading::Written, &hits.written),
        (Heading::Nearly, &hits.nearly),
        (Heading::Seen, &hits.seen),
    ]);
    let reasons: Vec<_> = reasons.filter(|(_, paths)| !paths.is_empty()).collect();
    if !reasons.is_empty() {
        let mut others: HashMap<&Path, &Entry> = there
            .iter()
            .filter(|e| shows(e) && !matches(&e.path))
            .map(|e| (&*e.path, *e))
            .collect();
        // Each of them only once, for the better reason.
        for (heading, paths) in reasons {
            let mut files: Vec<_> =
                paths.iter().filter_map(|p| others.remove(p.as_path())).collect();
            // What can be seen on them is there more or less: the best ones first.
            if heading != Heading::Seen {
                sort_files(&mut files, how);
            }
            more.push((heading, files));
        }
        more.retain(|(_, files)| !files.is_empty());
    }
    let mut files: Vec<&Entry> =
        there.into_iter().filter(|e| shows(e) && matches(&e.path)).collect();
    sort_files(&mut files, how);

    if !more.is_empty() {
        // Why they were found counts more than when they were taken.
        let parts = [(Heading::Named, files)].into_iter().chain(more);
        let parts: Vec<_> = parts.filter(|(_, files)| !files.is_empty()).collect();
        let groups = parts.iter().map(|(heading, files)| (heading.clone(), files.len())).collect();
        let files = parts.into_iter().flat_map(|(_, files)| files).cloned().collect();
        return Listing { folders, kinds, files, groups, formats, hidden, ..Listing::default() };
    }

    let by_date = matches!(how.sort, Sort::Modified | Sort::Created);
    let mut dated: Vec<(Option<[u16; 3]>, &Entry)> = files
        .into_iter()
        .map(|e| (date_of(e, how).and_then(shell::local_time).map(|[y, m, d, ..]| [y, m, d]), e))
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
    Listing { folders, kinds, files, groups, marks, formats, hidden, ..Listing::default() }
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

    fn folders(paths: &[&str]) -> Vec<Folder> {
        plain(paths.iter().map(|p| Entry::new(p.into())).collect())
    }

    #[test]
    fn suggests_folders() {
        let all = [("a", 5), ("b10", 9), ("b2", 1), (".x", 99), ("Music", 2)];
        let mut all = plain(all.map(|(name, day)| entry(name, day, 0)).into());
        suggest(&mut all, &["Music".into(), "D:/nowhere/Videos".into()]);
        let files = Vec::new();
        let found = Found { folders: all, files };
        let list = |sort, descending| {
            let l =
                arrange(&found, &How { sort, descending, ..How::default() }, &[], &Hits::default());
            let first = l.kinds.iter().filter(|k| **k == Kind::Suggested).count();
            assert!(l.kinds[..first].iter().all(|k| *k == Kind::Suggested));
            let names: Vec<_> = l.folders.iter().map(|p| p.display().to_string()).collect();
            (first, names.join(" "))
        };
        // Those that changed last are among them, except the ones of programs.
        assert_eq!(list(Sort::Name, false), (4, "a b10 Music D:/nowhere/Videos .x b2".into()));
        assert_eq!(list(Sort::Modified, true), (4, "b10 a Music D:/nowhere/Videos .x b2".into()));
    }

    fn names(l: &Listing) -> Vec<String> {
        l.files.iter().map(|e| e.path.display().to_string()).collect()
    }

    #[test]
    fn videos_are_left_out_until_asked_for() {
        let mut how = How::default();
        let l = arrange(&found(), &how, &[], &Hits::default());
        assert_eq!(names(&l), ["b2.JPG", "a.png", "b10.jpg", "c.gif"]);
        assert_eq!(l.formats.iter().map(|f| f.1).sum::<usize>(), 5, "but they are counted");
        assert_eq!(l.formats[0], ("jpg".to_owned(), 2));
        how.show("mp4", true);
        how.show("jpg", false);
        assert_eq!(
            names(&arrange(&found(), &how, &[], &Hits::default())),
            ["clip.mp4", "a.png", "c.gif"]
        );
        how.show("mp4", false);
        how.show("jpg", true);
        assert_eq!(how, How::default(), "only differences are remembered");
    }

    #[test]
    fn searches_names_only() {
        let found = Found { folders: folders(&["C:/b2", "C:/x"]), ..found() };
        let search = |s: &str| {
            let l = arrange(
                &found,
                &How { search: s.to_owned(), ..How::default() },
                &[],
                &Hits::default(),
            );
            (l.folders.len(), names(&l))
        };
        assert_eq!(search(" JPG b "), (0, vec!["b2.JPG".to_owned(), "b10.jpg".to_owned()]));
        assert_eq!(search("B2"), (1, vec!["b2.JPG".to_owned()]));
        assert_eq!(search("  ").1.len(), 4);
        assert_eq!(search("c:"), (0, vec![]));
    }

    #[test]
    fn what_can_be_seen_comes_after_names() {
        let how = |s: &str| How { search: s.to_owned(), ..How::default() };
        let list = |s: &str, written: &[&str], seen: &[&str]| {
            let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect();
            let hits = Hits { written: paths(written), seen: paths(seen), ..Hits::default() };
            arrange(&found(), &how(s), &[], &hits)
        };
        let l = list("b", &[], &["c.gif", "clip.mp4", "b2.JPG", "a.png"]);
        assert_eq!(names(&l), ["b2.JPG", "b10.jpg", "c.gif", "a.png"], "the best one first");
        assert_eq!(l.groups, [(Heading::Named, 2), (Heading::Seen, 2)]);
        let l = list("cat", &["a.png"], &["c.gif", "a.png"]);
        assert_eq!(names(&l), ["a.png", "c.gif"], "each of them once");
        assert_eq!(l.groups, [(Heading::Written, 1), (Heading::Seen, 1)]);
        // What is written there or not has no order of its own.
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect();
        let hits = Hits { nearly: paths(&["a.png", "c.gif", "b10.jpg"]), ..Hits::default() };
        for (descending, order) in
            [(true, ["c.gif", "b10.jpg", "a.png"]), (false, ["a.png", "b10.jpg", "c.gif"])]
        {
            let how = How { sort: Sort::Name, descending, ..how("cat") };
            let l = arrange(&found(), &how, &[], &hits);
            assert_eq!(names(&l), order);
            assert_eq!(l.groups, [(Heading::Nearly, 3)]);
        }
        // As always if there is nothing.
        let l = list("b2", &["b2.JPG"], &["b2.JPG"]);
        assert_eq!(l.groups, [(Heading::Month([1971, 2]), 1)]);
    }

    #[test]
    fn lists_only_those_that_are_alike() {
        let query = |only| Query {
            place: Place::Home,
            how: How::default(),
            only,
            by: Senses::default(),
            excluded: Vec::new(),
            known: None,
        };
        let sets = [&["a.png", "b2.JPG"][..], &["b10.jpg", "clip.mp4"], &["c.gif", "gone.jpg"]];
        let sets = sets.map(|s| s.iter().map(PathBuf::from).collect()).into();
        let hits = Hits { sets, seen: vec!["c.gif".into(), "a.png".into()], ..Hits::default() };
        let l = query(Only::Alike).arrange(&found(), &hits);
        assert_eq!(names(&l), ["a.png", "b2.JPG"], "nothing is left alone");
        assert_eq!(l.groups, [(Heading::Alike, 2)]);
        let l = query(Only::Like("c.gif".into())).arrange(&found(), &hits);
        assert_eq!((names(&l), l.marks.len()), (vec!["c.gif".into(), "a.png".into()], 0));
        assert_eq!(l.formats.len(), 4, "one can still choose from all formats");
    }

    #[test]
    fn excluded_folders_are_left_out() {
        assert!(within(Path::new("C:\\a\\B"), Path::new("c:\\A")));
        assert!(within(Path::new("C:\\a"), Path::new("C:\\a")));
        assert!(within(Path::new("C:\\a"), Path::new("C:\\")));
        assert!(!within(Path::new("C:\\ab"), Path::new("C:\\a")));
        assert!(!within(Path::new("C:\\"), Path::new("C:\\a")));

        let files = ["C:\\p\\a.png", "C:\\p\\own\\b.png", "C:\\p\\own\\in\\c.mp4"];
        let files = files.map(|f| entry(f, 1, 1)).into();
        let found = Found { folders: folders(&["C:\\p\\own", "C:\\p\\x"]), files };
        let list = |place| {
            let excluded = vec!["C:\\p\\own".into(), "D:\\other".into()];
            let how = How::default();
            let l = Query {
                place,
                how,
                only: Only::Everything,
                by: Senses::default(),
                excluded,
                known: None,
            }
            .arrange(&found, &Hits::default());
            (l.folders.len(), l.files.len(), l.formats.len(), l.hidden)
        };
        assert_eq!(list(Place::Home), (1, 1, 1, 1));
        assert_eq!(list(Place::Tree("C:\\p".into())), (1, 1, 1, 1));
        // One may still go there.
        assert_eq!(list(Place::Folder("C:\\p\\own".into())), (2, 2, 2, 0));
    }

    #[test]
    fn sorts_and_groups() {
        let how = |sort, descending, group| How { sort, descending, group, ..How::default() };
        let l = arrange(&found(), &how(Sort::Name, false, Group::None), &[], &Hits::default());
        assert_eq!(names(&l), ["a.png", "b2.JPG", "b10.jpg", "c.gif"]);
        assert!(l.groups.is_empty() && l.marks.is_empty());

        let l = arrange(&found(), &how(Sort::Size, true, Group::Year), &[], &Hits::default());
        assert_eq!(names(&l), ["b2.JPG", "c.gif", "b10.jpg", "a.png"]);
        assert_eq!(l.groups, [(Heading::Year(1971), 1), (Heading::Year(1970), 3)]);
        assert_eq!(l.marks, [([1971, 0], 0), ([1970, 0], 1)]);

        let l = arrange(&found(), &how(Sort::Modified, false, Group::Month), &[], &Hits::default());
        assert_eq!(l.groups.iter().map(|g| g.1).collect::<Vec<_>>(), [1, 2, 1]);
        assert_eq!(l.marks, [([1970, 1], 0), ([1970, 2], 1), ([1971, 2], 3)]);

        let l = arrange(&found(), &how(Sort::Name, false, Group::Format), &[], &Hits::default());
        assert_eq!(names(&l), ["c.gif", "b2.JPG", "b10.jpg", "a.png"]);
    }
}
