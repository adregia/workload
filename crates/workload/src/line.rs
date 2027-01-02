//! Splits program source into classified logical lines that format back to
//! the original text verbatim.
//!
//! # Rules
//!
//! - A physical line terminates at `\n` or `\r\n`; a bare `\r` is ordinary
//!   text. (Our own choice.) **(pending)** Probes suggest that upstream
//!   treats a bare `\r` as a line break (open question 83).
//! - **(doc)** The first physical line of a logical line determines its kind,
//!   tested in this order: empty or whitespace-only is [`LineKind::Blank`],
//!   `///` is [`LineKind::Note`], `//` is [`LineKind::Description`], `##` is
//!   [`LineKind::Day`], `#` is [`LineKind::Week`], and anything else is
//!   [`LineKind::Exercise`]. No space is required after a marker.
//!   **(observed)** Spaces, tabs, and carriage returns may precede a marker,
//!   and `###` starts a day (just like `##`). A line containing only those
//!   characters is blank. Any other Unicode whitespace (a no-break space, a
//!   vertical tab, an em space, and so on) is text, so a line that contains
//!   or starts with one is an exercise line.
//! - **(observed)** Week, day, description, and note lines each span a single
//!   physical line: any `\` or `{~` within them is treated as ordinary text.
//! - **(doc)** An exercise line whose final character before its line break is
//!   `\` joins with the next physical line, regardless of how that line
//!   starts. Both the `\` and the line break remain in the logical line's text.
//!   **(observed)** Spaces and tabs may follow the `\`. A `\` that ends the
//!   text, with no line break after it, is an error immediately after the
//!   `\`. A `\` followed by a line break and nothing else is accepted.
//!   (Upstream accepts it too, and then fails to read back the day that it
//!   stored: a recorded decision of the oracle comparison.)
//!   **(observed)** A heading on the next line is joined like any other line,
//!   and an empty next line is accepted.
//!   **(observed)** In the header (before the line's first `/`), a `\`
//!   directly after text is part of that text and doesn't join lines: the
//!   logical line ends at that line break.
//! - **(doc)** In an exercise line, `{~` opens a script block and the first
//!   following `~}` closes it.
//!   **(observed)** `{~}` isn't closed, whereas `{~~}` is. A `~}` inside a
//!   script comment still closes the block, leaving any later `~}` as stray
//!   text that produces an error where the parser of its segment puts it (at
//!   the `}` when the `~}` starts a line). Every line break inside the block
//!   belongs to the same logical line, and a trailing `\` inside the block has
//!   no special meaning. A single logical line may contain multiple blocks.
//!   Once a block closes, the rest of the physical line follows the
//!   continuation and script block rules again.
//! - An unclosed script block extends to the end of the input and emits
//!   exactly one [`Diagnostic`] of its own. (Our own choice.) **(observed)**
//!   That diagnostic points to the `~` of its `{~` when a function call
//!   comes directly before the block in a property value (for any key except
//!   `warmup` and `superset`), with at most whitespace between them, and to
//!   the `{` otherwise. A `\` between the call and the block puts it at the
//!   `{`.
//! - **(observed)** A diagnostic's line is the 1-based physical line number,
//!   and its column is the 0-based offset from the start of that physical line.
//!   **(observed)** Columns are measured in UTF-16 code units, so characters
//!   outside the Basic Multilingual Plane (such as emoji) count as two units.
//! - Each exercise line is parsed into an [`ExerciseLine`]. An unclosed `{~`
//!   consumes the remainder of its header or section; that header or section
//!   isn't parsed, and the unclosed block is reported once. Any errors in
//!   preceding segments are preserved. (Our own choice.) The exercise module
//!   lists the errors that are still reported from the unparsed segment.
//! - **(doc)** Each exercise, week, and day line attaches the descriptions
//!   written above it as [`Annotations`], along with any notes. (Our own
//!   choice for the notes.) Other line kinds carry no annotations; see the
//!   annotation module for the attachment and parsing rules.
//! - A leading front matter block is a Workload extension (our own choice):
//!   an opening physical line at the very start of the document consisting of
//!   `---` followed only by spaces or tabs, zero or more opaque UTF-8 lines,
//!   and a closing line consisting of `---` followed only by spaces or tabs.
//!   - In [`ParseMode::Extended`], a closed front matter block is accepted as
//!     a single [`LineKind::FrontMatter`] logical line, and an opening `---`
//!     with no closing `---` consumes the rest of the input and emits a single
//!     [`LineExpected::FrontMatterClose`] diagnostic at line 1, column 0.
//!   - In [`ParseMode::Strict`] (the default), a closed front matter block is
//!     rejected with a single [`LineExpected::NoFrontMatter`] diagnostic at
//!     line 1, column 0 while still consuming the block as
//!     [`LineKind::FrontMatter`] so the rest of the program parses without
//!     cascading errors. An unclosed leading `---` in strict mode falls
//!     through to normal line classification, preserving strict compatibility
//!     with upstream Liftoscript.

use std::fmt;
use std::ops::Range;

