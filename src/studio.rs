//! Does the work for the editor on threads of its own: one for what has to
//! follow the mouse, and one for what takes its time.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

use crate::decode::{self, Pixels, Tones};
use crate::edit::{self, Borrowed, Hole, Look, Mask, Patch, Recipe, Rub};
use crate::fetch::{self, Brain};
use crate::model::Networks;
use crate::ocr;
use crate::ui::Rect;

/// Longer side of the picture one works on, as long as it is not enlarged.
pub const DRAFT: u32 = 2560;
/// The same for the small pictures of the looks.
const TINY: u32 = 160;

/// A picture that is being edited, upright and as it was.
pub struct Base {
    pub path: PathBuf,
    /// At full size.
    pub size: (u32, u32),
    /// All of them, or of a smaller copy.
    pub pixels: Pixels,
    pub profile: Option<Vec<u8>>,
}

impl Base {
    pub fn is_full(&self) -> bool {
        self.pixels.w == self.size.0
    }
}

/// What may take its time.
pub enum Task {
    /// Load a picture, with a longer side of at most this.
    Open(PathBuf, Option<u32>),
    /// The number tells the results apart.
    Render(u64, Arc<Base>, Recipe),
    /// Small pictures of what the looks make of it.
    Looks(Arc<Base>, Recipe),
    /// The colours of another picture.
    Borrow(PathBuf),
    /// Get ready to erase.
    WarmUp,
    /// With the network, unless it is not there.
    Erase(Arc<Base>, Vec<Arc<Patch>>, Rub, bool),
    Cut(Arc<Base>),
    Find(Arc<Base>, Subject),
    /// Let go of the files of the networks, and delete them.
    Forget,
}

/// What can be found to be hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    Faces,
    Texts,
}

pub enum Made {
    Opened(PathBuf, Result<Arc<Base>, String>),
    Rendered(u64, Pixels, Option<Box<Tones>>),
    Looks(PathBuf, Vec<Pixels>),
    Borrowed(Option<Borrowed>),
    Erased(PathBuf, Option<Patch>),
    Cut(PathBuf, Option<Mask>),
    Found(PathBuf, Subject, Vec<Rect>),
    Forgotten,
}

#[derive(Clone)]
pub struct Studio {
    quick: Sender<Task>,
    slow: Sender<Task>,
}

impl Studio {
    pub fn new(tell: impl Fn(Made) + Send + Clone + 'static) -> Self {
        let start = |tell: Box<dyn Fn(Made) + Send>| {
            let (send, tasks) = channel::<Task>();
            std::thread::spawn(move || {
                // SAFETY: the thread keeps COM for its whole life.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let Ok(wic) = decode::factory() else { return };
                let mut networks = Networks::default();
                while let Ok(task) = tasks.recv() {
                    if let Some(made) = run(&wic, task, &mut networks) {
                        tell(made);
                    }
                }
            });
            send
        };
        Self { quick: start(Box::new(tell.clone())), slow: start(Box::new(tell)) }
    }

    pub fn ask(&self, task: Task) {
        let slow = matches!(
            task,
            Task::WarmUp | Task::Erase(..) | Task::Cut(_) | Task::Find(..) | Task::Forget
        );
        // Fails only if the thread could not start, and then nothing works.
        let _ = if slow { self.slow.send(task) } else { self.quick.send(task) };
    }
}

