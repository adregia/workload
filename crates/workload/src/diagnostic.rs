//! Problems reported while parsing, shared by every parser layer.

use std::fmt;

use crate::exercise::ExerciseExpected;
use crate::header::HeaderExpected;
use crate::line::LineExpected;
use crate::scan::NumberExpected;
use crate::sets::SetsExpected;

/// A problem found while parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// The physical line, counted from 1.
    pub line: usize,
    /// The column, counted from 0 in UTF-16 code units.
    pub column: usize,
    /// The offending source text. Empty at the end of a line.
    pub found: String,
    /// What the parser expected instead.
    pub expected: Expected,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let found = if self.found.is_empty() {
            "the end of the line".to_owned()
        } else {
            format!("`{}`", self.found)
        };
        write!(
            f,
            "line {}, column {}: expected {}, found {found}",
            self.line, self.column, self.expected
        )
    }
}

/// Turns byte offsets in a source into diagnostics, reading the source once
/// from start to end. Offsets must not decrease from one call to the next.
pub(crate) struct Locator<'a> {
    source: &'a str,
    offset: usize,
    line: usize,
    column: usize,
}

impl<'a> Locator<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        Self {
            source,
            offset: 0,
            line: 1,
            column: 0,
        }
    }

    /// Reports `source[start..end]`.
    pub(crate) fn diagnostic(
        &mut self,
        start: usize,
        end: usize,
        expected: Expected,
    ) -> Diagnostic {
        for c in self.source[self.offset..start].chars() {
            if c == '\n' {
                self.line += 1;
                self.column = 0;
            } else {
                self.column += c.len_utf16();
            }
        }
        self.offset = start;
        Diagnostic {
            line: self.line,
            column: self.column,
            found: self.source[start..end].to_owned(),
            expected,
        }
    }
}

/// What a parser expected where it found a problem.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    /// From the line layer.
    Line(LineExpected),
    /// From the exercise layer, about a `\` line continuation.
    Exercise(ExerciseExpected),
    /// From the header parser.
    Header(HeaderExpected),
    /// From the set list parser.
    Sets(SetsExpected),
    /// About a number, from the header or the set list parser.
    Number(NumberExpected),
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Line(expected) => expected.fmt(f),
            Self::Exercise(expected) => expected.fmt(f),
            Self::Header(expected) => expected.fmt(f),
            Self::Sets(expected) => expected.fmt(f),
            Self::Number(expected) => expected.fmt(f),
        }
    }
}

impl From<LineExpected> for Expected {
    fn from(expected: LineExpected) -> Self {
        Self::Line(expected)
    }
}

impl From<ExerciseExpected> for Expected {
    fn from(expected: ExerciseExpected) -> Self {
        Self::Exercise(expected)
    }
}

impl From<HeaderExpected> for Expected {
    fn from(expected: HeaderExpected) -> Self {
        Self::Header(expected)
    }
}

impl From<SetsExpected> for Expected {
    fn from(expected: SetsExpected) -> Self {
        Self::Sets(expected)
    }
}

impl From<NumberExpected> for Expected {
    fn from(expected: NumberExpected) -> Self {
        Self::Number(expected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_position_found_and_expected() {
        let diagnostic = Locator::new("Plank\nRow {~").diagnostic(
            10,
            12,
            Expected::Line(LineExpected::ScriptBlockClose),
        );
        assert_eq!(
            diagnostic.to_string(),
            "line 2, column 4: expected `~}` to close the script block, found `{~`"
        );
    }

    #[test]
    fn display_names_the_end_of_the_line_when_nothing_was_found() {
        let diagnostic =
            Locator::new("Row |").diagnostic(5, 5, Expected::Header(HeaderExpected::ExerciseName));
        assert_eq!(
            diagnostic.to_string(),
            "line 1, column 5: expected an exercise name, found the end of the line"
        );
    }

    #[test]
    fn locator_counts_on_from_its_last_position() {
        let mut locator = Locator::new("Row\nRé {~ x {~");
        assert_eq!(
            locator
                .diagnostic(4, 5, Expected::Sets(SetsExpected::SetItem))
                .column,
            0
        );
        let later = locator.diagnostic(13, 15, Expected::Line(LineExpected::ScriptBlockClose));
        assert_eq!((later.line, later.column), (2, 8));
        assert_eq!(later.found, "{~");
    }

    #[test]
    fn every_expectation_has_its_own_message() {
        let all = [
            Expected::Line(LineExpected::ScriptBlockClose),
            Expected::Exercise(ExerciseExpected::SectionBeforeContinuation),
            Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation),
            Expected::Exercise(ExerciseExpected::ContinuationOutsideBrackets),
            Expected::Exercise(ExerciseExpected::SectionAfterContinuation),
            Expected::Header(HeaderExpected::Label),
            Expected::Header(HeaderExpected::ExerciseName),
            Expected::Header(HeaderExpected::Equipment),
            Expected::Header(HeaderExpected::NameText),
            Expected::Header(HeaderExpected::Position),
            Expected::Header(HeaderExpected::LastWeek),
            Expected::Header(HeaderExpected::PositionEnd),
            Expected::Header(HeaderExpected::HeaderEnd),
            Expected::Sets(SetsExpected::SetItem),
            Expected::Sets(SetsExpected::CountOrUnit),
            Expected::Sets(SetsExpected::CountAndReps),
            Expected::Sets(SetsExpected::NextSetGroup),
            Expected::Sets(SetsExpected::RpeValue),
            Expected::Sets(SetsExpected::AskWeight),
            Expected::Sets(SetsExpected::SetLabelEnd),
            Expected::Sets(SetsExpected::RestAfterCountUp),
            Expected::Sets(SetsExpected::TimerRest),
            Expected::Sets(SetsExpected::Seconds),
            Expected::Number(NumberExpected::WholeNumber),
            Expected::Number(NumberExpected::SmallerNumber),
        ];
        let mut messages: Vec<_> = all.iter().map(Expected::to_string).collect();
        messages.sort();
        messages.dedup();
        assert_eq!(messages.len(), all.len());
        assert!(messages.iter().all(|message| !message.is_empty()));
    }
}
