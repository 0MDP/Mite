//! The path above a gallery as a field to type into, with a list of folders
//! below it: recent and usual ones, or those that begin with what was typed.

use std::path::{Path, PathBuf};

use super::{Action, App, Crumb, Effect, MenuItem, Timer};
use crate::catalog::{Place, within};
use crate::field::Edit;
use crate::gfx::{Font, Icon, Symbol};
use crate::loader::Job;
use crate::ui::{Id, Rect};
use crate::{folder, shell};

/// Typed paths that are remembered.
pub const MAX_RECENT: usize = 6;
/// Folders offered while something is typed.
const MAX_OFFERS: usize = 12;

/// A folder everybody has, under the name people know it by.
pub struct Usual {
    dir: PathBuf,
    label: String,
    icon: Symbol,
    /// Listed below the path.
    offered: bool,
}

/// Something to choose from the list below the path.
struct Offer {
    dir: PathBuf,
    label: String,
    icon: Icon,
    /// Starts another part of the list.
    line_above: bool,
}

impl App {
    fn usual(&self) -> &[Usual] {
        self.usual.get_or_init(|| {
            let s = self.s;
            let known = [
                (s.pictures, Symbol::FolderPictures),
                (s.all_videos, Symbol::FolderVideos),
                (s.downloads, Symbol::FolderDownloads),
                (s.desktop, Symbol::Desktop),
                (s.documents, Symbol::FolderDocuments),
                (s.music, Symbol::FolderMusic),
                // These go by their own names.
                ("", Symbol::FolderUser),
                ("", Symbol::FolderCloud),
            ];
            let offered = shell::usual_folders().map(|dir| (dir, true));
            let others = shell::other_folders().map(|dir| (dir, false));
            let all = offered.into_iter().chain(others).zip(known);
            all.filter_map(|((dir, offered), (label, icon))| {
                let dir = dir?;
                let label = if label.is_empty() { name(&dir) } else { label.to_owned() };
                Some(Usual { dir, label, icon, offered })
            })
            .collect()
        })
    }

    /// Name and icon of a folder inside a gallery.
    pub fn folder_label(&self, dir: &Path) -> (String, Symbol) {
        match self.usual().iter().find(|u| u.dir == dir) {
            Some(u) => (u.label.clone(), u.icon),
            None => {
                let name = name(dir);
                let icon = match () {
                    _ if dir.parent().is_none() && shell::is_removable(dir) => Symbol::Usb,
                    _ if dir.parent().is_none() => Symbol::Drive,
                    _ if is_cloud(&name) => Symbol::FolderCloud,
                    _ => Symbol::Folder,
                };
                (name, icon)
            }
        }
    }

    /// The way from the drive to a folder.
    pub(super) fn crumbs_to(&self, place: &Place) -> Vec<Crumb> {
        let Some(dir) = place.dir() else {
            return vec![Crumb { label: self.s.all_photos.to_owned(), place: Place::Home }];
        };
        let crumb =
            |p: &Path| Crumb { label: self.folder_label(p).0, place: Place::Folder(p.to_owned()) };
        let mut out: Vec<Crumb> = dir.ancestors().map(crumb).collect();
        out.reverse();
        out
    }

    /// Turns the path into a field, with everything selected.
    pub(super) fn start_path(&mut self) {
        self.stop_typing();
        if let Some(dir) = self.gallery.place.dir() {
            let text = dir.display().to_string();
            self.path.insert(&text);
            self.path.edit(Edit::SelectAll);
        }
        self.path.active = true;
        self.show_caret();
        self.relayout();
        self.offer();
    }

    /// Where the path is typed, and how far it is moved to the left.
    pub fn path_area(&self) -> (Rect, f32) {
        let r = self.layout.path;
        self.typing_area(&self.path, Rect::new(r.x + 14.0, r.y, (r.w - 28.0).max(10.0), r.h))
    }

    pub(super) fn click_path(&mut self, x: f32) {
        if !self.path.active {
            return self.start_path();
        }
        let (area, moved) = self.path_area();
        let count = self.characters_before(&self.path, x - area.x + moved);
        self.path.place(count);
        self.show_caret();
        self.offer();
    }

