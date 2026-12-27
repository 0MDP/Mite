//! Listens to the sound of a video while it plays: how loud its low, middle and
//! high notes are at every moment.
//!
//! The player gives no access to what it plays. So a thread of its own decodes
//! the sound once more, always a little ahead, and only while somebody looks.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{GUID, Result};

use crate::video;

/// From the lowest notes to the highest. More than there is ever room for: a
/// chart shows the loudest of those that share one of its bars.
pub const BANDS: usize = 120;
pub type Bands = [f32; BANDS];

/// Samples that are looked at together.
const WINDOW: usize = 4096;
/// How many times that is done in a second of sound.
const RATE: usize = 40;
/// Seconds that are known ahead of time, and kept afterwards.
const AHEAD: f64 = 1.5;
const BEHIND: f64 = 0.5;
/// Frequencies of the first and the last band.
const LOWEST: f32 = 45.0;
const HIGHEST: f32 = 15_000.0;
/// What counts as silence, and as loud as it gets, in dB.
const QUIET: f32 = -62.0;
const LOUD: f32 = -4.0;

/// Where a frequency is between the first band and the last, 0 to 1.
pub fn place(frequency: f32) -> f32 {
    (frequency / LOWEST).ln() / (HIGHEST / LOWEST).ln()
}

/// Turns dB into the height of a bar, up to 1.
pub fn height(db: f32) -> f32 {
    ((db - QUIET) / (LOUD - QUIET)).clamp(0.0, 1.0)
}

#[derive(Default)]
struct State {
    wanted: f64,
    stop: bool,
    deaf: bool,
    /// By their time in seconds.
    found: VecDeque<(f64, Bands)>,
}

pub struct Listener {
    shared: Arc<(Mutex<State>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    pub fn new(path: &Path) -> Self {
        let shared = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let (path, theirs) = (path.to_owned(), shared.clone());
        let thread = std::thread::spawn(move || {
            // SAFETY: the thread keeps COM for its whole life.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if listen(path, &theirs).is_err() {
                theirs.0.lock().unwrap().deaf = true;
            }
        });
        Self { shared, thread: Some(thread) }
    }

    /// What is to be heard at this moment, 0 to 1 each.
    pub fn at(&self, time: f64) -> Bands {
        let mut state = self.shared.0.lock().unwrap();
        state.wanted = time;
        self.shared.1.notify_one();
        let near = |(t, _): &&(f64, Bands)| (t - time).abs();
        let found = state.found.iter().min_by(|a, b| near(a).total_cmp(&near(b)));
        found.filter(|f| near(f) < 0.1).map_or([0.0; BANDS], |(_, bands)| *bands)
    }

    /// There is no sound, or none that could be decoded.
    pub fn is_deaf(&self) -> bool {
        self.shared.0.lock().unwrap().deaf
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.shared.0.lock().unwrap().stop = true;
        self.shared.1.notify_one();
        // The file has to be free afterwards.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(path: PathBuf, shared: &(Mutex<State>, Condvar)) -> Result<()> {
    const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
    const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    let (reader, wish) = video::reader(&path)?;
    // SAFETY: plain COM calls on live objects.
    let (channels, rate) = unsafe {
        reader.SetStreamSelection(ALL, false)?;
        reader.SetStreamSelection(SOUND, true)?;
        wish.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        wish.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        reader.SetCurrentMediaType(SOUND, None, &wish)?;
        let kind = reader.GetCurrentMediaType(SOUND)?;
        let channels = kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?.max(1) as usize;
        (channels, kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?.max(8000) as usize)
    };
    let hop = rate / RATE;
    // Sound that has not been looked at yet, and the time it begins at.
    let (mut waiting, mut start) = (Vec::<f32>::new(), 0.0f64);
    let mut ended = false;
    loop {
        let wanted = {
            let mut state = shared.0.lock().unwrap();
            let end = start + waiting.len() as f64 / rate as f64;
            loop {
                if state.stop {
                    return Ok(());
                }
                let jumped = state.wanted > end + 3.0
                    || state.found.front().is_some_and(|(t, _)| state.wanted < t - 0.2);
                if jumped {
                    state.found.clear();
                    break Some(state.wanted);
                }
                if !ended && end < state.wanted + AHEAD {
                    break None;
                }
                state = shared.1.wait_timeout(state, Duration::from_millis(200)).unwrap().0;
            }
        };
        if let Some(time) = wanted {
            let time = (time - 0.1).max(0.0);
            // SAFETY: as above; positions are counted in units of 100 ns.
            unsafe {
                let to = PROPVARIANT::from((time * 1e7) as i64);
                reader.SetCurrentPosition(&GUID::zeroed(), &to)?;
            }
            waiting.clear();
            (start, ended) = (time, false);
        }
        let (mut flags, mut stamp, mut sample) = (0u32, 0i64, None);
        // SAFETY: as above; the buffer is read while it is locked.
        unsafe {
            let (flags_to, stamp_to) = (Some(&raw mut flags), Some(&raw mut stamp));
            reader.ReadSample(SOUND, 0, None, flags_to, stamp_to, Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                ended = true;
            }
            let Some(sample) = sample else { continue };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut len) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut len))?;
            let all = std::slice::from_raw_parts(data.cast::<f32>(), len as usize / 4);
            if waiting.is_empty() {
                start = stamp as f64 / 1e7;
            }
            let mono = |c: &[f32]| c.iter().sum::<f32>() / channels as f32;
            waiting.extend(all.chunks_exact(channels).map(mono));
            buffer.Unlock()?;
        }
        let mut new = Vec::new();
        let mut done = 0;
        while waiting.len() - done >= WINDOW {
            let middle = start + (done + WINDOW / 2) as f64 / rate as f64;
            new.push((middle, bands(&waiting[done..done + WINDOW], rate as f32)));
            done += hop;
        }
        waiting.drain(..done);
        start += done as f64 / rate as f64;
        let mut state = shared.0.lock().unwrap();
        state.found.extend(new);
        let old = state.wanted - BEHIND;
        while state.found.front().is_some_and(|(t, _)| *t < old) {
            state.found.pop_front();
        }
    }
}

