//! What is written on pictures, so that they can be found by it. All of them are
//! read once, in the background; the text is kept in a file on this computer.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Of one picture, in bytes.
const MOST: usize = 6000;
/// Files change and move; past this size it is time to start over.
const MAX_BYTES: u64 = 200 << 20;
/// The key of a file, and the length of the text after it.
const HEAD: usize = 12;

/// How well a text fits what is searched for, the best last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    /// A letter is different, but looks alike: it may have been misread.
    Nearly,
    /// All the words are there, somewhere, maybe with another ending.
    Words,
    Phrase,
}

/// The text of every picture that has been read, by the key of its file.
#[derive(Default)]
pub struct Texts {
    /// Ready to be searched, see `plain`.
    all: HashMap<u64, Box<str>>,
    file: Option<File>,
}

impl Texts {
    /// Tests have none of their own unless they say where.
    pub fn place() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA").filter(|_| !cfg!(test))?;
        Some(PathBuf::from(base).join(crate::APP_ID).join("texts.bin"))
    }

    pub fn open(path: Option<&Path>) -> Self {
        let Some(path) = path else { return Self::default() };
        let _ = path.parent().map(std::fs::create_dir_all);
        let large = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES);
        let data = if large { Vec::new() } else { std::fs::read(path).unwrap_or_default() };
        let (mut all, mut rest) = (HashMap::new(), &data[..]);
        while let Some((key, text, after)) = record(rest) {
            all.insert(key, plain(text).into());
            rest = after;
        }
        // The last one may not have been written to its end.
        if large || !rest.is_empty() {
            let kept = (data.len() - rest.len()) as u64;
            let _ = File::options().write(true).open(path).and_then(|f| f.set_len(kept));
        }
        Self { all, file: File::options().append(true).create(true).open(path).ok() }
    }

    pub fn has(&self, key: u64) -> bool {
        self.all.contains_key(&key)
    }

    /// Empty if there is nothing to be read.
    pub fn add(&mut self, key: u64, text: &str) {
        let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let end = (0..=MOST.min(text.len())).rev().find(|i| text.is_char_boundary(*i));
        text.truncate(end.unwrap_or(0));
        self.all.insert(key, plain(&text).into());
        let mut out = Vec::with_capacity(HEAD + text.len());
        out.extend(key.to_le_bytes());
        out.extend((text.len() as u32).to_le_bytes());
        out.extend(text.as_bytes());
        // Losing it only costs reading again.
        if let Some(f) = &mut self.file {
            let _ = f.write_all(&out);
        }
    }

    pub fn fit(&self, key: u64, wanted: &Wanted) -> Option<Fit> {
        wanted.fit(self.all.get(&key)?)
    }
}