    /// Lists the folders that may be meant.
    pub(super) fn offer(&mut self) {
        let typed = if self.path.all { "" } else { typed(self.path.text()) };
        let offers = match typed.rfind(['\\', '/']) {
            Some(i) => {
                let (dir, start) = (PathBuf::from(&typed[..=i]), typed[i + 1..].to_lowercase());
                match &self.inside {
                    Some((of, folders)) if *of == dir => folders
                        .iter()
                        .filter(|f| name(f).to_lowercase().starts_with(&start))
                        .filter(|f| !self.is_excluded(f))
                        .take(MAX_OFFERS)
                        .map(|f| self.offer_of(f))
                        .collect(),
                    _ => {
                        if dir.is_absolute() && !self.pending.contains(&Job::Inside(dir.clone())) {
                            self.queue(Job::Inside(dir), true);
                        }
                        // What is there stays until the answer comes.
                        return;
                    }
                }
            }
            None => self.first_offers(&typed.to_lowercase()),
        };
        self.offers = offers.iter().map(|o| o.dir.clone()).collect();
        if offers.is_empty() {
            self.menu = None;
            return;
        }
        let room = self.layout.path.w - 80.0;
        let items = offers.into_iter().enumerate().map(|(i, o)| {
            // A folder inside the typed one needs no explanation.
            let whole = o.dir.display().to_string();
            let keys = if typed.contains(['\\', '/']) || o.dir.parent().is_none() {
                String::new()
            } else {
                let room = room - self.width_of(&o.label, Font::Body);
                shortened(&whole, room, |s| self.width_of(s, Font::Caption))
            };
            MenuItem {
                icon: Some(o.icon),
                label: o.label,
                keys,
                action: Action::Offer(i),
                line_above: o.line_above,
                checked: None,
            }
        });
        let items = items.collect();
        self.open_menu(Id::Path, items);
    }

    /// Not to be mentioned to somebody who looks for folders.
    fn is_excluded(&self, dir: &Path) -> bool {
        self.excluded.iter().any(|e| within(dir, e))
    }

    fn offer_of(&self, dir: &Path) -> Offer {
        let (label, icon) = self.folder_label(dir);
        Offer { dir: dir.to_owned(), label, icon: icon.into(), line_above: false }
    }

    /// Recent folders, the usual ones and the drives.
    fn first_offers(&self, typed: &str) -> Vec<Offer> {
        let recent =
            self.recent.iter().map(|d| Offer { icon: '\u{E81C}'.into(), ..self.offer_of(d) });
        let usual = self.usual().iter().filter(|u| u.offered).map(|u| self.offer_of(&u.dir));
        let drives = shell::drives().into_iter().map(|d| self.offer_of(&d));
        let mut out: Vec<Offer> = Vec::new();
        for part in [recent.collect(), usual.collect(), drives.collect::<Vec<_>>()] {
            let begins = out.len();
            for o in part {
                let fits = o.label.to_lowercase().contains(typed)
                    || o.dir.to_string_lossy().to_lowercase().contains(typed);
                if fits && !self.is_excluded(&o.dir) && out.iter().all(|known| known.dir != o.dir) {
                    out.push(Offer { line_above: begins > 0 && out.len() == begins, ..o });
                }
            }
        }
        out
    }

    fn width_of(&self, s: &str, font: Font) -> f32 {
        self.gfx.as_ref().map_or(0.0, |g| g.text_width(s, font))
    }

    /// The folders inside another one have been found.
    pub(super) fn on_inside(&mut self, dir: PathBuf, folders: Vec<PathBuf>) {
        self.inside = Some((dir, folders));
        if self.path.active && !self.path.all {
            self.offer();
        }
    }

