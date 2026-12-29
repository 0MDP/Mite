//! Finds pictures by what can be seen on them, described in one's own words and
//! in nearly any language. Two networks that belong together (SigLIP 2) turn
//! pictures and words into directions in the same space, and what means the same
//! points the same way. Every picture is looked at once, in the background
//! (see `seeker`); what came of it is kept in a file, so that a search takes no time.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::core::Result;

use crate::decode::{self, Pixels};
use crate::model::Network;

/// What looks at pictures, what reads words, and the parts words are made of.
pub const FILES: [&str; 3] = ["search-eye.onnx", "search-words.onnx", "search-words.model"];

/// Numbers in a direction.
pub const WAY: usize = 768;
/// Side of the pictures the network looks at.
const SIDE: usize = 256;
/// Parts of words it reads at once; there is padding after them.
const PARTS: usize = 64;
const END: i64 = 1;
/// Nothing that has less in common with the words is found.
const LEAST: f32 = 0.02;
/// Nor what has much less than the best one.
const BESIDE_BEST: f32 = 0.5;
const MOST: usize = 300;

/// Where words point on average, as `f32`. Some pictures, such as empty ones, have
/// something in common with anything one may ask for; without this, only what they
/// have in common with these words is left. `real_usual` makes the file.
static USUAL: &[u8] = include_bytes!("../assets/models/usual.bin");

// ---- Words ----

/// Takes text apart the way the network has learned it (SentencePiece).
struct Words {
    /// Their numbers, and how much each of them is preferred to others.
    parts: HashMap<String, (i64, f32)>,
    /// For characters that are no parts themselves.
    bytes: [i64; 256],
}

/// Of a protocol buffer: a number, or some bytes.
enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

fn number(data: &mut &[u8]) -> Option<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let (b, rest) = data.split_first()?;
        *data = rest;
        n |= u64::from(b & 0x7f) << shift;
        if *b < 0x80 {
            return Some(n);
        }
    }
    None
}

/// The next field, with its own number.
fn field<'a>(data: &mut &'a [u8]) -> Option<(u64, Field<'a>)> {
    let key = number(data)?;
    let length = match key & 7 {
        0 => return Some((key >> 3, Field::Number(number(data)?))),
        1 => 8,
        2 => usize::try_from(number(data)?).ok()?,
        5 => 4,
        _ => return None,
    };
    let (own, rest) = data.split_at_checked(length)?;
    *data = rest;
    Some((key >> 3, Field::Bytes(own)))
}

impl Words {
    fn open(file: &Path) -> Option<Self> {
        Self::parse(&std::fs::read(file).ok()?)
    }

    fn parse(mut data: &[u8]) -> Option<Self> {
        const USUAL: u64 = 1;
        const BYTE: u64 = 6;
        let mut words = Self { parts: HashMap::new(), bytes: [0; 256] };
        let mut id = 0;
        while !data.is_empty() {
            let (1, Field::Bytes(mut part)) = field(&mut data)? else { continue };
            let (mut text, mut score, mut kind) = ("", 0.0, USUAL);
            while !part.is_empty() {
                match field(&mut part)? {
                    (1, Field::Bytes(b)) => text = str::from_utf8(b).ok()?,
                    (2, Field::Bytes(b)) => score = f32::from_le_bytes(b.try_into().ok()?),
                    (3, Field::Number(n)) => kind = n,
                    _ => {}
                }
            }
            if kind == USUAL {
                words.parts.insert(text.to_owned(), (id, score));
            } else if kind == BYTE {
                let value = text.strip_prefix("<0x").and_then(|t| t.strip_suffix('>'))?;
                words.bytes[usize::from(u8::from_str_radix(value, 16).ok()?)] = id;
            }
            id += 1;
        }
        (!words.parts.is_empty()).then_some(words)
    }

    /// The numbers of the parts, always `PARTS` of them.
    fn numbers(&self, text: &str) -> Vec<i64> {
        let text = text.split_whitespace().collect::<Vec<_>>().join("▁");
        // Far more than fits.
        let mut parts: Vec<String> = text.chars().take(400).map(String::from).collect();
        // Puts together the two that belong together the most, again and again.
        loop {
            let mut best: Option<(usize, f32)> = None;
            for (i, pair) in parts.windows(2).enumerate() {
                if let Some((_, score)) = self.parts.get(&pair.concat())
                    && best.is_none_or(|b| *score > b.1)
                {
                    best = Some((i, *score));
                }
            }
            let Some((i, _)) = best else { break };
            let second = parts.remove(i + 1);
            parts[i] += &second;
        }
        let one = |p: &String| match self.parts.get(p) {
            Some((id, _)) => vec![*id],
            None => p.bytes().map(|b| self.bytes[usize::from(b)]).collect(),
        };
        let mut numbers: Vec<i64> = parts.iter().flat_map(one).take(PARTS - 1).collect();
        numbers.push(END);
        numbers.resize(PARTS, 0);
        numbers
    }
}