fn run(wic: &IWICImagingFactory, task: Task, networks: &mut Networks) -> Option<Made> {
    let file = |brain: Brain| {
        let dir = fetch::folder().filter(|dir| brain.is_here(dir))?;
        Some(brain.file(&dir))
    };
    Some(match task {
        Task::Open(path, side) => {
            let base = open(wic, &path, side).map(Arc::new);
            Made::Opened(path, base)
        }
        Task::Render(number, base, recipe) => {
            let pixels = recipe.colored(&base.pixels, base.size);
            let tones = pixels.tones().map(Box::new);
            Made::Rendered(number, pixels, tones)
        }
        Task::Looks(base, recipe) => {
            let small = decode::shrunk(wic, &base.pixels, TINY).ok()?;
            // What is not the same everywhere would only be confusing here.
            let with = |look| Recipe { look, look_strength: 1.0, ..recipe.transferable() };
            let one = |look| with(look).colored(&small, base.size);
            Made::Looks(base.path.clone(), Look::ALL.map(one).into())
        }
        Task::Borrow(path) => {
            let small = decode::decode(wic, &path, Some((600, 600))).ok();
            Made::Borrowed(small.map(|d| Borrowed {
                palette: edit::palette(&d.pixels),
                name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            }))
        }
        Task::WarmUp => {
            let _ = networks.open_eraser(&file(Brain::Eraser)?);
            return None;
        }
        Task::Erase(base, patches, rub, network) => {
            let mut patch = || {
                let full;
                let whole = if base.is_full() {
                    &base.pixels
                } else {
                    full = open(wic, &base.path, None).ok()?;
                    &full.pixels
                };
                let hole = Hole::new(whole, &patches, &rub)?;
                let filled = match file(Brain::Eraser).filter(|_| network) {
                    Some(file) => networks.fill(&file, &hole).ok()?,
                    None => hole.healed(),
                };
                Some(hole.filled(&filled, &rub, base.size))
            };
            Made::Erased(base.path.clone(), patch())
        }
        Task::Cut(base) => {
            let mask = file(Brain::Cutter).and_then(|f| networks.cut(&f, &base.pixels).ok());
            Made::Cut(base.path.clone(), mask)
        }
        Task::Find(base, what) => {
            let found = match what {
                Subject::Faces => faces(networks, &base.pixels),
                Subject::Texts => texts(wic, &base.pixels),
            };
            let (w, h) = (base.size.0 as f32, base.size.1 as f32);
            let whole = Rect::new(0.0, 0.0, w, h);
            let place = |r: Rect| Rect::new(r.x * w, r.y * h, r.w * w, r.h * h).meet(whole);
            Made::Found(base.path.clone(), what, found.into_iter().map(place).collect())
        }
        Task::Forget => {
            networks.close();
            if let Some(dir) = fetch::folder() {
                for brain in Brain::ALL {
                    let file = brain.file(&dir);
                    let _ = std::fs::remove_file(file.with_extension("onnx.part"));
                    let _ = std::fs::remove_file(file);
                }
            }
            Made::Forgotten
        }
    })
}

fn open(wic: &IWICImagingFactory, path: &Path, side: Option<u32>) -> Result<Base, String> {
    let d = decode::decode(wic, path, side.map(|s| (s, s)))?;
    if d.pixels.data.is_empty() {
        // Something that moves.
        return Err(String::new());
    }
    Ok(Base {
        path: path.to_owned(),
        size: d.orientation.apply_size(d.size),
        pixels: d.pixels.oriented(d.orientation),
        profile: d.profile,
    })
}

/// Both axes run from 0 to 1.
fn faces(networks: &mut Networks, p: &Pixels) -> Vec<Rect> {
    // The box ends at the forehead, chin and ears; an oval has to reach beyond.
    let more = |r: Rect| Rect::new(r.x - 0.17 * r.w, r.y - 0.24 * r.h, r.w * 1.34, r.h * 1.42);
    networks.faces(p).unwrap_or_default().into_iter().map(more).collect()
}

fn texts(wic: &IWICImagingFactory, p: &Pixels) -> Vec<Rect> {
    let lines = decode::shrunk(wic, p, ocr::max_side()).ok().and_then(|p| ocr::read(&p).ok());
    let more = |l: ocr::Line| {
        let r = l.at;
        Rect::new(r.x - r.h * 0.12, r.y - r.h * 0.12, r.w + r.h * 0.24, r.h * 1.24)
    };
    lines.unwrap_or_default().into_iter().map(more).collect()
}