    /// Puts the selected folder, or else the first one, into the field.
    pub fn complete_path(&mut self) {
        let at = self.menu.as_ref().and_then(|m| m.selected).unwrap_or(0);
        if self.path.all {
            // Nothing was typed yet: goes on inside the folder that is shown.
            self.path.edit(Edit::End);
        } else if let Some(dir) = self.offers.get(at).filter(|_| self.menu.is_some()) {
            let text = dir.display().to_string();
            self.path.clear();
            self.path.insert(&text);
        }
        if !self.path.text().is_empty() && !self.path.text().ends_with('\\') {
            self.path.insert("\\");
        }
        self.show_caret();
        self.offer();
    }

    /// Goes where the typed path leads.
    pub fn enter_path(&mut self) {
        let Some(path) = parse(self.path.text()) else { return self.stop_typing() };
        if path.is_dir() {
            self.go_to(path);
        } else if path.is_file() && folder::is_media(&path) {
            self.open(path);
        } else {
            self.notify(self.s.no_such_folder);
        }
    }

    pub(super) fn take_offer(&mut self, index: usize) {
        if let Some(dir) = self.offers.get(index).cloned() {
            self.go_to(dir);
        }
    }

    fn go_to(&mut self, dir: PathBuf) {
        let usual = self.usual().iter().any(|u| u.offered && u.dir == dir);
        if !usual && !self.is_excluded(&dir) && dir.parent().is_some() {
            self.recent.retain(|d| *d != dir);
            self.recent.insert(0, dir.clone());
            self.recent.truncate(MAX_RECENT);
        }
        self.stop_typing();
        self.open_gallery(Place::Folder(dir));
    }

    /// The path as text, for the clipboard.
    pub fn copy_typed_path(&mut self) {
        if self.path.all {
            self.effects.push(Effect::CopyText(self.path.text().to_owned(), self.s.path_copied));
        }
    }

    pub(super) fn end_path(&mut self) {
        self.path.clear();
        self.path.active = false;
        if self.menu.as_ref().is_some_and(|m| m.owner == Id::Path) {
            self.menu = None;
        }
        self.effects.push(Effect::StopTimer(Timer::Caret));
    }
}

fn name(dir: &Path) -> String {
    match dir.file_name() {
        Some(n) => n.to_string_lossy().into_owned(),
        None => dir.display().to_string().trim_end_matches('\\').to_owned(),
    }
}

/// The end of a path, as much of it as there is room for.
pub fn shortened(path: &str, room: f32, width: impl Fn(&str) -> f32) -> String {
    if width(path) <= room {
        return path.to_owned();
    }
    let ends = path.char_indices().filter(|(_, c)| *c == '\\').map(|(i, _)| i);
    ends.map(|i| format!("…{}", &path[i..])).find(|s| width(s) <= room).unwrap_or_default()
}

/// Whether a folder with this name is kept in step with one on the internet.
fn is_cloud(name: &str) -> bool {
    const NAMES: [&str; 9] = [
        "dropbox",
        "google drive",
        "googledrive",
        "icloud drive",
        "iclouddrive",
        "icloud photos",
        "icloudphotos",
        "yandexdisk",
        "yandex.disk",
    ];
    let name = name.to_lowercase();
    name.starts_with("onedrive") || name == "яндекс.диск" || NAMES.contains(&name.as_str())
}

/// "Copy as path" in File Explorer adds quotation marks.
fn typed(text: &str) -> &str {
    text.trim().trim_matches('"').trim()
}

fn parse(text: &str) -> Option<PathBuf> {
    let text = typed(text);
    // On its own this would be the current folder of that drive.
    let text = if text.ends_with(':') { format!("{text}\\") } else { text.to_owned() };
    // Leaves out separators at the end.
    let path: PathBuf = Path::new(&text).components().collect();
    (!text.is_empty()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_what_people_paste() {
        let is = |text: &str, path: &str| assert_eq!(parse(text).unwrap().as_os_str(), path);
        is(" \"D:\\My photos\\2024\\\" ", "D:\\My photos\\2024");
        is("c:", "c:\\");
        is("C:/Users/x/", "C:\\Users\\x");
        is("\\\\server\\share\\a", "\\\\server\\share\\a");
        assert_eq!(parse(" \"\" "), None);
        assert_eq!((name(Path::new("C:\\")), name(Path::new("C:\\a"))), ("C:".into(), "a".into()));
    }
}
