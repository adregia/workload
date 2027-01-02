//! Parses a reuse reference: `...` followed by the exercise line whose sets
//! are reused.
//!
//! # Rules
//!
//! - **(doc)** A reuse consists of `...` followed by an exercise name.
//!   **(observed)** An optional label terminated by `:` may precede the name.
//!   Whitespace may follow `...` and precede `[`.
//! - **(observed)** The label may be empty (`...: Row` is `...Row`), and so
//!   may the name after a label or before a `,`. A `:` after the label's own
//!   is name text. Such a name matches no line, which the resolver reports.
//!   A label consisting only of characters that a name is trimmed of (such
//!   as a no-break space) is no label. A reuse with no label, name, or
//!   equipment at all is an error immediately after the `...`.
//! - The name ends at the first `[`, `}`, or the end of the section, and the
//!   label ends at the first `:` before that. Names and labels forbid the same
//!   characters as header names. (Our own choice.)
//! - **(observed)** Equipment may follow the name after a `,` (as in
//!   `...Sled Push, band`). It's everything up to the end of the name, kept as
//!   written with surrounding whitespace trimmed, so it may be empty or contain
//!   another `,`. The resolver decides whether it names a line.
//! - **(doc)** An optional bracket after the name specifies a day (`[3]`) or a
//!   week and day (`[2:3]`). Without a bracket, any day in the same week is
//!   searched. **(observed)** Both the label and the name must match.
//!   Resolving the target exercise is left to the resolver.
//!   **(observed)** The reuse of a script (inside `{`…`}`) takes no bracket.
//! - **(observed)** In the bracket of a set reuse, `_` may replace a number:
//!   `[_:3]` is the current week, like `[3]`; `[2:_]` is week 2 on any day;
//!   `[_]` and `[_:_]` are no bracket at all. Text immediately after a `_`
//!   other than `:` or `]` is an error at that text. A description reuse takes
//!   no `_`.
//! - Bracket numbers must be whole numbers. (Our own choice.)
//!   **(observed)** Whitespace inside the bracket is ignored, matching header
//!   brackets.
//! - Formatting a reuse produces text that parses back to an equal value. (Our
//!   own choice.) When there's no label, both an empty name with no equipment
//!   and a name or equipment that contains a `:` print with `: ` before the
//!   name.

use crate::header;
use crate::scan::{Cursor, SyntaxError, Trimmed, is_space_or_continuation};
use std::fmt;

/// Syntax elements expected by the reuse parser when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReuseExpected {
    /// The leading `...` that begins a reuse reference.
    Start,
    /// The name of the target exercise to reuse.
    ExerciseName,
    /// Valid name text (excluding `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `|`,
    /// and `!`).
    NameText,
    /// A day number or `week:day` pair inside `[`…`]`.
    Day,
    /// A day number following the week and `:`.
    DayAfterWeek,
    /// A closing `]` for the target bracket.
    DayEnd,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `reuse.start`.
    ReuseExpected {
        Start => "reuse.start",
        ExerciseName => "reuse.exercise-name",
        NameText => "reuse.name-text",
        Day => "reuse.day",
        DayAfterWeek => "reuse.day-after-week",
        DayEnd => "reuse.day-end",
    }
}

impl fmt::Display for ReuseExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Start => "`...` before the exercise to reuse",
            Self::ExerciseName => "the name of the exercise to reuse",
            Self::NameText => {
                "a name to reuse without `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `|`, or `!`"
            }
            Self::Day => "a day, or a week and a day as `week:day`",
            Self::DayAfterWeek => "a day after `:`",
            Self::DayEnd => "`]` after the day",
        })
    }
}

/// A reference to another exercise line by its label, name, equipment, and
/// optional target day.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Reuse {
    label: Option<String>,
    name: String,
    equipment: Option<String>,
    week: Option<u32>,
    day: Option<u32>,
}

impl Reuse {
    pub(crate) fn new(
        label: Option<String>,
        name: String,
        equipment: Option<String>,
        week: Option<u32>,
        day: Option<u32>,
    ) -> Self {
        Self {
            label,
            name,
            equipment,
            week,
            day,
        }
    }

