//! Splits an exercise line into its header and sections, and parses each
//! segment.
//!
//! # Rules
//!
//! - **(doc)** An exercise line consists of a header followed by zero or more
//!   sections, each introduced by `/`.
//!   **(observed)** A header-only line is valid.
//! - A `/` splits the line only outside parentheses, braces, and script
//!   blocks, allowing set labels, calls, and scripts to contain `/`. `(` and
//!   `{` share a single nesting depth, and unmatched `)` or `}` characters are
//!   ignored. Both the section classifier and set labels follow the same
//!   nesting rule. (Our own choice.)
//! - Sections are classified in this order (after skipping leading whitespace
//!   and line continuations):
//!   - An empty section (such as `Row / / 3x8` or a trailing `/`) produces an
//!     error at its end.
//!     **(pending)** Whether upstream accepts an empty section. Until then,
//!     it's rejected as an error.
//!   - A section starting with `...` is parsed as a reuse.
//!   - A section starting with a key and `:` is parsed as a property.
//!   - A section containing a count, `x`, and reps anywhere outside
//!     parentheses, braces, and script blocks is parsed as a set list.
//!   - Anything else is parsed as section-wide values. Consequently, a
//!     malformed set list lacking a valid count, lowercase `x`, and reps (such
//!     as `3x` or `3X8`) receives section-wide value diagnostics.
//!
//!   Whitespace and `\` may appear between the count, `x`, and reps (matching
//!   the set list parser), so a misplaced `\` there is reported as a
//!   continuation error.
//!
//!   (Our own choice, following the Parser Design Notes.)
//! - Only whitespace and line continuations may follow a section's parsed
//!   content; anything else produces an error where it begins. (Our own
//!   choice.)
//! - Any `\` outside script blocks must serve as a line continuation. Each
//!   segment is validated in this order, reporting the first failing check:
//!   - **(observed)** A `\` in the header is rejected as an error at the `\`,
//!     regardless of what follows it.
//!     **(pending)** Whether that applies to a `\` at the end of the input.
//!     Until then, it's rejected as an error here too.
//!   - **(observed)** A `\` immediately after a `/` (with only whitespace
//!     preceding it in its section) is rejected as an error.
//!     **(pending)** Where upstream reports it. Until then, we'll report it at
//!     the `\`.
//!   - **(observed)** A `\` followed by non-whitespace on the same physical
//!     line (including a `/`) is rejected as an error.
//!     **(pending)** Where upstream reports it. Until then, it's reported at
//!     the `\`.
//!   - A `\` inside parentheses or braces is rejected as an error at the `\`,
//!     since a `/` inside brackets can't start a new section. (Our own
//!     choice.)
//!     **(pending)** What upstream does.
//!   - **(observed)** After a continuation, the next non-whitespace text must
//!     be `/` or the end of the line; anything else is an error. A heading
//!     joined this way is reported at its `#`.
//!     **(pending)** Where upstream reports other text. Until then, it's
//!     reported where the text begins.
//! - Each segment reports at most one error (its first), and parsing resumes
//!   at the next `/`. When a continuation error and a parse error occur at the
//!   same position, the continuation error takes precedence. (Our own choice.)
//! - A segment containing an unclosed script block isn't parsed, because the
//!   block consumes the remainder of it. Its header is `None` or its section
//!   is [`SectionKind::Invalid`], without emitting a duplicate error; the line
//!   layer reports the unclosed block once. (Our own choice.)
//! - Segment text is preserved verbatim: joining the header and sections with
//!   `/` reconstructs the original line. (Our own choice.)

use std::ops::Range;

use crate::header::{self, Header};
use crate::property::{self, Property};
use crate::reuse::{self, Reuse};
use crate::scan::{Cursor, Nested, Nesting, SyntaxError, is_whitespace_or_continuation};
use crate::sets::{self, Overrides, SetList};
use std::fmt;

/// Syntax elements expected by the exercise layer around sections and `\` line
/// continuations.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExerciseExpected {
    /// A section preceding a `\` line continuation.
    SectionBeforeContinuation,
    /// A line break following a `\` line continuation (with only optional
    /// whitespace between them).
    LineBreakAfterContinuation,
    /// A `\` line continuation outside parentheses and braces.
    ContinuationOutsideBrackets,
    /// A leading `/` on the line following a `\` line continuation.
    SectionAfterContinuation,
    /// Content inside a section following a `/`.
    Section,
    /// The end of a section after its parsed content.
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

