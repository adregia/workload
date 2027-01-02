//! A scanning cursor over a single segment of an exercise line, shared across
//! all exercise-line parsers.
//!
//! # Rules
//!
//! - **(observed)** Only a space and a tab separate the parts of a line. Any
//!   other character that Unicode classifies as whitespace (a no-break space,
//!   a vertical tab, and so on) is ordinary text. A line break inside a
//!   logical line also separates parts, as does a carriage return.
//!   (Our own choice for a carriage return not followed by a line feed.
//!   **(pending)** Open question 83.)
//! - **(observed)** A name is trimmed more broadly: every character that
//!   JavaScript's `trim` removes is dropped from both ends, which is Unicode
//!   whitespace excluding U+0085 and including U+FEFF. This applies to
//!   labels, exercise names, equipment names, heading names, and description
//!   text. (Our own choice beyond the
//!   characters observed: U+00A0, U+000B, U+FEFF, and U+0085.)
//! - **(observed)** A number consists of ASCII digits with an optional decimal
//!   point and fractional digits. The digits before the `.` may be left out,
//!   so `.5` is a number. The digits after it may not, so in `5.` the number
//!   is `5` and the `.` is left for the caller.

use crate::diagnostic::Expected;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Range;

#[derive(Debug, Clone, Default)]
pub(crate) struct Uncompared<T>(pub(crate) T);

impl<T> PartialEq for Uncompared<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl<T> Eq for Uncompared<T> {}

impl<T> Hash for Uncompared<T> {
    fn hash<H: Hasher>(&self, _: &mut H) {}
}

/// Numeric constraints expected by a parser when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberExpected {
    /// A whole number without a fractional part.
    WholeNumber,
    /// A number small enough to fit in `u32`.
    SmallerNumber,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `number.whole-number`.
    NumberExpected {
        WholeNumber => "number.whole-number",
        SmallerNumber => "number.smaller-number",
    }
}

impl fmt::Display for NumberExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WholeNumber => "a whole number",
            Self::SmallerNumber => "a number no greater than 4294967295",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) expected: Expected,
}

impl SyntaxError {
    pub(crate) fn at(text: &str, start: usize, expected: impl Into<Expected>) -> Self {
        Self {
            start,
            end: start + token_len(&text[start..]),
            expected: expected.into(),
        }
    }
}

fn token_len(rest: &str) -> usize {
    match rest.chars().next() {
        None => 0,
        Some(c) if c.is_alphanumeric() || c == '_' => rest
            .find(|inside: char| !inside.is_alphanumeric() && inside != '.' && inside != '_')
            .unwrap_or(rest.len()),
        Some(c) => c.len_utf8(),
    }
}

pub(crate) fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// The characters that each form a token of their own wherever they appear.
/// Where text isn't allowed, the error is at the text when it starts with one
/// of these, and immediately after the preceding construct otherwise.
pub(crate) const STANDALONE: [char; 8] = ['!', '(', ')', '[', ']', '{', '|', '}'];

/// Whether `c` separates the parts of a line.
pub(crate) fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// Whether a character may be part of a word: an ASCII letter, a digit, or
/// `_`.
pub(crate) fn is_word_character(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub(crate) fn is_space_or_continuation(c: char) -> bool {
    is_space(c) || c == '\\'
}

/// Whether `c` is dropped from the ends of a name.
pub(crate) fn is_padding(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

/// The two ways of trimming text: of what separates the parts of a line, and
/// of what a name is padded with.
pub(crate) trait Trimmed {
    /// The text without the spaces at its start.
    fn after_spaces(&self) -> &str;
    /// The text without the spaces at its end.
    fn before_spaces(&self) -> &str;
    /// The text without the spaces at either end.
    fn between_spaces(&self) -> &str;
    /// The text without the padding at its end.
    fn before_padding(&self) -> &str;
    /// The text without the padding at either end.
    fn unpadded(&self) -> &str;
}

impl Trimmed for str {
    fn after_spaces(&self) -> &str {
        self.trim_start_matches(is_space)
    }

    fn before_spaces(&self) -> &str {
        self.trim_end_matches(is_space)
    }

    fn between_spaces(&self) -> &str {
        self.trim_matches(is_space)
    }

    fn before_padding(&self) -> &str {
        self.trim_end_matches(is_padding)
    }

    fn unpadded(&self) -> &str {
        self.trim_matches(is_padding)
    }
}

pub(crate) struct Cursor<'a> {
    text: &'a str,
    pos: usize,
    end: usize,
    last_skipped: Range<usize>,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(text: &'a str, start: usize, end: usize) -> Self {
        Self {
            text,
            pos: start,
            end,
            last_skipped: start..start,
        }
    }

    pub(crate) fn text(&self) -> &'a str {
        self.text
    }

    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    pub(crate) fn rest(&self) -> &'a str {
        &self.text[self.pos..self.end]
    }

    pub(crate) fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    pub(crate) fn advance(&mut self, len: usize) {
        self.pos += len;
    }

    pub(crate) fn eat(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            self.pos += token.len();
        }
        found
    }

    pub(crate) fn skip_space(&mut self) {
        self.pos = self.end - self.rest().after_spaces().len();
    }

    pub(crate) fn skip_whitespace_and_continuations(&mut self) {
        let start = self.pos;
        let rest = self.rest();
        self.pos = self.end - rest.trim_start_matches(is_space_or_continuation).len();
        if start != self.pos {
            self.last_skipped = start..self.pos;
        }
    }

    pub(crate) fn number(&mut self) -> Option<Number<'a>> {
        let rest = self.rest();
        let whole = digits(rest);
        let fraction = rest[whole..].strip_prefix('.').map_or(0, digits);
        let len = whole + if fraction > 0 { 1 + fraction } else { 0 };
        if whole + fraction == 0 {
            return None;
        }
        let number = Number {
            text: self.text,
            start: self.pos,
            end: self.pos + len,
        };
        self.pos += len;
        Some(number)
    }

    pub(crate) fn whole(&mut self, missing: impl Into<Expected>) -> Result<u32, SyntaxError> {
        match self.number() {
            Some(number) => number.whole(),
            None => Err(self.error(missing)),
        }
    }

    pub(crate) fn error(&self, expected: impl Into<Expected>) -> SyntaxError {
        match self.continuation_skipped_at_segment_end() {
            Some(start) => SyntaxError {
                start,
                end: start,
                expected: expected.into(),
            },
            None => self.error_at(self.pos, expected),
        }
    }

    fn continuation_skipped_at_segment_end(&self) -> Option<usize> {
        let at_end = self.rest().is_empty() && self.last_skipped.end == self.pos;
        let skipped = &self.text[self.last_skipped.clone()];
        let backslash = at_end.then(|| skipped.find('\\')).flatten();
        backslash.map(|at| self.last_skipped.start + at)
    }

    pub(crate) fn error_at(&self, start: usize, expected: impl Into<Expected>) -> SyntaxError {
        SyntaxError::at(self.text, start, expected)
    }

    pub(crate) fn read_since(&self, start: usize) -> Range<usize> {
        let read = self.text[start..self.pos].trim_end_matches(is_space_or_continuation);
        start..start + read.len()
    }
}