    /// The optional label preceding `:`.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// The target exercise name with surrounding whitespace trimmed.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The equipment written after `,`, with surrounding whitespace trimmed.
    pub fn equipment(&self) -> Option<&str> {
        self.equipment.as_deref()
    }

    /// The target week in `[week:day]`. It's `None` for a bracket with a day
    /// alone and for a `_` in place of the week, both of which mean the week
    /// of the reusing line.
    pub fn week(&self) -> Option<u32> {
        self.week
    }

    /// The target day in `[day]` or `[week:day]`. It's `None` for a `_` in
    /// place of the day, which means any day of the week.
    pub fn day(&self) -> Option<u32> {
        self.day
    }
}

impl fmt::Display for Reuse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let equipment =
            (self.equipment.as_ref()).map_or(String::new(), |equipment| format!(", {equipment}"));
        let target = format!("{}{equipment}", self.name);
        let label = match &self.label {
            Some(label) => format!("{label}: "),
            None if target.is_empty() || target.contains(':') => ": ".to_owned(),
            None => String::new(),
        };
        let bracket = match (self.week, self.day) {
            (None, None) => String::new(),
            (None, Some(day)) => format!("[{day}]"),
            (Some(week), None) => format!("[{week}:_]"),
            (Some(week), Some(day)) => format!("[{week}:{day}]"),
        };
        write!(f, "...{label}{target}{bracket}")
    }
}

/// A reuse with an optional bracket. `blanks` specifies whether the bracket may
/// contain a `_` in place of a number.
pub(crate) fn parse(c: &mut Cursor<'_>, blanks: bool) -> Result<Reuse, SyntaxError> {
    let mut reuse = target(c)?;
    if c.eat("[") {
        (reuse.week, reuse.day) = bracket(c, blanks)?;
    }
    Ok(reuse)
}

pub(crate) fn target(c: &mut Cursor<'_>) -> Result<Reuse, SyntaxError> {
    if !c.eat("...") {
        return Err(c.error(ReuseExpected::Start));
    }
    let after_dots = c.pos();
    c.skip_whitespace_and_continuations();
    let text = c.text();
    let end = c.pos() + c.rest().find(['[', '}']).unwrap_or(c.rest().len());
    if c.pos() == end {
        return Err(c.error_at(after_dots, ReuseExpected::ExerciseName));
    }
    let label = match text[c.pos()..end].find(':') {
        Some(colon) => {
            let colon = c.pos() + colon;
            let label = header::label(text, c.pos(), colon, ReuseExpected::NameText)?;
            c.advance(colon + 1 - c.pos());
            c.skip_whitespace_and_continuations();
            label
        }
        None => None,
    };
    let start = c.pos();
    let raw = text[start..end].trim_end_matches(is_space_or_continuation);
    let comma = raw.find(',').map(|at| start + at);
    let name_end = comma.unwrap_or(start + raw.len());
    if let Some(at) = text[start..name_end].find(header::NOT_IN_NAME) {
        return Err(SyntaxError::at(text, start + at, ReuseExpected::NameText));
    }
    let name = text[start..name_end].unpadded().to_owned();
    let equipment = match comma {
        Some(comma) => Some(header::equipment(
            text,
            comma + 1,
            start + raw.len(),
            ReuseExpected::NameText,
        )?),
        None => None,
    };
    c.advance(end - start);
    Ok(Reuse {
        label,
        name,
        equipment,
        week: None,
        day: None,
    })
}

/// A week or day number. A decimal point after its digits is text that
/// doesn't belong there, so the error is at the point.
///
/// With `blanks`, a `_` replaces the number and yields `None`.
fn bracket_number(
    c: &mut Cursor<'_>,
    blanks: bool,
    expected: ReuseExpected,
) -> Result<Option<u32>, SyntaxError> {
    if blanks && c.eat("_") {
        return Ok(None);
    }
    let digits = c.rest().len()
        - c.rest()
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .len();
    if digits > 0 && c.rest()[digits..].starts_with('.') {
        return Err(c.error_at(c.pos() + digits, ReuseExpected::DayEnd));
    }
    c.whole(expected).map(Some)
}

