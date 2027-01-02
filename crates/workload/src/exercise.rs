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
//!   - **(observed)** An empty section (such as `Row / / 3x8` or a trailing
//!     `/`) is accepted and has no content.
//!   - A section starting with `...` is parsed as a reuse.
//!   - A section starting with a key and `:` is parsed as a property.
//!   - A section containing a number and then a lowercase `x` anywhere
//!     outside parentheses, braces, and script blocks is parsed as a set
//!     list, so `3x` receives set list diagnostics. A `+` may come between
//!     the number and the `x`.
//!   - Anything else is parsed as section-wide values. Consequently, a set
//!     list written with an uppercase `X` (such as `3X8`) receives
//!     section-wide value diagnostics.
//!
//!   Whitespace and `\` may appear between the number, the `+`, and the `x`
//!   (matching the set list parser), so a misplaced `\` there is reported as
//!   a continuation error.
//!
//!   (Our own choice, following the Parser Design Notes.)
//! - **(observed)** Before a section is parsed by its class, a section that
//!   starts with a word and has no `:` after it is reported by the rule in the
//!   `property` module, regardless of its class.
//! - Only whitespace and line continuations may follow a section's parsed
//!   content; anything else produces an error where it begins. (Our own
//!   choice.)
//! - Any `\` outside script blocks and set labels must serve as a line
//!   continuation. Each segment is validated in this order, reporting the
//!   first failing check:
//!   - **(observed)** In the header, a `\` directly after text belongs to
//!     that text, so `Row\` names an exercise. Such a `\` never joins lines:
//!     when it ends its physical line, the logical line ends there, and the
//!     next physical line is parsed on its own. A `\` at the start of the
//!     header or after whitespace in it is rejected as an error at the `\`,
//!     regardless of what follows it (including the end of the input) and of
//!     any earlier `\` that is text.
//!   - **(observed)** A `\` immediately after a `/` (with only whitespace
//!     preceding it in its section) is rejected as an error at the `\`.
//!   - **(observed)** A `\` that doesn't end its physical line is rejected as
//!     an error. Inside the parentheses or braces of a property, it's
//!     reported at the `\`, or where the text before the `\` ends when the
//!     `\` ends the input. Elsewhere it's reported at a second `\` that
//!     follows it, at the `\` when text touches it on both sides (as in
//!     `@\8`), and at the text after it when the break of its line is the
//!     last of the input and that text doesn't start with `#`. In every other
//!     case it's reported immediately after the `\`.
//!   - **(observed)** A `\` that ends its line inside the parentheses or
//!     braces of a property is rejected as an error: at the `\` when a `)`
//!     follows in the section, and where the text before the `\` ends
//!     otherwise. Inside a set label, the set list parser decides (see the
//!     `sets` module).
//!   - **(observed)** After a continuation, the next non-whitespace text must
//!     be `/` or the end of the line. Anything else is an error at the first
//!     column of its line, unless the section before the `\` has an error of
//!     its own, which is reported instead. A heading joined this way is
//!     reported the same way.
//! - Each segment reports at most one error (its first), and parsing resumes
//!   at the next `/`. When a continuation error and a parse error occur at the
//!   same position, the continuation error takes precedence. (Our own choice.)
//! - A segment containing an unclosed script block isn't parsed, because the
//!   block consumes the remainder of it. Its header is `None` or its section
//!   is [`SectionKind::Invalid`], and the line layer reports the unclosed
//!   block once. (Our own choice.) **(observed)** Three errors before the
//!   block are still reported: text between a property's function call and
//!   the `{~`, at that text; a misplaced `\` in a header; and the error that
//!   a header has before a block in its own segment. Of the last two, the
//!   earlier one in the line is reported. A header takes no script,
//!   regardless of its label and name, so a block there is always reported
//!   at its `{`.
//! - Segment text is preserved verbatim: joining the header and sections with
//!   `/` reconstructs the original line. (Our own choice.)

use std::ops::Range;

use crate::header::{self, Header};
use crate::property::{self, BeforeScript, Property};
use crate::reuse::{self, Reuse};
use crate::scan::{
    Cursor, Nested, Nesting, SyntaxError, Trimmed, is_space, is_space_or_continuation,
};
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
    /// The end of a section after its parsed content.
    SectionEnd,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `exercise.section-before-continuation`.
    ExerciseExpected {
        SectionBeforeContinuation => "exercise.section-before-continuation",
        LineBreakAfterContinuation => "exercise.line-break-after-continuation",
        ContinuationOutsideBrackets => "exercise.continuation-outside-brackets",
        SectionAfterContinuation => "exercise.section-after-continuation",
        SectionEnd => "exercise.section-end",
    }
}

