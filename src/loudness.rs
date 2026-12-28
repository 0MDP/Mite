//! How loud a video is, as people hear it (EBU R 128). The player has it before
//! the video begins, so that one need not reach for the volume each time.

use std::path::Path;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, Result};

use crate::video;

/// Stands for a video without sound.
pub const SILENT: f32 = 100.0;
/// What all videos are brought to, in LUFS: about as loud as in the web.
const TARGET: f32 = -16.0;
/// The most that quiet ones get louder, in dB. What rustles in them does, too.
const MOST: f32 = 12.0;
/// Longer ones are only listened to here and there.
const LONG: f64 = 360.0;
const PIECES: usize = 36;
const PIECE: f64 = 8.0;

/// What to multiply the sound with.
pub fn gain(loudness: f32) -> f32 {
    if loudness == SILENT { 1.0 } else { 10f32.powf((TARGET - loudness).min(MOST) / 20.0) }
}

/// A filter for one channel.
#[derive(Clone, Copy)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Filter {
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    /// The two of the standard: the head makes high notes louder, and nobody
    /// hears very low ones.
    fn pair(rate: f64) -> [Self; 2] {
        let k = |f: f64| (std::f64::consts::PI * f / rate).tan();
        let (f, q) = (k(1681.974450955533), 0.7071752369554196);
        let high = 10f64.powf(3.999843853973347 / 20.0);
        let middle = high.powf(0.4996667741545416);
        let a = 1.0 + f / q + f * f;
        let shelf = Self {
            b: [
                (high + middle * f / q + f * f) / a,
                2.0 * (f * f - high) / a,
                (high - middle * f / q + f * f) / a,
            ],
            a: [2.0 * (f * f - 1.0) / a, (1.0 - f / q + f * f) / a],
            z: [0.0; 2],
        };
        let (f, q) = (k(38.13547087602444), 0.5003270373238773);
        let a = 1.0 + f / q + f * f;
        let pass = Self {
            b: [1.0, -2.0, 1.0],
            a: [2.0 * (f * f - 1.0) / a, (1.0 - f / q + f * f) / a],
            z: [0.0; 2],
        };
        [shelf, pass]
    }
}

struct Meter {
    filters: Vec<[Filter; 2]>,
    /// Samples in a tenth of a second, and how many there are of the current one.
    tenth: usize,
    count: usize,
    sum: f64,
    /// Of the last tenths without a gap.
    tenths: Vec<f64>,
    /// Power in 0.4 seconds each, beginning at every tenth.
    blocks: Vec<f64>,
}

impl Meter {
    fn new(channels: usize, rate: usize) -> Self {
        let filters = vec![Filter::pair(rate as f64); channels];
        let tenth = rate / 10;
        Self { filters, tenth, count: 0, sum: 0.0, tenths: Vec::new(), blocks: Vec::new() }
    }

    /// Something else begins.
    fn gap(&mut self) {
        (self.count, self.sum) = (0, 0.0);
        self.tenths.clear();
    }

    fn hear(&mut self, sound: &[f32]) {
        for one in sound.chunks_exact(self.filters.len()) {
            for (n, (v, [shelf, pass])) in one.iter().zip(&mut self.filters).enumerate() {
                let v = pass.run(shelf.run(f64::from(*v)));
                // Of six: the fourth is for low notes only, then those behind.
                let weight = match n {
                    3 => 0.0,
                    4.. => 1.41,
                    _ => 1.0,
                };
                self.sum += weight * v * v;
            }
            self.count += 1;
            if self.count == self.tenth {
                self.tenths.push(self.sum / self.tenth as f64);
                (self.count, self.sum) = (0, 0.0);
                if let [.., a, b, c, d] = self.tenths[..] {
                    self.blocks.push((a + b + c + d) / 4.0);
                }
            }
        }
    }

    /// Of everything that is not silence.
    fn loudness(&self) -> Option<f32> {
        let level = |power: f64| 10.0 * power.log10() - 0.691;
        let average = |least: f64| {
            let all = self.blocks.iter().filter(|b| level(**b) > least);
            let (sum, n) = all.fold((0.0, 0), |(s, n), b| (s + b, n + 1));
            (n > 0).then(|| level(sum / f64::from(n)))
        };
        average(average(-70.0)? - 10.0).map(|v| v as f32)
    }
}