fn bracket(c: &mut Cursor<'_>, blanks: bool) -> Result<(Option<u32>, Option<u32>), SyntaxError> {
    c.skip_whitespace_and_continuations();
    let first = bracket_number(c, blanks, ReuseExpected::Day)?;
    c.skip_whitespace_and_continuations();
    let position = if c.eat(":") {
        c.skip_whitespace_and_continuations();
        let day = bracket_number(c, blanks, ReuseExpected::DayAfterWeek)?;
        (first, day)
    } else {
        (None, first)
    };
    c.skip_whitespace_and_continuations();
    if !c.eat("]") {
        return Err(c.error(ReuseExpected::DayEnd));
    }
    Ok(position)
}

#[cfg(test)]
mod tests {
    use crate::testing::{check, parsed, resolved};

    #[test]
    fn a_reuse_is_an_ellipsis_an_optional_label_a_name_and_optional_equipment() {
        check(
            parsed,
            &[
                (
                    "Drag / 3x8 / ...Sled Push",
                    &["Drag / sets 3x8 / reuse ...Sled Push"],
                ),
                (
                    "Drag / ...  heavy : Sled Push  \\\n",
                    &["Drag / reuse ...heavy: Sled Push"],
                ),
                (
                    "Drag / ...Sled Push, band [2]",
                    &["Drag / reuse ...Sled Push, band[2]"],
                ),
                (
                    "Drag / ...a: Sled Push,  EZ  bar, more ",
                    &["Drag / reuse ...a: Sled Push, EZ  bar, more"],
                ),
                ("Drag / ...Sled Push,", &["Drag / reuse ...Sled Push, "]),
                (
                    "Drag / ...heavy: top: Sled",
                    &["Drag / reuse ...heavy: top: Sled"],
                ),
            ],
        );
    }

    #[test]
    fn names_labels_and_equipment_cannot_contain_what_a_header_name_cannot_contain() {
        check(
            parsed,
            &[
                (
                    "Drag / ...Sled (band)",
                    &["Drag / invalid", "1:15 \"(\" => Reuse(NameText)"],
                ),
                (
                    "Drag / ...he(avy: Sled",
                    &["Drag / invalid", "1:12 \"(\" => Reuse(NameText)"],
                ),
                (
                    "Drag / ...Sled, ba(nd",
                    &["Drag / invalid", "1:18 \"(\" => Reuse(NameText)"],
                ),
                ("Drag / ...: Sled", &["Drag / reuse ...Sled"]),
                (
                    "Drag / ...",
                    &["Drag / invalid", "1:10 \"\" => Reuse(ExerciseName)"],
                ),
                (
                    "Drag / ... [2]",
                    &["Drag / invalid", "1:10 \" \" => Reuse(ExerciseName)"],
                ),
                ("Drag / ..., band", &["Drag / reuse ..., band"]),
                ("Drag / ...heavy: \\\n", &["Drag / reuse ...heavy: "]),
                (
                    "Drag / ...Sled } [2]",
                    &["Drag / invalid", "1:15 \"}\" => Exercise(SectionEnd)"],
                ),
            ],
        );
    }

    #[test]
    fn a_bracket_gives_a_day_or_a_week_and_a_day_and_ignores_whitespace() {
        check(
            parsed,
            &[
                ("Drag / ...Sled Push[3]", &["Drag / reuse ...Sled Push[3]"]),
                (
                    "Drag / ...Sled Push [ 2 : 3 ]  ",
                    &["Drag / reuse ...Sled Push[2:3]"],
                ),
                (
                    "Drag / ...Sled []",
                    &["Drag / invalid", "1:16 \"]\" => Reuse(Day)"],
                ),
                (
                    "Drag / ...Sled [x]",
                    &["Drag / invalid", "1:16 \"x\" => Reuse(Day)"],
                ),
                (
                    "Drag / ...Sled [2:]",
                    &["Drag / invalid", "1:18 \"]\" => Reuse(DayAfterWeek)"],
                ),
                (
                    "Drag / ...Sled [2 3]",
                    &["Drag / invalid", "1:18 \"3\" => Reuse(DayEnd)"],
                ),
                (
                    "Drag / ...Sled [2:3",
                    &["Drag / invalid", "1:19 \"\" => Reuse(DayEnd)"],
                ),
                (
                    "Drag / ...Sled [1.5]",
                    &["Drag / invalid", "1:17 \".\" => Reuse(DayEnd)"],
                ),
                (
                    "Drag / ...Sled [4294967296]",
                    &[
                        "Drag / invalid",
                        "1:16 \"4294967296\" => Number(SmallerNumber)",
                    ],
                ),
                (
                    "Drag / ...Sled [2] x",
                    &["Drag / invalid", "1:19 \"x\" => Exercise(SectionEnd)"],
                ),
            ],
        );
    }

