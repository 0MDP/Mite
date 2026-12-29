//! Runs neural networks with the engine built into Windows, on the graphics
//! card if there is one that can. The files are not part of the program: see
//! `fetch`.

use std::path::Path;

use windows::AI::MachineLearning::*;
use windows::Foundation::Collections::IVectorView;
use windows::Storage::Streams::{
    DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::WinRT::ML::ILearningModelSessionOptionsNative;
use windows::core::{HSTRING, Interface, Result};

use crate::decode::{self, Pixels};
use crate::edit::{Hole, Mask, SQUARE};
use crate::ocr::{Formulas, Reader};
use crate::ui::Rect;

/// A network that is ready to be used.
pub struct Network {
    session: LearningModelSession,
    inputs: Vec<(HSTRING, TensorKind)>,
    outputs: Vec<HSTRING>,
}

impl Network {
    pub fn open(path: &Path, kind: LearningModelDeviceKind) -> Result<Self> {
        Self::new(&LearningModel::LoadFromFilePath(&HSTRING::from(path))?, kind, None)
    }

    /// For work in the background, on this many threads of the processor. With one,
    /// everything is done by the thread that asks; there can be many of those.
    pub fn gentle(path: &Path, threads: usize) -> Result<Self> {
        let model = LearningModel::LoadFromFilePath(&HSTRING::from(path))?;
        Self::new(&model, LearningModelDeviceKind::Cpu, Some(threads as u32))
    }

    /// One that is part of the program.
    fn built_in(file: &[u8], threads: Option<u32>) -> Result<Self> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(file)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        let file = RandomAccessStreamReference::CreateFromStream(&stream)?;
        Self::new(&LearningModel::LoadFromStream(&file)?, LearningModelDeviceKind::Cpu, threads)
    }

    fn new(
        model: &LearningModel,
        kind: LearningModelDeviceKind,
        threads: Option<u32>,
    ) -> Result<Self> {
        let mut inputs = Vec::new();
        for f in model.InputFeatures()? {
            let kind = f.cast::<TensorFeatureDescriptor>()?.TensorKind()?;
            inputs.push((f.Name()?, kind));
        }
        let outputs = model.OutputFeatures()?.into_iter().map(|f| f.Name());
        let outputs = outputs.collect::<Result<_>>()?;
        let device = LearningModelDevice::Create(kind)?;
        let options = LearningModelSessionOptions::new()?;
        if let Some(n) = threads {
            // SAFETY: plain COM call on a live object.
            unsafe {
                options
                    .cast::<ILearningModelSessionOptionsNative>()?
                    .SetIntraOpNumThreadsOverride(n)?
            };
        }
        let session = LearningModelSession::CreateFromModelOnDeviceWithSessionOptions(
            model, &device, &options,
        )?;
        // Everything needed is in the session by now.
        let _ = model.Close();
        Ok(Self { session, inputs, outputs })
    }

    /// The first of what [`Network::some`] returns.
    pub fn run(&self, inputs: &[(&[i64], &[f32])]) -> Result<Vec<f32>> {
        self.some(inputs, &self.outputs[..1])?.pop().ok_or(E_FAIL.into())
    }

    /// Goes through the network once. The numbers are for its inputs, in the
    /// order it has them; returned are the outputs with these names.
    pub fn some(&self, inputs: &[(&[i64], &[f32])], names: &[HSTRING]) -> Result<Vec<Vec<f32>>> {
        let binding = LearningModelBinding::CreateFromSession(&self.session)?;
        for ((name, kind), (shape, data)) in self.inputs.iter().zip(inputs) {
            if *kind == TensorKind::Float16 {
                let t = TensorFloat16Bit::CreateFromShapeArrayAndDataArray(shape, data)?;
                binding.Bind(name, &t)?;
            } else {
                let t = TensorFloat::CreateFromShapeArrayAndDataArray(shape, data)?;
                binding.Bind(name, &t)?;
            }
        }
        self.go(&binding, names)
    }

    /// What comes after these `parts`, for a network that writes: its first input
    /// is what there is already, and the second one what it writes about.
    pub fn next(&self, parts: &[i64], shape: &[i64], about: &[f32]) -> Result<Vec<f32>> {
        let [(first, _), (second, _)] = &self.inputs[..] else { return Err(E_FAIL.into()) };
        let binding = LearningModelBinding::CreateFromSession(&self.session)?;
        let count = [1, parts.len() as i64];
        binding.Bind(first, &TensorInt64Bit::CreateFromShapeArrayAndDataArray(&count, parts)?)?;
        binding.Bind(second, &TensorFloat::CreateFromShapeArrayAndDataArray(shape, about)?)?;
        self.go(&binding, &self.outputs[..1])?.pop().ok_or(E_FAIL.into())
    }

    /// What it makes of one row of numbers that stand for words.
    pub fn told(&self, words: &[i64], name: &str) -> Result<Vec<f32>> {
        let (first, _) = self.inputs.first().ok_or(E_FAIL)?;
        let binding = LearningModelBinding::CreateFromSession(&self.session)?;
        let shape = [1, words.len() as i64];
        binding.Bind(first, &TensorInt64Bit::CreateFromShapeArrayAndDataArray(&shape, words)?)?;
        self.go(&binding, &[name.into()])?.pop().ok_or(E_FAIL.into())
    }

    fn go(&self, binding: &LearningModelBinding, names: &[HSTRING]) -> Result<Vec<Vec<f32>>> {
        let made = self.session.Evaluate(binding, &HSTRING::new())?;
        let one = |name: &HSTRING| {
            let out = made.Outputs()?.Lookup(name)?;
            match out.cast::<TensorFloat>() {
                Ok(t) => all_of(&t.GetAsVectorView()?),
                Err(_) => all_of(&out.cast::<TensorFloat16Bit>()?.GetAsVectorView()?),
            }
        };
        names.iter().map(one).collect()
    }
}

