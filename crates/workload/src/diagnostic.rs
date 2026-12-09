//! Problems reported while parsing, shared by every parser layer.

use std::fmt;

/// A problem found while parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// The physical line, counted from 1.
    pub line: usize,
    /// The column, counted from 1 in Unicode scalar values.
    pub column: usize,
    /// The offending source text.
    pub found: String,
    /// What the parser expected instead.
    pub expected: Expected,
}

impl Diagnostic {
    /// Reports `found`, which starts at byte `offset` of `source`.
    pub(crate) fn at(source: &str, offset: usize, found: &str, expected: Expected) -> Self {
        let before = &source[..offset];
        let line_start = before.rfind('\n').map_or(0, |at| at + 1);
        Self {
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
            found: found.to_owned(),
            expected,
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: expected {}, found `{}`",
            self.line, self.column, self.expected, self.found
        )
    }
}

/// What the parser expected where it found a problem.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    /// A `~}` closing a script block that was opened but never closed.
    ScriptBlockClose,
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ScriptBlockClose => f.write_str("`~}` to close the script block"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_position_found_and_expected() {
        let diagnostic = Diagnostic::at("Plank\nRow {~", 10, "{~", Expected::ScriptBlockClose);
        assert_eq!(
            diagnostic.to_string(),
            "line 2, column 5: expected `~}` to close the script block, found `{~`"
        );
    }
}
