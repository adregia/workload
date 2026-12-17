//! Parses the header of an exercise line (everything preceding its first `/`).
//!
//! # Rules
//!
//! - **(doc)** A header consists of an optional label terminated by `:`, one or
//!   more exercise variants separated by `|`, optional equipment after `,`, and
//!   an optional position bracket `[`…`]`.
//! - Components are located in a fixed order: the position bracket begins at
//!   the first `[`, the label ends at the first `:` before it, and the variant
//!   list ends at the first `,` after the label. (Our own choice.)
//!   **(pending)** Whether upstream treats a `,` inside an exercise name as
//!   part of the name or as the start of the equipment specification.
//! - **(doc)** A variant may be prefixed with `!` to mark it as current, with
//!   optional whitespace between `!` and the name. Leading and trailing
//!   whitespace around a name is trimmed. (Our own choice for whitespace around
//!   names.)
//! - **(observed)** Exercise names cannot contain `/`, `{`, `}`, `(`, `)`, `#`,
//!   `[`, `]`, `|`, `!`, or `:`, aside from the leading `!` marker noted above.
//!   All other characters (including digits, `-`, `'`, and non-ASCII letters)
//!   are valid name text. Labels and equipment follow the same restriction. (Our
//!   own choice for labels and equipment.)
//!   **(observed)** A `|` appearing before the label's `:` is rejected as an
//!   error.
//! - **(doc)** The position bracket specifies an order number, a week range
//!   (`first-last`), or both (`order, first-last`).
//!   **(observed)** A second week range following the first (with or without
//!   an order number) is accepted and ignored. Whitespace inside the bracket is
//!   ignored, and only whitespace may follow the closing `]`.
//!   **(pending)** A third week range is rejected as an error.
//! - **(observed)** Order and week numbers must be whole numbers. Values
//!   exceeding 4294967295 (`u32::MAX`) are rejected as errors. (Our own
//!   choice.)
//!   **(pending)** How upstream handles very large numbers.

use crate::diagnostic::Expected;
use crate::scan::{Cursor, NumberExpected, SyntaxError};
use std::fmt;

/// Syntax elements expected by the header parser when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderExpected {
    /// A label preceding the `:` in an exercise header.
    Label,
    /// An exercise name.
    ExerciseName,
    /// Equipment following the `,` in an exercise header.
    Equipment,
    /// Valid name text (excluding `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `|`,
    /// `!`, and `:`).
    NameText,
    /// An order number or week range inside `[`…`]`.
    Position,
    /// A `-` separating the first and last week of a range.
    LastWeek,
    /// A closing `]` for the position bracket.
    PositionEnd,
    /// End of the header following its position bracket.
    HeaderEnd,
}

impl fmt::Display for HeaderExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Label => "a label before `:`",
            Self::ExerciseName => "an exercise name",
            Self::Equipment => "equipment after `,`",
            Self::NameText => {
                "a name without `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `|`, `!` or `:`"
            }
            Self::Position => "an order number or a week range",
            Self::LastWeek => "`-` between the first and last week",
            Self::PositionEnd => "`]`",
            Self::HeaderEnd => "`/` or the end of the line after `]`",
        })
    }
}

/// The parsed header of an exercise line, specifying what is being trained and
/// where it's placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    label: Option<String>,
    variants: Vec<Variant>,
    equipment: Option<String>,
    position: Option<Position>,
}

impl Header {
    /// The optional label before `:`, used to disambiguate multiple lines for
    /// the same exercise.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// The exercise variants in written order (guaranteed non-empty).
    pub fn variants(&self) -> &[Variant] {
        &self.variants
    }

    /// The optional equipment specifier following `,`.
    pub fn equipment(&self) -> Option<&str> {
        self.equipment.as_deref()
    }

    /// The optional order and week range enclosed in `[`…`]`.
    pub fn position(&self) -> Option<&Position> {
        self.position.as_ref()
    }
}

/// A single exercise variant within a header, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    name: String,
    current: bool,
}

impl Variant {
    /// The exercise name with surrounding whitespace trimmed.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether a leading `!` marks this as the current variant.
    pub fn is_current(&self) -> bool {
        self.current
    }
}

