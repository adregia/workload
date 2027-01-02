//! Parses the header of an exercise line (everything preceding its first `/`).
//!
//! # Rules
//!
//! - **(doc)** A header consists of one or more exercise variants separated
//!   by `|` and an optional position bracket `[`…`]`. A variant is an optional
//!   label terminated by `:`, an exercise name, and optional equipment after
//!   `,`.
//! - The position bracket begins at the first `[`, and the variants are split
//!   at each `|` before it. Within a variant, the label ends at the first `:`
//!   and the name ends at the first `,` after the label. (Our own choice.)
//! - **(observed)** Each variant may have its own equipment. The equipment is
//!   everything after the name's `,`, kept as written with surrounding
//!   whitespace trimmed, so it may be empty or contain another `,`. The
//!   resolver decides whether the name and equipment are known.
//! - **(observed)** The label of the first variant is the line's label. A
//!   label on a later variant is accepted and dropped. A `|` appearing before
//!   the first label's `:` splits the variants there, so the text before it is
//!   a variant of its own.
//! - **(doc)** A variant may be prefixed with `!` to mark it as current.
//!   **(observed)** The `!` comes first in the variant, before any label, with
//!   optional whitespace around it. A `!` after the label's `:` is rejected as
//!   an error at the `!`.
//! - **(observed)** A label, name, or equipment is trimmed as a name is (see
//!   the scan module), so a no-break space at either end is dropped. A name
//!   consisting only of such characters is an empty name, which no exercise
//!   has. A label consisting only of such characters is no label, so
//!   `\u{a0}: Row` is `Row`.
//! - **(observed)** A label may be empty (`: Row` is `Row` with an empty
//!   label), and so may the name after a label (`heavy:`). A variant with
//!   neither is an error: at a `|` that starts the header, immediately after
//!   a `|` or `!` not followed by a name, and at the `/` or the end of the
//!   line when the header is empty.
//! - **(observed)** Labels, names, and equipment cannot contain `/`, `{`, `}`,
//!   `(`, `)`, `#`, `[`, `]`, `|`, or `!`, aside from the leading `!` marker
//!   noted above. A label cannot contain `:`, while a `:` after the label's own
//!   is name text. All other characters (including digits, `-`, `'`, and
//!   non-ASCII letters) are valid. (Our own choice for equipment.) A `\`
//!   immediately after other text is text too (see the exercise module).
//! - **(doc)** The position bracket specifies an order number, a week range
//!   (`first-last`), or both (`order, first-last`). **(observed)** The bracket
//!   contains one or more items separated by `,`, each a whole number or a week
//!   range. The first whole number anywhere in the bracket is the order number
//!   and the first week range anywhere is the week range, so `[1-2, 3]` is
//!   order 3 in weeks 1 to 2. Every other item is accepted and ignored.
//!   Whitespace inside the bracket is ignored, and only whitespace may follow
//!   the closing `]`. Text after the `]` is an error where it starts when it
//!   starts with `!`, `(`, `)`, `[`, `]`, `{`, `|`, `}`, or `\`, and
//!   immediately after the `]` otherwise.
//! - **(observed)** Order and week numbers must be whole numbers, with no
//!   limit. Values exceeding 4294967295 (`u32::MAX`) are stored as that. (Our
//!   own choice for the stored value. **(pending)** How upstream handles
//!   them is open question 85.)
//! - Formatting a header produces text that parses back to an equal value,
//!   unless a label, name, or equipment starts with a `\`. (Our own choice.)
//!   When there's no label, both an empty name and a name or equipment that
//!   contains a `:` print with `: ` before the name.

use crate::diagnostic::Expected;
use crate::scan::{Cursor, NumberExpected, STANDALONE, SyntaxError, Trimmed};
use std::fmt;

/// Syntax elements expected by the header parser when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderExpected {
    /// An exercise name.
    ExerciseName,
    /// Valid name text (excluding `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `|`,
    /// and `!`).
    NameText,
    /// An order number or week range inside `[`…`]`.
    Position,
    /// A closing `]` for the position bracket.
    PositionEnd,
    /// End of the header following its position bracket.
    HeaderEnd,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `header.exercise-name`.
    HeaderExpected {
        ExerciseName => "header.exercise-name",
        NameText => "header.name-text",
        Position => "header.position",
        PositionEnd => "header.position-end",
        HeaderEnd => "header.header-end",
    }
}