/// How loud the bands are in a piece of sound.
fn bands(sound: &[f32], rate: f32) -> Bands {
    let n = sound.len();
    let turn = std::f32::consts::TAU / n as f32;
    // Without soft ends, every note would spread over all bands.
    let mut re: Vec<f32> =
        sound.iter().enumerate().map(|(i, v)| v * (0.5 - 0.5 * (turn * i as f32).cos())).collect();
    let mut im = vec![0.0; n];
    transform(&mut re, &mut im);
    let loud: Vec<f32> = re.iter().zip(&im).take(n / 2).map(|(a, b)| a.hypot(*b)).collect();
    // Low bands are narrower than the steps of the transform: in between, too.
    let at = |k: f32| {
        let (i, rest) = (k as usize, k.fract());
        let of = |i: usize| loud.get(i).copied().unwrap_or(0.0);
        of(i) * (1.0 - rest) + of(i + 1) * rest
    };
    let step = rate / n as f32;
    let edge = |i: f32| LOWEST * (HIGHEST / LOWEST).powf(i / BANDS as f32);
    std::array::from_fn(|i| {
        let [from, middle, to] = [0.0, 0.5, 1.0].map(|d| edge(i as f32 + d) / step);
        let whole = (from.ceil() as usize..=to.floor() as usize).map(|k| at(k as f32));
        let loudest = whole.fold(at(middle), f32::max);
        let level = 20.0 * (loudest * 4.0 / n as f32).max(1e-6).log10();
        // High notes carry less, but are heard just as well.
        height(level + 3.0 * (middle * step / 200.0).log2().max(0.0))
    })
}

/// The fast Fourier transform, in place. The length has to be a power of two.
fn transform(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= n {
        let half = size / 2;
        for k in 0..half {
            let (sin, cos) = (-std::f32::consts::TAU * k as f32 / size as f32).sin_cos();
            for a in (k..n).step_by(size) {
                let b = a + half;
                let (x, y) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        size *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudest(b: &Bands) -> usize {
        (0..BANDS).max_by(|x, y| b[*x].total_cmp(&b[*y])).unwrap()
    }

    #[test]
    fn notes_are_told_apart() {
        let note = |f: f32| -> Vec<f32> {
            let turn = std::f32::consts::TAU * f / 48_000.0;
            (0..WINDOW).map(|i| 0.5 * (turn * i as f32).sin()).collect()
        };
        let [low, middle, high] = [80.0, 1000.0, 9000.0].map(|f| bands(&note(f), 48_000.0));
        for (bands, f) in [(low, 80.0), (middle, 1000.0), (high, 9000.0)] {
            let there = (place(f) * BANDS as f32) as usize;
            assert!(loudest(&bands).abs_diff(there) < 4, "{f}: {bands:?}");
        }
        assert!(middle[loudest(&middle)] > 0.7 && middle[2] < 0.3, "{middle:?}");
        assert_eq!(bands(&vec![0.0; WINDOW], 48_000.0), [0.0; BANDS]);
    }
}
