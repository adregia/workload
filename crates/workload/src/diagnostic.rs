//! Diagnostics emitted while parsing, checking, or resolving a program,
//! shared across all layers.
//!
//! # Rules
//!
//! - Every expectation, including those of write-back, has a code of its own in
//!   the form `<group>.<variant>`. Renaming or removing a code, or changing
//!   what it covers, is a breaking change under section 1.4 of `docs/spec.md`,
//!   while the words that describe the expectation may change in any version.
//!   (Our own choice.)
//! - A message says what was found: the text, or the end of the line when
//!   there's none. An unknown exercise name or unknown equipment with no text
//!   is an empty name instead, because it can be anywhere in its line. (Our
//!   own choice.)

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

/// Gives an expectation enum its `code` method from one row for each variant.
/// The tests get a list of every variant from the same rows. The `match` must
/// cover the enum, so a variant can't be left out of that list.
macro_rules! codes {
    ($(#[$doc:meta])* $name:ident { $($variant:ident => $code:literal,)+ }) => {
        impl $name {
            $(#[$doc])*
            pub fn code(self) -> &'static str {
                match self {
                    $(Self::$variant => $code,)+
                }
            }

            #[cfg(test)]
            pub(crate) const ALL: &'static [Self] = &[$(Self::$variant,)+];
        }
    };
}

pub(crate) use codes;

/// A diagnostic reported while parsing, checking, or resolving a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// The 1-based physical line number.
    pub line: usize,
    /// The 0-based column offset, measured in UTF-16 code units.
    pub column: usize,
    /// The offending source token or text (empty at the end of a line). For an
    /// unknown exercise name or unknown equipment, it's that name alone, which
    /// may come later in the line than `column` or be empty.
    pub found: String,
    /// The syntax element or semantic constraint that wasn't met.
    pub expected: Expected,
    /// The 1-based week number (counted among weeks with a week line) when
    /// the diagnostic applies to a specific week, or `None` when it isn't tied
    /// to one week (such as parse errors, structure errors, unknown exercise
    /// names, unknown equipment, and values that are invalid as written).
    pub week: Option<usize>,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let found = match (self.found.as_str(), self.expected) {
            (
                "",
                Expected::Resolve(ResolveExpected::KnownExercise | ResolveExpected::KnownEquipment),
            ) => "an empty name".to_owned(),
            ("", _) => "the end of the line".to_owned(),
            (found, _) => format!("`{found}`"),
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

impl Expected {
    /// The stable code of this expectation, in the form `<group>.<variant>`
    /// (such as `resolve.known-exercise`).
    ///
    /// Match the code to act on one kind of error, and show the words of
    /// [`Display`](fmt::Display) to the user. Renaming or removing a code, or
    /// changing what it covers, is a breaking change, while the words may
    /// change in any version. `docs/diagnostic-codes.md` lists every code.
    pub fn code(self) -> &'static str {
        match self {
            Self::Line(expected) => expected.code(),
            Self::Exercise(expected) => expected.code(),
            Self::Header(expected) => expected.code(),
            Self::Sets(expected) => expected.code(),
            Self::Reuse(expected) => expected.code(),
            Self::Property(expected) => expected.code(),
            Self::Number(expected) => expected.code(),
            Self::Program(expected) => expected.code(),
            Self::Resolve(expected) => expected.code(),
            Self::Edit(expected) => expected.code(),
        }
    }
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
    use std::collections::HashSet;
    use std::fmt::Display;
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::evaluate::EvaluateExpected;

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
    fn display_names_an_empty_name_when_an_unknown_name_has_no_text() {
        for (expected, words) in [
            (ResolveExpected::KnownExercise, "an exercise"),
            (ResolveExpected::KnownEquipment, "equipment"),
        ] {
            let diagnostic = Locator::new("Row").diagnostic(0, 0, expected.into());
            assert_eq!(
                diagnostic.to_string(),
                format!(
                    "line 1, column 0: expected {words} from the exercise list, found an empty name"
                )
            );
        }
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

    // These codes are a public promise, so a change to one must fail here.
    const PROGRAM_CODES: &[(Expected, &str)] = &[
        (
            Expected::Line(LineExpected::ScriptBlockClose),
            "line.script-block-close",
        ),
        (
            Expected::Line(LineExpected::FrontMatterClose),
            "line.front-matter-close",
        ),
        (
            Expected::Line(LineExpected::NoFrontMatter),
            "line.no-front-matter",
        ),
        (
            Expected::Exercise(ExerciseExpected::SectionBeforeContinuation),
            "exercise.section-before-continuation",
        ),
        (
            Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation),
            "exercise.line-break-after-continuation",
        ),
        (
            Expected::Exercise(ExerciseExpected::ContinuationOutsideBrackets),
            "exercise.continuation-outside-brackets",
        ),
        (
            Expected::Exercise(ExerciseExpected::SectionAfterContinuation),
            "exercise.section-after-continuation",
        ),
        (
            Expected::Exercise(ExerciseExpected::SectionEnd),
            "exercise.section-end",
        ),
        (
            Expected::Header(HeaderExpected::ExerciseName),
            "header.exercise-name",
        ),
        (
            Expected::Header(HeaderExpected::NameText),
            "header.name-text",
        ),
        (
            Expected::Header(HeaderExpected::Position),
            "header.position",
        ),
        (
            Expected::Header(HeaderExpected::PositionEnd),
            "header.position-end",
        ),
        (
            Expected::Header(HeaderExpected::HeaderEnd),
            "header.header-end",
        ),
        (Expected::Sets(SetsExpected::SetItem), "sets.set-item"),
        (
            Expected::Sets(SetsExpected::CountOrUnit),
            "sets.count-or-unit",
        ),
        (
            Expected::Sets(SetsExpected::CountAndReps),
            "sets.count-and-reps",
        ),
        (Expected::Sets(SetsExpected::RpeValue), "sets.rpe-value"),
        (Expected::Sets(SetsExpected::AskLoad), "sets.ask-load"),
        (
            Expected::Sets(SetsExpected::SetLabelText),
            "sets.set-label-text",
        ),
        (
            Expected::Sets(SetsExpected::SetLabelEnd),
            "sets.set-label-end",
        ),
        (
            Expected::Sets(SetsExpected::RestAfterCountUp),
            "sets.rest-after-count-up",
        ),
        (Expected::Sets(SetsExpected::TimerRest), "sets.timer-rest"),
        (Expected::Sets(SetsExpected::WarmupItem), "sets.warmup-item"),
        (Expected::Sets(SetsExpected::WarmupOnce), "sets.warmup-once"),
        (
            Expected::Sets(SetsExpected::SectionWideValue),
            "sets.section-wide-value",
        ),
        (Expected::Sets(SetsExpected::Unit), "sets.unit"),
        (Expected::Reuse(ReuseExpected::Start), "reuse.start"),
        (
            Expected::Reuse(ReuseExpected::ExerciseName),
            "reuse.exercise-name",
        ),
        (Expected::Reuse(ReuseExpected::NameText), "reuse.name-text"),
        (Expected::Reuse(ReuseExpected::Day), "reuse.day"),
        (
            Expected::Reuse(ReuseExpected::DayAfterWeek),
            "reuse.day-after-week",
        ),
        (Expected::Reuse(ReuseExpected::DayEnd), "reuse.day-end"),
        (
            Expected::Property(PropertyExpected::Progression),
            "property.progression",
        ),
        (
            Expected::Property(PropertyExpected::CustomCall),
            "property.custom-call",
        ),
        (
            Expected::Property(PropertyExpected::UsedNone),
            "property.used-none",
        ),
        (Expected::Property(PropertyExpected::Tags), "property.tags"),
        (
            Expected::Property(PropertyExpected::ArgumentValue),
            "property.argument-value",
        ),
        (
            Expected::Property(PropertyExpected::ArgumentEnd),
            "property.argument-end",
        ),
        (
            Expected::Property(PropertyExpected::ArgumentCount),
            "property.argument-count",
        ),
        (
            Expected::Property(PropertyExpected::Increment),
            "property.increment",
        ),
        (
            Expected::Property(PropertyExpected::VariableName),
            "property.variable-name",
        ),
        (
            Expected::Property(PropertyExpected::VariableSeparator),
            "property.variable-separator",
        ),
        (
            Expected::Property(PropertyExpected::VariableValue),
            "property.variable-value",
        ),
        (
            Expected::Property(PropertyExpected::Script),
            "property.script",
        ),
        (
            Expected::Property(PropertyExpected::NoStateVariables),
            "property.no-state-variables",
        ),
        (
            Expected::Property(PropertyExpected::ScriptReuseEnd),
            "property.script-reuse-end",
        ),
        (
            Expected::Property(PropertyExpected::SupersetName),
            "property.superset-name",
        ),
        (
            Expected::Property(PropertyExpected::KeyColon),
            "property.key-colon",
        ),
        (
            Expected::Property(PropertyExpected::KnownKey),
            "property.known-key",
        ),
        (
            Expected::Property(PropertyExpected::Value),
            "property.value",
        ),
        (
            Expected::Number(NumberExpected::WholeNumber),
            "number.whole-number",
        ),
        (
            Expected::Number(NumberExpected::SmallerNumber),
            "number.smaller-number",
        ),
        (
            Expected::Program(ProgramExpected::DayLine),
            "program.day-line",
        ),
        (
            Expected::Program(ProgramExpected::WeekLine),
            "program.week-line",
        ),
        (
            Expected::Resolve(ResolveExpected::KnownExercise),
            "resolve.known-exercise",
        ),
        (
            Expected::Resolve(ResolveExpected::KnownEquipment),
            "resolve.known-equipment",
        ),
        (
            Expected::Resolve(ResolveExpected::ExerciseOncePerDay),
            "resolve.exercise-once-per-day",
        ),
        (
            Expected::Resolve(ResolveExpected::ReuseTarget),
            "resolve.reuse-target",
        ),
        (
            Expected::Resolve(ResolveExpected::WeekInProgram),
            "resolve.week-in-program",
        ),
        (
            Expected::Resolve(ResolveExpected::DayInWeek),
            "resolve.day-in-week",
        ),
        (
            Expected::Resolve(ResolveExpected::TargetOnOneDay),
            "resolve.target-on-one-day",
        ),
        (
            Expected::Resolve(ResolveExpected::TargetOtherThanSelf),
            "resolve.target-other-than-self",
        ),
        (
            Expected::Resolve(ResolveExpected::TargetWithoutReuse),
            "resolve.target-without-reuse",
        ),
        (
            Expected::Resolve(ResolveExpected::TargetWithOwnProgression),
            "resolve.target-with-own-progression",
        ),
        (
            Expected::Resolve(ResolveExpected::OneProgressionPerExercise),
            "resolve.one-progression-per-exercise",
        ),
        (
            Expected::Resolve(ResolveExpected::OneUpdatePerExercise),
            "resolve.one-update-per-exercise",
        ),
        (
            Expected::Resolve(ResolveExpected::TargetWithScript),
            "resolve.target-with-script",
        ),
        (
            Expected::Resolve(ResolveExpected::TargetWithOwnScript),
            "resolve.target-with-own-script",
        ),
        (
            Expected::Resolve(ResolveExpected::DescriptionWithoutReuse),
            "resolve.description-without-reuse",
        ),
        (
            Expected::Resolve(ResolveExpected::ShorterSetLabel),
            "resolve.shorter-set-label",
        ),
        (
            Expected::Resolve(ResolveExpected::FewerSets),
            "resolve.fewer-sets",
        ),
        (
            Expected::Edit(EditExpected::ProgramWithoutErrors),
            "edit.program-without-errors",
        ),
        (
            Expected::Edit(EditExpected::WeekInProgram),
            "edit.week-in-program",
        ),
        (Expected::Edit(EditExpected::DayInWeek), "edit.day-in-week"),
        (
            Expected::Edit(EditExpected::PositionInRange),
            "edit.position-in-range",
        ),
        (
            Expected::Edit(EditExpected::HeadingName),
            "edit.heading-name",
        ),
        (
            Expected::Edit(EditExpected::ReuseTargetKept),
            "edit.reuse-target-kept",
        ),
        (Expected::Edit(EditExpected::RepeatKept), "edit.repeat-kept"),
        (
            Expected::Edit(EditExpected::WeeksInOneRange),
            "edit.weeks-in-one-range",
        ),
        (
            Expected::Edit(EditExpected::SameMeaning),
            "edit.same-meaning",
        ),
    ];

    const WRITE_BACK_CODES: &[(EvaluateExpected, &str)] = &[
        (EvaluateExpected::WeekInProgram, "evaluate.week-in-program"),
        (EvaluateExpected::DayInWeek, "evaluate.day-in-week"),
        (EvaluateExpected::ExerciseOnDay, "evaluate.exercise-on-day"),
        (EvaluateExpected::SetVariation, "evaluate.set-variation"),
        (
            EvaluateExpected::SetInVariation,
            "evaluate.set-in-variation",
        ),
        (EvaluateExpected::WarmupSet, "evaluate.warmup-set"),
        (
            EvaluateExpected::OneSetVariation,
            "evaluate.one-set-variation",
        ),
        (
            EvaluateExpected::ProgramWithoutErrors,
            "evaluate.program-without-errors",
        ),
        (
            EvaluateExpected::IncreaseInWeight,
            "evaluate.increase-in-weight",
        ),
        (
            EvaluateExpected::WeightNotPercentage,
            "evaluate.weight-not-percentage",
        ),
        (
            EvaluateExpected::IncreaseInUnit,
            "evaluate.increase-in-unit",
        ),
        (
            EvaluateExpected::WeightUsedInUnit,
            "evaluate.weight-used-in-unit",
        ),
        (
            EvaluateExpected::IncreaseInHalves,
            "evaluate.increase-in-halves",
        ),
        (EvaluateExpected::OneRepMax, "evaluate.one-rep-max"),
        (EvaluateExpected::WeightInRange, "evaluate.weight-in-range"),
        (
            EvaluateExpected::OneTextPerLine,
            "evaluate.one-text-per-line",
        ),
        (EvaluateExpected::WritableChange, "evaluate.writable-change"),
        (
            EvaluateExpected::CopiedProgressionOfOneKind,
            "evaluate.copied-progression-of-one-kind",
        ),
    ];

    #[test]
    fn the_code_of_every_expectation_stays_the_same() {
        for &(expected, code) in PROGRAM_CODES {
            assert_eq!(expected.code(), code);
        }
        for &(expected, code) in WRITE_BACK_CODES {
            assert_eq!(expected.code(), code);
        }
    }

    fn every_expectation() -> Vec<Expected> {
        fn all<E: Copy + Into<Expected>>(variants: &[E]) -> impl Iterator<Item = Expected> + '_ {
            variants.iter().map(|&variant| variant.into())
        }
        all(LineExpected::ALL)
            .chain(all(ExerciseExpected::ALL))
            .chain(all(HeaderExpected::ALL))
            .chain(all(SetsExpected::ALL))
            .chain(all(ReuseExpected::ALL))
            .chain(all(PropertyExpected::ALL))
            .chain(all(NumberExpected::ALL))
            .chain(all(ProgramExpected::ALL))
            .chain(all(ResolveExpected::ALL))
            .chain(all(EditExpected::ALL))
            .collect()
    }

    #[test]
    fn every_expectation_has_its_code_pinned() {
        let pinned: Vec<_> = PROGRAM_CODES
            .iter()
            .map(|&(expected, _)| expected)
            .collect();
        assert_eq!(pinned, every_expectation());
        let written_back: Vec<_> = WRITE_BACK_CODES
            .iter()
            .map(|&(expected, _)| expected)
            .collect();
        assert_eq!(written_back, EvaluateExpected::ALL);
    }

    #[test]
    fn every_expectation_has_its_own_code() {
        let program = PROGRAM_CODES.iter().map(|(expected, _)| expected.code());
        let write_back = WRITE_BACK_CODES.iter().map(|(expected, _)| expected.code());
        let codes: Vec<_> = program.chain(write_back).collect();
        let distinct: HashSet<_> = codes.iter().collect();
        assert_eq!(distinct.len(), codes.len());
    }

    fn table<E: Display>(codes: &[(E, &str)]) -> String {
        let rows = codes.iter().map(|(expected, code)| {
            // A `|` ends a cell of a Markdown table, even inside backticks.
            let words = expected.to_string().replace('|', "\\|");
            format!("| `{code}` | {words} |\n")
        });
        format!(
            "| Code | Words |\n| --- | --- |\n{}",
            rows.collect::<String>()
        )
    }

    #[test]
    fn the_documentation_lists_every_code_with_its_words() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/diagnostic-codes.md");
        let documentation = fs::read_to_string(path).expect("the file is readable");
        let mut documented = String::new();
        for line in documentation.lines().filter(|line| line.starts_with('|')) {
            documented.push_str(line);
            documented.push('\n');
        }
        let program = table(PROGRAM_CODES);
        let write_back = table(WRITE_BACK_CODES);
        assert!(
            documented == format!("{program}{write_back}"),
            "the tables in docs/diagnostic-codes.md are out of date; replace them with these:\n\n\
             {program}\n{write_back}"
        );
    }

    #[test]
    fn every_expectation_has_its_own_message() {
        let messages = PROGRAM_CODES
            .iter()
            .map(|(expected, _)| expected.to_string());
        let mut messages: Vec<_> = messages.collect();
        messages.sort();
        messages.dedup();
        assert_eq!(messages.len(), PROGRAM_CODES.len());
        assert!(messages.iter().all(|message| !message.is_empty()));
    }
}