/// The words as the network has learned to find them below pictures.
fn sentence(words: &str) -> String {
    format!("this is a photo of {}.", words.trim().to_lowercase())
}

fn of_length_one(mut way: Vec<f32>) -> Option<Vec<f32>> {
    let length = way.iter().map(|v| v * v).sum::<f32>().sqrt();
    if way.len() != WAY || !length.is_finite() || length <= 0.0 {
        return None;
    }
    way.iter_mut().for_each(|v| *v /= length);
    Some(way)
}

/// Knows where words point.
pub struct Reader {
    words: Words,
    network: Network,
}

impl Reader {
    pub fn open(dir: &Path) -> Option<Self> {
        let words = Words::open(&dir.join(FILES[2]))?;
        Some(Self {
            words,
            network: Network::gentle(&dir.join(FILES[1]), Pace::Slow.threads()).ok()?,
        })
    }

    fn plain_way(&self, text: &str) -> Option<Vec<f32>> {
        let numbers = self.words.numbers(&sentence(text));
        of_length_one(self.network.told(&numbers, "pooler_output").ok()?)
    }

    pub fn way(&self, text: &str) -> Option<Vec<f32>> {
        let usual = USUAL.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b));
        Some(self.plain_way(text)?.into_iter().zip(usual).map(|(v, u)| v - u).collect())
    }
}

// ---- Pictures ----

/// Where a picture points.
pub fn look(wic: &IWICImagingFactory, eye: &Network, p: &Pixels) -> Result<Vec<f32>> {
    let small = decode::resized(wic, &decode::source(wic, p)?, (SIDE as u32, SIDE as u32))?;
    let pixels = small.data.as_chunks::<4>().0;
    // What is transparent becomes white.
    let one = |p: &[u8; 4], c: usize| (f32::from(p[c]) + 255.0 - f32::from(p[3])) / 127.5 - 1.0;
    let image: Vec<f32> =
        [2, 1, 0].iter().flat_map(|c| pixels.iter().map(|p| one(p, *c))).collect();
    let shape = [1, 3, SIDE as i64, SIDE as i64];
    let out = eye.some(&[(&shape, &image)], &["pooler_output".into()])?.pop();
    out.and_then(of_length_one).ok_or(E_FAIL.into())
}

/// Its key, how much to multiply with, and a byte for every number.
const RECORD: usize = 8 + 4 + WAY;
/// Files change and move; past this size it is time to start over.
const MAX_BYTES: u64 = 250 << 20;

/// Where all pictures point that have been looked at.
#[derive(Default)]
pub struct Shelf {
    places: HashMap<u64, usize>,
    records: Vec<u8>,
    file: Option<File>,
}

