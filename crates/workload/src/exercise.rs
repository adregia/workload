//! Splits an exercise line into its header and sections, and parses each
//! of them.
//!
//! # Rules
//!
//! - **(doc)** An exercise line is a header, then zero or more sections,
//!   each after a `/`.
//!   **(observed)** A line with only a header is valid.
//! - A `/` splits the line only outside parentheses, braces and script
//!   blocks, so that set labels, calls, and scripts can hold `/`. `(` and `{`
//!   share one nesting depth, and an unmatched `)` or `}` is ignored. The
//!   section classifier and set labels nest by the same rule.
//!   (Our own choice.)
//! - A section is tested in this order, after its leading whitespace and
//!   line continuations:
//!   - An empty one, as in `Row / / 3x8` or after a trailing `/`, is an
//!     error at its end.
//!     **(pending)** Whether upstream accepts an empty section. Until then
//!     it is an error.
//!   - One that starts with `...` is a reuse.
//!   - One that starts with a key and `:` is a property.
//!   - One that holds a count, `x` and reps outside parentheses, braces and
//!     script blocks, wherever they sit, is a set list.
//!   - Anything else is section-wide values. So a broken set list with no
//!     count, lowercase `x` and reps, such as `3x` or `3X8`, gets the
//!     errors of section-wide values.
//!
//!   Whitespace and `\` may come between the count, the `x` and the reps,
//!   as the set list parser reads them, so a misplaced `\` there is
//!   reported as a continuation error.
//!
//!   (Our own choice, following the Parser Design Notes.)
//! - Only whitespace and line continuations may follow what a section
//!   holds. Anything else is an error where it starts. (Our own choice.)
//! - A `\` outside script blocks must be a line continuation. Each segment
//!   is checked in this order, and the first failed check is its error:
//!   - **(observed)** A `\` in the header is an error at the `\`, whatever
//!     follows it.
//!     **(pending)** Whether that holds for a `\` at the end of the input.
//!     Until then it is an error here too.
//!   - **(observed)** A `\` straight after a `/`, with only whitespace
//!     before it in its section, is an error.
//!     **(pending)** Where upstream reports it. Until then, we'll report it
//!     at the `\`.
//!   - **(observed)** A `\` followed by more than whitespace on its physical
//!     line is an error. A `/` on the same line counts as more.
//!     **(pending)** Where upstream reports it. Until then it is reported
//!     at the `\`.
//!   - A `\` inside parentheses or braces is an error at the `\`, because a
//!     `/` there does not start a section. (Our own choice.)
//!     **(pending)** What upstream does.
//!   - **(observed)** After a continuation, the next text must be a `/` or
//!     the end of the line. Other text is an error. A heading joined this
//!     way is reported at its `#`.
//!     **(pending)** Where upstream reports other text. Until then it is
//!     reported where the text starts.
//! - Each segment reports at most one error, its first, and parsing goes on
//!   at the next `/`. A continuation error wins over a parse error at the
//!   same place. (Our own choice.)
//! - The segment that holds an unclosed script block is not parsed, because
//!   the block swallows the rest of it. A header is then `None` and a
//!   section is [`SectionKind::Invalid`], with no error of its own: the
//!   line layer reports the block once. (Our own choice.)
//! - A segment's text is kept verbatim. Joining the header and the sections
//!   with `/` gives back the line. (Our own choice.)

use std::ops::Range;

use crate::header::{self, Header};
use crate::property::{self, Property};
use crate::reuse::{self, Reuse};
use crate::scan::{Cursor, Nesting, SyntaxError};
use crate::sets::{self, Overrides, SetList};
use std::fmt;

/// What the exercise layer expected around a section or a `\` line
/// continuation.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExerciseExpected {
    /// A section before a `\` line continuation.
    SectionBeforeContinuation,
    /// A line break after a `\` line continuation.
    LineBreakAfterContinuation,
    /// A `\` line continuation outside parentheses and braces.
    ContinuationOutsideBrackets,
    /// A `/` starting the line after a `\` line continuation.
    SectionAfterContinuation,
    /// Something in a section after a `/`.
    Section,
    /// The end of a section after what it holds.
    SectionEnd,
}

