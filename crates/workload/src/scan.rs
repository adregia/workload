//! A cursor over one segment of an exercise line. Shared by every parser of
//! an exercise line.
//!
//! # Rules
//!
//! - A number is digits, with an optional `.` and more digits. A `.` needs
//!   a digit on both sides, so `.5` and `5.` are not numbers. (Our own
//!   choice.)
//!   **(pending)** What upstream does with `.5` and `5.`.

use crate::diagnostic::Expected;
use std::fmt;
use std::ops::Range;

/// What a number has to be where a parser reads it.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberExpected {
    /// A whole number, with no fraction.
    WholeNumber,
    /// A number small enough to store.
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

/// A problem in an exercise line, as byte offsets into the logical line's
/// text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) expected: Expected,
}

impl SyntaxError {
    /// Reports the token that starts at `start`: a run of letters, digits,
    /// `_` and `.`, or else one character. At the end of `text` it is
    /// empty.
    pub(crate) fn at(text: &str, start: usize, expected: impl Into<Expected>) -> Self {
        let rest = &text[start..];
        let len = match rest.chars().next() {
            None => 0,
            Some(c) if c.is_alphanumeric() || c == '_' => rest
                .find(|c: char| !c.is_alphanumeric() && c != '.' && c != '_')
                .unwrap_or(rest.len()),
            Some(c) => c.len_utf8(),
        };
        Self {
            start,
            end: start + len,
            expected: expected.into(),
        }
    }
}

/// Reads one segment, `start..end` of a logical line's `text`.
pub(crate) struct Cursor<'a> {
    text: &'a str,
    pos: usize,
    end: usize,
    /// What the last `skip_trivia` that moved the cursor skipped.
    trivia: Range<usize>,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(text: &'a str, start: usize, end: usize) -> Self {
        Self {
            text,
            pos: start,
            end,
            trivia: start..start,
        }
    }

    /// The whole logical line.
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

    /// Skips whitespace.
    pub(crate) fn skip_space(&mut self) {
        self.pos = self.end - self.rest().trim_start().len();
    }

    /// Skips whitespace and `\`. A `\` that reaches a parser is a valid
    /// line continuation, because the exercise layer reports any other.
    pub(crate) fn skip_trivia(&mut self) {
        let start = self.pos;
        self.pos = self.end
            - self
                .rest()
                .trim_start_matches(|c: char| c.is_whitespace() || c == '\\')
                .len();
        if start != self.pos {
            self.trivia = start..self.pos;
        }
    }

    /// Reads a `(` at the cursor through the `)` that matches it, by the
    /// rule of [`Nesting`], and returns the text between them. Returns
    /// `None`, without moving, if the `(` is closed by a `}` or not at all.
    pub(crate) fn parenthesized(&mut self) -> Option<&'a str> {
        let open = self.pos;
        let (close, _, _) = Nesting::new(self.text, open, self.end)
            .skip(1)
            .find(|&(_, byte, depth)| depth == 1 && matches!(byte, b')' | b'}'))
            .filter(|&(_, byte, _)| byte == b')')?;
        self.pos = close + 1;
        Some(&self.text[open + 1..close])
    }

    /// Reads digits with an optional `.` and fraction digits.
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

    /// Reads a whole number, reporting `missing` if there is no number.
    pub(crate) fn whole(&mut self, missing: impl Into<Expected>) -> Result<u32, SyntaxError> {
        match self.number() {
            Some(number) => number.whole(),
            None => Err(self.error(missing)),
        }
    }

    /// Reports the token at the cursor. At the end of the segment, after a
    /// line continuation, it reports the end of the line at the `\`
    /// instead, so that the error stays on the line that is missing
    /// something.
    pub(crate) fn error(&self, expected: impl Into<Expected>) -> SyntaxError {
        let continued = (self.rest().is_empty() && self.trivia.end == self.pos)
            .then(|| self.text[self.trivia.clone()].find('\\'))
            .flatten();
        match continued {
            Some(at) => {
                let start = self.trivia.start + at;
                SyntaxError {
                    start,
                    end: start,
                    expected: expected.into(),
                }
            }
            None => self.error_at(self.pos, expected),
        }
    }

    pub(crate) fn error_at(&self, start: usize, expected: impl Into<Expected>) -> SyntaxError {
        SyntaxError::at(self.text, start, expected)
    }
}

/// Walks the bytes of `text[start..end]` that are outside script blocks,
/// giving each one's offset, the byte, and the nesting depth before it. `(`
/// and `{` share one depth, and a `)` or `}` at depth 0 is ignored. An
/// unclosed script block ends the walk. The splitter, the section
/// classifier and the set label parser all nest by this one rule.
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

impl Iterator for Nesting<'_> {
    type Item = (usize, u8, usize);

    fn next(&mut self) -> Option<Self::Item> {
        let bytes = &self.text.as_bytes()[..self.end];
        while bytes[self.pos..].starts_with(b"{~") {
            self.pos =
                script_block_end(self.text, self.pos + 2).map_or(self.end, |end| end.min(self.end));
        }
        let at = self.pos;
        let byte = *bytes.get(at)?;
        let depth = self.depth;
        match byte {
            b'(' | b'{' => self.depth += 1,
            b')' | b'}' => self.depth = depth.saturating_sub(1),
            _ => {}
        }
        self.pos += 1;
        Some((at, byte, depth))
    }
}

/// Returns the offset just after the first `~}` at or after `body`, the
/// start of a script block's body, or `None` if the block is never closed.
pub(crate) fn script_block_end(text: &str, body: usize) -> Option<usize> {
    text[body..].find("~}").map(|at| body + at + 2)
}

fn digits(text: &str) -> usize {
    text.find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len())
}

/// A number as written, before it is checked.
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