use crate::annotation::{Annotations, Gap, Pending};
use crate::diagnostic::{Diagnostic, Locator};
use crate::exercise::{self, ExerciseExpected, ExerciseLine, LineEnd};
use crate::property::BeforeScript;
use crate::scan::{SyntaxError, Trimmed, is_space, script_block_end};

/// Controls whether Workload extensions beyond strict Liftoscript
/// compatibility are accepted during parsing.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ParseMode {
    /// Strict Liftoscript compatibility mode (the default). Front matter is
    /// rejected.
    #[default]
    Strict,
    /// Extended mode, accepting a leading `---` front matter block before the
    /// program body.
    Extended,
}

/// Syntax elements expected by the line layer when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineExpected {
    /// A closing `~}` for a script block that was opened but never closed.
    ScriptBlockClose,
    /// A closing `---` line for a front matter block opened at the start of
    /// the document in extended mode.
    FrontMatterClose,
    /// A program without front matter when parsing in strict mode.
    NoFrontMatter,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `line.script-block-close`.
    LineExpected {
        ScriptBlockClose => "line.script-block-close",
        FrontMatterClose => "line.front-matter-close",
        NoFrontMatter => "line.no-front-matter",
    }
}

impl fmt::Display for LineExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ScriptBlockClose => "`~}` to close the script block",
            Self::FrontMatterClose => "`---` to close the front matter block",
            Self::NoFrontMatter => {
                "a program without front matter (front matter requires extended mode)"
            }
        })
    }
}

/// Splits `source` into classified logical lines in [`ParseMode::Strict`],
/// parses each exercise line, and attaches preceding descriptions and notes to
/// the line below them. Any errors encountered are collected in
/// [`Parse::errors`].
pub fn parse(source: &str) -> Parse {
    parse_with_mode(source, ParseMode::Strict)
}

/// Splits `source` into classified logical lines using the specified
/// [`ParseMode`], parses each exercise line, and attaches preceding
/// descriptions and notes to the line below them. Any errors encountered are
/// collected in [`Parse::errors`].
pub fn parse_with_mode(source: &str, mode: ParseMode) -> Parse {
    let mut lines = Vec::new();
    let mut errors = Vec::new();
    let mut locator = Locator::new(source);
    let mut pending = Pending::default();
    let mut start = 0;
    if let Some((line, error, end)) = front_matter_line(source, mode) {
        if let Some(expected) = error {
            errors.push(locator.diagnostic(0, FENCE.len(), expected.into()));
        }
        lines.push(line);
        start = end;
    }
    // `start`, `end`, and `open` are places in the source. The parsers of a
    // line count from the start of the line's text.
    while start < source.len() {
        let physical_end = physical_line_end(source, start);
        let kind = classify(split_ending(&source[start..physical_end]).0);
        let (end, unclosed) = match kind {
            LineKind::Exercise => match exercise_line_end(source, start) {
                Ok(end) => (end, None),
                Err(UnclosedBlock { open }) => (source.len(), Some(open)),
            },
            _ => (physical_end, None),
        };
        let (text, ending) = split_ending(&source[start..end]);
        let index = lines.len();
        let annotations = match kind {
            LineKind::Blank | LineKind::FrontMatter => {
                pending.gap();
                None
            }
            LineKind::Note => {
                pending.note(index, text);
                None
            }
            LineKind::Description => {
                pending.description(index, text);
                None
            }
            LineKind::Week | LineKind::Day | LineKind::Exercise => {
                let gap = match kind {
                    LineKind::Exercise => Gap::SeparatesDescriptions,
                    _ => Gap::JoinsDescriptions,
                };
                Some(pending.take(gap))
            }
        };
        let mut exercise = None;
        if kind == LineKind::Exercise {
            let line_end = match (unclosed, ending) {
                (Some(open), _) => LineEnd::UnclosedBlock(open - start),
                (None, LineEnding::Eof) => LineEnd::Text,
                (None, _) if end == source.len() => LineEnd::LastBreak,
                (None, _) => LineEnd::Break,
            };
            let (parsed, mut line_errors) = exercise::parse(text, line_end);
            if let Some(open) = unclosed {
                line_errors.extend(unclosed_block_errors(text, open - start));
            }
            for error in line_errors {
                let (from, to) = (start + error.start, start + error.end);
                errors.push(locator.diagnostic(from, to, error.expected));
            }
            exercise = Some(parsed);
        }
        lines.push(Line {
            kind,
            text: text.to_owned(),
            ending,
            exercise,
            annotations,
            front_matter: None,
        });
        start = end;
    }
    Parse {
        tree: Tree { lines, mode },
        errors,
    }
}

/// The `---` that opens and closes a front matter block.
const FENCE: &str = "---";