impl fmt::Display for ExerciseExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SectionBeforeContinuation => "a section before the `\\` continuation",
            Self::LineBreakAfterContinuation => "a line break after the `\\` continuation",
            Self::ContinuationOutsideBrackets => "`)` or `}` before the `\\` continuation",
            Self::SectionAfterContinuation => "`/` at the start of the continued line",
            Self::Section => "a section",
            Self::SectionEnd => "`/` or the end of the line",
        })
    }
}

/// The parsed parts of an exercise line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExerciseLine {
    header: Option<Header>,
    header_span: Range<usize>,
    sections: Vec<Section>,
}

impl ExerciseLine {
    /// The header, or `None` if it has an error.
    pub fn header(&self) -> Option<&Header> {
        self.header.as_ref()
    }

    /// Where the header is, as byte offsets into the line's text.
    pub fn header_span(&self) -> Range<usize> {
        self.header_span.clone()
    }

    /// The sections after the header, in order.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }
}

/// The text between one `/` and the next, or the end of the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    span: Range<usize>,
    kind: SectionKind,
}

impl Section {
    /// Where the section is, as byte offsets into the line's text. The `/`
    /// before it is not included.
    pub fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    /// What the section holds.
    pub fn kind(&self) -> &SectionKind {
        &self.kind
    }
}

/// What a section holds.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionKind {
    /// Set groups.
    Sets(SetList),
    /// Section-wide values for every set of the line.
    Overrides(Overrides),
    /// Another exercise line whose sets to reuse.
    Reuse(Reuse),
    /// A key and its value.
    Property(Property),
    /// A section with an error, or one that holds an unclosed script
    /// block.
    Invalid,
}

/// Parses the logical line `text`, returning errors in order.
///
/// `unclosed` says that the line ends inside an unclosed script block. Its
/// last segment then holds the block and is not parsed: it gets no value
/// and no error, and the block is reported once, by the line layer.
pub(crate) fn parse(text: &str, unclosed: bool) -> (ExerciseLine, Vec<SyntaxError>) {
    let mut errors = Vec::new();
    let segments = split(text);
    let parsed = segments.len() - usize::from(unclosed);
    let mut segments = segments.into_iter();
    let header_segment = segments.next().unwrap_or_default();
    let header = if parsed == 0 {
        None
    } else {
        checked(
            &mut errors,
            continuation(text, &header_segment, true),
            header::parse(text, header_segment.span.end),
        )
    };
    let sections = segments
        .enumerate()
        .map(|(index, segment)| {
            let kind = if index + 1 < parsed {
                let continuation = continuation(text, &segment, false);
                let section = section(text, segment.span.clone());
                checked(&mut errors, continuation, section)
            } else {
                None
            };
            Section {
                span: segment.span,
                kind: kind.unwrap_or(SectionKind::Invalid),
            }
        })
        .collect();
    let line = ExerciseLine {
        header,
        header_span: header_segment.span,
        sections,
    };
    (line, errors)
}

/// Logs the earlier of a segment's continuation error and its parse
/// error, preferring the continuation error at the same place.
fn checked<T>(
    errors: &mut Vec<SyntaxError>,
    continuation: Option<SyntaxError>,
    parsed: Result<T, SyntaxError>,
) -> Option<T> {
    let error = match (continuation, parsed.as_ref().err()) {
        (Some(first), Some(parse)) if parse.start < first.start => *parse,
        (Some(first), _) => first,
        (None, Some(parse)) => *parse,
        (None, None) => return parsed.ok(),
    };
    errors.push(error);
    None
}

