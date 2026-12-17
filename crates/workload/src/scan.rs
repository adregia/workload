//! A scanning cursor over a single segment of an exercise line, shared across
//! all exercise-line parsers.
//!
//! # Rules
//!
//! - A number consists of ASCII digits with an optional decimal point and
//!   fractional digits. Both sides of `.` require at least one digit, so `.5`
//!   and `5.` aren't valid numbers. (Our own choice.)
//!   **(pending)** What upstream does with `.5` and `5.`.

use crate::diagnostic::Expected;
use std::fmt;
use std::ops::Range;

/// Numeric constraints expected by a parser when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberExpected {
    /// A whole number without a fractional part.
    WholeNumber,
    /// A number small enough to fit in `u32`.
    SmallerNumber,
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
            .find(|c: char| !c.is_alphanumeric() && c != '.' && c != '_')
            .unwrap_or(rest.len()),
        Some(c) => c.len_utf8(),
    }
}

pub(crate) fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

pub(crate) fn is_whitespace_or_continuation(c: char) -> bool {
    c.is_whitespace() || c == '\\'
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
        self.pos = self.end - self.rest().trim_start().len();
    }

    pub(crate) fn skip_whitespace_and_continuations(&mut self) {
        let start = self.pos;
        let rest = self.rest();
        self.pos = self.end - rest.trim_start_matches(is_whitespace_or_continuation).len();
        if start != self.pos {
            self.last_skipped = start..self.pos;
        }
    }

    pub(crate) fn parenthesized(&mut self) -> Option<&'a str> {
        if !self.rest().starts_with('(') {
            return None;
        }
        let open = self.pos;
        let close = Nesting::new(self.text, open, self.end)
            .skip(1)
            .find(|nested| nested.depth_before == 1 && matches!(nested.byte, b')' | b'}'))
            .filter(|nested| nested.byte == b')')?;
        self.pos = close.at + 1;
        Some(&self.text[open + 1..close.at])
    }

    pub(crate) fn number(&mut self) -> Option<Number<'a>> {
        let rest = self.rest();
        let whole = digits(rest);
        if whole == 0 {
            return None;
        }
        let fraction = rest[whole..].strip_prefix('.').map_or(0, digits);
        let len = whole + if fraction > 0 { 1 + fraction } else { 0 };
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
    fn parenthesized_reads_nothing_unless_the_cursor_is_at_a_parenthesis() {
        let text = "top (set)";
        let mut c = Cursor::new(text, 0, text.len());
        assert_eq!(c.parenthesized(), None);
        assert_eq!(c.pos(), 0);
        c.advance(4);
        assert_eq!(c.parenthesized(), Some("set"));
        assert_eq!(c.pos(), text.len());
    }
}
