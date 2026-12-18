//! Single-line input. Store byte offsets at grapheme boundaries and measure terminal cells separately.

use unicode_width::UnicodeWidthStr;
use unicode_segmentation::UnicodeSegmentation;
use ratatui::crossterm::event::KeyCode;

/// ### Editable text and the visible horizontal range
#[derive(Default)]
pub(super) struct Editor {
    pub text: String,
    cursor: usize,
    start: usize,
}

impl Editor {
    /// ### Insert text without interpreting pasted newlines as keystrokes
    ///
    /// * `text` - Typed character or bracketed paste
    pub fn insert(&mut self, text: &str) {
        let clean = text.replace(['\r', '\n', '\t'], " ");
        let clean = clean.trim_matches(char::is_control);
        if clean.chars().any(char::is_control) || clean.is_empty() {
            return;
        }
        self.text.insert_str(self.cursor, clean);
        let end = self.cursor + clean.len();
        if end == self.text.len() {
            self.cursor = end;
            return;
        }
        // Combining marks and joiners can merge with the character on either side.
        self.cursor = self
            .text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .find(|&i| i >= end)
            .unwrap_or(self.text.len());
    }

    /// ### Move or delete one displayed character at a time
    ///
    /// * `key` - Unmodified editing key
    pub fn edit(&mut self, key: KeyCode) {
        let prev = || {
            self.text[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let next = || self.cursor + self.text[self.cursor..].graphemes(true).next().map_or(0, str::len);
        match key {
            KeyCode::Left => self.cursor = prev(),
            KeyCode::Right => self.cursor = next(),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Backspace => {
                let i = prev();
                self.text.drain(i..self.cursor);
                self.cursor = i;
            }
            KeyCode::Delete => {
                self.text.drain(self.cursor..next());
            }
            KeyCode::Char(c) => self.insert(c.encode_utf8(&mut [0; 4])),
            _ => return,
        }
        self.start = self.start.min(self.cursor);
    }

    /// ### Move between words or erase the preceding word with Ctrl+W
    ///
    /// * `key` - Control-modified Left, Right or W
    pub fn word(&mut self, key: KeyCode) {
        let whitespace = |g: &str| g.chars().next().is_some_and(char::is_whitespace);
        if key == KeyCode::Right {
            let mut rest = self.text[self.cursor..].grapheme_indices(true).peekable();
            while rest.next_if(|(_, g)| !whitespace(g)).is_some() {}
            while rest.next_if(|(_, g)| whitespace(g)).is_some() {}
            self.cursor += rest.peek().map_or(self.text.len() - self.cursor, |(i, _)| *i);
        } else {
            let end = self.cursor;
            let mut before = self.text[..end].grapheme_indices(true).rev().peekable();
            while let Some((i, _)) = before.next_if(|(_, g)| whitespace(g)) {
                self.cursor = i;
            }
            while let Some((i, _)) = before.next_if(|(_, g)| !whitespace(g)) {
                self.cursor = i;
            }
            if key == KeyCode::Char('w') {
                self.text.drain(self.cursor..end);
            }
        }
        self.start = self.start.min(self.cursor);
    }

    /// ### Fit the cursor and preceding text into the composer
    ///
    /// * `width` - Available terminal columns including the cursor
    pub fn visible(&mut self, width: u16) -> (&str, u16) {
        let mut cells = 0;
        self.start = self.cursor;
        for (i, g) in self.text[..self.cursor].grapheme_indices(true).rev() {
            if cells + g.width() >= usize::from(width) {
                break;
            }
            cells += g.width();
            self.start = i;
        }
        (&self.text[self.start..], cells as u16)
    }

    /// ### Place the cursor at a clicked column
    ///
    /// * `column` - Cell offset from the visible input's left edge
    pub fn click(&mut self, column: u16) {
        let mut cells = 0;
        self.cursor = self.start;
        for g in self.text[self.start..].graphemes(true) {
            cells += g.width();
            if cells > usize::from(column) {
                break;
            }
            self.cursor += g.len();
        }
    }
}