/// The line that a front matter block at the start of the source makes, the
/// error at its opening `---` if it has one, and where the block ends.
fn front_matter_line(source: &str, mode: ParseMode) -> Option<(Line, Option<LineExpected>, usize)> {
    let (end, body, error) = match (mode, scan_front_matter(source)?) {
        (ParseMode::Extended, FrontMatterScan::Closed { end, body }) => (end, Some(body), None),
        (ParseMode::Extended, FrontMatterScan::Unclosed) => {
            (source.len(), None, Some(LineExpected::FrontMatterClose))
        }
        (ParseMode::Strict, FrontMatterScan::Closed { end, .. }) => {
            (end, None, Some(LineExpected::NoFrontMatter))
        }
        (ParseMode::Strict, FrontMatterScan::Unclosed) => return None,
    };
    let (text, ending) = split_ending(&source[..end]);
    let line = Line {
        kind: LineKind::FrontMatter,
        text: text.to_owned(),
        ending,
        exercise: None,
        annotations: None,
        front_matter: body.map(|body| source[body].to_owned()),
    };
    Some((line, error, end))
}

/// The errors of a line whose `{~` at `open` is never closed: one where text
/// follows a function call before the block, and then the block's own, which
/// starts at the `~` when a call comes directly before the block and at the
/// `{` otherwise.
fn unclosed_block_errors(text: &str, open: usize) -> Vec<SyntaxError> {
    let mut errors = Vec::new();
    let before = exercise::before_script(text, open);
    if let BeforeScript::Text(extra) = before {
        errors.push(SyntaxError::at(text, extra, ExerciseExpected::SectionEnd));
    }
    let after_brace = open + "{".len();
    errors.push(SyntaxError {
        start: if matches!(before, BeforeScript::Call) {
            after_brace
        } else {
            open
        },
        end: open + "{~".len(),
        expected: LineExpected::ScriptBlockClose.into(),
    });
    errors
}

enum FrontMatterScan {
    Closed { end: usize, body: Range<usize> },
    Unclosed,
}

fn scan_front_matter(source: &str) -> Option<FrontMatterScan> {
    let first_end = physical_line_end(source, 0);
    let (first_line, first_ending) = split_ending(&source[..first_end]);
    if !is_front_matter_fence(first_line) {
        return None;
    }
    if first_ending == LineEnding::Eof {
        return Some(FrontMatterScan::Unclosed);
    }
    let body_start = first_end;
    let mut pos = first_end;
    while pos < source.len() {
        let line_end = physical_line_end(source, pos);
        let (physical, _) = split_ending(&source[pos..line_end]);
        if is_front_matter_fence(physical) {
            return Some(FrontMatterScan::Closed {
                end: line_end,
                body: body_start..pos,
            });
        }
        pos = line_end;
    }
    Some(FrontMatterScan::Unclosed)
}

fn is_front_matter_fence(physical: &str) -> bool {
    physical
        .strip_prefix(FENCE)
        .is_some_and(|rest| rest.bytes().all(|b| b == b' ' || b == b'\t'))
}

fn physical_line_end(source: &str, start: usize) -> usize {
    source[start..]
        .find('\n')
        .map_or(source.len(), |at| start + at + 1)
}

fn exercise_line_end(source: &str, start: usize) -> Result<usize, UnclosedBlock> {
    let bytes = source.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        match &bytes[i..] {
            [b'{', b'~', ..] => {
                i = script_block_end(source, i + 2).ok_or(UnclosedBlock { open: i })?;
                continue;
            }
            [b'\n', ..] => {
                let joined = &source[start..i];
                let physical = joined.rsplit_once('\n').map_or(joined, |(_, last)| last);
                let Some(before) = physical.before_spaces().strip_suffix('\\') else {
                    return Ok(i + 1);
                };
                // In a header, a `\` immediately after text is part of that
                // text.
                let in_header = !joined.contains('/');
                if in_header && before.ends_with(|c: char| !is_space(c)) {
                    return Ok(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    Ok(source.len())
}

struct UnclosedBlock {
    open: usize,
}

fn split_ending(segment: &str) -> (&str, LineEnding) {
    if let Some(text) = segment.strip_suffix("\r\n") {
        (text, LineEnding::CrLf)
    } else if let Some(text) = segment.strip_suffix('\n') {
        (text, LineEnding::Lf)
    } else {
        (segment, LineEnding::Eof)
    }
}

/// The result of parsing a program: its logical line tree and all diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parse {
    /// The parsed logical lines, covering the entire input.
    pub tree: Tree,
    /// Diagnostics collected in source order.
    pub errors: Vec<Diagnostic>,
}

/// The logical lines of a source program, in source order.
///
/// Formatting a `Tree` with [`fmt::Display`] reproduces the input byte for
/// byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    lines: Vec<Line>,
    mode: ParseMode,
}

impl Tree {
    /// The logical lines in source order.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The [`ParseMode`] used to parse this tree.
    pub fn mode(&self) -> ParseMode {
        self.mode
    }
}

impl fmt::Display for Tree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.lines
            .iter()
            .try_for_each(|line| write!(f, "{}{}", line.text, line.ending.as_str()))
    }
}

/// A logical line, consisting of one or more physical lines joined by line
/// continuations or script blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    kind: LineKind,
    text: String,
    ending: LineEnding,
    exercise: Option<ExerciseLine>,
    annotations: Option<Annotations>,
    front_matter: Option<String>,
}

