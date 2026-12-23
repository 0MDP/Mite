//! A line of text that is being typed. Pure code: no Win32, no drawing.

#[derive(Default)]
pub struct Field {
    text: String,
    /// In bytes, always between two characters.
    caret: usize,
    /// Everything is selected: the next thing typed replaces it.
    pub all: bool,
    /// Receives what is typed.
    pub active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    Left,
    Right,
    Start,
    End,
    /// Deletes the character before the caret, or the whole word.
    Back {
        word: bool,
    },
    Delete,
    SelectAll,
}

impl Field {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn before_caret(&self) -> &str {
        &self.text[..self.caret]
    }

    pub fn clear(&mut self) {
        *self = Self { active: self.active, ..Self::default() };
    }

    /// Types something. Control characters, such as line breaks, are left out.
    pub fn insert(&mut self, s: &str) {
        if std::mem::take(&mut self.all) {
            self.clear();
        }
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        self.text.insert_str(self.caret, &s);
        self.caret += s.len();
    }

    /// Puts the caret behind the first `count` characters.
    pub fn place(&mut self, count: usize) {
        self.all = false;
        self.caret = self.text.char_indices().nth(count).map_or(self.text.len(), |(i, _)| i);
    }

    /// Returns whether the text has changed.
    pub fn edit(&mut self, edit: Edit) -> bool {
        let all = std::mem::take(&mut self.all) && !self.text.is_empty();
        let before = self.before_caret().chars().next_back().map_or(0, char::len_utf8);
        let after = self.text[self.caret..].chars().next().map_or(0, char::len_utf8);
        let length = self.text.len();
        match edit {
            Edit::Back { .. } | Edit::Delete if all => self.clear(),
            Edit::Left if all => self.caret = 0,
            Edit::Right if all => self.caret = length,
            Edit::Left => self.caret -= before,
            Edit::Right => self.caret += after,
            Edit::Start => self.caret = 0,
            Edit::End => self.caret = length,
            Edit::SelectAll => (self.caret, self.all) = (length, length > 0),
            Edit::Delete => drop(self.text.drain(self.caret..self.caret + after)),
            Edit::Back { word } => {
                let from = if word {
                    let word = self.before_caret().trim_end();
                    word.rfind(char::is_whitespace)
                        .map_or(0, |i| i + word[i..].chars().next().map_or(0, char::len_utf8))
                } else {
                    self.caret - before
                };
                self.text.drain(from..self.caret);
                self.caret = from;
            }
        }
        self.text.len() != length
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_deleting() {
        let mut f = Field::default();
        f.insert("кот и\r\n пёс");
        assert_eq!(f.text(), "кот и пёс");
        assert!(f.edit(Edit::Back { word: true }));
        assert_eq!(f.text(), "кот и ");
        assert!(f.edit(Edit::Back { word: false }) && f.edit(Edit::Back { word: true }));
        assert_eq!(f.text(), "кот ");
        assert!(!f.edit(Edit::Start) && !f.edit(Edit::Back { word: false }));
        assert!(f.edit(Edit::Delete));
        f.edit(Edit::Right);
        f.insert("!");
        assert_eq!((f.text(), f.before_caret()), ("о!т ", "о!"));
        f.place(1);
        assert_eq!(f.before_caret(), "о");
        f.place(99);
        assert!(!f.edit(Edit::Delete) && !f.edit(Edit::Right));
        assert_eq!(f.before_caret(), "о!т ");
    }

    #[test]
    fn everything_selected() {
        let mut f = Field { active: true, ..Field::default() };
        assert!(!f.edit(Edit::SelectAll) && !f.all);
        f.insert("abc");
        f.edit(Edit::SelectAll);
        f.insert("x");
        assert_eq!(f.text(), "x");
        f.edit(Edit::SelectAll);
        f.edit(Edit::Left);
        assert_eq!((f.before_caret(), f.all), ("", false));
        f.edit(Edit::SelectAll);
        assert!(f.edit(Edit::Delete));
        assert_eq!((f.text(), f.active), ("", true));
    }
}
