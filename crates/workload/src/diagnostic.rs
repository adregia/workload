//! Diagnostics emitted while parsing, checking, or resolving a program,
//! shared across all layers.

use std::fmt;

use crate::edit::EditExpected;
use crate::exercise::ExerciseExpected;
use crate::header::HeaderExpected;
use crate::line::LineExpected;
use crate::model::ProgramExpected;
use crate::property::PropertyExpected;
use crate::resolve::ResolveExpected;
use crate::reuse::ReuseExpected;
use crate::scan::NumberExpected;
use crate::sets::SetsExpected;

/// A diagnostic reported while parsing, checking, or resolving a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// The 1-based physical line number.
    pub line: usize,
    /// The 0-based column offset, measured in UTF-16 code units.
    pub column: usize,
    /// The offending source token or text (empty at the end of a line).
    pub found: String,
    /// The syntax element or semantic constraint that wasn't met.
    pub expected: Expected,
    /// The 1-based week number (counted among weeks with a week line) when
    /// the diagnostic applies to a specific week, or `None` when it isn't tied
    /// to one week (such as parse errors, structure errors, unknown exercise
    /// names, and values that are invalid as written).
    pub week: Option<usize>,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let found = if self.found.is_empty() {
            "the end of the line".to_owned()
        } else {
            format!("`{}`", self.found)
        };
        let week = self
            .week
            .map_or(String::new(), |week| format!(", in week {week}"));
        write!(
            f,
            "line {}, column {}{week}: expected {}, found {found}",
            self.line, self.column, self.expected
        )
    }
}

#[derive(Clone)]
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

    pub(crate) fn diagnostic(
        &mut self,
        start: usize,
        end: usize,
        expected: Expected,
    ) -> Diagnostic {
        let (line, column) = self.position(start);
        Diagnostic {
            line,
            column,
            found: self.source[start..end].to_owned(),
            expected,
            week: None,
        }
    }

    pub(crate) fn position(&mut self, offset: usize) -> (usize, usize) {
        if offset < self.offset {
            *self = Self::new(self.source);
        }
        for c in self.source[self.offset..offset].chars() {
            if c == '\n' {
                self.line += 1;
                self.column = 0;
            } else {
                self.column += c.len_utf16();
            }
        }
        self.offset = offset;
        (self.line, self.column)
    }
}

/// The syntax element or constraint expected by a parser, structure check, or
/// resolver when reporting a diagnostic.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    /// Emitted by the line layer.
    Line(LineExpected),
    /// Emitted by the exercise layer for a section or `\` line continuation.
    Exercise(ExerciseExpected),
    /// Emitted by the header parser.
    Header(HeaderExpected),
    /// Emitted by the set list parser.
    Sets(SetsExpected),
    /// Emitted by the reuse parser.
    Reuse(ReuseExpected),
    /// Emitted by the property parser.
    Property(PropertyExpected),
    /// Emitted by any parser for a numeric token.
    Number(NumberExpected),
    /// Emitted by
    /// [`Program::structure_errors`](crate::model::Program::structure_errors)
    /// for structural line-ordering violations.
    Program(ProgramExpected),
    /// Emitted by the resolver.
    Resolve(ResolveExpected),
    /// Emitted by [`edit_structure`](crate::edit_structure).
    Edit(EditExpected),
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Line(expected) => expected.fmt(f),
            Self::Exercise(expected) => expected.fmt(f),
            Self::Header(expected) => expected.fmt(f),
            Self::Sets(expected) => expected.fmt(f),
            Self::Reuse(expected) => expected.fmt(f),
            Self::Property(expected) => expected.fmt(f),
            Self::Number(expected) => expected.fmt(f),
            Self::Program(expected) => expected.fmt(f),
            Self::Resolve(expected) => expected.fmt(f),
            Self::Edit(expected) => expected.fmt(f),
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

impl From<ReuseExpected> for Expected {
    fn from(expected: ReuseExpected) -> Self {
        Self::Reuse(expected)
    }
}

impl From<PropertyExpected> for Expected {
    fn from(expected: PropertyExpected) -> Self {
        Self::Property(expected)
    }
}

impl From<NumberExpected> for Expected {
    fn from(expected: NumberExpected) -> Self {
        Self::Number(expected)
    }
}

impl From<ProgramExpected> for Expected {
    fn from(expected: ProgramExpected) -> Self {
        Self::Program(expected)
    }
}

impl From<ResolveExpected> for Expected {
    fn from(expected: ResolveExpected) -> Self {
        Self::Resolve(expected)
    }
}