impl Line {
    /// The classification of this logical line.
    pub fn kind(&self) -> LineKind {
        self.kind
    }

    /// The full logical line without its trailing line break. Internal line
    /// breaks (following a `\` continuation or inside a script block) are
    /// preserved verbatim.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The line ending that terminates this line.
    pub fn ending(&self) -> LineEnding {
        self.ending
    }

    /// The parsed structure of an exercise line, or `None` for other line
    /// kinds.
    pub fn exercise(&self) -> Option<&ExerciseLine> {
        self.exercise.as_ref()
    }

    /// The descriptions and notes attached from above an exercise, week, or
    /// day line, or `None` for other line kinds.
    pub fn annotations(&self) -> Option<&Annotations> {
        self.annotations.as_ref()
    }

    /// The raw UTF-8 body between the opening and closing `---` fences of a
    /// valid [`LineKind::FrontMatter`] block in extended mode, or `None` for
    /// other lines and rejected or unclosed front matter.
    pub fn front_matter(&self) -> Option<&str> {
        self.front_matter.as_deref()
    }
}

/// The classification of a logical line, determined by the start of its first
/// physical line.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// A leading `---` front matter block.
    FrontMatter,
    /// Empty or containing only whitespace.
    Blank,
    /// Begins with `#` (after optional leading whitespace).
    Week,
    /// Begins with `##` (after optional leading whitespace).
    Day,
    /// Begins with `///` (after optional leading whitespace).
    Note,
    /// Begins with `//` (after optional leading whitespace).
    Description,
    /// Any other line.
    Exercise,
}

fn classify(physical: &str) -> LineKind {
    let unindented = physical.after_spaces();
    if unindented.is_empty() {
        LineKind::Blank
    } else if unindented.starts_with("///") {
        LineKind::Note
    } else if unindented.starts_with("//") {
        LineKind::Description
    } else if unindented.starts_with("##") {
        LineKind::Day
    } else if unindented.starts_with('#') {
        LineKind::Week
    } else {
        LineKind::Exercise
    }
}

/// The line break terminating a logical line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    /// No line break; occurs only on the final line when the input doesn't end
    /// with a newline.
    Eof,
    /// Unix newline (`\n`).
    Lf,
    /// Windows newline (`\r\n`).
    CrLf,
}

impl LineEnding {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Eof => "",
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LineEnding::{CrLf, Eof, Lf};
    use super::LineKind::*;
    use super::*;
    use crate::{ExerciseExpected, Expected, HeaderExpected};
    use std::ops::Range;

    fn assert_lines(source: &str, expected: &[(LineKind, &str, LineEnding)]) {
        assert_lines_and_errors(source, expected, &[]);
    }

    fn assert_lines_and_errors(
        source: &str,
        expected: &[(LineKind, &str, LineEnding)],
        errors: &[Diagnostic],
    ) {
        let parse = parse(source);
        assert_eq!(parse.errors, errors, "{source:?}");
        let actual: Vec<_> = parse
            .tree
            .lines()
            .iter()
            .map(|line| (line.kind(), line.text(), line.ending()))
            .collect();
        assert_eq!(actual, expected);
        assert_eq!(parse.tree.to_string(), source);
    }

    fn unclosed_blocks(parse: &Parse) -> Vec<&Diagnostic> {
        parse
            .errors
            .iter()
            .filter(|error| error.expected == Expected::Line(LineExpected::ScriptBlockClose))
            .collect()
    }

    fn unclosed_at(line: usize, column: usize) -> Diagnostic {
        Diagnostic {
            line,
            column,
            found: "{~".to_owned(),
            expected: Expected::Line(LineExpected::ScriptBlockClose),
            week: None,
        }
    }

    #[test]
    fn empty_input_has_no_lines() {
        assert_lines("", &[]);
    }

    #[test]
    fn last_line_without_a_break_has_no_ending() {
        assert_lines(
            "Hill Sprint\nBear Crawl",
            &[(Exercise, "Hill Sprint", Lf), (Exercise, "Bear Crawl", Eof)],
        );
    }

    #[test]
    fn crlf_endings_are_kept() {
        assert_lines(
            "# Base\r\n## Push\r\nRing Dip\r\n",
            &[
                (Week, "# Base", CrLf),
                (Day, "## Push", CrLf),
                (Exercise, "Ring Dip", CrLf),
            ],
        );
    }

    #[test]
    fn lone_carriage_return_is_text() {
        assert_lines("Ring\rDip\n", &[(Exercise, "Ring\rDip", Lf)]);
    }

    #[test]
    fn continuation_chain_joins_into_one_line() {
        assert_lines(
            "Sled Push / 2x9 \\\n  / 40s \\\r\n  / @8\nPlank",
            &[
                (Exercise, "Sled Push / 2x9 \\\n  / 40s \\\r\n  / @8", Lf),
                (Exercise, "Plank", Eof),
            ],
        );
    }