/// The parsed representation of an exercise line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExerciseLine {
    header: Option<Header>,
    header_span: Range<usize>,
    sections: Vec<Section>,
}

impl ExerciseLine {
    /// The parsed header, or `None` if parsing failed.
    pub fn header(&self) -> Option<&Header> {
        self.header.as_ref()
    }

    /// The byte range of the header within the line's text.
    pub fn header_span(&self) -> Range<usize> {
        self.header_span.clone()
    }

    /// The sections following the header, in written order.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }
}

/// A section delimited by `/` characters (or extending to the end of the
/// line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    span: Range<usize>,
    kind: SectionKind,
}

impl Section {
    /// The byte range of the section within the line's text, excluding its
    /// leading `/`.
    pub fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    /// The parsed content of this section.
    pub fn kind(&self) -> &SectionKind {
        &self.kind
    }
}

/// The parsed content of an exercise section.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionKind {
    /// One or more set groups.
    Sets(SetList),
    /// Section-wide modifiers applying to every set on the line.
    Overrides(Overrides),
    /// A reference reusing sets from another exercise line.
    Reuse(Reuse),
    /// A `key: value` property.
    Property(Property),
    /// A section that failed to parse or contains an unclosed script block.
    Invalid,
}

pub(crate) fn parse(
    text: &str,
    ends_in_unclosed_script_block: bool,
) -> (ExerciseLine, Vec<SyntaxError>) {
    let mut errors = Vec::new();
    let segments = split(text);
    let parsed = segments.len() - usize::from(ends_in_unclosed_script_block);
    let mut segments = segments.into_iter();
    let header_segment = segments.next().unwrap_or_default();
    let header = if parsed == 0 {
        None
    } else {
        value_or_log_earlier_error(
            &mut errors,
            misplaced_continuation(text, &header_segment, SegmentKind::Header),
            header::parse(text, header_segment.span.end),
        )
    };
    let sections = segments
        .enumerate()
        .map(|(index, segment)| {
            let kind = if index + 1 < parsed {
                let continuation = misplaced_continuation(text, &segment, SegmentKind::Section);
                let section = section(text, segment.span.clone());
                value_or_log_earlier_error(&mut errors, continuation, section)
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

fn value_or_log_earlier_error<T>(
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum SegmentKind {
    Header,
    Section,
}

fn misplaced_continuation(text: &str, segment: &Segment, kind: SegmentKind) -> Option<SyntaxError> {
    let Backslash {
        at,
        inside_brackets,
    } = segment.first_backslash_outside_script_blocks?;
    let after = &text[at + 1..segment.span.end];
    let rest = after.trim_start();
    let ends_line = after[..after.len() - rest.len()].contains('\n');
    let no_section_before =
        kind == SegmentKind::Header || text[segment.span.start..at].trim().is_empty();
    let (start, expected) = if no_section_before {
        (at, ExerciseExpected::SectionBeforeContinuation)
    } else if !ends_line && !(rest.is_empty() && segment.span.end == text.len()) {
        (at, ExerciseExpected::LineBreakAfterContinuation)
    } else if inside_brackets {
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

#[derive(Default)]
struct Segment {
    span: Range<usize>,
    first_backslash_outside_script_blocks: Option<Backslash>,
}

#[derive(Clone, Copy)]
struct Backslash {
    at: usize,
    inside_brackets: bool,
}

fn split(text: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut segment = Segment::default();
    for nested in Nesting::new(text, 0, text.len()) {
        let Nested {
            at,
            byte,
            depth_before,
        } = nested;
        match byte {
            b'\\' if segment.first_backslash_outside_script_blocks.is_none() => {
                segment.first_backslash_outside_script_blocks = Some(Backslash {
                    at,
                    inside_brackets: depth_before > 0,
                });
            }
            b'/' if depth_before == 0 => {
                segment.span.end = at;
                segments.push(segment);
                segment = Segment {
                    span: at + 1..at + 1,
                    first_backslash_outside_script_blocks: None,
                };
            }
            _ => {}
        }
    }
    segment.span.end = text.len();
    segments.push(segment);
    segments
}

fn section(text: &str, span: Range<usize>) -> Result<SectionKind, SyntaxError> {
    let mut c = Cursor::new(text, span.start, span.end);
    c.skip_whitespace_and_continuations();
    let rest = c.rest();
    let kind = if rest.is_empty() {
        return Err(c.error(ExerciseExpected::Section));
    } else if rest.starts_with("...") {
        SectionKind::Reuse(reuse::parse(&mut c)?)
    } else if let Some(key) = property::key(&mut c) {
        SectionKind::Property(property::parse(key, &mut c)?)
    } else if has_count_and_reps(&text[span]) {
        SectionKind::Sets(sets::parse(&mut c)?)
    } else {
        SectionKind::Overrides(sets::overrides(&mut c)?)
    };
    c.skip_whitespace_and_continuations();
    if !c.rest().is_empty() {
        return Err(c.error(ExerciseExpected::SectionEnd));
    }
    Ok(kind)
}

fn has_count_and_reps(section: &str) -> bool {
    Nesting::new(section, 0, section.len()).any(|nested| {
        nested.byte == b'x' && nested.depth_before == 0 && is_between_digits(section, nested.at)
    })
}

fn is_between_digits(section: &str, at: usize) -> bool {
    let digit = |c: char| c.is_ascii_digit();
    let before = section[..at].trim_end_matches(is_whitespace_or_continuation);
    let after = section[at + 1..].trim_start_matches(is_whitespace_or_continuation);
    before.ends_with(digit) && after.starts_with(digit)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        Diagnostic, Expected, HeaderExpected, LineExpected, NumberExpected, SetsExpected, parse,
    };

    pub(crate) fn exercise(source: &str) -> ExerciseLine {
        let parse = parse(source);
        assert_eq!(parse.errors, [], "{source:?}");
        parse.tree.lines()[0].exercise().unwrap().clone()
    }

    pub(crate) fn error(source: &str) -> (usize, usize, String, Expected) {
        let parse = parse(source);
        assert_eq!(parse.errors.len(), 1, "{source:?} gave {:?}", parse.errors);
        let Diagnostic {
            line,
            column,
            found,
            expected,
            ..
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
            week: None,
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

    fn check_line(source: &str) {
        let parse = parse(source);
        let mut invalid = 0;
        for line in parse.tree.lines() {
            let Some(exercise) = line.exercise() else {
                continue;
            };
            assert_segments_join_back_into_the_line(source, line.text(), exercise);
            if !source.contains('{') && parse.errors.is_empty() {
                assert_each_backslash_ends_its_physical_line(source, line.text());
            }
            invalid += usize::from(exercise.header().is_none());
            for section in exercise.sections() {
                invalid += usize::from(section.kind() == &SectionKind::Invalid);
                check_printed(source, section.kind());
            }
        }
        assert_eq!(parse.errors.len(), invalid, "{source:?}");
        assert_each_error_points_at_its_found_text(source, &parse.errors);
    }

    fn assert_segments_join_back_into_the_line(source: &str, text: &str, exercise: &ExerciseLine) {
        let mut joined = text[exercise.header_span()].to_owned();
        for section in exercise.sections() {
            joined.push('/');
            joined.push_str(&text[section.span()]);
        }
        assert_eq!(joined, text, "{source:?}");
    }

    fn assert_each_backslash_ends_its_physical_line(source: &str, text: &str) {
        for (at, _) in text.match_indices('\\') {
            let physical = text[at + 1..].split('\n').next().unwrap();
            assert!(physical.trim().is_empty(), "{source:?}");
        }
    }

    pub(crate) fn assert_errors_are_in_source_order(source: &str, errors: &[Diagnostic]) {
        let positions: Vec<_> = errors.iter().map(|e| (e.line, e.column)).collect();
        assert!(positions.is_sorted(), "{source:?}");
    }

    fn assert_each_error_points_at_its_found_text(source: &str, errors: &[Diagnostic]) {
        assert_errors_are_in_source_order(source, errors);
        for error in errors {
            let physical = source.split('\n').nth(error.line - 1).unwrap();
            let at = byte_at_column(physical, error.column);
            assert!(physical[at..].starts_with(&error.found), "{source:?}");
        }
    }
}