impl Network {
    /// Finds faces, for work in the background.
    pub fn finder() -> Result<Self> {
        Self::built_in(FACES, Some(1))
    }

    /// Large ones in the whole picture and small ones in parts of it. Both axes run
    /// from 0 to 1. The picture is made no larger than `most` for it.
    pub fn faces(&self, p: &Pixels, most: u32) -> Result<Vec<Face>> {
        let f = decode::factory()?;
        let longest = p.w.max(p.h);
        let (mut side, mut found) = (LOOK, Vec::new());
        loop {
            let k = side as f32 / longest as f32;
            let one = |v: u32| ((v as f32 * k).round() as u32).max(1);
            let (w, h) = (one(p.w), one(p.h));
            let small = decode::resized(&f, &decode::source(&f, p)?, (w, h))?;
            // Among so many squares, some look like a face by accident.
            let sure = if side == LOOK { 0.6 } else { 0.7 };
            for y in starts(h) {
                for x in starts(w) {
                    for face in self.faces_at(&small, (x, y))?.into_iter().filter(|f| f.sure > sure)
                    {
                        let r = face.at;
                        // What is cut off here is whole in the next one.
                        let cut = x > 0 && r.x < 3.0
                            || y > 0 && r.y < 3.0
                            || x + LOOK < w && r.right() > LOOK as f32 - 3.0
                            || y + LOOK < h && r.bottom() > LOOK as f32 - 3.0;
                        if !cut {
                            let (left, top) = (r.x + x as f32, r.y + y as f32);
                            let (w, h) = (w as f32, h as f32);
                            let at = Rect::new(left / w, top / h, r.w / w, r.h / h);
                            let mark = |m: (f32, f32)| ((m.0 + x as f32) / w, (m.1 + y as f32) / h);
                            found.push(Face { at, marks: face.marks.map(mark), ..face });
                        }
                    }
                }
            }
            if side >= longest.min(most) {
                return Ok(distinct(found));
            }
            side *= 2;
        }
    }