    #[test]
    fn a_reuse_prints_without_optional_whitespace() {
        check(
            parsed,
            &[(
                "Drag / ... heavy :Sled Push , band[ 3 ] / ...Sled Push [1:2] / ...Sled Push",
                &[
                    "Drag / reuse ...heavy: Sled Push, band[3] / reuse ...Sled Push[1:2] / reuse ...Sled Push",
                ],
            )],
        );
    }

    #[test]
    fn a_name_may_be_empty_or_contain_colons_and_then_matches_nothing() {
        check(
            parsed,
            &[
                ("Drag / ...: Sled", &["Drag / reuse ...Sled"]),
                (
                    "Drag / ...heavy: top: Sled",
                    &["Drag / reuse ...heavy: top: Sled"],
                ),
                ("Drag / ...heavy:", &["Drag / reuse ...heavy: "]),
                ("Drag / ...:", &["Drag / reuse ...: "]),
                ("Drag / ...::", &["Drag / reuse ...: :"]),
                ("Drag / ..., band", &["Drag / reuse ..., band"]),
                ("Drag / ...Sled, a, b", &["Drag / reuse ...Sled, a, b"]),
                ("Drag / ...: Sled, a:b", &["Drag / reuse ...: Sled, a:b"]),
                ("Drag / ...Sled,", &["Drag / reuse ...Sled, "]),
                (
                    "Drag / ...",
                    &["Drag / invalid", "1:10 \"\" => Reuse(ExerciseName)"],
                ),
                (
                    "Drag / ...  [2]",
                    &["Drag / invalid", "1:10 \" \" => Reuse(ExerciseName)"],
                ),
                (
                    "Drag / ... / 40s",
                    &[
                        "Drag / invalid / wide 40s",
                        "1:10 \" \" => Reuse(ExerciseName)",
                    ],
                ),
                (
                    "Drag / ...Sled [1.5]",
                    &["Drag / invalid", "1:17 \".\" => Reuse(DayEnd)"],
                ),
                (
                    "Drag / ...Sled [1:2.5]",
                    &["Drag / invalid", "1:19 \".\" => Reuse(DayEnd)"],
                ),
                (
                    "Drag / ...Sled [ 1.5:2]",
                    &["Drag / invalid", "1:18 \".\" => Reuse(DayEnd)"],
                ),
                (
                    "Drag / ...Sl(ed)",
                    &["Drag / invalid", "1:12 \"(\" => Reuse(NameText)"],
                ),
            ],
        );
    }

    #[test]
    fn an_underscore_in_a_bracket_is_the_current_week_or_any_day() {
        check(
            parsed,
            &[
                ("Drag / ...Sled[_:2]", &["Drag / reuse ...Sled[2]"]),
                ("Drag / ...Sled[ _ : 2 ]", &["Drag / reuse ...Sled[2]"]),
                ("Drag / ...Sled[_]", &["Drag / reuse ...Sled"]),
                ("Drag / ...Sled[_:_]", &["Drag / reuse ...Sled"]),
                ("Drag / ...Sled[3:_]", &["Drag / reuse ...Sled[3:_]"]),
                (
                    "Drag / ...Sled[__:1]",
                    &["Drag / invalid", "1:16 \"_\" => Reuse(DayEnd)"],
                ),
                (
                    "Drag / ...Sled[_1]",
                    &["Drag / invalid", "1:16 \"1\" => Reuse(DayEnd)"],
                ),
                (
                    "Drag / ...Sled[_:]",
                    &["Drag / invalid", "1:17 \"]\" => Reuse(DayAfterWeek)"],
                ),
                (
                    "Drag / ...Sled[_:1",
                    &["Drag / invalid", "1:18 \"\" => Reuse(DayEnd)"],
                ),
            ],
        );
    }