impl fmt::Display for HeaderExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ExerciseName => "an exercise name",
            Self::NameText => "a name without `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `|`, or `!`",
            Self::Position => "an order number or a week range",
            Self::PositionEnd => "`]`",
            Self::HeaderEnd => "`/` or the end of the line after `]`",
        })
    }
}

/// The parsed header of an exercise line, specifying what is being trained and
/// where it's placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub(crate) label: Option<String>,
    pub(crate) variants: Vec<Variant>,
    pub(crate) position: Option<Position>,
}

impl Header {
    /// The optional label before the first variant's `:`, used to
    /// disambiguate multiple lines for the same exercise.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// The exercise variants in written order (guaranteed non-empty).
    pub fn variants(&self) -> &[Variant] {
        &self.variants
    }

    /// The optional order and week range enclosed in `[`…`]`.
    pub fn position(&self) -> Option<&Position> {
        self.position.as_ref()
    }
}

impl fmt::Display for Header {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut label = self.label.as_deref();
        let variants = self.variants.iter().map(|variant| {
            let mark = if variant.current { "!" } else { "" };
            let equipment = variant.equipment.as_ref();
            let equipment = equipment.map_or(String::new(), |equipment| format!(", {equipment}"));
            let exercise = format!("{}{equipment}", variant.name);
            let label = match label.take() {
                Some(label) => format!("{label}: "),
                None if variant.name.is_empty() || exercise.contains(':') => ": ".to_owned(),
                None => String::new(),
            };
            format!("{mark}{label}{exercise}")
        });
        let variants: Vec<_> = variants.collect();
        let position = self.position.map_or(String::new(), |position| {
            let order = position.order.map(|order| order.to_string());
            let weeks = position.weeks;
            let weeks = weeks.map(|weeks| format!("{}-{}", weeks.first, weeks.last));
            let items: Vec<_> = [order, weeks].into_iter().flatten().collect();
            format!(" [{}]", items.join(", "))
        });
        write!(f, "{}{position}", variants.join(" | "))
    }
}

/// A single exercise variant within a header, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub(crate) name: String,
    pub(crate) equipment: Option<String>,
    pub(crate) current: bool,
}

