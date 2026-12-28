//! Text storage for the notepad: the whole file as one string, an index of display
//! lines, and undo. No UI in here.
//!
//! Line endings stay in the text exactly as they were in the file, so a file that is
//! mixed keeps being mixed and an unedited file saves back byte for byte.
// ponytail: flat String, so a keystroke moves the tail in memory (~1 ms at 10 MB).
// Switch to a rope if 100 MB+ files ever matter.
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// Longer lines are shown as several display lines, so a minified file on a single
/// line stays usable. Nothing is inserted into the text.
const MAX_LINE: usize = 4096;

struct Edit {
    at: usize,
    removed: String,
    inserted: String,
    /// Selection (anchor, cursor) to restore on undo.
    before: (usize, usize),
}

pub struct Buffer {
    text: String,
    /// Start of every display line; the first is always 0.
    lines: Vec<usize>,
    eol: &'static str,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Undo depth at the last save; None when that state can't be reached any more.
    saved: Option<usize>,
    sealed: bool,
    /// Goes up with every change, to notice that something derived is out of date.
    pub rev: u64,
}

impl Buffer {
    pub fn new(text: String) -> Self {
        let mut lines = vec![0];
        split(&text, 0..text.len(), &mut lines);
        // The first line ending decides what Enter inserts; new files get Windows endings.
        let eol = match text.find('\n') {
            Some(i) if !text[..i].ends_with('\r') => "\n",
            _ => "\r\n",
        };
        Buffer { text, lines, eol, undo: vec![], redo: vec![], saved: Some(0), sealed: true, rev: 0 }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn eol(&self) -> &'static str {
        self.eol
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Display line holding this byte.
    pub fn line_of(&self, pos: usize) -> usize {
        self.lines.partition_point(|&s| s <= pos) - 1
    }

    /// Bytes of a display line, without its line ending.
    pub fn line(&self, i: usize) -> Range<usize> {
        let start = self.lines[i];
        let end = self.lines.get(i + 1).copied().unwrap_or(self.text.len());
        let s = &self.text[start..end];
        let s = s.strip_suffix('\n').map_or(s, |s| s.strip_suffix('\r').unwrap_or(s));
        start..start + s.len()
    }

    /// Line and column as people count them, from 1; a long line counts once.
    pub fn line_and_column(&self, pos: usize) -> (usize, usize) {
        let row = self.line_of(pos);
        let begins = |i: &usize| self.text.as_bytes()[self.lines[*i] - 1] == b'\n';
        let start = (1..=row).rev().find(begins).map_or(0, |i| self.lines[i]);
        (1 + (1..=row).filter(begins).count(), 1 + self.text[start..pos].chars().count())
    }

    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.undo.len())
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
        self.sealed = true;
    }

    /// For recovered text: differs from the disk until it is saved.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    /// Ends the current typing run, so the next edit is a separate undo step.
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    /// Replaces a range as one undoable step; runs of typing or deleting merge.
    pub fn edit(&mut self, range: Range<usize>, new: &str, before: (usize, usize)) {
        if range.is_empty() && new.is_empty() {
            return;
        }
        let removed = self.text[range.clone()].to_owned();
        self.splice(range.clone(), new);
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None; // the saved state was in the redo list we just dropped
        }
        let newline = new.contains('\n') || removed.contains('\n');
        if !self.sealed && !newline && let Some(last) = self.undo.last_mut() {
            if range.is_empty() && last.at + last.inserted.len() == range.start && last.removed.is_empty() {
                last.inserted.push_str(new);
                return;
            }
            if new.is_empty() && last.inserted.is_empty() {
                if range.end == last.at {
                    last.removed.insert_str(0, &removed);
                    last.at = range.start;
                    return;
                }
                if range.start == last.at {
                    last.removed.push_str(&removed);
                    return;
                }
            }
        }
        self.undo.push(Edit { at: range.start, removed, inserted: new.to_owned(), before });
        self.sealed = newline;
    }

    /// Returns the selection to show afterwards.
    pub fn undo(&mut self) -> Option<(usize, usize)> {
        let e = self.undo.pop()?;
        self.splice(e.at..e.at + e.inserted.len(), &e.removed);
        let sel = e.before;
        self.redo.push(e);
        self.sealed = true;
        Some(sel)
    }

    pub fn redo(&mut self) -> Option<(usize, usize)> {
        let e = self.redo.pop()?;
        self.splice(e.at..e.at + e.removed.len(), &e.inserted);
        let end = e.at + e.inserted.len();
        self.undo.push(e);
        self.sealed = true;
        Some((end, end))
    }

    /// Changes the text and re-indexes only the lines it touches.
    fn splice(&mut self, range: Range<usize>, new: &str) {
        self.rev += 1;
        // Back to the real start of a long line: its cuts depend on what follows them.
        let mut first = self.line_of(range.start);
        while first > 0 && self.text.as_bytes()[self.lines[first] - 1] != b'\n' {
            first -= 1;
        }
        self.text.replace_range(range.clone(), new);
        let new_end = range.start + new.len();
        // Up to the next real line break, long lines may be cut in different places now.
        let end = self.text.as_bytes()[new_end..].iter().position(|&b| b == b'\n').map_or(self.text.len(), |i| new_end + i + 1);
        let old_end = end - new_end + range.end;
        let last = self.lines.partition_point(|&s| s <= old_end);
        for s in &mut self.lines[last..] {
            *s = *s - range.end + new_end;
        }
        let mut fresh = vec![];
        split(&self.text, self.lines[first]..end, &mut fresh);
        self.lines.splice(first + 1..last, fresh);
    }

    /// Next caret stop to the right; a line ending counts as one step.
    pub fn next(&self, pos: usize) -> usize {
        // Whole-text grapheme cursor: looks only at the neighbourhood of `pos`.
        GraphemeCursor::new(pos, self.text.len(), true).next_boundary(&self.text, 0).ok().flatten().unwrap_or(self.text.len())
    }

    pub fn prev(&self, pos: usize) -> usize {
        GraphemeCursor::new(pos, self.text.len(), true).prev_boundary(&self.text, 0).ok().flatten().unwrap_or(0)
    }

    /// Ctrl+Right: past this word and the blanks after it, stopping at line ends.
    pub fn next_word(&self, pos: usize) -> usize {
        let mut it = self.text[pos..].char_indices().peekable();
        let Some(&(_, c)) = it.peek() else { return pos };
        if class(c) == Class::Eol {
            return self.next(pos);
        }
        let kind = class(c);
        while it.next_if(|&(_, c)| class(c) == kind).is_some() {}
        while it.next_if(|&(_, c)| class(c) == Class::Blank).is_some() {}
        it.peek().map_or(self.text.len(), |&(i, _)| pos + i)
    }

    /// Ctrl+Left: start of the word before `pos`.
    pub fn prev_word(&self, pos: usize) -> usize {
        let mut it = self.text[..pos].char_indices().rev().peekable();
        let mut at = pos;
        while let Some((i, _)) = it.next_if(|&(_, c)| class(c) == Class::Blank) {
            at = i;
        }
        let Some(&(_, c)) = it.peek() else { return at };
        let kind = class(c);
        if kind == Class::Eol {
            return if at == pos { self.prev(pos) } else { at };
        }
        while let Some((i, _)) = it.next_if(|&(_, c)| class(c) == kind) {
            at = i;
        }
        at
    }

    /// The run of same-kind characters around `pos`, for double-click.
    pub fn word_at(&self, pos: usize) -> Range<usize> {
        let line = self.line(self.line_of(pos));
        let pos = pos.min(line.end);
        let (before, after) = (&self.text[line.start..pos], &self.text[pos..line.end]);
        let Some(c) = after.chars().next().or(before.chars().next_back()) else { return pos..pos };
        let kind = class(c);
        let end = after.find(|c| class(c) != kind).map_or(line.end, |i| pos + i);
        let start = before.char_indices().rev().take_while(|&(_, c)| class(c) == kind).last().map_or(pos, |(i, _)| line.start + i);
        start..end
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Class {
    Word,
    Blank,
    Eol,
    Other,
}

fn class(c: char) -> Class {
    match c {
        '\r' | '\n' => Class::Eol,
        c if c.is_alphanumeric() || c == '_' => Class::Word,
        c if c.is_whitespace() => Class::Blank,
        _ => Class::Other,
    }
}

/// Appends the line starts that follow `range.start`, including one at `range.end`
/// when the range ends in a line break.
fn split(text: &str, range: Range<usize>, out: &mut Vec<usize>) {
    let mut start = range.start;
    let bytes = text.as_bytes();
    loop {
        let window = range.end.min(start + MAX_LINE);
        if let Some(i) = bytes[start..window].iter().position(|&b| b == b'\n') {
            start += i + 1;
        } else if range.end - start > MAX_LINE {
            // Cut between whole characters, never inside a \r\n pair.
            let cut = text.floor_char_boundary(window);
            let tail = text.floor_char_boundary(cut - 64);
            let whole = text[tail..cut].grapheme_indices(true).next_back().map_or(cut, |(i, _)| tail + i);
            start = if whole > start { whole } else { cut };
        } else {
            return;
        }
        out.push(start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(b: &Buffer) {
        let fresh = Buffer::new(b.text.clone());
        assert_eq!(b.lines, fresh.lines, "index drifted for {:?}", &b.text[..b.text.len().min(80)]);
    }

    #[test]
    fn index_matches_a_rebuild_after_random_edits() {
        let mut seed = 7u64;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let long = "é\r\nab".repeat(3) + &"x".repeat(MAX_LINE + 50);
        let bits = ["\n", "\r\n", "a", "é", "👩‍🚀", "", "one\ntwo\r\nthree", &long];
        let mut b = Buffer::new("start\r\nmiddle\nend".into());
        let original = b.text.clone();
        for _ in 0..3000 {
            let a = b.text.floor_char_boundary(rnd(b.len() + 1));
            let z = b.text.floor_char_boundary((a + rnd(40)).min(b.len())).max(a);
            b.edit(a..z, bits[rnd(bits.len())], (a, z));
            check(&b);
            if rnd(5) == 0 {
                b.undo();
                check(&b);
            }
        }
        while b.undo().is_some() {}
        assert_eq!(b.text, original);
        check(&b);
        while b.redo().is_some() {}
        check(&b);
    }

    #[test]
    fn lines_hide_their_endings() {
        let b = Buffer::new("a\r\nb\n\nc\r".into());
        let got: Vec<_> = (0..b.line_count()).map(|i| &b.text[b.line(i)]).collect();
        assert_eq!(got, ["a", "b", "", "c\r"]);
        assert_eq!(b.eol(), "\r\n");
        assert_eq!(Buffer::new("a\nb".into()).eol(), "\n");
        assert_eq!(Buffer::new("a\n".into()).line_count(), 2);
    }

    #[test]
    fn typing_undoes_as_one_step_and_dirty_follows_the_saved_state() {
        let mut b = Buffer::new(String::new());
        for (i, c) in ["a", "b", "c"].iter().enumerate() {
            b.edit(i..i, c, (i, i));
        }
        assert!(b.is_dirty());
        b.mark_saved();
        b.edit(3..3, "d", (3, 3));
        assert!(b.is_dirty());
        b.undo();
        assert_eq!((b.text(), b.is_dirty()), ("abc", false));
        b.undo();
        assert_eq!((b.text(), b.is_dirty()), ("", true));
        b.edit(0..0, "z", (0, 0)); // the saved "abc" is gone for good
        b.undo();
        assert!(b.is_dirty());
    }

    #[test]
    fn caret_steps() {
        let b = Buffer::new("ab  cd.\r\ne👩‍🚀".into());
        assert_eq!(b.next(7), 9); // over \r\n in one step
        assert_eq!(b.prev(9), 7);
        assert_eq!(b.next(10), b.len()); // one emoji, one step
        assert_eq!((b.next_word(0), b.next_word(4), b.next_word(7)), (4, 6, 9));
        assert_eq!((b.prev_word(4), b.prev_word(6), b.prev_word(9)), (0, 4, 7));
        assert_eq!((b.word_at(1), b.word_at(7)), (0..2, 6..7));
    }

    #[test]
    fn counts_lines_the_way_people_do() {
        let b = Buffer::new(format!("é1\r\n{}\nend", "x".repeat(10_000)));
        assert!(b.line_count() > 3, "the long line is split for display");
        let at = |s: &str| b.line_and_column(b.text().find(s).unwrap());
        assert_eq!((b.line_and_column(0), at("1"), at("x"), at("end")), ((1, 1), (1, 2), (2, 1), (3, 1)));
        assert_eq!(b.line_and_column(5 + 9_999), (2, 10_000));
    }
}