    #[test]
    fn whitespace_after_backslash_still_continues() {
        assert_lines(
            "Sled Push / 2x9 \\ \t\n  / 40s \\  \r\n  / @8\nPlank",
            &[
                (
                    Exercise,
                    "Sled Push / 2x9 \\ \t\n  / 40s \\  \r\n  / @8",
                    Lf,
                ),
                (Exercise, "Plank", Eof),
            ],
        );
    }

    #[test]
    fn a_blank_continued_line_ends_the_logical_line() {
        assert_lines(
            "Row / 2x9 \\\n\n# Base\nLunge / 2x9 \\\r\n \t\r\n## Pull\n",
            &[
                (Exercise, "Row / 2x9 \\\n", Lf),
                (Week, "# Base", Lf),
                (Exercise, "Lunge / 2x9 \\\r\n \t", CrLf),
                (Day, "## Pull", Lf),
            ],
        );
    }

    #[test]
    fn backslash_before_the_last_line_break_is_not_an_error() {
        assert_lines("Plank / 1x1 \\\n", &[(Exercise, "Plank / 1x1 \\", Lf)]);
        assert_lines("Plank / 1x1 \\\r\n", &[(Exercise, "Plank / 1x1 \\", CrLf)]);
        assert_lines(
            "Plank / 1x1 \\\n\n## Rest",
            &[(Exercise, "Plank / 1x1 \\\n", Lf), (Day, "## Rest", Eof)],
        );
    }

    #[test]
    fn backslash_that_ends_the_text_is_an_error_immediately_after_it() {
        for (source, column) in [("Plank / 1x1 \\", 13), ("Plank / 1x1\\ \t", 12)] {
            let parse = parse(source);
            let positions: Vec<_> = parse.errors.iter().map(|e| (e.line, e.column)).collect();
            assert_eq!(positions, [(1, column)], "{source:?}");
            assert_eq!(parse.tree.to_string(), source);
        }
    }

    #[test]
    fn script_block_spans_lines() {
        assert_lines(
            "Farmer Walk / update: custom() {~\n  laps += 1\r\n~} / 2x9\nPlank\n",
            &[
                (
                    Exercise,
                    "Farmer Walk / update: custom() {~\n  laps += 1\r\n~} / 2x9",
                    Lf,
                ),
                (Exercise, "Plank", Lf),
            ],
        );
    }

    #[test]
    fn two_script_blocks_on_one_line() {
        assert_lines(
            "Farmer Walk / update: custom() {~ a\n~} / progress: custom() {~\nb ~}\nPlank",
            &[
                (
                    Exercise,
                    "Farmer Walk / update: custom() {~ a\n~} / progress: custom() {~\nb ~}",
                    Lf,
                ),
                (Exercise, "Plank", Eof),
            ],
        );
    }

    #[test]
    fn continuation_after_a_block_closes() {
        assert_lines(
            "Farmer Walk / update: custom() {~\n~} \\\n/ 2x9\nPlank",
            &[
                (
                    Exercise,
                    "Farmer Walk / update: custom() {~\n~} \\\n/ 2x9",
                    Lf,
                ),
                (Exercise, "Plank", Eof),
            ],
        );
    }

    #[test]
    fn backslash_inside_a_block_has_no_special_meaning() {
        assert_lines(
            "Farmer Walk / update: custom() {~ a \\\n~}\nPlank / update: custom() {~ b \\~}\nSit-up",
            &[
                (Exercise, "Farmer Walk / update: custom() {~ a \\\n~}", Lf),
                (Exercise, "Plank / update: custom() {~ b \\~}", Lf),
                (Exercise, "Sit-up", Eof),
            ],
        );
    }

    #[test]
    fn a_block_needs_a_close_after_its_open() {
        let parse = parse("Plank {~}\nSit-up");
        assert_eq!(parse.errors, [unclosed_at(1, 6)]);
        assert_eq!(parse.tree.lines().len(), 1);
        assert_lines(
            "Plank / update: custom() {~~}\nSit-up",
            &[
                (Exercise, "Plank / update: custom() {~~}", Lf),
                (Exercise, "Sit-up", Eof),
            ],
        );
    }

    #[test]
    fn a_close_inside_a_script_comment_still_ends_the_block() {
        let source = "Plank / update: custom() {~\n// hold ~}\n~}";
        let parse = parse(source);
        let texts: Vec<_> = parse.tree.lines().iter().map(Line::text).collect();
        assert_eq!(texts, ["Plank / update: custom() {~\n// hold ~}", "~}"]);
        assert_eq!(
            parse.errors,
            [Diagnostic {
                line: 3,
                column: 1,
                found: "}".to_owned(),
                expected: Expected::Header(HeaderExpected::NameText),
                week: None,
            }]
        );
    }

