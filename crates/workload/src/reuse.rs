//! Parses a reuse: `...` and the exercise line whose sets to reuse.
//!
//! # Rules
//!
//! - **(doc)** A reuse is `...`, then the name of an exercise.
//!   **(observed)** An optional label and `:` may come before the name.
//!   **(pending)** Whether whitespace may follow `...` or come before the
//!   `[`. Until then it is accepted.
//! - The name ends at the first `[` or `}`, or at the end of the section,
//!   and the label ends at the first `:` before that. Names and labels
//!   cannot hold the characters that a header's name cannot hold. (Our own
//!   choice.)
//!   **(pending)** Whether a reuse may name an exercise with its
//!   equipment, as in `...Sled Push, band`. Until then a `,` in the name is
//!   an error at the `,`.
//! - **(doc)** A bracket after the name gives a day, as in `[3]`, or a week
//!   and a day, as in `[2:3]`. Without one, any day of the same week is
//!   searched. **(observed)** The label and the name must both match.
//!   Finding the exercise is left to the resolver.
//! - Bracket numbers are whole numbers. (Our own choice.)
//!   **(pending)** Whether whitespace may come inside the bracket. Until
//!   then it is ignored, as in the header's bracket.
//! - A reuse prints as text that parses back to an equal reuse. (Our own
//!   choice.)

use crate::header;
use crate::scan::{Cursor, SyntaxError, is_whitespace_or_continuation};
use std::fmt;

/// What the reuse parser expected where it found a problem.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReuseExpected {
    /// The `...` that starts a reuse.
    Start,
    /// A label before the `:` in a reuse.
    Label,
    /// The name of the exercise to reuse.
    ExerciseName,
    /// Name text, which cannot hold `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`,
    /// `|`, `!` or `:`.
    NameText,
    /// A name with no `,` and equipment after it.
    NameWithoutEquipment,
    /// A day, or a week, `:` and a day, inside `[`…`]`.
    Day,
    /// A day after the week and `:`.
    DayAfterWeek,
    /// A `]` closing the bracket.
    DayEnd,
}

impl fmt::Display for ReuseExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Start => "`...` before the exercise to reuse",
            Self::Label => "a label before the `:` of the reuse",
            Self::ExerciseName => "the name of the exercise to reuse",
            Self::NameText => {
                "a name to reuse without `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `|`, `!` or `:`"
            }
            Self::NameWithoutEquipment => "an exercise name without `,` or equipment",
            Self::Day => "a day, or a week and a day as `week:day`",
            Self::DayAfterWeek => "a day after `:`",
            Self::DayEnd => "`]` after the day",
        })
    }
}

/// A reference to another exercise line, by its label and name, and the
/// day it is on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Reuse {
    label: Option<String>,
    name: String,
    week: Option<u32>,
    day: Option<u32>,
}

impl Reuse {
    pub(crate) fn new(
        label: Option<String>,
        name: String,
        week: Option<u32>,
        day: Option<u32>,
    ) -> Self {
        Self {
            label,
            name,
            week,
            day,
        }
    }

    /// The label before `:`.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// The exercise name, without surrounding whitespace.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The week in `[week:day]`. Only given with a day.
    pub fn week(&self) -> Option<u32> {
        self.week
    }

    /// The day in `[day]` or `[week:day]`.
    pub fn day(&self) -> Option<u32> {
        self.day
    }
}

impl fmt::Display for Reuse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = (self.label.as_ref()).map_or(String::new(), |label| format!("{label}: "));
        let week = self.week.map_or(String::new(), |week| format!("{week}:"));
        let bracket = self
            .day
            .map_or(String::new(), |day| format!("[{week}{day}]"));
        write!(f, "...{label}{}{bracket}", self.name)
    }
}

pub(crate) fn parse(c: &mut Cursor<'_>) -> Result<Reuse, SyntaxError> {
    if !c.eat("...") {
        return Err(c.error(ReuseExpected::Start));
    }
    c.skip_whitespace_and_continuations();
    let text = c.text();
    let end = c.pos() + c.rest().find(['[', '}']).unwrap_or(c.rest().len());
    let label = match text[c.pos()..end].find(':') {
        Some(colon) => {
            let colon = c.pos() + colon;
            let label = header::name(
                text,
                c.pos(),
                colon,
                ReuseExpected::Label,
                ReuseExpected::NameText,
            )?;
            c.advance(colon + 1 - c.pos());
            c.skip_whitespace_and_continuations();
            Some(label)
        }
        None => None,
    };
    let start = c.pos();
    if start == end {
        return Err(c.error(ReuseExpected::ExerciseName));
    }
    let raw = text[start..end].trim_end_matches(is_whitespace_or_continuation);
    let comma = start + raw.find(',').unwrap_or(raw.len());
    let name = header::name(
        text,
        start,
        comma,
        ReuseExpected::ExerciseName,
        ReuseExpected::NameText,
    )?;
    if comma < start + raw.len() {
        return Err(c.error_at(comma, ReuseExpected::NameWithoutEquipment));
    }
    c.advance(end - start);
    let (week, day) = if c.eat("[") {
        bracket(c)?
    } else {
        (None, None)
    };
    Ok(Reuse {
        label,
        name,
        week,
        day,
    })
}