    /// Faces in one square of a picture, in pixels of that square.
    fn faces_at(&self, p: &Pixels, (left, top): (u32, u32)) -> Result<Vec<Face>> {
        let side = LOOK as usize;
        let mut image = vec![0.0f32; 3 * side * side];
        let (w, h) = ((p.w - left).min(LOOK) as usize, (p.h - top).min(LOOK) as usize);
        for y in 0..h {
            let from = ((top as usize + y) * p.w as usize + left as usize) * 4;
            for (x, c) in p.data[from..from + w * 4].as_chunks::<4>().0.iter().enumerate() {
                (0..3).for_each(|n| image[(n * side + y) * side + x] = f32::from(c[n]));
            }
        }
        let names: Vec<HSTRING> = [8, 16, 32]
            .iter()
            .flat_map(|s| ["cls", "obj", "bbox", "kps"].map(|n| HSTRING::from(format!("{n}_{s}"))))
            .collect();
        let n = i64::from(LOOK);
        let out = self.some(&[(&[1, 3, n, n], &image)], &names)?;
        let mut found = Vec::new();
        for ([kinds, there, boxes, marks], step) in
            out.as_chunks::<4>().0.iter().zip([8usize, 16, 32])
        {
            let across = side / step;
            let n = kinds.len();
            if there.len() < n || boxes.len() < 4 * n || marks.len() < 10 * n {
                return Err(E_FAIL.into());
            }
            for (i, (kind, there)) in kinds.iter().zip(there).enumerate() {
                let sure = (kind.clamp(0.0, 1.0) * there.clamp(0.0, 1.0)).sqrt();
                if sure > 0.5 {
                    let b = &boxes[i * 4..];
                    let s = step as f32;
                    let (column, row) = ((i % across) as f32, (i / across) as f32);
                    let (x, y) = ((column + b[0]) * s, (row + b[1]) * s);
                    let (w, h) = (b[2].exp() * s, b[3].exp() * s);
                    let mark = |n: usize| {
                        let m = &marks[i * 10 + 2 * n..];
                        ((column + m[0]) * s, (row + m[1]) * s)
                    };
                    let at = Rect::new(x - w / 2.0, y - h / 2.0, w, h);
                    found.push(Face { sure, at, marks: [0, 1, 2, 3, 4].map(mark) });
                }
            }
        }
        Ok(found)
    }
}

fn all_of(view: &IVectorView<f32>) -> Result<Vec<f32>> {
    let mut data = vec![0.0; view.Size()? as usize];
    let count = view.GetMany(0, &mut data)?;
    data.truncate(count as usize);
    Ok(data)
}

/// The networks, opened when they are first needed: that takes seconds.
#[derive(Default)]
pub struct Networks {
    eraser: Option<Network>,
    /// With the graphics card.
    cutter: Option<Network>,
    /// That does not work here.
    slow: bool,
    faces: Option<Network>,
    pub reader: Reader,
    pub formulas: Formulas,
}

/// Finds faces: YuNet, small enough to be part of the program. It looks at squares
/// of this size.
static FACES: &[u8] = include_bytes!("../assets/models/faces.onnx");
const LOOK: u32 = 640;
/// Squares beside each other share this much, so that no face is cut by both.
const SHARED: u32 = 160;

#[derive(Clone)]
pub struct Face {
    pub sure: f32,
    pub at: Rect,
    /// The eyes, the tip of the nose, and the corners of the mouth.
    pub marks: [(f32, f32); 5],
}

/// Where squares have to begin to cover this length.
fn starts(length: u32) -> Vec<u32> {
    if length <= LOOK {
        return vec![0];
    }
    let n = (length - SHARED).div_ceil(LOOK - SHARED);
    (0..n).map(|i| i * (length - LOOK) / (n - 1).max(1)).collect()
}

