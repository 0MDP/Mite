//! A line of text that is being typed. Pure code: no Win32, no drawing.

use std::ops::Range;

#[derive(Default)]
pub struct Field {
    text: String,
    /// In bytes, always between two characters.
    caret: usize,
    /// The other end of what is selected; the same as the caret if nothing is.
    anchor: usize,
    /// Receives what is typed.
    pub active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    /// Moves the caret, and selects what it passes if wanted.
    Go(Step, bool),
    /// Deletes what is selected, or else the character before the caret, or the
    /// whole word.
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

    /// In bytes. What is typed next replaces it.
    pub fn selected(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn is_all(&self) -> bool {
        !self.text.is_empty() && self.selected() == (0..self.text.len())
    }

    pub fn unselect(&mut self) {
        self.anchor = self.caret;
    }

    pub fn clear(&mut self) {
        *self = Self { active: self.active, ..Self::default() };
    }

    /// Types something. Control characters, such as line breaks, are left out.
    pub fn insert(&mut self, s: &str) {
        self.remove(self.selected());
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        self.text.insert_str(self.caret, &s);
        self.caret += s.len();
        self.unselect();
    }

    fn remove(&mut self, part: Range<usize>) {
        self.caret = part.start;
        self.text.drain(part);
        self.unselect();
    }

    /// Puts the caret behind the first `count` characters. What it passes gets
    /// selected if wanted.
    pub fn place(&mut self, count: usize, select: bool) {
        self.caret = self.text.char_indices().nth(count).map_or(self.text.len(), |(i, _)| i);
        if !select {
            self.unselect();
        }
    }

    /// Selects the word around the place behind the first `count` characters.
    pub fn pick_word(&mut self, count: usize) {
        self.place(count, false);
        let after = self.text[self.caret..].chars().next();
        let Some(like) = after.or(self.before_caret().chars().next_back()) else { return };
        let same = |c: &char| c.is_alphanumeric() == like.is_alphanumeric();
        let length = |c: char| c.len_utf8();
        let before: usize = self.before_caret().chars().rev().take_while(same).map(length).sum();
        let after: usize = self.text[self.caret..].chars().take_while(same).map(length).sum();
        self.anchor = self.caret - before;
        self.caret += after;
    }

    /// Where a step leads.
    fn at(&self, step: Step) -> usize {
        let (before, after) = self.text.split_at(self.caret);
        match step {
            Step::Left => self.caret - before.chars().next_back().map_or(0, char::len_utf8),
            Step::Right => self.caret + after.chars().next().map_or(0, char::len_utf8),
            Step::WordLeft => {
                let word = before.trim_end();
                let space = word.char_indices().rev().find(|(_, c)| c.is_whitespace());
                space.map_or(0, |(i, c)| i + c.len_utf8())
            }
            Step::WordRight => {
                let word = after.find(char::is_whitespace).unwrap_or(after.len());
                let rest = &after[word..];
                self.caret + word + (rest.len() - rest.trim_start().len())
            }
            Step::Start => 0,
            Step::End => self.text.len(),
        }
    }

    /// Returns whether the text has changed.
    pub fn edit(&mut self, edit: Edit) -> bool {
        let (length, selected) = (self.text.len(), self.selected());
        match edit {
            // To that end of what was selected.
            Edit::Go(Step::Left, false) if !selected.is_empty() => self.caret = selected.start,
            Edit::Go(Step::Right, false) if !selected.is_empty() => self.caret = selected.end,
            Edit::Go(step, _) => self.caret = self.at(step),
            Edit::SelectAll => (self.anchor, self.caret) = (0, length),
            Edit::Back { .. } | Edit::Delete if !selected.is_empty() => self.remove(selected),
            Edit::Delete => self.remove(self.caret..self.at(Step::Right)),
            Edit::Back { word } => {
                let step = if word { Step::WordLeft } else { Step::Left };
                self.remove(self.at(step)..self.caret);
            }
        }
        if matches!(edit, Edit::Go(_, false)) {
            self.unselect();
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
        assert!(!f.edit(Edit::Go(Step::Start, false)) && !f.edit(Edit::Back { word: false }));
        assert!(f.edit(Edit::Delete));
        f.edit(Edit::Go(Step::Right, false));
        f.insert("!");
        assert_eq!((f.text(), f.before_caret()), ("о!т ", "о!"));
        f.place(1, false);
        assert_eq!(f.before_caret(), "о");
        f.place(99, false);
        assert!(!f.edit(Edit::Delete) && !f.edit(Edit::Go(Step::Right, false)));
        assert_eq!(f.before_caret(), "о!т ");
    }

    #[test]
    fn everything_selected() {
        let mut f = Field { active: true, ..Field::default() };
        assert!(!f.edit(Edit::SelectAll) && !f.is_all());
        f.insert("abc");
        f.edit(Edit::SelectAll);
        f.insert("x");
        assert_eq!(f.text(), "x");
        f.edit(Edit::SelectAll);
        f.edit(Edit::Go(Step::Left, false));
        assert_eq!((f.before_caret(), f.is_all()), ("", false));
        f.edit(Edit::SelectAll);
        assert!(f.edit(Edit::Delete));
        assert_eq!((f.text(), f.active), ("", true));
    }

    #[test]
    fn parts_are_selected() {
        let mut f = Field::default();
        let picked = |f: &Field| f.text()[f.selected()].to_owned();
        f.insert("кот на окне");
        f.edit(Edit::Go(Step::WordLeft, true));
        assert_eq!(picked(&f), "окне");
        f.edit(Edit::Go(Step::Right, true));
        assert_eq!(picked(&f), "кне");
        f.insert("м");
        assert_eq!(f.text(), "кот на ом");
        // With the mouse, in both directions.
        f.place(5, false);
        f.place(1, true);
        assert_eq!((picked(&f).as_str(), f.before_caret()), ("от н", "к"));
        f.edit(Edit::Go(Step::Right, false));
        assert_eq!((picked(&f).as_str(), f.before_caret()), ("", "кот н"));
        for at in [4, 5, 6] {
            f.pick_word(at);
            assert_eq!(picked(&f), if at == 6 { " " } else { "на" }, "{at}");
        }
        f.pick_word(99);
        assert_eq!(picked(&f), "ом");
        assert!(f.edit(Edit::Back { word: false }) && f.text() == "кот на ");
        f.edit(Edit::Go(Step::Start, false));
        f.edit(Edit::Go(Step::WordRight, true));
        assert_eq!(picked(&f), "кот ");
        assert!(f.edit(Edit::Delete) && f.text() == "на ");
        f.edit(Edit::SelectAll);
        f.edit(Edit::Go(Step::End, false));
        assert!(!f.is_all());
        f.clear();
        f.pick_word(0);
        assert!(picked(&f).is_empty());
    }
}