impl Shelf {
    /// Tests have none of their own unless they say where.
    pub fn place() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA").filter(|_| !cfg!(test))?;
        Some(PathBuf::from(base).join(crate::APP_ID).join("looks.bin"))
    }

    pub fn open(path: Option<&Path>) -> Self {
        let Some(path) = path else { return Self::default() };
        let _ = path.parent().map(std::fs::create_dir_all);
        let length = std::fs::metadata(path).map_or(0, |m| m.len());
        let file = File::options().append(true).create(true).open(path).ok();
        // The last one may not have been written to its end.
        let kept = if length > MAX_BYTES { 0 } else { length - length % RECORD as u64 };
        if kept != length {
            let _ = File::options().write(true).open(path).and_then(|w| w.set_len(kept));
        }
        let mut records = std::fs::read(path).unwrap_or_default();
        records.truncate(records.len() - records.len() % RECORD);
        let one = |(i, r): (usize, &[u8; RECORD])| {
            r.first_chunk().map(|key| (u64::from_le_bytes(*key), i))
        };
        let places = records.as_chunks().0.iter().enumerate().filter_map(one).collect();
        Self { places, records, file }
    }

    pub fn has(&self, key: u64) -> bool {
        self.places.contains_key(&key)
    }

    /// Without a direction if there is nothing to be seen.
    pub fn add(&mut self, key: u64, way: Option<&[f32]>) {
        let most = way.map_or(0.0, |w| w.iter().fold(0.0f32, |m, v| m.max(v.abs())));
        let scale = most / 127.0;
        let mut record = Vec::with_capacity(RECORD);
        record.extend(key.to_le_bytes());
        record.extend(scale.to_le_bytes());
        match way.filter(|_| scale > 0.0) {
            Some(w) => record.extend(w.iter().map(|v| (v / scale).round() as i8 as u8)),
            None => record.resize(RECORD, 0),
        }
        record.resize(RECORD, 0);
        self.places.insert(key, self.records.len() / RECORD);
        self.records.extend(&record);
        // Losing it only costs looking again.
        if let Some(f) = &mut self.file {
            let _ = f.write_all(&record);
        }
    }

    /// What was kept, to be multiplied with the first number.
    pub fn numbers(&self, key: u64) -> Option<(f32, &[u8; WAY])> {
        let record = &self.records.as_chunks::<RECORD>().0[*self.places.get(&key)?];
        let (head, numbers) = record.split_at(12);
        let scale = f32::from_le_bytes(*head.last_chunk()?);
        (scale > 0.0).then_some((scale, numbers.first_chunk()?))
    }

    pub fn way(&self, key: u64) -> Option<Vec<f32>> {
        let (scale, numbers) = self.numbers(key)?;
        Some(numbers.iter().map(|v| f32::from(*v as i8) * scale).collect())
    }

    /// How much a picture has in common with what points this way.
    pub fn common(&self, key: u64, way: &[f32]) -> Option<f32> {
        let (scale, numbers) = self.numbers(key)?;
        let sum: f32 = numbers.iter().zip(way).map(|(a, b)| f32::from(*a as i8) * b).sum();
        Some(sum * scale)
    }
}

/// Which of them are worth showing, the best ones first.
pub fn worth(mut all: Vec<(f32, &Path)>) -> Vec<PathBuf> {
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let least = all.first().map_or(LEAST, |best| (best.0 * BESIDE_BEST).max(LEAST));
    let good = all.into_iter().take_while(|(v, _)| *v >= least).take(MOST);
    good.map(|(_, path)| path.to_owned()).collect()
}

/// How much of the processor may be used to look at pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pace {
    /// One hardly notices it.
    Slow,
    /// All there is.
    Fast,
}

impl Pace {
    pub const ALL: [Self; 2] = [Self::Slow, Self::Fast];

    fn cores() -> usize {
        std::thread::available_parallelism().map_or(4, |n| n.get())
    }

    pub fn threads(self) -> usize {
        match self {
            Self::Slow => (Self::cores() / 4).max(1),
            Self::Fast => Self::cores(),
        }
    }

    /// Of the processor, at most.
    pub fn percent(self) -> usize {
        100 * self.threads() / Self::cores()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    /// A file with these parts, the later ones less preferred.
    fn words(parts: &[&str]) -> Words {
        let mut data = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            let mut one = vec![10, part.len() as u8];
            one.extend(part.as_bytes());
            one.push(21);
            one.extend((-(i as f32)).to_le_bytes());
            if part.starts_with("<0x") {
                one.extend([24, 6]);
            }
            data.extend([10, one.len() as u8]);
            data.extend(one);
        }
        // Something else that is not needed.
        data.extend([18, 2, 8, 1]);
        Words::parse(&data).unwrap()
    }

    #[test]
    fn text_is_taken_apart() {
        let w = words(&["a", "b", "▁", "ab", "▁ab", "bb", "<0xC3>", "<0xA9>"]);
        let numbers = |t: &str| {
            let all = w.numbers(t);
            assert_eq!(all.len(), PARTS);
            let end = all.iter().rposition(|n| *n != 0).unwrap();
            assert_eq!(all[end], END);
            all[..end].to_vec()
        };
        // The pair that is preferred is put together first, wherever it is.
        assert_eq!(numbers("abb  ab"), [3, 1, 4]);
        assert_eq!(numbers("bbé"), [5, 6, 7]);
        assert_eq!(numbers(&"b a ".repeat(90)).len(), PARTS - 1);
        assert!(Words::parse(&[10, 200, 1]).is_none(), "cut off");
    }