/// Of several finds of one face, the one that is the most certain.
fn distinct(mut all: Vec<Face>) -> Vec<Face> {
    all.sort_by(|a, b| b.sure.total_cmp(&a.sure));
    let mut kept: Vec<Face> = Vec::new();
    for f in all {
        let same = |k: &Face| {
            let both = k.at.meet(f.at);
            both.w * both.h > 0.4 * (k.at.w * k.at.h).min(f.at.w * f.at.h)
        };
        if !kept.iter().any(same) {
            kept.push(f);
        }
    }
    kept
}

impl Networks {
    pub fn open_eraser(&mut self, file: &Path) -> Result<&Network> {
        if self.eraser.is_none() {
            // Its Fourier transforms do not work on graphics cards.
            self.eraser = Some(Network::open(file, LearningModelDeviceKind::Cpu)?);
        }
        self.eraser.as_ref().ok_or(E_FAIL.into())
    }

    /// Lets go of the files.
    pub fn close(&mut self) {
        *self = Self { slow: self.slow, ..Self::default() };
    }

    /// Frees the memory of those that read.
    pub fn rest(&mut self) {
        (self.reader, self.formulas) = Default::default();
    }

    /// Invents what may be behind what is to be erased.
    pub fn fill(&mut self, file: &Path, hole: &Hole) -> Result<Vec<[f32; 3]>> {
        let n = SQUARE as i64;
        let image: Vec<f32> = (0..3).flat_map(|c| hole.image.iter().map(move |p| p[c])).collect();
        let net = self.open_eraser(file)?;
        let out = net.run(&[(&[1, 3, n, n], &image), (&[1, 1, n, n], &hole.mask)])?;
        let all = SQUARE * SQUARE;
        if out.len() != 3 * all || out.iter().any(|v| !v.is_finite()) {
            return Err(E_FAIL.into());
        }
        Ok((0..all).map(|i| [0, 1, 2].map(|c| out[c * all + i] / 255.0)).collect())
    }

    /// Finds faces. Both axes run from 0 to 1.
    pub fn faces(&mut self, p: &Pixels) -> Result<Vec<Rect>> {
        if self.faces.is_none() {
            self.faces = Some(Network::built_in(FACES, None)?);
        }
        let all = self.faces.as_ref().ok_or(E_FAIL)?.faces(p, u32::MAX)?;
        Ok(all.into_iter().map(|f| f.at).collect())
    }

    /// Finds what is in front.
    pub fn cut(&mut self, file: &Path, p: &Pixels) -> Result<Mask> {
        const SIDE: usize = 1024;
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const SPREAD: [f32; 3] = [0.229, 0.224, 0.225];
        let f = decode::factory()?;
        let small = decode::resized(&f, &decode::source(&f, p)?, (SIDE as u32, SIDE as u32))?;
        let pixels = small.data.as_chunks::<4>().0;
        let image: Vec<f32> = (0..3)
            .flat_map(|c| {
                let one = move |p: &[u8; 4]| (f32::from(p[2 - c]) / 255.0 - MEAN[c]) / SPREAD[c];
                pixels.iter().map(one)
            })
            .collect();
        let shape = [1, 3, SIDE as i64, SIDE as i64];
        let usable = |out: &Vec<f32>| out.len() == SIDE * SIDE && out.iter().all(|v| v.is_finite());
        let mut out = None;
        if !self.slow {
            if self.cutter.is_none() {
                let kind = LearningModelDeviceKind::DirectXHighPerformance;
                self.cutter = Network::open(file, kind).ok();
            }
            let run = |net: &Network| net.run(&[(&shape, &image)]).ok();
            out = self.cutter.as_ref().and_then(run).filter(usable);
            self.slow = out.is_none();
        }
        let out = match out {
            Some(out) => out,
            None => {
                self.cutter = None;
                // Takes much longer, and only the first time can be relied on.
                let net = Network::open(file, LearningModelDeviceKind::Cpu)?;
                Some(net.run(&[(&shape, &image)])?).filter(usable).ok_or(E_FAIL)?
            }
        };
        let data = out.iter().map(|v| (255.0 / (1.0 + (-v).exp()) + 0.5) as u8).collect();
        Ok(Mask { side: SIDE, data })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Behind, Recipe, Rub, put};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Instant;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    fn file(name: &str) -> PathBuf {
        std::env::current_dir().unwrap().join("target/models").join(name)
    }