fn bracket(c: &mut Cursor<'_>) -> Result<(Option<u32>, Option<u32>), SyntaxError> {
    c.skip_whitespace_and_continuations();
    let first = c.whole(ReuseExpected::Day)?;
    c.skip_whitespace_and_continuations();
    let position = if c.eat(":") {
        c.skip_whitespace_and_continuations();
        (Some(first), Some(c.whole(ReuseExpected::DayAfterWeek)?))
    } else {
        (None, Some(first))
    };
    c.skip_whitespace_and_continuations();
    if !c.eat("]") {
        return Err(c.error(ReuseExpected::DayEnd));
    }
    Ok(position)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exercise::tests::{error, exercise};
    use crate::{ExerciseExpected, Expected, NumberExpected, SectionKind};

    fn reuse(source: &str) -> Reuse {
        let mut reuses = Vec::new();
        for section in exercise(source).sections() {
            if let SectionKind::Reuse(reuse) = section.kind() {
                reuses.push(reuse.clone());
            }
        }
        reuses.remove(0)
    }

    #[test]
    fn a_reuse_is_an_ellipsis_an_optional_label_and_a_name() {
        let plain = reuse("Drag / 3x8 / ...Sled Push");
        assert_eq!(
            (plain.label(), plain.name(), plain.week(), plain.day()),
            (None, "Sled Push", None, None)
        );
        let labelled = reuse("Drag / ...  heavy : Sled Push  \\\n");
        assert_eq!(
            (labelled.label(), labelled.name()),
            (Some("heavy"), "Sled Push")
        );
    }

    #[test]
    fn a_name_ends_at_a_bracket_or_brace_and_a_label_at_the_first_colon_before_it() {
        let both = reuse("Drag / ...heavy: Sled Push [1:2]");
        assert_eq!(
            (both.label(), both.name(), both.week(), both.day()),
            (Some("heavy"), "Sled Push", Some(1), Some(2))
        );
        assert_eq!(
            error("Drag / ...heavy: top: Sled"),
            (
                1,
                20,
                ":".to_owned(),
                Expected::Reuse(ReuseExpected::NameText)
            )
        );
        assert_eq!(
            error("Drag / ...Sled } [2]"),
            (
                1,
                15,
                "}".to_owned(),
                Expected::Exercise(ExerciseExpected::SectionEnd)
            )
        );
    }

    #[test]
    fn names_and_labels_cannot_hold_what_a_header_name_cannot_hold() {
        let cases = [
            ("Drag / ...Sled (band)", 15, "(", ReuseExpected::NameText),
            ("Drag / ...he(avy: Sled", 12, "(", ReuseExpected::NameText),
            ("Drag / ...: Sled", 10, ":", ReuseExpected::Label),
            ("Drag / ...", 10, "", ReuseExpected::ExerciseName),
            ("Drag / ... [2]", 11, "[", ReuseExpected::ExerciseName),
            ("Drag / ...heavy: \\\n", 17, "", ReuseExpected::ExerciseName),
        ];
        for (source, column, found, expected) in cases {
            assert_eq!(
                error(source),
                (1, column, found.to_owned(), Expected::Reuse(expected)),
                "{source:?}"
            );
        }
    }

    #[test]
    fn a_comma_in_the_name_is_an_error_at_the_comma() {
        let cases = [
            (
                "Drag / ...Sled Push, band [2]",
                19,
                ",",
                ReuseExpected::NameWithoutEquipment,
            ),
            ("Drag / ..., band", 10, ",", ReuseExpected::ExerciseName),
            ("Drag / ...Sled (a), band", 15, "(", ReuseExpected::NameText),
        ];
        for (source, column, found, expected) in cases {
            assert_eq!(
                error(source),
                (1, column, found.to_owned(), Expected::Reuse(expected)),
                "{source:?}"
            );
        }
        assert_eq!(reuse("Drag / ...a, b: Sled Push").label(), Some("a, b"));
    }

    #[test]
    fn a_bracket_gives_a_day_or_a_week_and_a_day_and_ignores_whitespace() {
        let day = reuse("Drag / ...Sled Push[3]");
        assert_eq!((day.week(), day.day()), (None, Some(3)));
        let both = reuse("Drag / ...Sled Push [ 2 : 3 ]  ");
        assert_eq!(
            (both.name(), both.week(), both.day()),
            ("Sled Push", Some(2), Some(3))
        );
    }

    #[test]
    fn bracket_numbers_are_whole_numbers_and_the_bracket_must_close() {
        let cases = [
            (
                "Drag / ...Sled []",
                16,
                "]",
                Expected::Reuse(ReuseExpected::Day),
            ),
            (
                "Drag / ...Sled [x]",
                16,
                "x",
                Expected::Reuse(ReuseExpected::Day),
            ),
            (
                "Drag / ...Sled [2:]",
                18,
                "]",
                Expected::Reuse(ReuseExpected::DayAfterWeek),
            ),
            (
                "Drag / ...Sled [2 3]",
                18,
                "3",
                Expected::Reuse(ReuseExpected::DayEnd),
            ),
            (
                "Drag / ...Sled [2:3",
                19,
                "",
                Expected::Reuse(ReuseExpected::DayEnd),
            ),
            (
                "Drag / ...Sled [1.5]",
                16,
                "1.5",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / ...Sled [4294967296]",
                16,
                "4294967296",
                Expected::Number(NumberExpected::SmallerNumber),
            ),
        ];
        for (source, column, found, expected) in cases {
            assert_eq!(
                error(source),
                (1, column, found.to_owned(), expected),
                "{source:?}"
            );
        }
    }

    #[test]
    fn a_reuse_prints_as_text_that_parses_back_to_it() {
        let cases = [
            ("Drag / ...  Sled Push", "...Sled Push"),
            ("Drag / ... heavy :Sled Push[ 3 ]", "...heavy: Sled Push[3]"),
            ("Drag / ...Sled Push [1:2]", "...Sled Push[1:2]"),
        ];
        for (source, printed) in cases {
            let parsed = reuse(source);
            assert_eq!(parsed.to_string(), printed);
            assert_eq!(reuse(&format!("Drag / {printed}")), parsed);
        }
    }
}