/// Placement metadata for an exercise line: its ordering within the day, the
/// week range across which it repeats, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    order: Option<u32>,
    weeks: Option<WeekRange>,
}

impl Position {
    /// The explicit order number within the day, if specified.
    pub fn order(&self) -> Option<u32> {
        self.order
    }

    /// The range of weeks across which the line repeats, if specified.
    pub fn weeks(&self) -> Option<WeekRange> {
        self.weeks
    }
}

/// An inclusive range of weeks, as written in a position bracket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeekRange {
    first: u32,
    last: u32,
}

impl WeekRange {
    /// The starting week of the range (inclusive).
    pub fn first(&self) -> u32 {
        self.first
    }

    /// The ending week of the range (inclusive).
    pub fn last(&self) -> u32 {
        self.last
    }
}

pub(crate) fn parse(text: &str, end: usize) -> Result<Header, SyntaxError> {
    let bracket = text[..end].find('[').unwrap_or(end);
    let (label, names) = match text[..bracket].find(':') {
        Some(colon) => (
            Some(name(
                text,
                0,
                colon,
                HeaderExpected::Label,
                HeaderExpected::NameText,
            )?),
            colon + 1,
        ),
        None => (None, 0),
    };
    let comma = text[names..bracket]
        .find(',')
        .map_or(bracket, |at| names + at);
    let mut variants = Vec::new();
    let mut start = names;
    for piece in text[names..comma].split('|') {
        variants.push(variant(text, start, start + piece.len())?);
        start += piece.len() + 1;
    }
    let equipment = if comma < bracket {
        Some(name(
            text,
            comma + 1,
            bracket,
            HeaderExpected::Equipment,
            HeaderExpected::NameText,
        )?)
    } else {
        None
    };
    let position = if bracket < end {
        Some(position(&mut Cursor::new(text, bracket + 1, end))?)
    } else {
        None
    };
    Ok(Header {
        label,
        variants,
        equipment,
        position,
    })
}

fn variant(text: &str, start: usize, end: usize) -> Result<Variant, SyntaxError> {
    let raw = &text[start..end];
    let indent = raw.len() - raw.trim_start().len();
    let current = raw[indent..].starts_with('!');
    let from = start + indent + usize::from(current);
    Ok(Variant {
        name: name(
            text,
            from,
            end,
            HeaderExpected::ExerciseName,
            HeaderExpected::NameText,
        )?,
        current,
    })
}

pub(crate) const NOT_IN_NAME: [char; 11] = ['/', '{', '}', '(', ')', '#', '[', ']', '|', '!', ':'];

pub(crate) fn name(
    text: &str,
    start: usize,
    end: usize,
    missing: impl Into<Expected>,
    invalid: impl Into<Expected>,
) -> Result<String, SyntaxError> {
    let raw = &text[start..end];
    if let Some(at) = raw.find(NOT_IN_NAME) {
        return Err(SyntaxError::at(text, start + at, invalid));
    }
    let name = raw.trim();
    if name.is_empty() {
        return Err(SyntaxError::at(text, end, missing));
    }
    Ok(name.to_owned())
}

fn position(c: &mut Cursor<'_>) -> Result<Position, SyntaxError> {
    c.skip_space();
    let first = c.whole(HeaderExpected::Position)?;
    c.skip_space();
    let position = if c.eat("-") {
        Position {
            order: None,
            weeks: Some(WeekRange {
                first,
                last: last_week(c)?,
            }),
        }
    } else if c.eat(",") {
        Position {
            order: Some(first),
            weeks: Some(week_range(c)?),
        }
    } else {
        Position {
            order: Some(first),
            weeks: None,
        }
    };
    c.skip_space();
    if position.weeks.is_some() && c.eat(",") {
        week_range(c)?;
    }
    c.skip_space();
    if !c.eat("]") {
        return Err(c.error(HeaderExpected::PositionEnd));
    }
    c.skip_space();
    if c.rest().is_empty() {
        Ok(position)
    } else {
        Err(c.error(HeaderExpected::HeaderEnd))
    }
}