impl Variant {
    /// The exercise name with surrounding whitespace trimmed.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The equipment written after the name's `,`, with surrounding
    /// whitespace trimmed.
    pub fn equipment(&self) -> Option<&str> {
        self.equipment.as_deref()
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
    pub(crate) order: Option<u32>,
    pub(crate) weeks: Option<WeekRange>,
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
    pub(crate) first: u32,
    pub(crate) last: u32,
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
    let mut label = None;
    let mut variants = Vec::new();
    let mut start = 0;
    for piece in text[..bracket].split('|') {
        let (variant_label, variant) = variant(text, start, start + piece.len())?;
        if variants.is_empty() {
            label = variant_label;
        }
        variants.push(variant);
        start += piece.len() + 1;
    }
    let position = if bracket < end {
        Some(position(&mut Cursor::new(text, bracket + 1, end))?)
    } else {
        None
    };
    Ok(Header {
        label,
        variants,
        position,
    })
}

fn variant(text: &str, start: usize, end: usize) -> Result<(Option<String>, Variant), SyntaxError> {
    let raw = &text[start..end];
    let indent = raw.len() - raw.after_spaces().len();
    let current = raw[indent..].starts_with('!');
    let mut from = start + indent + usize::from(current);
    let label = match text[from..end].find(':') {
        Some(colon) => {
            let colon = from + colon;
            let label = label(text, from, colon, HeaderExpected::NameText)?;
            from = colon + 1;
            (label, true)
        }
        None => (None, false),
    };
    let (label, labeled) = label;
    let marked_at = current.then_some(from);
    let comma = text[from..end].find(',').map(|at| from + at);
    let invalid = HeaderExpected::NameText;
    let name_end = comma.unwrap_or(end);
    let name = match named(
        text,
        from,
        name_end,
        HeaderExpected::ExerciseName,
        invalid,
        &NOT_IN_NAME,
    ) {
        Err(error) if error.expected == HeaderExpected::ExerciseName.into() => match marked_at {
            _ if labeled => String::new(),
            Some(after_mark) => {
                return Err(SyntaxError::at(
                    text,
                    after_mark,
                    HeaderExpected::ExerciseName,
                ));
            }
            None if start > 0 => {
                return Err(SyntaxError::at(text, start, HeaderExpected::ExerciseName));
            }
            None => return Err(error),
        },
        name => name?,
    };
    let equipment = match comma {
        Some(comma) => Some(equipment(text, comma + 1, end, invalid)?),
        None => None,
    };
    let variant = Variant {
        name,
        equipment,
        current,
    };
    Ok((label, variant))
}

pub(crate) const SATURATED_NUMBER: u32 = u32::MAX;

pub(crate) const NOT_IN_NAME: [char; 10] = ['/', '{', '}', '(', ')', '#', '[', ']', '|', '!'];

pub(crate) const NOT_IN_LABEL: [char; 11] = ['/', '{', '}', '(', ')', '#', '[', ']', '|', '!', ':'];

/// The label written between `start` and `end`, or none when only padding is
/// written there.
pub(crate) fn label(
    text: &str,
    start: usize,
    end: usize,
    invalid: impl Into<Expected>,
) -> Result<Option<String>, SyntaxError> {
    let raw = &text[start..end];
    if let Some(at) = raw.find(NOT_IN_LABEL) {
        return Err(SyntaxError::at(text, start + at, invalid));
    }
    let label = raw.unpadded();
    Ok((!label.is_empty()).then(|| label.to_owned()))
}

pub(crate) fn equipment(
    text: &str,
    start: usize,
    end: usize,
    invalid: impl Into<Expected>,
) -> Result<String, SyntaxError> {
    let raw = &text[start..end];
    if let Some(at) = raw.find(NOT_IN_NAME) {
        return Err(SyntaxError::at(text, start + at, invalid));
    }
    Ok(raw.unpadded().to_owned())
}

fn named(
    text: &str,
    start: usize,
    end: usize,
    missing: impl Into<Expected>,
    invalid: impl Into<Expected>,
    forbidden: &[char],
) -> Result<String, SyntaxError> {
    let raw = &text[start..end];
    if let Some(at) = raw.find(forbidden) {
        return Err(SyntaxError::at(text, start + at, invalid));
    }
    if raw.between_spaces().is_empty() {
        return Err(SyntaxError::at(text, end, missing));
    }
    Ok(raw.unpadded().to_owned())
}

fn position(c: &mut Cursor<'_>) -> Result<Position, SyntaxError> {
    let mut position = Position {
        order: None,
        weeks: None,
    };
    loop {
        c.skip_space();
        let first = saturating(c, HeaderExpected::Position)?;
        c.skip_space();
        let weeks = if c.eat("-") {
            c.skip_space();
            let last = saturating(c, NumberExpected::WholeNumber)?;
            Some(WeekRange { first, last })
        } else {
            None
        };
        match weeks {
            Some(_) => position.weeks = position.weeks.or(weeks),
            None => position.order = position.order.or(Some(first)),
        }
        c.skip_space();
        if !c.eat(",") {
            break;
        }
    }
    if !c.eat("]") {
        return Err(c.error(HeaderExpected::PositionEnd));
    }
    let after_bracket = c.pos();
    c.skip_space();
    match c.peek() {
        None => Ok(position),
        Some(found) if found == '\\' || STANDALONE.contains(&found) => {
            Err(c.error(HeaderExpected::HeaderEnd))
        }
        Some(_) => Err(c.error_at(after_bracket, HeaderExpected::HeaderEnd)),
    }
}

fn saturating(c: &mut Cursor<'_>, missing: impl Into<Expected>) -> Result<u32, SyntaxError> {
    let start = c.pos();
    let Some(number) = c.number() else {
        return Err(c.error(missing));
    };
    let digits = number.as_str();
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(c.error_at(start, NumberExpected::WholeNumber));
    }
    Ok(digits.parse().unwrap_or(SATURATED_NUMBER))
}

#[cfg(test)]
mod tests {
    use crate::testing::{check, parsed};

