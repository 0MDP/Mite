//! Gets the tiles of the map: from the disk if they have been there before, or from
//! OpenFreeMap. The server learns which parts of the world are looked at, but nothing
//! about the pictures.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

use super::Tile;
use super::tile::{DEEPEST, Drawn, Look, Painter};
use crate::fetch::{self, Site};

/// Tells where the tiles are at present.
const INDEX: &str = "https://tiles.openfreemap.org/planet";
/// Most of the time is spent waiting for an answer.
const THREADS: usize = 4;
/// Larger ones do not exist.
const MOST: usize = 12 << 20;
/// Once more is kept on the disk, the oldest tiles go.
const KEPT: u64 = 300 << 20;

/// A tile that was asked for, unless it could not be had.
pub struct Got {
    pub tile: Tile,
    pub look: Look,
    pub drawn: Option<Drawn>,
}

#[derive(Default)]
struct State {
    /// The most important one first.
    wanted: Vec<(Tile, Look)>,
    busy: HashSet<Tile>,
    /// Addresses of tiles, with gaps for their numbers.
    pattern: Option<String>,
}

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    tell: Box<dyn Fn(Got) + Send + Sync>,
}

#[derive(Clone)]
pub struct Tiles(Arc<Shared>);

impl Tiles {
    pub fn new(tell: impl Fn(Got) + Send + Sync + 'static) -> Self {
        let shared =
            Shared { state: Mutex::default(), ready: Condvar::new(), tell: Box::new(tell) };
        let shared = Arc::new(shared);
        std::thread::spawn(|| {
            if let Some(dir) = folder() {
                tidy(&dir);
            }
        });
        for _ in 0..THREADS {
            let s = shared.clone();
            std::thread::spawn(move || work(&s));
        }
        Self(shared)
    }

    /// Only these are needed from now on, the first one most of all.
    pub fn want(&self, tiles: Vec<Tile>, look: Look) {
        let mut state = self.0.state.lock().unwrap();
        state.wanted = tiles.into_iter().map(|t| (t, look)).collect();
        self.0.ready.notify_all();
    }
}

fn work(s: &Shared) {
    // SAFETY: the thread keeps COM for its whole life.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let Ok(painter) = Painter::new() else { return };
    let mut site = None;
    loop {
        let (tile, look) = {
            let mut state = s.state.lock().unwrap();
            loop {
                let free = state.wanted.iter().position(|(t, _)| !state.busy.contains(t));
                if let Some(i) = free {
                    let one = state.wanted.remove(i);
                    state.busy.insert(one.0);
                    break one;
                }
                state = s.ready.wait(state).unwrap();
            }
        };
        let data = data(s, &mut site, tile);
        let drawn = data.and_then(|d| painter.draw(tile, &d, look).ok());
        let mut state = s.state.lock().unwrap();
        state.busy.remove(&tile);
        // It may have been asked for again in the meantime.
        state.wanted.retain(|w| *w != (tile, look));
        drop(state);
        (s.tell)(Got { tile, look, drawn });
    }
}

/// Where tiles are kept.
pub fn folder() -> Option<PathBuf> {
    if cfg!(test) {
        // Tests are not to ask anybody, nor to look at what the user has.
        return std::env::var_os("MITE_MAP").map(PathBuf::from);
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join(crate::APP_ID).join("map"))
}

fn data(s: &Shared, site: &mut Option<Site>, mut tile: Tile) -> Option<Vec<u8>> {
    while tile.level > DEEPEST {
        tile = tile.above()?;
    }
    let dir = folder()?;
    let Tile { level, x, y } = tile;
    let file = dir.join(format!("{level}-{x}-{y}.pbf"));
    if let Ok(data) = std::fs::read(&file) {
        return Some(data);
    }
    if cfg!(test) && std::env::var_os("MITE_ONLINE").is_none() {
        return None;
    }
    let url = pattern(s, &dir)?;
    let numbers = [("{z}", u32::from(level)), ("{x}", x), ("{y}", y)];
    let url = numbers.iter().fold(url, |url, (gap, n)| url.replace(gap, &n.to_string()));
    if site.as_ref().is_none_or(|site| !site.has(&url)) {
        *site = Site::open(&url).ok();
    }
    let got = site.as_ref()?.get(&url, MOST);
    let Ok(data) = got else {
        // The next one gets a new connection.
        *site = None;
        return None;
    };
    // In one go, so that nobody reads a half of it.
    let part = dir.join(format!("{level}-{x}-{y}.{:?}", std::thread::current().id()));
    let _ = std::fs::create_dir_all(&dir);
    if std::fs::write(&part, &data).and_then(|()| std::fs::rename(&part, &file)).is_err() {
        let _ = std::fs::remove_file(&part);
    }
    Some(data)
}

/// Asks where the tiles are, once. Without an answer, where they were the last time.
fn pattern(s: &Shared, dir: &Path) -> Option<String> {
    if let Some(url) = &s.state.lock().unwrap().pattern {
        return Some(url.clone());
    }
    let file = dir.join("source.txt");
    let asked = fetch::small(INDEX, 1 << 20).and_then(|d| address(&String::from_utf8_lossy(&d)));
    let url = match asked {
        Some(url) => {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(&file, &url);
            url
        }
        None => std::fs::read_to_string(&file).ok()?,
    };
    s.state.lock().unwrap().pattern = Some(url.clone());
    Some(url)
}

/// The first address in the list of a description of a map.
fn address(json: &str) -> Option<String> {
    let list = json.split_once("\"tiles\"")?.1;
    let url = list.split_once('"')?.1.split_once('"')?.0.replace("\\/", "/");
    let whole =
        url.starts_with("https://") && ["{z}", "{x}", "{y}"].iter().all(|n| url.contains(n));
    whole.then_some(url)
}

/// Deletes what has not been used for the longest time.
fn tidy(dir: &Path) {
    let Ok(all) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = all
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "pbf"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    let mut all: u64 = files.iter().map(|f| f.1).sum();
    if all <= KEPT {
        return;
    }
    files.sort();
    for (_, bytes, path) in files {
        if all <= KEPT / 2 {
            break;
        }
        let _ = std::fs::remove_file(path);
        all -= bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_is_found_in_the_description() {
        let json = r#"{"a":1,"tiles":["https://a.b/p/1/{z}/{x}/{y}.pbf"],"b":"c"}"#;
        assert_eq!(address(json).as_deref(), Some("https://a.b/p/1/{z}/{x}/{y}.pbf"));
        assert_eq!(address(r#"{"tiles":["http://a.b/{z}"]}"#), None);
        assert_eq!(address("nothing"), None);
    }
}