    /// A ball in front of stripes, and a small square on them.
    fn scene() -> Pixels {
        let (w, h) = (900u32, 600u32);
        let one = |i: u32| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let d = (x - 300.0).hypot(y - 320.0) / 170.0;
            if d < 1.0 {
                let k = 1.0 - 0.7 * ((x - 240.0).hypot(y - 260.0) / 300.0);
                return [40.0 * k, 60.0 * k, 230.0 * k, 255.0].map(|v| v as u8);
            }
            if (680.0..740.0).contains(&x) && (280.0..340.0).contains(&y) {
                return [20, 20, 20, 255];
            }
            let v = 170.0 + 30.0 * (x / 40.0).sin();
            [v, v, v * 0.9, 255.0].map(|v| v as u8)
        };
        Pixels { w, h, data: (0..w * h).flat_map(one).collect() }
    }

    #[test]
    fn squares_cover_everything() {
        for length in [100, 640, 641, 900, 1280, 2560, 4000] {
            let all = starts(length);
            assert!(all[0] == 0 && all.last().unwrap() + LOOK >= length, "{length}");
            assert!(all.windows(2).all(|p| p[1] - p[0] <= LOOK - SHARED), "{length}: {all:?}");
        }
    }

    #[test]
    fn a_face_is_found_once() {
        let face =
            |sure, x| Face { sure, at: Rect::new(x, 0.0, 10.0, 10.0), marks: Default::default() };
        let left = distinct(vec![face(0.7, 1.0), face(0.9, 0.0), face(0.8, 30.0)]);
        assert_eq!(left.iter().map(|f| f.at.x).collect::<Vec<_>>(), [0.0, 30.0]);
    }

    /// The network that is built in can be opened, and sees no faces in a landscape.
    #[test]
    fn no_faces() {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        assert!(Networks::default().faces(&scene()).unwrap().is_empty());
    }

    /// Needs `target/faces/selfie.jpg`, a photo with a crowd.
    #[test]
    #[ignore]
    fn real_faces() {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let f = decode::factory().unwrap();
        let d = decode::decode(&f, Path::new("target/faces/selfie.jpg"), None).unwrap();
        let t = Instant::now();
        let all = Networks::default().faces(&d.pixels).unwrap();
        println!("{} faces in {:?}", all.len(), t.elapsed());
        assert!(all.len() > 120);
    }

    /// Both need the files, which are large: `cargo test real_ -- --ignored`.
    #[test]
    #[ignore]
    fn real_eraser() {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut p = scene();
        let rub = Rub { points: vec![(685.0, 310.0), (735.0, 310.0)], width: 90.0 };
        let hole = Hole::new(&p, &[], &rub).unwrap();
        let t = Instant::now();
        let new = Networks::default().fill(&file("lama.onnx"), &hole).unwrap();
        println!("erased in {:?}", t.elapsed());
        put(&mut p, &hole.filled(&new, &rub, (900, 600)), 1.0);
        let i = (310 * 900 + 710) * 4;
        println!("{:?}", &p.data[i..i + 4]);
        assert!(p.data[i] > 110, "nothing dark is left");
    }

    #[test]
    #[ignore]
    fn real_cutter() {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let p = scene();
        for slow in [false, true] {
            let t = Instant::now();
            let mut n = Networks { slow, ..Networks::default() };
            let mask = n.cut(&file("background.onnx"), &p).unwrap();
            println!("cut out in {:?}, without the graphics card: {}", t.elapsed(), n.slow);
            let r =
                Recipe { mask: Some(Arc::new(mask)), behind: Behind::Removed, ..Recipe::default() };
            let out = r.colored(&p, (900, 600));
            let alpha = |x: usize, y: usize| out.data[(y * 900 + x) * 4 + 3];
            assert!(alpha(300, 320) > 200 && alpha(880, 20) < 60);
        }
    }
}