fn week_range(c: &mut Cursor<'_>) -> Result<WeekRange, SyntaxError> {
    c.skip_space();
    let first = c.whole(NumberExpected::WholeNumber)?;
    c.skip_space();
    if !c.eat("-") {
        return Err(c.error(HeaderExpected::LastWeek));
    }
    Ok(WeekRange {
        first,
        last: last_week(c)?,
    })
}

fn last_week(c: &mut Cursor<'_>) -> Result<u32, SyntaxError> {
    c.skip_space();
    c.whole(NumberExpected::WholeNumber)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exercise::tests::{error, exercise};
    use crate::{ExerciseExpected, Expected};

    fn header(source: &str) -> Header {
        exercise(source).header().unwrap().clone()
    }

    fn weeks(first: u32, last: u32) -> Option<WeekRange> {
        Some(WeekRange { first, last })
    }

    #[test]
    fn header_parses_label_variants_equipment_and_position() {
        let header = header("heavy: Zercher Squat | !Box Squat , safety bar [2, 3-6] / 2x9");
        assert_eq!(header.label(), Some("heavy"));
        let variants: Vec<_> = header
            .variants()
            .iter()
            .map(|variant| (variant.name(), variant.is_current()))
            .collect();
        assert_eq!(variants, [("Zercher Squat", false), ("Box Squat", true)]);
        assert_eq!(header.equipment(), Some("safety bar"));
        let position = header.position().unwrap();
        assert_eq!(position.order(), Some(2));
        assert_eq!(position.weeks(), weeks(3, 6));
        assert_eq!(
            (weeks(3, 6).unwrap().first(), weeks(3, 6).unwrap().last()),
            (3, 6)
        );
    }

    #[test]
    fn whitespace_may_follow_the_bang_of_a_current_variant() {
        let header = header("Zercher Squat |  ! Box Squat / 2x9");
        let variant = &header.variants()[1];
        assert_eq!((variant.name(), variant.is_current()), ("Box Squat", true));
    }

    #[test]
    fn parts_are_found_bracket_first_then_label_then_equipment() {
        let two_commas = header("Row, band, extra / 2x9");
        assert_eq!(two_commas.variants()[0].name(), "Row");
        assert_eq!(two_commas.equipment(), Some("band, extra"));
        let colon_after_comma = header("top, set: Row | Curl, band");
        assert_eq!(colon_after_comma.label(), Some("top, set"));
        assert_eq!(colon_after_comma.variants().len(), 2);
        assert_eq!(colon_after_comma.equipment(), Some("band"));
        assert_eq!(
            error("Row [1]: Curl"),
            (
                1,
                7,
                ":".to_owned(),
                Expected::Header(HeaderExpected::HeaderEnd)
            )
        );
        assert_eq!(
            error("Row [1], band"),
            (
                1,
                7,
                ",".to_owned(),
                Expected::Header(HeaderExpected::HeaderEnd)
            )
        );
    }

    #[test]
    fn every_header_part_but_one_variant_is_optional() {
        let header = header("Hip Thrust");
        assert_eq!(header.label(), None);
        assert_eq!(header.equipment(), None);
        assert_eq!(header.position(), None);
    }

    #[test]
    fn position_holds_an_order_a_week_range_or_both() {
        let order = *header("Hip Thrust [4]").position().unwrap();
        assert_eq!((order.order(), order.weeks()), (Some(4), None));
        let range = *header("Hip Thrust [ 1 - 3 ]  ").position().unwrap();
        assert_eq!((range.order(), range.weeks()), (None, weeks(1, 3)));
        let both = *header("Hip Thrust[ 2 , 5 - 7 ]").position().unwrap();
        assert_eq!((both.order(), both.weeks()), (Some(2), weeks(5, 7)));
    }

    #[test]
    fn a_second_week_range_is_ignored() {
        let position = *header("Hip Thrust [2-3, 5-5]").position().unwrap();
        assert_eq!((position.order(), position.weeks()), (None, weeks(2, 3)));
        let position = *header("Hip Thrust [1, 2-3, 4-5]").position().unwrap();
        assert_eq!((position.order(), position.weeks()), (Some(1), weeks(2, 3)));
    }

    #[test]
    fn names_accept_digits_hyphens_apostrophes_and_non_ascii_letters() {
        let header = header("Farmer's Carry 2-Arm Épaulé / 2x9");
        assert_eq!(header.variants()[0].name(), "Farmer's Carry 2-Arm Épaulé");
    }

    #[test]
    fn names_reject_reserved_characters() {
        for reserved in ['{', '}', ')', '#', ']', '!', ':'] {
            let source = format!("Hip {reserved}Thrust");
            assert_eq!(
                error(&format!("top: {source}")),
                (
                    1,
                    9,
                    reserved.to_string(),
                    Expected::Header(HeaderExpected::NameText)
                ),
                "{source}"
            );
        }
    }

    #[test]
    fn names_reject_bar_bracket_and_parenthesis() {
        let rejected = (
            1,
            11,
            "(".to_owned(),
            Expected::Header(HeaderExpected::NameText),
        );
        assert_eq!(error("Hip Thrust (band) / 2x9"), rejected);
        assert_eq!(
            error("top|set: Hip Thrust"),
            (
                1,
                3,
                "|".to_owned(),
                Expected::Header(HeaderExpected::NameText)
            )
        );
        assert_eq!(
            error("Hip Thrust, band|bar"),
            (
                1,
                16,
                "|".to_owned(),
                Expected::Header(HeaderExpected::NameText)
            )
        );
        assert_eq!(
            error("Hip Thrust [1] [2]"),
            (
                1,
                15,
                "[".to_owned(),
                Expected::Header(HeaderExpected::HeaderEnd)
            )
        );
    }

    #[test]
    fn a_backslash_in_the_header_is_an_error_at_the_backslash() {
        let expected = (
            1,
            12,
            "\\".to_owned(),
            Expected::Exercise(ExerciseExpected::SectionBeforeContinuation),
        );
        assert_eq!(error("Pendlay Row \\\n/ 2x9"), expected);
        assert_eq!(error("Pendlay Row \\\n\n# Base"), expected);
        assert_eq!(error("Pendlay Row \\"), expected);
        assert_eq!(
            error("Pendlay Row [2] \\"),
            (
                1,
                16,
                "\\".to_owned(),
                Expected::Exercise(ExerciseExpected::SectionBeforeContinuation)
            )
        );
    }

    #[test]
    fn empty_header_parts_are_errors_at_their_end() {
        assert_eq!(
            error(": Hip Thrust"),
            (
                1,
                0,
                ":".to_owned(),
                Expected::Header(HeaderExpected::Label)
            )
        );
        assert_eq!(
            error("Hip Thrust |"),
            (
                1,
                12,
                String::new(),
                Expected::Header(HeaderExpected::ExerciseName)
            )
        );
        assert_eq!(
            error("Hip Thrust | ! / 2x9"),
            (
                1,
                15,
                "/".to_owned(),
                Expected::Header(HeaderExpected::ExerciseName)
            )
        );
        assert_eq!(
            error("Hip Thrust , [2]"),
            (
                1,
                13,
                "[".to_owned(),
                Expected::Header(HeaderExpected::Equipment)
            )
        );
    }

    #[test]
    fn a_malformed_position_is_an_error() {
        let cases = [
            (
                "Drag []",
                6,
                "]",
                Expected::Header(HeaderExpected::Position),
            ),
            (
                "Drag [2-]",
                8,
                "]",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag [1, 2]",
                10,
                "]",
                Expected::Header(HeaderExpected::LastWeek),
            ),
            (
                "Drag [1-2, 3]",
                12,
                "]",
                Expected::Header(HeaderExpected::LastWeek),
            ),
            (
                "Drag [1-2, 3-4, 5-6]",
                14,
                ",",
                Expected::Header(HeaderExpected::PositionEnd),
            ),
            (
                "Drag [1, 2-]",
                11,
                "]",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag [1",
                7,
                "",
                Expected::Header(HeaderExpected::PositionEnd),
            ),
            (
                "Drag [1] x",
                9,
                "x",
                Expected::Header(HeaderExpected::HeaderEnd),
            ),
            (
                "Drag [1.5]",
                6,
                "1.5",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag [4294967296]",
                6,
                "4294967296",
                Expected::Number(NumberExpected::SmallerNumber),
            ),
        ];
        for (source, column, found, expected) in cases {
            assert_eq!(error(source), (1, column, found.to_owned(), expected));
        }
    }
}