/// The first one, and what comes after it. None if it is damaged or cut off.
fn record(data: &[u8]) -> Option<(u64, &str, &[u8])> {
    let (key, rest) = data.split_first_chunk()?;
    let (length, rest) = rest.split_first_chunk()?;
    let (text, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    Some((u64::from_le_bytes(*key), str::from_utf8(text).ok()?, rest))
}

/// Only letters and digits, with single spaces between the words. Letters that look
/// the same in several alphabets become the same, as they are easily mixed up.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'ё' | 'e' => 'е',
            'a' => 'а',
            'b' => 'в',
            'c' => 'с',
            'h' => 'н',
            'k' => 'к',
            'm' => 'м',
            'o' | '0' => 'о',
            'p' => 'р',
            't' => 'т',
            'x' => 'х',
            'y' => 'у',
            '3' => 'з',
            'і' | 'l' | '1' => 'i',
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// What is searched for.
pub struct Wanted {
    phrase: String,
    words: Vec<Vec<char>>,
    /// A long number without its spaces: they are often elsewhere than one thinks.
    number: Option<String>,
}

impl Wanted {
    /// None if there is nothing one could look for.
    pub fn new(search: &str) -> Option<Self> {
        let phrase = plain(search);
        let mut words: Vec<Vec<char>> =
            phrase.split(' ').map(|w| w.chars().collect::<Vec<_>>()).collect();
        // "In" and "of" say nothing, unless there is nothing else.
        if words.iter().any(|w| w.len() > 2) {
            words.retain(|w| w.len() > 2 || w.iter().any(|c| c.is_ascii_digit()));
        }
        let digits = search.chars().filter(char::is_ascii_digit).count();
        let number: String = phrase.chars().filter(|c| *c != ' ').collect();
        let number = (digits >= 4 && digits * 2 > number.chars().count()).then_some(number);
        (phrase.chars().count() > 1).then_some(Self { phrase, words, number })
    }

    fn fit(&self, text: &str) -> Option<Fit> {
        if text.is_empty() {
            return None;
        }
        if begins_somewhere(text, &self.phrase) {
            return Some(Fit::Phrase);
        }
        if let Some(number) = &self.number {
            let tight: String = text.chars().filter(|c| *c != ' ').collect();
            if tight.contains(number) {
                return Some(Fit::Phrase);
            }
        }
        let mut fit = Fit::Words;
        for word in &self.words {
            let whole: String = word.iter().collect();
            // Words are often read without the space between them.
            let there = match word.len() {
                0..5 => begins_somewhere(text, &whole),
                _ => text.contains(&whole),
            };
            if !there && !text.split(' ').any(|other| is_form(word, other)) {
                fit = Fit::Nearly;
                text.split(' ').find(|other| is_misread(word, other))?;
            }
        }
        Some(fit)
    }
}

/// Whether a word of the text begins with this.
fn begins_somewhere(text: &str, part: &str) -> bool {
    text.match_indices(part).any(|(i, _)| i == 0 || text.as_bytes()[i - 1] == b' ')
}

/// Whether it is the same word with another ending. These are made of few letters,
/// which tells them from other words that begin alike.
fn is_form(word: &[char], other: &str) -> bool {
    const ENDINGS: &str = "аоуыиеяюьймхгs";
    // Bytes tell quickly that most words are far too short or long.
    if word.len() < 5 || other.len() < 4 || other.len() > 4 * (word.len() + 3) {
        return false;
    }
    let other: Vec<char> = other.chars().collect();
    let same = word.iter().zip(&other).take_while(|(a, b)| a == b).count();
    let is_ending = |rest: &[char]| rest.len() <= 3 && rest.iter().all(|c| ENDINGS.contains(*c));
    same >= 4 && is_ending(&word[same..]) && is_ending(&other[same..])
}

/// Whether it is the same word but for one letter that looks nearly the same.
fn is_misread(word: &[char], other: &str) -> bool {
    const ALIKE: [&str; 9] = ["ипнйц", "шщи", "осе", "еаз", "вьъы", "гтr", "лпд", "зэ", "ijл"];
    if word.len() < 6 || other.len() < word.len() || other.chars().count() != word.len() {
        return false;
    }
    let mut different = word.iter().zip(other.chars()).filter(|(a, b)| **a != *b);
    let (Some((a, b)), None) = (different.next(), different.next()) else { return false };
    ALIKE.iter().any(|same| same.contains(*a) && same.contains(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_in_texts() {
        let fit = |search: &str, text: &str| Wanted::new(search)?.fit(&plain(text));
        let receipt = "ООО «Ромашка»\nЗаказ №48 213, итого: 1 250,00 ₽\nСпасибо за покупку!";
        assert_eq!(fit("заказ", receipt), Some(Fit::Phrase));
        assert_eq!(fit("ЗАКАЗ № 48213", receipt), None);
        assert_eq!(fit("48213", receipt), Some(Fit::Phrase));
        assert_eq!(fit("99213", receipt), None);
        assert_eq!(fit("48 213", receipt), Some(Fit::Phrase));
        assert_eq!(fit("ромашка спасибо", receipt), Some(Fit::Words));
        assert_eq!(fit("покупка", receipt), Some(Fit::Words), "another ending");
        assert_eq!(fit("спасибо в ромашке", receipt), Some(Fit::Words));
        assert_eq!(fit("нокупка", "покупка"), Some(Fit::Nearly), "badly read");
        assert_eq!(fit("каз", receipt), None, "short ones only at the beginning of a word");
        assert_eq!(fit("телефон", receipt), None);
        for (search, other) in [
            ("сочинение", "химическое соединение"),
            ("наибольшее", "наиболее"),
            ("заказы", "закат"),
            ("вокзал", "вокал"),
            ("компания", "кампания тут"),
        ] {
            assert_eq!(fit(search, other), None, "{search}");
        }
        for (search, other) in
            [("сочинение", "о сочинениях"), ("наибольшее", "наибольшая"), ("письмо", "письма")]
        {
            assert_eq!(fit(search, other), Some(Fit::Words), "{search}");
        }
        // A Latin letter among others, and words that stick together.
        assert_eq!(fit("спокойной", "Cпoкoйнoй ночи"), Some(Fit::Phrase));
        assert_eq!(fit("вокзал", "Казанскийвокзал"), Some(Fit::Words));
        assert_eq!(fit("on", "nothing here"), None);
        assert!(Wanted::new(" - ").is_none() && Wanted::new("я").is_none());
    }

    #[test]
    fn texts_are_kept() {
        let path = std::env::temp_dir().join(format!("mite-texts-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let find = |t: &Texts, key, s: &str| t.fit(key, &Wanted::new(s).unwrap());
        let mut texts = Texts::open(Some(&path));
        texts.add(7, "Hello,\n  world");
        texts.add(8, "");
        texts.add(9, &"ю".repeat(MOST));
        drop(texts);
        // As if the computer had been switched off while writing.
        File::options().append(true).open(&path).unwrap().write_all(&[1; 20]).unwrap();
        let mut texts = Texts::open(Some(&path));
        texts.add(10, "again");
        for t in [texts, Texts::open(Some(&path))] {
            assert_eq!(find(&t, 7, "hello world"), Some(Fit::Phrase));
            assert!(t.has(8) && find(&t, 8, "hello").is_none() && t.has(9));
            assert!(find(&t, 10, "again").is_some() && !t.has(11));
        }
        let _ = std::fs::remove_file(path);
    }
}