    #[test]
    fn a_header_is_variants_separated_by_bars_and_an_optional_position() {
        check(
            parsed,
            &[
                ("Hip Thrust", &["Hip Thrust"]),
                (
                    "heavy: Zercher Squat | Box Squat , safety bar [2, 3-6] / 2x9",
                    &["heavy: Zercher Squat | Box Squat, safety bar [2, 3-6] / sets 2x9"],
                ),
                (
                    "Hip Thrust |",
                    &["invalid", "1:12 \"\" => Header(ExerciseName)"],
                ),
                ("|", &["invalid", "1:0 \"|\" => Header(ExerciseName)"]),
                (
                    "/",
                    &["invalid / empty", "1:0 \"/\" => Header(ExerciseName)"],
                ),
                (
                    "Row | | Curl",
                    &["invalid", "1:5 \" \" => Header(ExerciseName)"],
                ),
            ],
        );
    }

    #[test]
    fn each_variant_may_have_its_own_equipment_kept_as_written() {
        check(
            parsed,
            &[
                (
                    "Row, band | Curl,  EZ  bar  | Dip",
                    &["Row, band | Curl, EZ  bar | Dip"],
                ),
                ("Row, band, extra / 2x9", &["Row, band, extra / sets 2x9"]),
                ("Hip Thrust , [2]", &["Hip Thrust,  [2]"]),
                (",", &["invalid", "1:0 \",\" => Header(ExerciseName)"]),
                ("Row, (band)", &["invalid", "1:5 \"(\" => Header(NameText)"]),
            ],
        );
    }

    #[test]
    fn the_label_of_the_first_variant_is_the_label_of_the_line() {
        check(
            parsed,
            &[
                ("top: Row | low: Curl", &["top: Row | Curl"]),
                ("top|set: Hip Thrust", &["top | Hip Thrust"]),
                (
                    "top, set: Row | Curl, band",
                    &["top, set: Row | Curl, band"],
                ),
                (": Hip Thrust", &["Hip Thrust"]),
                (":", &[": "]),
                ("a: b: Row", &["a: b: Row"]),
                (
                    "Row [1]: Curl",
                    &["invalid", "1:7 \":\" => Header(HeaderEnd)"],
                ),
            ],
        );
    }

    #[test]
    fn a_bang_comes_first_in_a_variant() {
        check(
            parsed,
            &[
                (
                    "Zercher Squat |  ! Box Squat / 2x9",
                    &["Zercher Squat | !Box Squat / sets 2x9"],
                ),
                (" ! top: Row | !Curl", &["!top: Row | !Curl"]),
                ("top: !Row", &["invalid", "1:5 \"!\" => Header(NameText)"]),
                ("Row!", &["invalid", "1:3 \"!\" => Header(NameText)"]),
                (
                    "Hip Thrust | ! / 2x9",
                    &["invalid / sets 2x9", "1:14 \" \" => Header(ExerciseName)"],
                ),
            ],
        );
    }

    #[test]
    fn labels_names_and_equipment_reject_reserved_characters() {
        check(
            parsed,
            &[
                (
                    "Farmer's Carry 2-Arm Épaulé: Farmer's Carry 2-Arm Épaulé, 2-arm d'été / 2x9",
                    &[
                        "Farmer's Carry 2-Arm Épaulé: Farmer's Carry 2-Arm Épaulé, 2-arm d'été / sets 2x9",
                    ],
                ),
                (
                    "Hip {reserved}Thrust",
                    &["invalid", "1:4 \"{\" => Header(NameText)"],
                ),
                (
                    "top: {source}",
                    &["invalid", "1:5 \"{\" => Header(NameText)"],
                ),
                ("to}p: Row", &["invalid", "1:2 \"}\" => Header(NameText)"]),
                (
                    "Hip Thrust (band) / 2x9",
                    &["invalid / sets 2x9", "1:11 \"(\" => Header(NameText)"],
                ),
                (
                    "Hip # Thrust",
                    &["invalid", "1:4 \"#\" => Header(NameText)"],
                ),
                (
                    "Hip ] Thrust",
                    &["invalid", "1:4 \"]\" => Header(NameText)"],
                ),
                ("Row, ba#nd", &["invalid", "1:7 \"#\" => Header(NameText)"]),
            ],
        );
    }

    #[test]
    fn a_position_keeps_the_first_order_number_and_the_first_week_range() {
        check(
            parsed,
            &[
                ("Hip Thrust [4]", &["Hip Thrust [4]"]),
                ("Hip Thrust [ 1 - 3 ]  ", &["Hip Thrust [1-3]"]),
                ("Hip Thrust[ 2 , 5 - 7 ]", &["Hip Thrust [2, 5-7]"]),
                ("Hip Thrust [2-3, 5-5]", &["Hip Thrust [2-3]"]),
                ("Hip Thrust [1, 2-3, 4-5]", &["Hip Thrust [1, 2-3]"]),
                ("Drag [1, 2]", &["Drag [1]"]),
                ("Drag [1-2, 3]", &["Drag [3, 1-2]"]),
                ("Drag [2-3, 1-2, 1, 7]", &["Drag [1, 2-3]"]),
                ("Drag [0]", &["Drag [0]"]),
            ],
        );
    }