    #[test]
    fn an_underscore_week_is_the_current_week_and_an_underscore_day_is_any_day() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nSquat / 2x5\n## Day 2\nSquat / 3x9\nBench Press / ...Squat[_:1]\n# Week 2\n## Day 1\nSquat / 4x4\n## Day 2\nBench Press / ...Squat[_:1]\nDeadlift / ...Squat[1]\nPull Up / ...Squat[1:1]\n",
                    &[
                        "1.1 Squat | 2x5",
                        "1.2 Squat | 3x9",
                        "1.2 Bench Press | 2x5 | from Squat",
                        "2.1 Squat | 4x4",
                        "2.2 Bench Press | 4x4 | from Squat",
                        "2.2 Deadlift | 4x4 | from Squat",
                        "2.2 Pull Up | 2x5 | from Squat",
                        "13:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat / 2x5\n## Day 2\nSquat / 3x9\n## Day 3\nBench Press / ...Squat[1:_]\n# Week 2\n## Day 1\nSquat / 4x4\n## Day 2\nSquat / 5x7\n## Day 3\nBench Press / ...Squat[1:_]\n",
                    &[
                        "1.1 Squat | 2x5",
                        "1.2 Squat | 3x9",
                        "1.3 Bench Press | no sets",
                        "2.1 Squat | 4x4",
                        "2.2 Squat | 5x7",
                        "2.3 Bench Press | no sets",
                        "7:14 in week 1 \"...Squat[1:_]\" => Resolve(TargetOnOneDay)",
                        "14:14 in week 2 \"...Squat[1:_]\" => Resolve(TargetOnOneDay)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat / 2x5\n## Day 2\nBench Press / 1x1\n# Week 2\n## Day 1\nSquat / 4x4\n## Day 2\nBench Press / ...Squat[1:_]\n",
                    &[
                        "1.1 Squat | 2x5",
                        "1.2 Bench Press | 1x1",
                        "2.1 Squat | 4x4",
                        "2.2 Bench Press | 2x5 | from Squat",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat / 2x5\n## Day 2\nBench Press / 1x1\n# Week 2\n## Day 1\nSquat / 4x4\n## Day 2\nBench Press / ...Squat[3:_]\n",
                    &[
                        "1.1 Squat | 2x5",
                        "1.2 Bench Press | 1x1",
                        "2.1 Squat | 4x4",
                        "2.2 Bench Press | no sets",
                        "10:14 in week 2 \"...Squat[3:_]\" => Resolve(WeekInProgram)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// ...Squat[_:2]\nBench Press / 2x5\n## Day 2\n// Brace\nSquat / 3x3\n",
                    &[
                        "1.1 Bench Press | 2x5 | // \"...Squat[_:2]\"",
                        "1.2 Squat | 3x3 | // \"Brace\"",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_reuse_label_of_only_padding_is_no_label() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1x1\nLunge / ...\u{a0}: Squat\n",
                    &["1.1 Squat | 1x1", "1.1 Lunge | 1x1 | from Squat"],
                ),
                (
                    "# Base\n## Heavy\n\u{a0}: Squat / 1x1\nLunge / ...Squat\n",
                    &["1.1 : Squat | 1x1", "1.1 Lunge | 1x1 | from : Squat"],
                ),
                (
                    "# Base\n## Heavy\nx: Squat / 1x1\nLunge / ...\u{a0}: Squat\n",
                    &[
                        "1.1 x: Squat | 1x1",
                        "1.1 Lunge | no sets",
                        "4:8 in week 1 \"...\\u{a0}: Squat\" => Resolve(ReuseTarget)",
                    ],
                ),
            ],
        );
    }
}