/// Reports a misplaced `\`. A segment's first `\` outside script blocks
/// must follow some section text and be followed only by whitespace up to
/// the end of the segment. If a `/` ends the segment, a line break must come
/// before it.
fn continuation(text: &str, segment: &Segment, header: bool) -> Option<SyntaxError> {
    let (at, nested) = segment.backslash?;
    let after = &text[at + 1..segment.span.end];
    let rest = after.trim_start();
    let ends_line = after[..after.len() - rest.len()].contains('\n');
    let (start, expected) = if header || text[segment.span.start..at].trim().is_empty() {
        (at, ExerciseExpected::SectionBeforeContinuation)
    } else if !ends_line && !(rest.is_empty() && segment.span.end == text.len()) {
        (at, ExerciseExpected::LineBreakAfterContinuation)
    } else if nested {
        (at, ExerciseExpected::ContinuationOutsideBrackets)
    } else if rest.is_empty() {
        return None;
    } else {
        (
            segment.span.end - rest.len(),
            ExerciseExpected::SectionAfterContinuation,
        )
    };
    Some(SyntaxError::at(text, start, expected))
}

/// One part of an exercise line between `/` separators.
#[derive(Default)]
struct Segment {
    span: Range<usize>,
    /// The first `\` outside script blocks, and whether it is inside
    /// parentheses or braces.
    backslash: Option<(usize, bool)>,
}

/// The header's segment, then each section's.
fn split(text: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut segment = Segment::default();
    for (at, byte, depth) in Nesting::new(text, 0, text.len()) {
        match byte {
            b'\\' if segment.backslash.is_none() => segment.backslash = Some((at, depth > 0)),
            b'/' if depth == 0 => {
                segment.span.end = at;
                segments.push(segment);
                segment = Segment {
                    span: at + 1..at + 1,
                    backslash: None,
                };
            }
            _ => {}
        }
    }
    segment.span.end = text.len();
    segments.push(segment);
    segments
}

/// Classifies and parses the section `text[span]`.
fn section(text: &str, span: Range<usize>) -> Result<SectionKind, SyntaxError> {
    let mut c = Cursor::new(text, span.start, span.end);
    c.skip_trivia();
    let rest = c.rest();
    let kind = if rest.is_empty() {
        return Err(c.error(ExerciseExpected::Section));
    } else if rest.starts_with("...") {
        SectionKind::Reuse(reuse::parse(&mut c)?)
    } else if let Some((key, len)) = property::key(rest) {
        c.advance(len);
        SectionKind::Property(property::parse(key, &mut c)?)
    } else if has_count_and_reps(&text[span]) {
        SectionKind::Sets(sets::parse(&mut c)?)
    } else {
        SectionKind::Overrides(sets::overrides(&mut c)?)
    };
    c.skip_trivia();
    if !c.rest().is_empty() {
        return Err(c.error(ExerciseExpected::SectionEnd));
    }
    Ok(kind)
}

fn has_count_and_reps(section: &str) -> bool {
    Nesting::new(section, 0, section.len())
        .any(|(at, byte, depth)| byte == b'x' && depth == 0 && is_between_digits(section, at))
}