    #[test]
    fn markers_need_no_space_and_longer_markers_win() {
        assert_lines_and_errors(
            "///n\n//d\n###D\n##D\n#W\n/2x9\nx#\n",
            &[
                (Note, "///n", Lf),
                (Description, "//d", Lf),
                (Day, "###D", Lf),
                (Day, "##D", Lf),
                (Week, "#W", Lf),
                (Exercise, "/2x9", Lf),
                (Exercise, "x#", Lf),
            ],
            &[
                Diagnostic {
                    line: 6,
                    column: 0,
                    found: "/".to_owned(),
                    expected: Expected::Header(HeaderExpected::ExerciseName),
                    week: None,
                },
                Diagnostic {
                    line: 7,
                    column: 1,
                    found: "#".to_owned(),
                    expected: Expected::Header(HeaderExpected::NameText),
                    week: None,
                },
            ],
        );
    }

    #[test]
    fn markers_may_be_indented() {
        assert_lines(
            " # Base\n\t## Pull\n  // d\n\t/// n\n  Row",
            &[
                (Week, " # Base", Lf),
                (Day, "\t## Pull", Lf),
                (Description, "  // d", Lf),
                (Note, "\t/// n", Lf),
                (Exercise, "  Row", Eof),
            ],
        );
    }

    #[test]
    fn lines_of_spaces_tabs_and_carriage_returns_are_blank() {
        assert_lines(
            "\n  \n\t \r\n\r\r\n# Base",
            &[
                (Blank, "", Lf),
                (Blank, "  ", Lf),
                (Blank, "\t ", CrLf),
                (Blank, "\r", CrLf),
                (Week, "# Base", Eof),
            ],
        );
    }

    #[test]
    fn other_unicode_whitespace_is_text() {
        let parse = parse("\u{a0}\n\u{2003}# Base\n\u{b}// Slow\n\u{feff}");
        let kinds: Vec<_> = parse.tree.lines().iter().map(Line::kind).collect();
        assert_eq!(kinds, [Exercise; 4]);
    }

    #[test]
    fn only_exercise_lines_join() {
        assert_lines(
            "# a \\\n ## b {~\n// c \\\n// d {~\n/// e \\\n/// f {~\nRow\n",
            &[
                (Week, "# a \\", Lf),
                (Day, " ## b {~", Lf),
                (Description, "// c \\", Lf),
                (Description, "// d {~", Lf),
                (Note, "/// e \\", Lf),
                (Note, "/// f {~", Lf),
                (Exercise, "Row", Lf),
            ],
        );
    }

    #[test]
    fn an_exercise_line_joins_whatever_follows() {
        assert_lines_and_errors(
            "Row / 2x9 \\\n# Base\nLunge / update: custom() {~\n// c\n~}\n# Peak",
            &[
                (Exercise, "Row / 2x9 \\\n# Base", Lf),
                (Exercise, "Lunge / update: custom() {~\n// c\n~}", Lf),
                (Week, "# Peak", Eof),
            ],
            &[Diagnostic {
                line: 2,
                column: 0,
                found: "#".to_owned(),
                expected: Expected::Exercise(ExerciseExpected::SectionAfterContinuation),
                week: None,
            }],
        );
    }

    #[test]
    fn unclosed_block_is_one_error_at_its_opening() {
        let source = "# Base\nPlank\n  Sit-up {~ a\nb {~ ~ }\n// c\n";
        let parse = parse(source);
        assert_eq!(parse.errors, [unclosed_at(3, 9)]);
        let kinds: Vec<_> = parse.tree.lines().iter().map(Line::kind).collect();
        assert_eq!(kinds, [Week, Exercise, Exercise]);
        assert_eq!(
            parse.tree.lines()[2].text(),
            "  Sit-up {~ a\nb {~ ~ }\n// c"
        );
        assert_eq!(parse.tree.to_string(), source);
    }

    #[test]
    fn error_column_counts_utf16_units_after_crlf() {
        let parse = parse("Plank\r\nDéveloppé 🛷 {~ x");
        assert_eq!(parse.errors, [unclosed_at(2, 13)]);
    }

    const ALPHABET: [char; 11] = ['\\', '\n', '\r', '{', '~', '}', '/', '#', ' ', 'a', 'é'];
    const MAX_LEN: u32 = 6;

    #[test]
    fn every_short_input_round_trips() {
        let mut source = String::new();
        for len in 0..=MAX_LEN {
            for mut n in 0..ALPHABET.len().pow(len) {
                source.clear();
                for _ in 0..len {
                    source.push(ALPHABET[n % ALPHABET.len()]);
                    n /= ALPHABET.len();
                }
                check_lossless(&source);
            }
        }
    }

    #[test]
    fn every_short_front_matter_input_round_trips() {
        const FM_ALPHABET: [char; 6] = ['-', ' ', '\t', '\n', '\r', 'a'];
        let mut source = String::new();
        for len in 0..=7_u32 {
            for mut n in 0..FM_ALPHABET.len().pow(len) {
                source.clear();
                for _ in 0..len {
                    source.push(FM_ALPHABET[n % FM_ALPHABET.len()]);
                    n /= FM_ALPHABET.len();
                }
                check_lossless(&source);
            }
        }
    }