impl From<EditExpected> for Expected {
    fn from(expected: EditExpected) -> Self {
        Self::Edit(expected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diagnostic_before_the_previous_one_is_still_located() {
        let mut locator = Locator::new("Plank\nRow {~\nDip }");
        let expected = Expected::Line(LineExpected::ScriptBlockClose);
        let positions = [17, 10, 0, 10].map(|start| {
            let diagnostic = locator.diagnostic(start, start + 1, expected);
            (diagnostic.line, diagnostic.column, diagnostic.found)
        });
        let expected_positions = [(3, 4, "}"), (2, 4, "{"), (1, 0, "P"), (2, 4, "{")];
        assert_eq!(
            positions,
            expected_positions.map(|(l, c, f)| (l, c, f.to_owned()))
        );
    }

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
    fn display_names_the_week_of_a_problem_in_one_week() {
        let diagnostic = Diagnostic {
            line: 5,
            column: 8,
            found: "...Sled Drag".to_owned(),
            expected: Expected::Resolve(ResolveExpected::ReuseTarget),
            week: Some(3),
        };
        assert_eq!(
            diagnostic.to_string(),
            "line 5, column 8, in week 3: expected an exercise line that the reuse names, found `...Sled Drag`"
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
            Expected::Line(LineExpected::FrontMatterClose),
            Expected::Line(LineExpected::NoFrontMatter),
            Expected::Exercise(ExerciseExpected::SectionBeforeContinuation),
            Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation),
            Expected::Exercise(ExerciseExpected::ContinuationOutsideBrackets),
            Expected::Exercise(ExerciseExpected::SectionAfterContinuation),
            Expected::Exercise(ExerciseExpected::SectionEnd),
            Expected::Header(HeaderExpected::ExerciseName),
            Expected::Header(HeaderExpected::NameText),
            Expected::Header(HeaderExpected::Position),
            Expected::Header(HeaderExpected::PositionEnd),
            Expected::Header(HeaderExpected::HeaderEnd),
            Expected::Sets(SetsExpected::SetItem),
            Expected::Sets(SetsExpected::CountOrUnit),
            Expected::Sets(SetsExpected::CountAndReps),
            Expected::Sets(SetsExpected::RpeValue),
            Expected::Sets(SetsExpected::AskLoad),
            Expected::Sets(SetsExpected::SetLabelText),
            Expected::Sets(SetsExpected::SetLabelEnd),
            Expected::Sets(SetsExpected::RestAfterCountUp),
            Expected::Sets(SetsExpected::TimerRest),
            Expected::Sets(SetsExpected::WarmupItem),
            Expected::Sets(SetsExpected::WarmupOnce),
            Expected::Sets(SetsExpected::SectionWideValue),
            Expected::Sets(SetsExpected::Unit),
            Expected::Reuse(ReuseExpected::Start),
            Expected::Reuse(ReuseExpected::ExerciseName),
            Expected::Reuse(ReuseExpected::NameText),
            Expected::Reuse(ReuseExpected::Day),
            Expected::Reuse(ReuseExpected::DayAfterWeek),
            Expected::Reuse(ReuseExpected::DayEnd),
            Expected::Property(PropertyExpected::Progression),
            Expected::Property(PropertyExpected::CustomCall),
            Expected::Property(PropertyExpected::UsedNone),
            Expected::Property(PropertyExpected::Tags),
            Expected::Property(PropertyExpected::ArgumentValue),
            Expected::Property(PropertyExpected::ArgumentEnd),
            Expected::Property(PropertyExpected::ArgumentCount),
            Expected::Property(PropertyExpected::Increment),
            Expected::Property(PropertyExpected::VariableName),
            Expected::Property(PropertyExpected::VariableSeparator),
            Expected::Property(PropertyExpected::VariableValue),
            Expected::Property(PropertyExpected::Script),
            Expected::Property(PropertyExpected::NoStateVariables),
            Expected::Property(PropertyExpected::ScriptReuseEnd),
            Expected::Property(PropertyExpected::SupersetName),
            Expected::Property(PropertyExpected::KeyColon),
            Expected::Property(PropertyExpected::KnownKey),
            Expected::Property(PropertyExpected::Value),
            Expected::Number(NumberExpected::WholeNumber),
            Expected::Number(NumberExpected::SmallerNumber),
            Expected::Program(ProgramExpected::DayLine),
            Expected::Program(ProgramExpected::WeekLine),
            Expected::Resolve(ResolveExpected::KnownExercise),
            Expected::Resolve(ResolveExpected::ExerciseOncePerDay),
            Expected::Resolve(ResolveExpected::ReuseTarget),
            Expected::Resolve(ResolveExpected::WeekInProgram),
            Expected::Resolve(ResolveExpected::DayInWeek),
            Expected::Resolve(ResolveExpected::TargetOnOneDay),
            Expected::Resolve(ResolveExpected::TargetOtherThanSelf),
            Expected::Resolve(ResolveExpected::TargetWithoutReuse),
            Expected::Resolve(ResolveExpected::TargetWithOwnProgression),
            Expected::Resolve(ResolveExpected::OneProgressionPerExercise),
            Expected::Resolve(ResolveExpected::OneUpdatePerExercise),
            Expected::Resolve(ResolveExpected::TargetWithScript),
            Expected::Resolve(ResolveExpected::TargetWithOwnScript),
            Expected::Resolve(ResolveExpected::DescriptionWithoutReuse),
            Expected::Resolve(ResolveExpected::ShorterSetLabel),
            Expected::Resolve(ResolveExpected::FewerSets),
            Expected::Edit(EditExpected::ProgramWithoutErrors),
            Expected::Edit(EditExpected::WeekInProgram),
            Expected::Edit(EditExpected::DayInWeek),
            Expected::Edit(EditExpected::PositionInRange),
            Expected::Edit(EditExpected::HeadingName),
            Expected::Edit(EditExpected::ReuseTargetKept),
            Expected::Edit(EditExpected::RepeatKept),
            Expected::Edit(EditExpected::WeeksInOneRange),
            Expected::Edit(EditExpected::SameMeaning),
        ];
        let mut messages: Vec<_> = all.iter().map(Expected::to_string).collect();
        messages.sort();
        messages.dedup();
        assert_eq!(messages.len(), all.len());
        assert!(messages.iter().all(|message| !message.is_empty()));
    }
}