/// Whether the `x` at `at` has a digit before and after it, with optional
/// whitespace and `\` in between, which is what the set list parser skips
/// there.
fn is_between_digits(section: &str, at: usize) -> bool {
    let digit = |c: char| c.is_ascii_digit();
    let trivia = |c: char| c.is_whitespace() || c == '\\';
    let before = section[..at].trim_end_matches(trivia);
    let after = section[at + 1..].trim_start_matches(trivia);
    before.ends_with(digit) && after.starts_with(digit)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        Diagnostic, Expected, HeaderExpected, LineExpected, NumberExpected, SetsExpected, parse,
    };

    /// Parses `source`, which must be one exercise line, with no errors.
    pub(crate) fn exercise(source: &str) -> ExerciseLine {
        let parse = parse(source);
        assert_eq!(parse.errors, [], "{source:?}");
        parse.tree.lines()[0].exercise().unwrap().clone()
    }

    /// Parses `source` and returns its only error.
    pub(crate) fn error(source: &str) -> (usize, usize, String, Expected) {
        let parse = parse(source);
        assert_eq!(parse.errors.len(), 1, "{source:?} gave {:?}", parse.errors);
        let Diagnostic {
            line,
            column,
            found,
            expected,
        } = &parse.errors[0];
        (*line, *column, found.clone(), *expected)
    }

    fn texts<'a>(source: &'a str, line: &ExerciseLine) -> Vec<&'a str> {
        line.sections()
            .iter()
            .map(|section| &source[section.span()])
            .collect()
    }

    #[test]
    fn slash_splits_only_outside_parentheses_braces_and_script_blocks() {
        let source = "Sled Push / 2x9 (in/out) / update: custom() {~ a / b ~} / superset: { c/d }";
        let line = exercise(source);
        assert_eq!(&source[line.header_span()], "Sled Push ");
        assert_eq!(
            texts(source, &line),
            [
                " 2x9 (in/out) ",
                " update: custom() {~ a / b ~} ",
                " superset: { c/d }"
            ]
        );
    }

    #[test]
    fn unmatched_closing_brackets_do_not_stop_splitting() {
        let source = "Sled Push ) / 2x9 } / 40s";
        let parse = parse(source);
        let line = parse.tree.lines()[0].exercise().unwrap();
        assert_eq!(texts(source, line), [" 2x9 } ", " 40s"]);
    }

    #[test]
    fn an_empty_section_is_an_error_at_its_end() {
        let section = Expected::Exercise(ExerciseExpected::Section);
        assert_eq!(error("Drag / / 3x8"), (1, 7, "/".to_owned(), section));
        assert_eq!(error("Drag / 3x8 /  "), (1, 14, String::new(), section));
    }

    #[test]
    fn a_section_is_a_reuse_then_a_property_then_a_set_list_then_section_wide_values() {
        let line = exercise(
            "Sled Push / ...Hip Thrust 2x9 / tempo: 3x8 / progress : none / 40s 2 x 9 / (a 2x9) 40s",
        );
        let kinds: Vec<_> = line.sections().iter().map(Section::kind).collect();
        assert!(matches!(kinds[0], SectionKind::Reuse(_)));
        assert!(matches!(kinds[1], SectionKind::Property(_)));
        assert!(matches!(kinds[2], SectionKind::Property(_)));
        assert!(matches!(kinds[3], SectionKind::Sets(_)));
        assert!(matches!(kinds[4], SectionKind::Overrides(_)));
    }

    #[test]
    fn a_broken_set_list_gets_the_errors_of_section_wide_values() {
        assert_eq!(
            error("Drag / 3X8"),
            (1, 8, "X8".to_owned(), Expected::Sets(SetsExpected::Unit))
        );
        assert_eq!(
            error("Drag / 40s 3x"),
            (1, 12, "x".to_owned(), Expected::Sets(SetsExpected::Unit))
        );
    }

    #[test]
    fn a_backslash_between_count_x_and_reps_is_a_continuation_error() {
        assert_eq!(
            error("Drag / 3 \\\n x8"),
            (
                2,
                1,
                "x8".to_owned(),
                Expected::Exercise(ExerciseExpected::SectionAfterContinuation)
            )
        );
        assert_eq!(
            error("Drag / 40s 3\\x8"),
            (
                1,
                12,
                "\\".to_owned(),
                Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation)
            )
        );
    }

    #[test]
    fn the_segment_that_holds_an_unclosed_block_is_not_parsed() {
        for source in [
            "Drag / 2x9 / tempo: {~ x",
            "Drag / 2x9 / superset: {~ x \\",
            "Drag / 2x9 / 3x8 (top {~ x",
        ] {
            let parse = parse(source);
            let line = parse.tree.lines()[0].exercise().unwrap();
            assert!(line.header().is_some(), "{source:?}");
            assert!(matches!(line.sections()[0].kind(), SectionKind::Sets(_)));
            assert_eq!(line.sections()[1].kind(), &SectionKind::Invalid);
            assert_eq!(parse.errors.len(), 1, "{source:?}");
        }
        let parse = parse("Drag {~ x / 2x9");
        let line = parse.tree.lines()[0].exercise().unwrap();
        assert_eq!((line.header(), line.sections()), (None, &[][..]));
        assert_eq!(parse.errors.len(), 1);
    }

    #[test]
    fn only_whitespace_and_continuations_may_follow_what_a_section_holds() {
        let end = Expected::Exercise(ExerciseExpected::SectionEnd);
        assert_eq!(
            error("Drag / ...Sled Push [2] 3x8"),
            (1, 24, "3x8".to_owned(), end)
        );
        assert_eq!(error("Drag / used: none (a)"), (1, 18, "(".to_owned(), end));
        let line = exercise("Drag / ...Sled Push [2] \\\n/ used: none \\");
        assert_eq!(line.sections().len(), 2);
    }

    #[test]
    fn the_missing_section_message_fits_a_header_and_an_empty_section() {
        for source in ["Pendlay Row \\", "Drag / 2x9 /\\\n/ 40s"] {
            let message = parse(source).errors[0].to_string();
            assert!(
                message.ends_with("expected a section before the `\\` continuation, found `\\`"),
                "{message}"
            );
        }
    }

    #[test]
    #[should_panic(expected = "no character starts at this column")]
    fn byte_at_column_rejects_a_column_past_the_end() {
        byte_at_column("Row", 4);
    }

    #[test]
    #[should_panic(expected = "no character starts at this column")]
    fn byte_at_column_rejects_a_column_inside_a_surrogate_pair() {
        byte_at_column("🛷", 1);
    }

    #[test]
    fn parentheses_and_braces_share_one_nesting_depth() {
        let source = "Sled Push / tag: (a } / 40s / tag: { ( } / 60s";
        assert_eq!(
            texts(source, &exercise(source)),
            [" tag: (a } ", " 40s ", " tag: { ( } / 60s"]
        );
    }

    #[test]
    fn count_x_reps_inside_a_script_block_does_not_make_a_set_list() {
        let wide = Expected::Sets(SetsExpected::SectionWideValue);
        for (source, column) in [
            ("Drag / 40s {~ a } 3x4 ~}", 11),
            ("Drag / 40s {~ ) 3x4 ~} b", 11),
            ("Drag / (a {~ ) ~} 3x4) {", 23),
        ] {
            assert_eq!(error(source), (1, column, "{".to_owned(), wide), "{source}");
        }
    }

    #[test]
    fn a_header_only_line_has_no_sections() {
        let line = exercise("Nordic Curl");
        assert_eq!(line.sections(), []);
        assert_eq!(line.header().unwrap().variants()[0].name(), "Nordic Curl");
    }

    #[test]
    fn each_segment_reports_its_first_error_and_parsing_goes_on() {
        let parse = parse("Sled | / 2x9 / 4x6.5 / 3x1 (a");
        let found: Vec<_> = parse
            .errors
            .iter()
            .map(|error| (error.column, error.found.as_str(), error.expected))
            .collect();
        assert_eq!(
            found,
            [
                (7, "/", Expected::Header(HeaderExpected::ExerciseName)),
                (17, "6.5", Expected::Number(NumberExpected::WholeNumber)),
                (27, "(", Expected::Sets(SetsExpected::SetLabelEnd)),
            ]
        );
        let line = parse.tree.lines()[0].exercise().unwrap();
        assert_eq!(line.header(), None);
        assert!(matches!(line.sections()[0].kind(), SectionKind::Sets(_)));
        assert_eq!(line.sections()[1].kind(), &SectionKind::Invalid);
    }

    #[test]
    fn errors_in_the_part_that_holds_an_unclosed_block_are_dropped() {
        let unclosed = |column| Diagnostic {
            line: 1,
            column,
            found: "{~".to_owned(),
            expected: Expected::Line(LineExpected::ScriptBlockClose),
        };
        assert_eq!(parse("Drag ( / 2x9 {~ x").errors, [unclosed(13)]);
        assert_eq!(parse("Drag / 3x8 (top {~ x").errors, [unclosed(16)]);
        assert_eq!(parse("Drag / 3x8 # {~ x").errors, [unclosed(13)]);
    }

    #[test]
    fn errors_before_the_part_that_holds_an_unclosed_block_are_kept() {
        let parse = parse("Drag | / 3x8 # / 2x2 {~ x");
        let found: Vec<_> = parse
            .errors
            .iter()
            .map(|error| (error.column, error.found.as_str(), error.expected))
            .collect();
        assert_eq!(
            found,
            [
                (7, "/", Expected::Header(HeaderExpected::ExerciseName)),
                (13, "#", Expected::Sets(SetsExpected::SetItem)),
                (21, "{~", Expected::Line(LineExpected::ScriptBlockClose)),
            ]
        );
    }

    #[test]
    fn a_continuation_inside_brackets_is_an_error_at_the_backslash() {
        let nested = Expected::Exercise(ExerciseExpected::ContinuationOutsideBrackets);
        assert_eq!(
            error("Drag / tag: (a \\\n/ 60s"),
            (1, 15, "\\".to_owned(), nested)
        );
        assert_eq!(
            error("Drag / 3x8 \\\n/ tag: {a \\\n/ 2x2"),
            (2, 10, "\\".to_owned(), nested)
        );
        assert_eq!(error("Drag / tag: (a \\"), (1, 15, "\\".to_owned(), nested));
    }

    #[test]
    fn errors_on_later_lines_count_lines_from_one_and_columns_from_zero() {
        assert_eq!(
            error("# Base\nSled Push / 2x9\n  Drag |"),
            (
                3,
                8,
                String::new(),
                Expected::Header(HeaderExpected::ExerciseName)
            )
        );
    }

    #[test]
    fn a_continuation_needs_section_text_before_it() {
        let expected = (
            1,
            12,
            "\\".to_owned(),
            Expected::Exercise(ExerciseExpected::SectionBeforeContinuation),
        );
        assert_eq!(error("Drag / 2x9 /\\\n/ 40s"), expected);
        assert_eq!(
            error("Drag / 2x9 /  \\  x"),
            (1, 14, "\\".to_owned(), expected.3)
        );
    }

    #[test]
    fn a_continuation_must_end_its_physical_line() {
        let expected = (
            1,
            11,
            "\\".to_owned(),
            Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation),
        );
        assert_eq!(error("Drag / 2x9 \\ @8"), expected);
        assert_eq!(error("Drag / 2x9 \\@8 / 40s"), expected);
        assert_eq!(
            error("Drag / tag: (a\\b)"),
            (
                1,
                14,
                "\\".to_owned(),
                Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation)
            )
        );
    }

    #[test]
    fn a_continuation_before_a_slash_on_the_same_line_is_an_error() {
        let expected = (
            1,
            11,
            "\\".to_owned(),
            Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation),
        );
        assert_eq!(error("Drag / 2x9 \\ / 40s"), expected);
        assert_eq!(error("Drag / 2x9 \\/ 40s \\\n/ @8"), expected);
        assert_eq!(
            error("Drag / tag: a \\ / 2x9"),
            (
                1,
                14,
                "\\".to_owned(),
                Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation)
            )
        );
    }

    #[test]
    fn the_continued_line_must_start_with_a_slash() {
        assert_eq!(
            error("Drag / 2x9 \\\r\n  @8"),
            (
                2,
                2,
                "@".to_owned(),
                Expected::Exercise(ExerciseExpected::SectionAfterContinuation)
            )
        );
        assert_eq!(
            error("Drag / 2 x 9 \\\n# Base"),
            (
                2,
                0,
                "#".to_owned(),
                Expected::Exercise(ExerciseExpected::SectionAfterContinuation)
            )
        );
    }

    #[test]
    fn a_continuation_error_wins_over_a_parse_error_at_the_same_place() {
        assert_eq!(
            error("Drag / 3x8 @ \\ / 60s"),
            (
                1,
                13,
                "\\".to_owned(),
                Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation)
            )
        );
    }

    #[test]
    fn the_earlier_of_a_continuation_error_and_a_parse_error_is_reported() {
        assert_eq!(
            error("Drag / 3x8 # \\ x"),
            (1, 11, "#".to_owned(), Expected::Sets(SetsExpected::SetItem))
        );
        assert_eq!(
            error("Drag / 3x8 \\ #"),
            (
                1,
                11,
                "\\".to_owned(),
                Expected::Exercise(ExerciseExpected::LineBreakAfterContinuation)
            )
        );
    }

    #[test]
    fn a_continuation_before_a_slash_or_the_end_is_valid() {
        let source = "Drag / 2x9 \\\n  / 40s \\ \n/ @8 \\";
        assert_eq!(exercise(source).sections().len(), 3);
    }

    #[test]
    fn a_backslash_inside_a_script_block_is_not_checked() {
        let line = exercise("Drag / update: custom() {~ a \\ b ~} / 2x9");
        assert_eq!(line.sections().len(), 2);
    }

    #[test]
    fn error_columns_count_utf16_code_units() {
        assert_eq!(
            error("Dévissé / 2 x 9 ;"),
            (1, 16, ";".to_owned(), Expected::Sets(SetsExpected::SetItem))
        );
        assert_eq!(
            error("Drag 🛷 / 2 x 9 ;"),
            (1, 16, ";".to_owned(), Expected::Sets(SetsExpected::SetItem))
        );
    }

    /// The byte offset of a diagnostic's column, which counts UTF-16 units.
    pub(crate) fn byte_at_column(physical: &str, column: usize) -> usize {
        let mut units = 0;
        for (at, c) in physical.char_indices() {
            if units == column {
                return at;
            }
            units += c.len_utf16();
        }
        assert_eq!(
            units, column,
            "no character starts at this column of {physical:?}"
        );
        physical.len()
    }

    /// Checks `prefix` followed by every string of up to `max_len` letters
    /// from `alphabet`.
    fn check_all(prefix: &str, alphabet: &[char], max_len: u32) {
        let mut source = String::new();
        for len in 0..=max_len {
            for mut n in 0..alphabet.len().pow(len) {
                source.clear();
                source.push_str(prefix);
                for _ in 0..len {
                    source.push(alphabet[n % alphabet.len()]);
                    n /= alphabet.len();
                }
                check_line(&source);
            }
        }
    }

    #[test]
    fn every_short_line_splits_losslessly_and_points_errors_at_found_text() {
        let alphabet = [
            '3', 'x', '/', '|', '(', '\\', '\n', '[', '-', ',', '@', 's', ' ', 'é',
        ];
        check_all("R/", &alphabet, 5);
    }

    #[test]
    fn every_short_header_parses_or_reports_one_error_at_found_text() {
        let alphabet = [
            'a', '[', ']', ':', ',', '|', '!', '1', '-', ' ', '\\', '\n', '(', '🛷', '/',
        ];
        check_all("R", &alphabet, 5);
    }

    #[test]
    fn every_short_set_list_parses_or_reports_one_error_at_found_text() {
        let alphabet = [
            '?', '+', '%', '(', ')', '.', '@', 's', 'l', 'b', 'x', '1', '|', ',', ' ',
        ];
        check_all("R/1x1 ", &alphabet, 5);
    }

    #[test]
    fn every_short_line_with_script_blocks_splits_losslessly_and_points_errors_at_found_text() {
        let alphabet = ['{', '~', '}', '3', 'x', '/', '(', ')', '\\', '\n', ' ', '@'];
        check_all("R/", &alphabet, 5);
    }

    #[test]
    fn every_short_reuse_or_property_parses_or_reports_one_error_at_found_text() {
        let alphabet = [
            '.', ':', '(', ')', '{', '~', '}', ',', 'l', 'p', '1', ' ', '\\', '\n',
        ];
        check_all("R/", &alphabet, 5);
    }

    #[test]
    fn every_short_reuse_bracket_parses_or_reports_one_error_at_found_text() {
        let alphabet = ['[', ']', ':', '1', '{', '}', ' ', '\\', '\n', '/', '.', 'b'];
        check_all("R/...a", &alphabet, 5);
    }

    #[test]
    fn every_short_progression_parses_or_reports_one_error_at_found_text() {
        let alphabet = [
            '1', ',', ')', '-', '%', 'k', 'g', '.', ' ', '\\', '\n', '{', '~', '}',
        ];
        check_all("R/progress: lp(", &alphabet, 5);
    }

    #[test]
    fn every_short_double_progression_parses_or_reports_one_error_at_found_text() {
        let alphabet = ['1', ',', ')', '-', '%', 'l', 'b', '.', ' ', '\\', '{', '~'];
        check_all("R/progress: dp(", &alphabet, 5);
    }

    #[test]
    fn every_short_sum_progression_parses_or_reports_one_error_at_found_text() {
        let alphabet = ['1', ',', ')', '-', '%', 'k', 'g', '.', ' ', '\n', '}', 'x'];
        check_all("R/progress: sum(", &alphabet, 5);
    }

    #[test]
    fn every_short_warmup_parses_or_reports_one_error_at_found_text() {
        let alphabet = [
            '1', 'x', '%', 's', '@', ',', ' ', '+', '-', '|', '?', '(', ')', '!', 'n',
        ];
        check_all("R/warmup: ", &alphabet, 5);
    }

    #[test]
    fn every_short_tag_list_parses_or_reports_one_error_at_found_text() {
        let alphabet = [
            '1', '0', ',', ')', '(', ' ', '.', '-', 'k', 'g', '%', '\\', '\n', 'é',
        ];
        check_all("R/id: tags(", &alphabet, 5);
    }

    #[test]
    fn every_short_custom_call_parses_or_reports_one_error_at_found_text() {
        let alphabet = [
            'a', '+', ':', '1', ',', ')', ' ', '{', '~', '}', '.', '\\', '\n', '-',
        ];
        check_all("R/update: custom(", &alphabet, 5);
    }

    /// Checks that a section prints as text that parses back to it.
    fn check_printed(source: &str, kind: &SectionKind) {
        let printed = match kind {
            SectionKind::Sets(sets) => sets.to_string(),
            SectionKind::Overrides(overrides) => overrides.to_string(),
            SectionKind::Reuse(reuse) => reuse.to_string(),
            SectionKind::Property(property) => property.to_string(),
            SectionKind::Invalid => return,
        };
        let parse = parse(&format!("R/{printed}"));
        assert_eq!(parse.errors, [], "{source:?} printed {printed:?}");
        let line = parse.tree.lines()[0].exercise().unwrap();
        assert_eq!(
            line.sections()[0].kind(),
            kind,
            "{source:?} printed {printed:?}"
        );
    }

    /// Checks one source of the exhaustive tests. The line splits
    /// losslessly, every error points at its found text, and each invalid
    /// header or section has exactly one error. For the part that holds an
    /// unclosed script block, that error is the block's. Every valid
    /// section prints as text that parses back to it. Without braces, an
    /// accepted `\` ends its physical line.
    fn check_line(source: &str) {
        let parse = parse(source);
        let mut invalid = 0;
        for line in parse.tree.lines() {
            let Some(exercise) = line.exercise() else {
                continue;
            };
            let text = line.text();
            let mut joined = text[exercise.header_span()].to_owned();
            for section in exercise.sections() {
                joined.push('/');
                joined.push_str(&text[section.span()]);
            }
            assert_eq!(joined, text, "{source:?}");
            if !source.contains('{') && parse.errors.is_empty() {
                for (at, _) in text.match_indices('\\') {
                    let physical = text[at + 1..].split('\n').next().unwrap();
                    assert!(physical.trim().is_empty(), "{source:?}");
                }
            }
            invalid += usize::from(exercise.header().is_none());
            for section in exercise.sections() {
                invalid += usize::from(section.kind() == &SectionKind::Invalid);
                check_printed(source, section.kind());
            }
        }
        assert_eq!(parse.errors.len(), invalid, "{source:?}");
        for error in &parse.errors {
            let physical = source.split('\n').nth(error.line - 1).unwrap();
            let at = byte_at_column(physical, error.column);
            assert!(physical[at..].starts_with(&error.found), "{source:?}");
        }
    }
}