    #[test]
    fn directions_are_kept() {
        let path = std::env::temp_dir().join(format!("mite-looks-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let way = |n: usize| -> Vec<f32> {
            of_length_one((0..WAY).map(|i| ((i * n) as f32).sin()).collect()).unwrap()
        };
        let mut shelf = Shelf::open(Some(&path));
        shelf.add(7, Some(&way(3)));
        shelf.add(8, None);
        let right = |shelf: &Shelf| {
            assert!((shelf.common(7, &way(3)).unwrap() - 1.0).abs() < 0.01);
            assert!(shelf.common(7, &way(5)).unwrap().abs() < 0.2);
            assert!(shelf.has(8) && shelf.common(8, &way(3)).is_none());
            assert!(!shelf.has(9) && shelf.common(9, &way(3)).is_none());
        };
        right(&shelf);
        drop(shelf);
        // As if the computer had been switched off while writing.
        File::options().append(true).open(&path).unwrap().write_all(&[1; 99]).unwrap();
        let mut shelf = Shelf::open(Some(&path));
        right(&shelf);
        shelf.add(9, Some(&way(5)));
        drop(shelf);
        assert!((Shelf::open(Some(&path)).common(9, &way(5)).unwrap() - 1.0).abs() < 0.01);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn only_what_fits_is_found() {
        let found = |all: &[(f32, &'static str)]| {
            worth(all.iter().map(|(v, p)| (*v, Path::new(*p))).collect())
        };
        assert_eq!(
            found(&[(0.04, "b"), (0.06, "a"), (0.02, "c")]),
            [Path::new("a"), Path::new("b")]
        );
        assert!(found(&[(0.01, "a")]).is_empty() && found(&[]).is_empty());
    }

    fn reader() -> Reader {
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Reader::open(&crate::fetch::folder().expect("no MITE_MODELS")).unwrap()
    }

    /// The same numbers as those of the library the network was trained with.
    #[test]
    #[ignore]
    fn real_words() {
        let reader = reader();
        for (text, right) in [
            ("Собака на пляже", &[883, 603, 476, 2686, 576, 197006, 1416, 84611, 2544, 235265, 1]),
            (
                "a red car, 2 people",
                &[
                    883, 603, 476, 2686, 576, 476, 3118, 1226, 235269, 235248, 235284, 1461,
                    235265, 1,
                ],
            ),
            (
                "кьюар-код 😀 ☃",
                &[
                    883, 603, 476, 2686, 576, 2186, 18429, 5318, 235290, 197821, 79937, 235248,
                    242923, 235265, 1,
                ],
            ),
            ("夕日の海", &[883, 603, 476, 2686, 576, 120204, 27710, 235878, 235265, 1]),
            ("naïve Straße", &[883, 603, 476, 2686, 576, 155245, 4091, 7156, 235265, 1]),
        ] as [(&str, &[i64]); 5]
        {
            let numbers = reader.words.numbers(&sentence(text));
            assert_eq!(&numbers[..right.len()], right, "{text}");
            assert!(numbers[right.len()..].iter().all(|n| *n == 0));
        }
    }

    /// Makes `usual.bin` anew.
    #[test]
    #[ignore]
    fn real_usual() {
        let words = "дом вода человек еда машина природа животное вечеринка ночь день комната работа \
        спорт небо зима лето красный белый рисунок текст игра музыка дети семья свадьба \
        горы река улица магазин цветок house water person food car nature animal party \
        night day room work sport sky winter summer red white drawing text game music \
        children family wedding mountain river street shop flower стол телефон компьютер \
        мем график карта одежда портрет солнце снег дождь праздник торт кофе птица рыба \
        мост поезд церковь музей концерт школа больница огонь";
        let more = [
            "красивое фото",
            "мужчина стоит у машины",
            "девушка улыбается",
            "старая фотография",
            "что-то на столе",
            "a photo of a man",
            "a dog in the park",
            "people at a party",
            "a screenshot of a website",
            "вид из окна",
            "чек из магазина",
            "смешная картинка",
        ];
        let reader = reader();
        let mut sum = vec![0.0f32; WAY];
        let all: Vec<&str> = words.split_whitespace().chain(more).collect();
        for w in &all {
            let way = reader.plain_way(w).unwrap();
            sum.iter_mut().zip(way).for_each(|(s, v)| *s += v / all.len() as f32);
        }
        let old = USUAL.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b));
        let off = sum.iter().zip(old).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt();
        println!("{} words, {off} away from what it was", all.len());
        let data: Vec<u8> = sum.iter().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write("assets/models/usual.bin", data).unwrap();
    }
}