/// The loudness in LUFS, or `SILENT`.
pub fn measure(path: &Path) -> Result<f32> {
    const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
    const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    const FILE: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;
    let (reader, wish) = video::reader(path)?;
    // SAFETY: plain COM calls on live objects.
    let (channels, rate, length) = unsafe {
        reader.SetStreamSelection(ALL, false)?;
        if reader.SetStreamSelection(SOUND, true).is_err() {
            return Ok(SILENT);
        }
        wish.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        wish.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        reader.SetCurrentMediaType(SOUND, None, &wish)?;
        let kind = reader.GetCurrentMediaType(SOUND)?;
        let length = reader.GetPresentationAttribute(FILE, &MF_PD_DURATION);
        let length = length.ok().and_then(|v| u64::try_from(&v).ok()).unwrap_or(0) as f64 / 1e7;
        let channels = kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?.max(1) as usize;
        (channels, kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?.max(8000) as usize, length)
    };
    let mut meter = Meter::new(channels, rate);
    if length <= LONG {
        listen(&reader, &mut meter, f64::MAX)?;
    } else {
        for i in 0..PIECES {
            let from = (length - PIECE) * (i as f64 + 0.5) / PIECES as f64;
            // SAFETY: as above; positions are counted in units of 100 ns.
            unsafe {
                let to = PROPVARIANT::from((from * 1e7) as i64);
                reader.SetCurrentPosition(&GUID::zeroed(), &to)?;
            }
            meter.gap();
            listen(&reader, &mut meter, PIECE)?;
        }
    }
    Ok(meter.loudness().unwrap_or(SILENT))
}

/// Goes on for so many seconds, or to the end.
fn listen(reader: &IMFSourceReader, meter: &mut Meter, seconds: f64) -> Result<()> {
    const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    let mut first = None;
    loop {
        let (mut flags, mut stamp, mut sample) = (0u32, 0i64, None);
        // SAFETY: as above; the buffer is read while it is locked.
        unsafe {
            let (flags_to, stamp_to) = (Some(&raw mut flags), Some(&raw mut stamp));
            reader.ReadSample(SOUND, 0, None, flags_to, stamp_to, Some(&mut sample))?;
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut len) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut data, None, Some(&mut len))?;
                meter.hear(std::slice::from_raw_parts(data.cast::<f32>(), len as usize / 4));
                buffer.Unlock()?;
            }
        }
        let time = stamp as f64 / 1e7;
        let ended = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
        if ended || time - *first.get_or_insert(time) > seconds {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: usize, level: f64, seconds: usize) -> Vec<f32> {
        let turn = std::f64::consts::TAU * 997.0 / rate as f64;
        let one = |i| (level * (turn * i as f64).sin()) as f32;
        (0..rate * seconds).flat_map(|i| [one(i); 2]).collect()
    }

    /// The standard says what a meter has to show for this one.
    #[test]
    fn a_tone_of_the_standard() {
        for rate in [44_100, 48_000] {
            let mut m = Meter::new(2, rate);
            m.hear(&tone(rate, 10f64.powf(-23.0 / 20.0), 5));
            assert!((m.loudness().unwrap() + 23.0).abs() < 0.1, "{:?}", m.loudness());
            // Silence, and what is much quieter, does not count.
            m.hear(&vec![0.0; rate * 10]);
            m.hear(&tone(rate, 10f64.powf(-50.0 / 20.0), 5));
            assert!((m.loudness().unwrap() + 23.0).abs() < 0.3, "{:?}", m.loudness());
        }
        assert_eq!(Meter::new(2, 48_000).loudness(), None);
    }

    /// Measures the files in `MITE_VIDEOS`.
    #[test]
    #[ignore]
    fn real_videos() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for file in std::fs::read_dir(std::env::var_os("MITE_VIDEOS").unwrap()).unwrap() {
            let (path, begun) = (file.unwrap().path(), std::time::Instant::now());
            let loud = measure(&path);
            println!("{:?}: {loud:?} in {:?}", path.file_name().unwrap(), begun.elapsed());
        }
    }

    #[test]
    fn quiet_ones_get_louder() {
        assert!((gain(-16.0) - 1.0).abs() < 1e-6 && gain(SILENT) == 1.0);
        assert!((gain(-10.0) - 0.501).abs() < 0.001 && (gain(-22.0) - 1.995).abs() < 0.001);
        assert_eq!(gain(-60.0), gain(-40.0));
    }
}