    #[test]
    fn every_short_sequence_of_lines_round_trips() {
        let pieces = [
            "// Grip.",
            "//! ...Sled [1] x",
            "/// Chalk.",
            "",
            "# Base",
            "## Pull",
            "Row / 3x8",
        ];
        let mut source = String::new();
        for len in 0..=5 {
            for mut n in 0..pieces.len().pow(len) {
                source.clear();
                for _ in 0..len {
                    source.push_str(pieces[n % pieces.len()]);
                    source.push('\n');
                    n /= pieces.len();
                }
                check_lossless(&source);
                check_description_errors(&source);
            }
        }
        let fm_pieces = ["---", "--- ", "----", "a: 1", "", "# Base", "Row / 3x8"];
        for len in 0..=4 {
            for mut n in 0..fm_pieces.len().pow(len) {
                source.clear();
                for _ in 0..len {
                    source.push_str(fm_pieces[n % fm_pieces.len()]);
                    source.push('\n');
                    n /= fm_pieces.len();
                }
                check_lossless(&source);
            }
        }
    }

    fn check_description_errors(source: &str) {
        assert_eq!(parse(source).errors, [], "{source:?}");
    }

    fn check_lossless(source: &str) {
        for mode in [ParseMode::Strict, ParseMode::Extended] {
            check_lossless_in_mode(source, mode);
        }
    }

    fn check_lossless_in_mode(source: &str, mode: ParseMode) {
        let parse = parse_with_mode(source, mode);
        assert_eq!(parse.tree.to_string(), source);

        let lines = parse.tree.lines();
        let mut rest = source;
        for (index, line) in lines.iter().enumerate() {
            rest = rest.strip_prefix(line.text()).unwrap();
            let ending = match line.ending() {
                Eof => {
                    assert_eq!(index, lines.len() - 1, "{source:?}");
                    assert!(!line.text().is_empty(), "{source:?}");
                    ""
                }
                Lf => "\n",
                CrLf => "\r\n",
            };
            rest = rest.strip_prefix(ending).unwrap();
        }
        assert_eq!(rest, "");

        let unclosed = unclosed_blocks(&parse);
        assert!(unclosed.len() <= 1, "{source:?}");
        for error in unclosed {
            let physical = source.split('\n').nth(error.line - 1).unwrap();
            let at = crate::testing::byte_at_column(physical, error.column);
            assert!(physical[at..].starts_with("{~"), "{source:?}");
        }
        check_annotations(source, lines);
        crate::testing::assert_errors_are_in_source_order(source, &parse.errors);
    }

    fn check_annotations(source: &str, lines: &[Line]) {
        let mut above = 0..0;
        for (index, line) in lines.iter().enumerate() {
            above.end = index;
            let takes = matches!(line.kind(), Week | Day | Exercise);
            assert_eq!(line.annotations().is_some(), takes, "{source:?}");
            let Some(annotations) = line.annotations() else {
                continue;
            };
            let descriptions = annotations.descriptions();
            let gap = match line.kind() {
                Exercise => Gap::SeparatesDescriptions,
                _ => {
                    assert!(descriptions.len() <= 1, "{source:?}");
                    Gap::JoinsDescriptions
                }
            };
            assert_descriptions_are_in_order_and_never_touch(source, descriptions, &above);
            for description in descriptions {
                assert_description_holds_only_its_lines(source, lines, description.lines(), gap);
            }
            for note in annotations.notes() {
                assert!(above.contains(&note.line()), "{source:?}");
                assert_eq!(lines[note.line()].kind(), Note, "{source:?}");
            }
            assert_no_annotation_line_is_left_out(source, lines, annotations, &above);
            above.start = index + 1;
        }
    }

    fn assert_descriptions_are_in_order_and_never_touch(
        source: &str,
        descriptions: &[crate::Description],
        above: &Range<usize>,
    ) {
        let mut earliest_start = above.start;
        for description in descriptions {
            let range = description.lines();
            assert!(earliest_start <= range.start, "{source:?}");
            assert!(
                range.start < range.end && range.end <= above.end,
                "{source:?}"
            );
            earliest_start = range.end + 1;
        }
    }

    fn assert_description_holds_only_its_lines(
        source: &str,
        lines: &[Line],
        range: Range<usize>,
        gap: Gap,
    ) {
        let allowed_inside: &[LineKind] = match gap {
            Gap::SeparatesDescriptions => &[Description],
            Gap::JoinsDescriptions => &[Description, Blank, Note],
        };
        for at in [range.start, range.end - 1] {
            assert_eq!(lines[at].kind(), Description, "{source:?}");
        }
        for at in range {
            assert!(allowed_inside.contains(&lines[at].kind()), "{source:?}");
        }
    }

    fn assert_no_annotation_line_is_left_out(
        source: &str,
        lines: &[Line],
        annotations: &Annotations,
        above: &Range<usize>,
    ) {
        for at in above.clone() {
            let taken = match lines[at].kind() {
                Description => annotations
                    .descriptions()
                    .iter()
                    .any(|description| description.lines().contains(&at)),
                Note => annotations.notes().iter().any(|note| note.line() == at),
                _ => continue,
            };
            assert!(taken, "{source:?}");
        }
    }