impl fmt::Display for ExerciseExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SectionBeforeContinuation => "a section before the `\\` continuation",
            Self::LineBreakAfterContinuation => "a line break after the `\\` continuation",
            Self::ContinuationOutsideBrackets => "`)` or `}` before the `\\` continuation",
            Self::SectionAfterContinuation => "`/` at the start of the continued line",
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
    /// A section holding only whitespace, which is accepted and skipped.
    Empty,
    /// A section that failed to parse or contains an unclosed script block.
    Invalid,
}

/// What ends an exercise line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineEnd {
    /// A line break that more text follows.
    Break,
    /// A line break that ends the text.
    LastBreak,
    /// The end of the text, with no line break.
    Text,
    /// A script block left unclosed, which runs to the end of the text. It
    /// records where the block's `{` is in the line.
    UnclosedBlock(usize),
}

pub(crate) fn parse(text: &str, line_end: LineEnd) -> (ExerciseLine, Vec<SyntaxError>) {
    let mut errors = Vec::new();
    let segments = split(text);
    let unclosed = match line_end {
        LineEnd::UnclosedBlock(open) => Some(open),
        _ => None,
    };
    let parsed = segments.len() - usize::from(unclosed.is_some());
    let mut segments = segments.into_iter();
    let header_segment = segments.next().unwrap_or_default();
    let header = if let Some(open) = unclosed.filter(|_| parsed == 0) {
        // The unclosed block is in the header's segment, so the header isn't
        // parsed. The block's `{` can't be in a header, and the first error
        // that the header has before it is still reported.
        let kind = SegmentKind::Header;
        let continuation = misplaced_continuation(text, &header_segment, kind, line_end);
        let in_header = header::parse(text, open + 1).err();
        let before = continuation.into_iter().chain(in_header);
        let before = before.filter(|error| error.start < open);
        errors.extend(before.min_by_key(|error| error.start));
        None
    } else {
        value_or_log_earlier_error(
            &mut errors,
            misplaced_continuation(text, &header_segment, SegmentKind::Header, line_end),
            header::parse(text, header_segment.span.end),
        )
    };
    let sections = segments
        .enumerate()
        .map(|(index, segment)| {
            let kind = if index + 1 < parsed {
                let class = SectionClass::of(text, segment.span.clone());
                let kind = SegmentKind::Section(class);
                let continuation = misplaced_continuation(text, &segment, kind, line_end);
                let section = section(text, segment.span.clone(), class);
                // An error at a property's key is about what its value is,
                // and a misplaced `\` comes before it.
                let key = segment.span.end - text[segment.span.clone()].after_spaces().len();
                let section = match (&continuation, section) {
                    (Some(_), Err(error))
                        if class == SectionClass::Property && error.start == key =>
                    {
                        Ok(SectionKind::Invalid)
                    }
                    (_, section) => section,
                };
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

/// What precedes the unclosed `{~` at `open` in its segment: a property's
/// function call (for any key except `warmup` and `superset`), a call
/// followed by text, or anything else.
pub(crate) fn before_script(text: &str, open: usize) -> BeforeScript {
    let mut segments = split(text);
    let segment = segments.pop().unwrap_or_default();
    if segments.is_empty() {
        // A header takes no script, regardless of its label and name.
        return BeforeScript::NoCall;
    }
    let mut c = Cursor::new(text, segment.span.start, open);
    c.skip_whitespace_and_continuations();
    match property::key(&mut c) {
        Some(key) => property::before_script(key, &mut c),
        None => BeforeScript::NoCall,
    }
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
    Section(SectionClass),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SectionClass {
    Empty,
    Reuse,
    Property,
    Sets,
    Overrides,
}

impl SectionClass {
    fn of(text: &str, span: Range<usize>) -> Self {
        let mut c = Cursor::new(text, span.start, span.end);
        c.skip_whitespace_and_continuations();
        if c.rest().is_empty() {
            Self::Empty
        } else if c.rest().starts_with("...") {
            Self::Reuse
        } else if property::key(&mut c).is_some() {
            Self::Property
        } else if has_count_and_reps(&text[span]) {
            Self::Sets
        } else {
            Self::Overrides
        }
    }

    fn parentheses_hold_labels(self) -> bool {
        matches!(self, Self::Sets | Self::Overrides)
    }
}

fn misplaced_continuation(
    text: &str,
    segment: &Segment,
    kind: SegmentKind,
    line_end: LineEnd,
) -> Option<SyntaxError> {
    let class = match kind {
        SegmentKind::Section(class) => Some(class),
        SegmentKind::Header => None,
    };
    let labels = class.is_some_and(SectionClass::parentheses_hold_labels);
    let (at, inside_brackets) = if labels {
        (segment.first_backslash_outside_brackets?, false)
    } else if kind == SegmentKind::Header {
        // A `\` directly after text in a header is text, and never joins lines.
        (segment.first_detached_backslash?, false)
    } else {
        let at = segment.first_backslash?;
        (at, segment.first_backslash_outside_brackets != Some(at))
    };
    let after = &text[at + 1..segment.span.end];
    let rest = after.after_spaces();
    let ends_line = after[..after.len() - rest.len()].contains('\n');
    let ends_text = rest.is_empty() && segment.span.end == text.len();
    let no_section_before =
        kind == SegmentKind::Header || text[segment.span.start..at].between_spaces().is_empty();
    let attached = !text[segment.span.start..at].ends_with(is_space) && at > segment.span.start;
    let (start, expected) = if no_section_before {
        (at, ExerciseExpected::SectionBeforeContinuation)
    } else if !ends_line && !(ends_text && line_end != LineEnd::Text) {
        let text_after = segment.span.end - rest.len();
        let start = if inside_brackets && ends_text {
            text[..at].before_spaces().len()
        } else if inside_brackets {
            at
        } else if rest.starts_with('\\') {
            text_after
        } else if attached && rest.len() == after.len() && !rest.is_empty() {
            at
        } else if rest.is_empty() || rest.starts_with('#') || line_end != LineEnd::LastBreak {
            at + 1
        } else {
            text_after
        };
        (start, ExerciseExpected::LineBreakAfterContinuation)
    } else if inside_brackets {
        let unclosed = !rest.contains(')');
        let start = if unclosed {
            text[..at].before_spaces().len()
        } else {
            at
        };
        (start, ExerciseExpected::ContinuationOutsideBrackets)
    } else if rest.is_empty() {
        return None;
    } else {
        let text_after = segment.span.end - rest.len();
        let line_start = text[..text_after]
            .rfind('\n')
            .map_or(text_after, |line_break| line_break + 1);
        let before = segment.span.start..at;
        let before = class.and_then(|class| section(text, before, class).err());
        return Some(before.unwrap_or_else(|| {
            SyntaxError::at(text, line_start, ExerciseExpected::SectionAfterContinuation)
        }));
    };
    Some(SyntaxError::at(text, start, expected))
}

#[derive(Default)]
struct Segment {
    span: Range<usize>,
    first_backslash: Option<usize>,
    first_backslash_outside_brackets: Option<usize>,
    /// The first `\` that starts the segment or comes after a space or tab.
    first_detached_backslash: Option<usize>,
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
            b'\\' => {
                segment.first_backslash.get_or_insert(at);
                if at == segment.span.start || text[..at].ends_with(is_space) {
                    segment.first_detached_backslash.get_or_insert(at);
                }
                if depth_before == 0 {
                    segment.first_backslash_outside_brackets.get_or_insert(at);
                }
            }
            b'/' if depth_before == 0 => {
                segment.span.end = at;
                segments.push(segment);
                segment = Segment {
                    span: at + 1..at + 1,
                    ..Segment::default()
                };
            }
            _ => {}
        }
    }
    segment.span.end = text.len();
    segments.push(segment);
    segments
}

fn section(
    text: &str,
    span: Range<usize>,
    class: SectionClass,
) -> Result<SectionKind, SyntaxError> {
    let mut c = Cursor::new(text, span.start, span.end);
    c.skip_whitespace_and_continuations();
    if let Some(error) = property::key_without_colon(&c) {
        return Err(error);
    }
    let kind = match class {
        SectionClass::Empty => SectionKind::Empty,
        SectionClass::Reuse => SectionKind::Reuse(reuse::parse(&mut c, true)?),
        SectionClass::Property => {
            let key_start = c.pos();
            let key = property::key(&mut c).expect("a property section starts with a key");
            SectionKind::Property(property::parse(key, key_start, &mut c)?)
        }
        SectionClass::Sets => SectionKind::Sets(sets::parse(&mut c)?),
        SectionClass::Overrides => SectionKind::Overrides(sets::overrides(&mut c)?),
    };
    c.skip_whitespace_and_continuations();
    if !c.rest().is_empty() {
        return Err(c.error(ExerciseExpected::SectionEnd));
    }
    Ok(kind)
}

fn has_count_and_reps(section: &str) -> bool {
    Nesting::new(section, 0, section.len()).any(|nested| {
        nested.byte == b'x' && nested.depth_before == 0 && follows_a_number(section, nested.at)
    })
}

fn follows_a_number(section: &str, at: usize) -> bool {
    let before = section[..at].trim_end_matches(is_space_or_continuation);
    let before = before.strip_suffix('+').unwrap_or(before);
    let before = before.trim_end_matches(is_space_or_continuation);
    before.ends_with(|c: char| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::Expected;
    use crate::line::LineExpected;
    use crate::parse;
    use crate::testing::{assert_each_error_points_at_its_found_text, check, parsed};

    #[test]
    fn a_slash_splits_only_outside_parentheses_braces_and_script_blocks() {
        check(
            parsed,
            &[
                (
                    "Sled Push / 2x9 / tag: (in/out) / update: custom() {~ a / b ~} / superset: { c/d }",
                    &[
                        "Sled Push / sets 2x9 / invalid / property update: custom() {~ a / b ~} / invalid",
                        "1:23 \"(\" => Property(Value)",
                        "1:75 \"{\" => Property(SupersetName)",
                    ],
                ),
                (
                    "Sled Push / tag: (a } / 40s / tag: { ( } / 60s",
                    &[
                        "Sled Push / invalid / wide 40s / invalid",
                        "1:17 \"(\" => Property(Value)",
                        "1:35 \"{\" => Property(Value)",
                    ],
                ),
                (
                    "Sled Push / tag: ) / 2x9 / tag: } / 40s",
                    &[
                        "Sled Push / invalid / sets 2x9 / invalid / wide 40s",
                        "1:17 \")\" => Property(Value)",
                        "1:32 \"}\" => Property(Value)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn an_empty_section_has_no_content() {
        check(
            parsed,
            &[
                ("Drag / / 3x8", &["Drag / empty / sets 3x8"]),
                ("Drag / 3x8 /  ", &["Drag / sets 3x8 / empty"]),
                ("Drag /", &["Drag / empty"]),
                ("Drag", &["Drag"]),
            ],
        );
    }

    #[test]
    fn a_section_is_a_reuse_then_a_property_then_a_set_list_then_section_wide_values() {
        check(
            parsed,
            &[
                (
                    "Sled Push / ...Hip Thrust / tempo: 3x8 / progress : none / 40s 2 x 9 / (a 2x9) 40s",
                    &[
                        "Sled Push / reuse ...Hip Thrust / invalid / property progress: none / sets 2x9 40s / wide (a 2x9) 40s",
                        "1:28 \"tempo\" => Property(KnownKey)",
                    ],
                ),
                (
                    "Drag / 3X8",
                    &["Drag / invalid", "1:8 \"X8\" => Sets(Unit)"],
                ),
                (
                    "Drag / 40s 3x",
                    &["Drag / invalid", "1:13 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 40s {~ a } 3x4 ~}",
                    &["Drag / invalid", "1:11 \"{\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / tag {~ 3x4 ~}: x",
                    &["Drag / invalid", "1:11 \"{\" => Property(KeyColon)"],
                ),
            ],
        );
    }

    #[test]
    fn only_whitespace_and_continuations_may_follow_what_a_section_holds() {
        check(
            parsed,
            &[
                (
                    "Drag / ...Sled Push [2] 3x8",
                    &["Drag / invalid", "1:24 \"3x8\" => Exercise(SectionEnd)"],
                ),
                (
                    "Drag / used: none (a)",
                    &["Drag / invalid", "1:18 \"(\" => Property(UsedNone)"],
                ),
                (
                    "Drag / ...Sled Push [2] \\\n/ used: none \\",
                    &[
                        "Drag / reuse ...Sled Push[2] / invalid",
                        "2:14 \"\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_backslash_in_the_header_or_immediately_after_a_slash_is_an_error() {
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
                    "Pendlay Row \\",
                    &[
                        "invalid",
                        "1:12 \"\\\\\" => Exercise(SectionBeforeContinuation)",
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
                    "Drag / 2x9 /\\\n/ 40s",
                    &[
                        "Drag / sets 2x9 / invalid / wide 40s",
                        "1:12 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 /  \\  x",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:14 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_continuation_must_end_its_physical_line() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9 \\ @8",
                    &[
                        "Drag / invalid",
                        "1:12 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\@8 / 40s",
                    &[
                        "Drag / invalid / wide 40s",
                        "1:12 \"@\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 3x8 @\\8",
                    &[
                        "Drag / invalid",
                        "1:12 \"\\\\\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\ / 40s",
                    &[
                        "Drag / invalid / wide 40s",
                        "1:12 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\/ 40s \\\n/ @8",
                    &[
                        "Drag / invalid / wide 40s / wide @8",
                        "1:12 \"/\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\ \\",
                    &[
                        "Drag / invalid",
                        "1:13 \"\\\\\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / tag: a \\ / 2x9",
                    &[
                        "Drag / invalid / sets 2x9",
                        "1:15 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 40s 3\\x8",
                    &[
                        "Drag / invalid",
                        "1:12 \"\\\\\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_continuation_inside_the_brackets_of_a_property_is_an_error_at_the_backslash() {
        check(
            parsed,
            &[
                (
                    "Drag / tag: (a \\\n/ 60s",
                    &["Drag / invalid", "1:12 \"(\" => Property(Value)"],
                ),
                (
                    "Drag / 3x8 \\\n/ tag: {a \\\n/ 2x2",
                    &["Drag / sets 3x8 / invalid", "2:7 \"{\" => Property(Value)"],
                ),
                (
                    "Drag / tag: (a \\",
                    &["Drag / invalid", "1:12 \"(\" => Property(Value)"],
                ),
                (
                    "Drag / tag: (a\\b)",
                    &["Drag / invalid", "1:12 \"(\" => Property(Value)"],
                ),
                (
                    "Drag / progress: lp(5lb, \\\n 2)",
                    &[
                        "Drag / invalid",
                        "1:25 \"\\\\\" => Exercise(ContinuationOutsideBrackets)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn the_continued_line_must_start_with_a_slash() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9 \\\r\n  @8",
                    &[
                        "Drag / invalid",
                        "2:0 \" \" => Exercise(SectionAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2 x 9 \\\n# Base",
                    &[
                        "Drag / invalid",
                        "2:0 \"#\" => Exercise(SectionAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 3 \\\n x8",
                    &["Drag / invalid", "1:8 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 \\\n  / 40s \\ \n/ @8 \\",
                    &[
                        "Drag / sets 2x9 / wide 40s / invalid",
                        "3:6 \"\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn each_segment_reports_its_first_error_and_parsing_goes_on() {
        check(
            parsed,
            &[
                (
                    "Sled | / 2x9 / 4x6.5 / 3x1 (a",
                    &[
                        "invalid / sets 2x9 / invalid / invalid",
                        "1:6 \" \" => Header(ExerciseName)",
                        "1:17 \"6.5\" => Number(WholeNumber)",
                        "1:29 \"\" => Sets(SetLabelEnd)",
                    ],
                ),
                (
                    "Drag / 3x8 @ \\ / 60s",
                    &["Drag / invalid / wide 60s", "1:12 \" \" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 3x8 # \\ x",
                    &["Drag / invalid", "1:11 \"#\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 3x8 \\ #",
                    &[
                        "Drag / invalid",
                        "1:12 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "# Base\nSled Push / 2x9\n  Drag |",
                    &[
                        "Sled Push / sets 2x9",
                        "invalid",
                        "3:8 \"\" => Header(ExerciseName)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_segment_with_an_unclosed_script_block_is_not_parsed() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9 / tempo: {~ x",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:20 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag / 2x9 / superset: {~ x \\",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:23 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag / 2x9 / 3x8 (top {~ x",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:22 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag {~ x / 2x9",
                    &["invalid", "1:5 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag ( / 2x9 {~ x",
                    &[
                        "invalid",
                        "1:5 \"(\" => Header(NameText)",
                        "1:13 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag | / 3x8 # / 2x2 {~ x",
                    &[
                        "invalid / invalid / invalid",
                        "1:6 \" \" => Header(ExerciseName)",
                        "1:13 \"#\" => Sets(SetItem)",
                        "1:21 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn an_unclosed_script_block_after_a_call_is_reported_at_its_tilde() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: custom() {~ x",
                    &["Drag / invalid", "1:27 \"~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / update: custom(a: 1) {~ x",
                    &["Drag / invalid", "1:29 \"~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / progress: lp(5lb) {~ x",
                    &["Drag / invalid", "1:26 \"~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / progress: lp(5lb) extra {~ x",
                    &[
                        "Drag / invalid",
                        "1:25 \"extra\" => Exercise(SectionEnd)",
                        "1:31 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag / progress: none {~ x",
                    &["Drag / invalid", "1:22 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / progress: custom() {~ a ~} {~ x",
                    &[
                        "Drag / invalid",
                        "1:26 \"{\" => Exercise(SectionEnd)",
                        "1:34 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag / id: tags(1) {~ x",
                    &["Drag / invalid", "1:20 \"~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / warmup: 1x5 {~ x",
                    &["Drag / invalid", "1:19 \"{~\" => Line(ScriptBlockClose)"],
                ),
            ],
        );
    }

    #[test]
    fn a_backslash_inside_a_script_block_is_not_checked() {
        check(
            parsed,
            &[(
                "Drag / update: custom() {~ a \\ b ~} / 2x9",
                &["Drag / property update: custom() {~ a \\ b ~} / sets 2x9"],
            )],
        );
    }

    #[test]
    fn error_columns_count_utf16_code_units() {
        check(
            parsed,
            &[
                (
                    "Dévissé / 2 x 9 ;",
                    &["Dévissé / invalid", "1:16 \";\" => Sets(SetItem)"],
                ),
                (
                    "Drag 🛷 / 2 x 9 ;",
                    &["Drag 🛷 / invalid", "1:16 \";\" => Sets(SetItem)"],
                ),
            ],
        );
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
            SectionKind::Empty | SectionKind::Invalid => return,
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

    fn check_printed_header(source: &str, header: &Header) {
        let exercises = header.variants().iter();
        let exercises = exercises.flat_map(|variant| [Some(variant.name()), variant.equipment()]);
        let mut texts = exercises.chain([header.label()]).flatten();
        if texts.any(|text| text.starts_with('\\')) {
            return;
        }
        let printed = header.to_string();
        let parse = parse(&printed);
        let line = parse.tree.lines()[0].exercise().unwrap();
        assert_eq!(
            line.header(),
            Some(header),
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
            let brackets = source.contains(['{', '(']);
            if !brackets && parse.errors.is_empty() {
                let sections = &line.text()[exercise.header_span().end..];
                assert_each_backslash_ends_its_physical_line(source, sections);
            }
            invalid += usize::from(exercise.header().is_none());
            if let Some(header) = exercise.header() {
                check_printed_header(source, header);
            }
            for section in exercise.sections() {
                invalid += usize::from(section.kind() == &SectionKind::Invalid);
                check_printed(source, section.kind());
            }
        }
        let unclosed = Expected::Line(LineExpected::ScriptBlockClose);
        let unclosed = parse
            .errors
            .iter()
            .filter(|e| e.expected == unclosed)
            .count();
        let errors = parse.errors.len();
        assert!(
            (invalid..=invalid + unclosed).contains(&errors),
            "{source:?}"
        );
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

    #[test]
    fn only_spaces_and_tabs_separate_the_parts_of_a_section() {
        check(
            parsed,
            &[
                (
                    "Drag /\u{a0}2x9",
                    &["Drag / invalid", "1:6 \"\\u{a0}\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9\u{a0}40s",
                    &["Drag / invalid", "1:10 \"\\u{a0}\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9 40s\u{b}",
                    &["Drag / invalid", "1:14 \"\\u{b}\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9 / progress:\u{a0}lp(5lb)",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:22 \"\\u{a0}\" => Property(Progression)",
                    ],
                ),
                (
                    "Drag / 2x9 \\\u{a0}\n/ 40s",
                    &[
                        "Drag / invalid",
                        "invalid / wide 40s",
                        "1:12 \"\\u{a0}\" => Exercise(LineBreakAfterContinuation)",
                        "2:0 \"/\" => Header(ExerciseName)",
                    ],
                ),
                (
                    "Drag / 2x9 / used: none\u{feff}",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:23 \"\\u{feff}\" => Property(UsedNone)",
                    ],
                ),
                (
                    "Drag / 2x9 / superset: A\u{a0}",
                    &["Drag / sets 2x9 / property superset: A\u{a0}"],
                ),
                (
                    "Drag / 2x9 (\u{a0}top\u{a0}) (\u{a0})",
                    &["Drag / sets 2x9 (\u{a0}top\u{a0}) (\u{a0})"],
                ),
                (
                    "Drag / ...\u{a0}Sled Push\u{feff}",
                    &["Drag / reuse ...Sled Push"],
                ),
            ],
        );
    }

    #[test]
    fn a_count_and_an_x_need_reps_right_after() {
        check(
            parsed,
            &[
                (
                    "Drag / 3x",
                    &["Drag / invalid", "1:9 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3 x",
                    &["Drag / invalid", "1:10 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x  ",
                    &["Drag / invalid", "1:9 \" \" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x / 40s",
                    &[
                        "Drag / invalid / wide 40s",
                        "1:9 \" \" => Number(WholeNumber)",
                    ],
                ),
                (
                    "Drag / 3xy",
                    &["Drag / invalid", "1:9 \"y\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x 40s",
                    &["Drag / invalid", "1:12 \"s\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9 / 3x",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:15 \"\" => Number(WholeNumber)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_continuation_that_ends_the_text_is_an_error_immediately_after_it() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9 \\",
                    &[
                        "Drag / invalid",
                        "1:12 \"\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9\\",
                    &[
                        "Drag / invalid",
                        "1:11 \"\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\ \t",
                    &[
                        "Drag / invalid",
                        "1:12 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\\n/ 40s \\",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "2:7 \"\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 (a\\",
                    &["Drag / invalid", "1:14 \"\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (a \\",
                    &["Drag / invalid", "1:13 \" \" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (ab\\\n/ 40s",
                    &["Drag / invalid", "1:15 \"\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (\\\n/ 40s",
                    &["Drag / invalid", "1:12 \"\\\\\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / progress: lp(5lb \\",
                    &[
                        "Drag / invalid",
                        "1:23 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                ("Drag / 2x9 \\\n", &["Drag / sets 2x9"]),
                ("Drag / 2x9 \\\n\n", &["Drag / sets 2x9"]),
            ],
        );
    }

    #[test]
    fn a_backslash_that_no_line_break_follows_is_an_error_immediately_after_it() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9 \\ @8",
                    &[
                        "Drag / invalid",
                        "1:12 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\ @8\n",
                    &[
                        "Drag / invalid",
                        "1:13 \"@\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\ @8\nSled / 1x1",
                    &[
                        "Drag / invalid",
                        "Sled / sets 1x1",
                        "1:12 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\ \\",
                    &[
                        "Drag / invalid",
                        "1:13 \"\\\\\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\\\",
                    &[
                        "Drag / invalid",
                        "1:12 \"\\\\\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\ #",
                    &[
                        "Drag / invalid",
                        "1:12 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\ #\n",
                    &[
                        "Drag / invalid",
                        "1:12 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9\\ x",
                    &[
                        "Drag / invalid",
                        "1:11 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 @\\8",
                    &[
                        "Drag / invalid",
                        "1:12 \"\\\\\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / tempo: a \\ / 2x9",
                    &[
                        "Drag / invalid / sets 2x9",
                        "1:17 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / progress: lp(5lb \\ , 2)",
                    &[
                        "Drag / invalid",
                        "1:24 \"\\\\\" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / progress: lp(5lb \\",
                    &[
                        "Drag / invalid",
                        "1:23 \" \" => Exercise(LineBreakAfterContinuation)",
                    ],
                ),
                (
                    "Drag / progress: lp(5lb \\\n",
                    &[
                        "Drag / invalid",
                        "1:23 \" \" => Exercise(ContinuationOutsideBrackets)",
                    ],
                ),
                (
                    "Drag / progress: lp(5lb \\\nSled / 1x1",
                    &[
                        "Drag / invalid",
                        "1:23 \" \" => Exercise(ContinuationOutsideBrackets)",
                    ],
                ),
                (
                    "Drag / progress: lp(5lb \\\n, 2)",
                    &[
                        "Drag / invalid",
                        "1:24 \"\\\\\" => Exercise(ContinuationOutsideBrackets)",
                    ],
                ),
                (
                    "Drag / progress: lp(5lb, \\\n 2)",
                    &[
                        "Drag / invalid",
                        "1:25 \"\\\\\" => Exercise(ContinuationOutsideBrackets)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn the_line_after_a_continuation_starts_with_a_slash() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9 \\\n@8",
                    &[
                        "Drag / invalid",
                        "2:0 \"@\" => Exercise(SectionAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\\r\n  @8",
                    &[
                        "Drag / invalid",
                        "2:0 \" \" => Exercise(SectionAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 2x9 \\\n x",
                    &[
                        "Drag / invalid",
                        "2:0 \" \" => Exercise(SectionAfterContinuation)",
                    ],
                ),
                (
                    "Drag / 3 \\\n x8",
                    &["Drag / invalid", "1:8 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x \\\n8",
                    &["Drag / invalid", "1:9 \" \" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 2x9 \\\n\\\n/ 40s",
                    &[
                        "Drag / invalid / wide 40s",
                        "2:0 \"\\\\\" => Exercise(SectionAfterContinuation)",
                    ],
                ),
                ("Drag / 2x9 \\\n  / @8", &["Drag / sets 2x9 / wide @8"]),
            ],
        );
    }

    #[test]
    fn an_unclosed_script_block_leaves_the_errors_before_it() {
        check(
            parsed,
            &[
                (
                    "Drag ( / 2x9 {~ x",
                    &[
                        "invalid",
                        "1:5 \"(\" => Header(NameText)",
                        "1:13 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag / 2x9 x / progress: custom() {~ x",
                    &[
                        "Drag / invalid / invalid",
                        "1:11 \"x\" => Sets(SetItem)",
                        "1:35 \"~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag / progress: lp(5lb) extra {~ x",
                    &[
                        "Drag / invalid",
                        "1:25 \"extra\" => Exercise(SectionEnd)",
                        "1:31 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag / id: tags(1) {~ x",
                    &["Drag / invalid", "1:20 \"~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / tempo: a {~ x",
                    &["Drag / invalid", "1:17 \"~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / used: none {~ x",
                    &["Drag / invalid", "1:18 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / warmup: abc {~ x",
                    &["Drag / invalid", "1:19 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / superset: a {~ x",
                    &["Drag / invalid", "1:19 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / progress: lp(5lb, {~ x",
                    &["Drag / invalid", "1:25 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag {~ x",
                    &["invalid", "1:5 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / 2x9 {~ x",
                    &["Drag / invalid", "1:11 \"{~\" => Line(ScriptBlockClose)"],
                ),
            ],
        );
    }

    #[test]
    fn an_unclosed_script_block_in_a_header_follows_the_rules_of_a_header() {
        check(
            parsed,
            &[
                (
                    "Drag {~ x",
                    &["invalid", "1:5 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "top: Drag {~ x",
                    &["invalid", "1:10 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "top: lp() {~ x",
                    &[
                        "invalid",
                        "1:7 \"(\" => Header(NameText)",
                        "1:10 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "top: Drag extra {~ x",
                    &["invalid", "1:16 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "progress: custom() {~ x",
                    &[
                        "invalid",
                        "1:16 \"(\" => Header(NameText)",
                        "1:19 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "top: Drag [2] {~ x",
                    &["invalid", "1:14 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "top: Drag [2] extra {~ x",
                    &[
                        "invalid",
                        "1:13 \" \" => Header(HeaderEnd)",
                        "1:20 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "top: Drag [x {~",
                    &[
                        "invalid",
                        "1:11 \"x\" => Header(Position)",
                        "1:13 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag | {~ x",
                    &["invalid", "1:7 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "top: Drag(a {~ / 2x9",
                    &[
                        "invalid",
                        "1:9 \"(\" => Header(NameText)",
                        "1:12 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag {~ ~} {~ x",
                    &[
                        "invalid",
                        "1:5 \"{\" => Header(NameText)",
                        "1:11 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_backslash_before_an_unclosed_script_block_is_reported_first() {
        check(
            parsed,
            &[
                (
                    "Drag \\ {~ x",
                    &[
                        "invalid",
                        "1:5 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                        "1:7 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag\\ {~ x",
                    &["invalid", "1:6 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "a: \\ Drag {~ x",
                    &[
                        "invalid",
                        "1:3 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                        "1:10 \"{~\" => Line(ScriptBlockClose)",
                    ],
                ),
                (
                    "Drag / progress: lp(5lb) \\ {~ x",
                    &["Drag / invalid", "1:27 \"{~\" => Line(ScriptBlockClose)"],
                ),
                (
                    "Drag / 3x3 \\ {~ x",
                    &["Drag / invalid", "1:13 \"{~\" => Line(ScriptBlockClose)"],
                ),
            ],
        );
    }

    #[test]
    fn a_backslash_after_whitespace_in_a_header_is_reported_after_one_that_is_text() {
        check(
            parsed,
            &[
                (
                    "Drag\\ \\\n/ 2x9",
                    &[
                        "invalid / sets 2x9",
                        "1:6 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                (
                    "Drag\\ x \\ / 2x9",
                    &[
                        "invalid / sets 2x9",
                        "1:8 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                (
                    "top: Drag\\ , sled \\\n/ 2x9",
                    &[
                        "invalid / sets 2x9",
                        "1:18 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                ("Drag\\\\ / 2x9", &["Drag\\\\ / sets 2x9"]),
            ],
        );
    }

    #[test]
    fn a_backslash_immediately_after_header_text_ends_its_line() {
        check(
            parsed,
            &[
                ("Drag\\\nRow / 2x9", &["Drag\\", "Row / sets 2x9"]),
                (
                    "Drag\\\n / 2x9",
                    &[
                        "Drag\\",
                        "invalid / sets 2x9",
                        "2:1 \"/\" => Header(ExerciseName)",
                    ],
                ),
                (
                    "Drag\\\n[1-2] / 2x2",
                    &[
                        "Drag\\",
                        "invalid / sets 2x2",
                        "2:0 \"[\" => Header(ExerciseName)",
                    ],
                ),
                (
                    "Drag\\\n, sled / 1x1",
                    &[
                        "Drag\\",
                        "invalid / sets 1x1",
                        "2:0 \",\" => Header(ExerciseName)",
                    ],
                ),
                ("Drag\\ \nRow / 1x1", &["Drag\\", "Row / sets 1x1"]),
                (
                    "Drag \\\nRow / 1x1",
                    &[
                        "invalid / sets 1x1",
                        "1:5 \"\\\\\" => Exercise(SectionBeforeContinuation)",
                    ],
                ),
                ("Drag / 3x5\\\n/ 60s", &["Drag / sets 3x5 / wide 60s"]),
                (
                    "Drag, sled\\\n/ 1x1",
                    &[
                        "Drag, sled\\",
                        "invalid / sets 1x1",
                        "2:0 \"/\" => Header(ExerciseName)",
                    ],
                ),
                (
                    "Drag\\\r\n/ 1x1",
                    &[
                        "Drag\\",
                        "invalid / sets 1x1",
                        "2:0 \"/\" => Header(ExerciseName)",
                    ],
                ),
            ],
        );
    }
}