    #[test]
    fn a_malformed_position_is_an_error() {
        check(
            parsed,
            &[
                ("Drag []", &["invalid", "1:6 \"]\" => Header(Position)"]),
                ("]", &["invalid", "1:0 \"]\" => Header(NameText)"]),
                (
                    "Drag [2-]",
                    &["invalid", "1:8 \"]\" => Number(WholeNumber)"],
                ),
                (
                    "Drag [1, 2-]",
                    &["invalid", "1:11 \"]\" => Number(WholeNumber)"],
                ),
                ("Drag [1,]", &["invalid", "1:8 \"]\" => Header(Position)"]),
                ("Drag [1", &["invalid", "1:7 \"\" => Header(PositionEnd)"]),
                ("Drag [1] x", &["invalid", "1:8 \" \" => Header(HeaderEnd)"]),
                (
                    "Hip Thrust [1] [2]",
                    &["invalid", "1:15 \"[\" => Header(HeaderEnd)"],
                ),
                (
                    "Row [1], band",
                    &["invalid", "1:7 \",\" => Header(HeaderEnd)"],
                ),
                ("[", &["invalid", "1:0 \"[\" => Header(ExerciseName)"]),
                (
                    "Drag [1.5]",
                    &["invalid", "1:6 \"1.5\" => Number(WholeNumber)"],
                ),
                ("Drag [-1]", &["invalid", "1:6 \"-\" => Header(Position)"]),
                (
                    "Drag [4294967296, 4294967296-99999999999]",
                    &["Drag [4294967295, 4294967295-4294967295]"],
                ),
            ],
        );
    }