    #[test]
    fn front_matter_is_accepted_in_extended_mode_and_preserves_bytes() {
        let source = "--- \t\ntitle: Four-Day Split\nauthor: Coach\n---\n# Base\n## Push\nPlank\n";
        let parsed = parse_with_mode(source, ParseMode::Extended);
        assert_eq!(parsed.errors, []);
        assert_eq!(parsed.tree.mode(), ParseMode::Extended);
        assert_eq!(parsed.tree.to_string(), source);
        let lines = parsed.tree.lines();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].kind(), FrontMatter);
        assert_eq!(
            lines[0].text(),
            "--- \t\ntitle: Four-Day Split\nauthor: Coach\n---"
        );
        assert_eq!(lines[0].ending(), Lf);
        assert_eq!(
            lines[0].front_matter(),
            Some("title: Four-Day Split\nauthor: Coach\n")
        );
        assert_eq!(lines[1].kind(), Week);
        assert_eq!(lines[1].text(), "# Base");
        assert_eq!(lines[1].front_matter(), None);
    }

    #[test]
    fn empty_and_crlf_front_matter_round_trip_in_extended_mode() {
        for (source, expected_body, expected_ending) in [
            ("---\n---", "", Eof),
            ("---\r\n---\r\n", "", CrLf),
            ("---\r\ntitle: Block\r\n---  \r\n", "title: Block\r\n", CrLf),
            ("---\n\n---\n", "\n", Lf),
        ] {
            let parsed = parse_with_mode(source, ParseMode::Extended);
            assert_eq!(parsed.errors, [], "{source:?}");
            assert_eq!(parsed.tree.to_string(), source);
            assert_eq!(parsed.tree.lines().len(), 1);
            assert_eq!(parsed.tree.lines()[0].kind(), FrontMatter);
            assert_eq!(parsed.tree.lines()[0].ending(), expected_ending);
            assert_eq!(parsed.tree.lines()[0].front_matter(), Some(expected_body));
        }
    }

    #[test]
    fn unclosed_front_matter_in_extended_mode_reports_one_error() {
        for (source, ending) in [
            ("---", Eof),
            ("---\n", Lf),
            ("---\ntitle: Draft\n# Base\n", Lf),
        ] {
            let parsed = parse_with_mode(source, ParseMode::Extended);
            assert_eq!(parsed.tree.to_string(), source);
            assert_eq!(parsed.tree.lines().len(), 1);
            assert_eq!(parsed.tree.lines()[0].kind(), FrontMatter);
            assert_eq!(parsed.tree.lines()[0].ending(), ending);
            assert_eq!(parsed.tree.lines()[0].front_matter(), None);
            assert_eq!(
                parsed.errors,
                [Diagnostic {
                    line: 1,
                    column: 0,
                    found: "---".to_owned(),
                    expected: Expected::Line(LineExpected::FrontMatterClose),
                    week: None,
                }],
                "{source:?}"
            );
        }
    }

    #[test]
    fn front_matter_is_rejected_in_strict_mode_without_cascading_errors() {
        let source = "---\ntitle: Four-Day Split\ntags: [a, b]\n---\n# Base\n## Push\nPlank\n";
        let parsed = parse(source);
        assert_eq!(parsed.tree.mode(), ParseMode::Strict);
        assert_eq!(parsed.tree.to_string(), source);
        assert_eq!(parsed.tree.lines()[0].kind(), FrontMatter);
        assert_eq!(parsed.tree.lines()[0].front_matter(), None);
        assert_eq!(parsed.tree.lines()[1].kind(), Week);
        assert_eq!(
            parsed.errors,
            [Diagnostic {
                line: 1,
                column: 0,
                found: "---".to_owned(),
                expected: Expected::Line(LineExpected::NoFrontMatter),
                week: None,
            }]
        );
    }

    #[test]
    fn non_fence_lines_and_unclosed_dashes_in_strict_mode_are_ordinary_lines() {
        for source in [
            " ---\n---\n",
            "----\n---\n",
            "--- title\n---\n",
            "\n---\n---\n",
        ] {
            let parsed = parse_with_mode(source, ParseMode::Extended);
            assert_eq!(parsed.tree.to_string(), source);
            assert_ne!(parsed.tree.lines()[0].kind(), FrontMatter, "{source:?}");
        }
        let strict_unclosed = parse("---\n# Base\n");
        assert_eq!(strict_unclosed.errors, []);
        assert_eq!(strict_unclosed.tree.lines()[0].kind(), Exercise);
        assert_eq!(strict_unclosed.tree.lines()[1].kind(), Week);
    }

    #[test]
    fn diagnostics_after_front_matter_report_accurate_line_numbers() {
        let source = "---\ntitle: Split\n---\n# Base\n## Push\nPlank / 3x\n";
        let parsed = parse_with_mode(source, ParseMode::Extended);
        assert_eq!(parsed.errors.len(), 1);
        assert_eq!(parsed.errors[0].line, 6);
        assert_eq!(parsed.errors[0].column, 10);
    }
}