pub(crate) struct Nesting<'a> {
    text: &'a str,
    pos: usize,
    end: usize,
    depth: usize,
}

impl<'a> Nesting<'a> {
    pub(crate) fn new(text: &'a str, start: usize, end: usize) -> Self {
        Self {
            text,
            pos: start,
            end,
            depth: 0,
        }
    }
}

pub(crate) struct Nested {
    pub(crate) at: usize,
    pub(crate) byte: u8,
    pub(crate) depth_before: usize,
}

impl Iterator for Nesting<'_> {
    type Item = Nested;

    fn next(&mut self) -> Option<Self::Item> {
        let bytes = &self.text.as_bytes()[..self.end];
        while bytes[self.pos..].starts_with(b"{~") {
            self.pos =
                script_block_end(self.text, self.pos + 2).map_or(self.end, |end| end.min(self.end));
        }
        let at = self.pos;
        let byte = *bytes.get(at)?;
        let depth_before = self.depth;
        match byte {
            b'(' | b'{' => self.depth += 1,
            b')' | b'}' => self.depth = depth_before.saturating_sub(1),
            _ => {}
        }
        self.pos += 1;
        Some(Nested {
            at,
            byte,
            depth_before,
        })
    }
}

pub(crate) fn script_block_end(text: &str, body: usize) -> Option<usize> {
    text[body..].find("~}").map(|at| body + at + 2)
}

fn digits(text: &str) -> usize {
    text.find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len())
}

pub(crate) struct Number<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

impl<'a> Number<'a> {
    pub(crate) fn as_str(&self) -> &'a str {
        &self.text[self.start..self.end]
    }

    pub(crate) fn start(&self) -> usize {
        self.start
    }

    pub(crate) fn end(&self) -> usize {
        self.end
    }

    pub(crate) fn whole(&self) -> Result<u32, SyntaxError> {
        let expected = if self.as_str().contains('.') {
            NumberExpected::WholeNumber
        } else {
            match self.as_str().parse() {
                Ok(value) => return Ok(value),
                Err(_) => NumberExpected::SmallerNumber,
            }
        };
        Err(SyntaxError {
            start: self.start,
            end: self.end,
            expected: expected.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_may_start_with_a_point_and_may_not_end_with_one() {
        let read = |text: &'static str| {
            let mut c = Cursor::new(text, 0, text.len());
            c.number().map(|number| number.as_str())
        };
        assert_eq!(read(".5kg"), Some(".5"));
        assert_eq!(read("5.kg"), Some("5"));
        assert_eq!(read("2.25"), Some("2.25"));
        assert_eq!(read(".kg"), None);
        assert_eq!(read("kg"), None);
    }

    #[test]
    fn an_uncompared_value_takes_no_part_in_comparing_or_hashing() {
        use std::collections::hash_map::DefaultHasher;
        let hash = |spans: &Uncompared<Range<usize>>| {
            let mut hasher = DefaultHasher::new();
            spans.hash(&mut hasher);
            hasher.finish()
        };
        let (here, there) = (Uncompared(0..3), Uncompared(5..9));
        assert_eq!(here, there);
        assert_eq!(hash(&here), hash(&there));
    }

    #[test]
    fn the_text_read_leaves_out_the_spaces_and_continuations_after_it() {
        let text = "5lb \\\n x";
        let mut c = Cursor::new(text, 0, text.len());
        c.advance(3);
        c.skip_whitespace_and_continuations();
        assert_eq!(c.read_since(0), 0..3);
    }
}