    #[test]
    fn a_backslash_in_the_header_is_an_error_at_the_backslash() {
        check(
            parsed,
            &[
                (
                    "\\",
                    &[
                        "invalid",
                        "1:0 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                (
                    "Pendlay Row \\\n/ 2x9",
                    &[
                        "invalid / sets 2x9",
                        "1:12 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                (
                    "Pendlay Row \\\n\n# Base",
                    &[
                        "invalid",
                        "1:12 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                (
                    "Pendlay Row [2] \\",
                    &[
                        "invalid",
                        "1:16 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn text_after_the_bracket_is_an_error_at_it_or_immediately_after_the_bracket() {
        check(
            parsed,
            &[
                (
                    "Drag [1]  slow",
                    &["invalid", "1:8 \" \" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]slow",
                    &["invalid", "1:8 \"slow\" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  2",
                    &["invalid", "1:8 \" \" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  , sled",
                    &["invalid", "1:8 \" \" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  :",
                    &["invalid", "1:8 \" \" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  ü",
                    &["invalid", "1:8 \" \" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  (",
                    &["invalid", "1:10 \"(\" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  )",
                    &["invalid", "1:10 \")\" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  {",
                    &["invalid", "1:10 \"{\" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  }",
                    &["invalid", "1:10 \"}\" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  !",
                    &["invalid", "1:10 \"!\" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  |",
                    &["invalid", "1:10 \"|\" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  [2]",
                    &["invalid", "1:10 \"[\" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  ]",
                    &["invalid", "1:10 \"]\" => Header(HeaderEnd)"],
                ),
                (
                    "Drag [1]  \\\n/ 2x9",
                    &[
                        "invalid / sets 2x9",
                        "1:10 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                ("Drag [1] \t / 2x9", &["Drag [1] / sets 2x9"]),
            ],
        );
    }

    #[test]
    fn a_name_is_trimmed_of_what_javascript_trims() {
        check(
            parsed,
            &[
                (
                    "\u{a0}top\u{feff}:\u{b}Drag\u{2003},\u{a0}sled\u{feff}| Push\u{a0}[2] / 2x9",
                    &["top: Drag, sled | Push [2] / sets 2x9"],
                ),
                ("\u{a0}", &[": "]),
                ("\u{a0} / 2x9", &[":  / sets 2x9"]),
                ("\u{85}Drag\u{85} / 2x9", &["\u{85}Drag\u{85} / sets 2x9"]),
                (
                    "Drag [\u{a0}1] / 2x9",
                    &["invalid / sets 2x9", "1:6 \"\\u{a0}\" => Header(Position)"],
                ),
                (
                    "Drag [1]\u{a0}/ 2x9",
                    &["invalid / sets 2x9", "1:8 \"\\u{a0}\" => Header(HeaderEnd)"],
                ),
                (
                    "\u{a0}!Drag / 2x9",
                    &["invalid / sets 2x9", "1:1 \"!\" => Header(NameText)"],
                ),
                ("!\u{a0}Drag / 2x9", &["!Drag / sets 2x9"]),
            ],
        );
    }

    #[test]
    fn an_empty_label_is_no_label_and_a_label_may_come_before_an_empty_name() {
        check(
            parsed,
            &[
                (": Drag / 2x9", &["Drag / sets 2x9"]),
                (" :Drag", &["Drag"]),
                (": Drag, a:b", &[": Drag, a:b"]),
                ("Drag | top: a: b", &["Drag | : a: b"]),
                (": , band", &[": , band"]),
                ("top: : Drag", &["top: : Drag"]),
                ("top: / 2x9", &["top:  / sets 2x9"]),
                ("top:", &["top: "]),
                (":", &[": "]),
                ("Drag | : Sled / 2x9", &["Drag | Sled / sets 2x9"]),
            ],
        );
    }

    #[test]
    fn a_missing_name_after_a_bar_or_a_bang_is_an_error_immediately_after_it() {
        check(
            parsed,
            &[
                (
                    "Drag | / 2x9",
                    &["invalid / sets 2x9", "1:6 \" \" => Header(ExerciseName)"],
                ),
                ("Drag |", &["invalid", "1:6 \"\" => Header(ExerciseName)"]),
                (
                    "Drag |  | Sled",
                    &["invalid", "1:6 \" \" => Header(ExerciseName)"],
                ),
                (
                    "Drag | ! / 2x9",
                    &["invalid / sets 2x9", "1:8 \" \" => Header(ExerciseName)"],
                ),
                (
                    "! / 2x9",
                    &["invalid / sets 2x9", "1:1 \" \" => Header(ExerciseName)"],
                ),
                ("!", &["invalid", "1:1 \"\" => Header(ExerciseName)"]),
                (
                    "Drag |Sled|",
                    &["invalid", "1:11 \"\" => Header(ExerciseName)"],
                ),
                (
                    " / 2x9",
                    &["invalid / sets 2x9", "1:1 \"/\" => Header(ExerciseName)"],
                ),
                ("Drag |\u{a0}", &["Drag | : "]),
            ],
        );
    }

    #[test]
    fn a_backslash_immediately_after_text_in_a_header_is_text() {
        check(
            parsed,
            &[
                ("Drag\\ / 2x9", &["Drag\\ / sets 2x9"]),
                ("Dr\\ag / 2x9", &["Dr\\ag / sets 2x9"]),
                ("top\\: Drag", &["top\\: Drag"]),
                ("Drag, sl\\ed", &["Drag, sl\\ed"]),
                ("Drag\\", &["Drag\\"]),
                (
                    "Drag\\\n/ 2x9",
                    &[
                        "Drag\\",
                        "invalid / sets 2x9",
                        "2:0 \"/\" => Header(ExerciseName)",
                    ],
                ),
                ("Drag\\\n", &["Drag\\"]),
                (
                    "\\Drag / 2x9",
                    &[
                        "invalid / sets 2x9",
                        "1:0 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                (
                    "Drag \\ / 2x9",
                    &[
                        "invalid / sets 2x9",
                        "1:5 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                (
                    "Drag \\\n/ 2x9",
                    &[
                        "invalid / sets 2x9",
                        "1:5 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_label_of_only_padding_is_no_label() {
        check(
            parsed,
            &[
                ("\u{a0}: Drag / 1x1", &["Drag / sets 1x1"]),
                (" \u{a0} : Drag / 1x1", &["Drag / sets 1x1"]),
                ("\u{3000}: Drag / 1x1", &["Drag / sets 1x1"]),
                ("a\u{a0}: Drag / 1x1", &["a: Drag / sets 1x1"]),
            ],
        );
    }
}
