//! Collects descriptions and notes preceding an exercise, week, or day line,
//! and parses each description.
//!
//! # Rules
//!
//! - **(doc)** Consecutive `//` lines form a single description. Multiple
//!   descriptions may precede a line, separated by empty lines.
//!   **(observed)** Whitespace-only lines separate descriptions as well.
//! - **(doc)** A `///` line is a private note, never a description.
//!   **(pending)** Whether a note between two `//` lines splits them. Until
//!   then, it does: a note closes the open description.
//! - **(doc)** Descriptions attach to the exercise, week, or day line below
//!   them. Notes attach the same way. (Our own choice for notes.)
//!   **(pending)** Whether descriptions attach across blank lines between the
//!   last description and that line. Until then, they do.
//! - **(observed)** Above a week or day line, an empty line doesn't separate
//!   descriptions: the `//` lines on either side form a single description
//!   joined by a space. Any number of blank lines and notes between `//` lines
//!   are merged the same way, so a week or day line has at most one
//!   description. (Our own choice for the space, the number of blank lines,
//!   and the notes.)
//!   **(pending)** Whether upstream joins the text with a space or a line
//!   break, and how it handles a note there.
//! - **(doc)** The rules below for `!`, an empty `//`, and reuse are defined
//!   for exercise lines; they apply identically to the single description of a
//!   week or day line. (Our own choice.)
//!   **(pending)** Whether upstream interprets `!`, an empty `//`, and a reuse
//!   above a week or day line the same way it does above an exercise line.
//! - Descriptions and notes appearing after the final exercise, week, or day
//!   line attach to nothing and emit no diagnostics, even for a malformed
//!   reuse. (Our own choice.) **(pending)** Whether upstream accepts them
//!   silently.
//! - A line's text begins after its leading indentation, its marker, and at
//!   most one following space or tab; the remainder is preserved verbatim.
//!   Consecutive lines within a description are joined with `\n`. (Our own
//!   choice.)
//! - **(doc)** `!` marks the current description. It must be the first
//!   non-whitespace character after `//` on the description's first line, and
//!   is stripped along with one following space or tab. Text may follow `!`
//!   directly without whitespace; a `!` on a subsequent line is ordinary text.
//!   (Our own choice for the whitespace before the `!`, the text straight
//!   after it, and the later lines.)
//!   **(pending)** Whether upstream allows these.
//!   Every marked description retains its flag; determining which description
//!   is current when none or several are marked is left to the resolver.
//! - **(doc)** An empty `//` prevents an earlier description from carrying
//!   forward. A single-line description containing only whitespace after its
//!   marker becomes [`DescriptionContent::Empty`]. A multi-line description of
//!   whitespace-only lines is also empty, as is one containing only whitespace
//!   after its `!`. A whitespace-only line remains part of the text when
//!   another line in the same description contains text. (Our own choice for
//!   these three.)
//!   **(pending)** What upstream does with each of them.
//! - **(doc)** A description whose first line begins with `...` reuses the
//!   description of another exercise line, specified with reuse section
//!   syntax. Because text starts after any `!`, a reuse may also be marked as
//!   current. Whitespace may precede `...`, a `\` terminates the reuse (since a
//!   description line spans one physical line), and a `...` starting a later
//!   line is ordinary text. (Our own choice for these four.)
//!   **(pending)** Whether upstream allows them.
//! - Only whitespace may follow a reuse on its line or on subsequent lines of
//!   the description; any other text produces an error where it begins. An
//!   error within or after a reuse turns the description into
//!   [`DescriptionContent::Invalid`], and each description emits at most one
//!   diagnostic. (Our own choice.)
//!   **(observed)** Trailing text after a reuse prevents the description from
//!   being reused.
//!   **(pending)** Whether upstream reports an error for it, and how it
//!   handles a malformed reuse. Until then, these are reported as errors.
//! - **(observed)** Description and note lines each span a single physical
//!   line, as tokenized by the line layer.

use std::fmt;
use std::mem;
use std::ops::Range;

use crate::reuse::{self, Reuse};
use crate::scan::{Cursor, SyntaxError, utf16_len};

/// Syntax elements expected by the description parser when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptionExpected {
    /// The end of a description following a reuse reference.
    ReuseEnd,
}

impl fmt::Display for DescriptionExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ReuseEnd => "the end of the description after the reuse",
        })
    }
}

/// Descriptions and notes attached to an exercise, week, or day line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotations {
    descriptions: Vec<Description>,
    notes: Vec<Note>,
}

impl Annotations {
    /// The attached descriptions, in source order.
    pub fn descriptions(&self) -> &[Description] {
        &self.descriptions
    }

    /// The attached private notes, in source order.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }
}

/// A description composed of one or more consecutive `//` lines. Above a week
/// or day line, this spans all preceding `//` lines regardless of intervening
/// blank lines or notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    lines: Range<usize>,
    current: bool,
    content: DescriptionContent,
}

impl Description {
    /// The index range of this description's lines within
    /// [`Tree::lines`](crate::Tree::lines). Above a week or day line, the
    /// range also includes any blank lines and notes between its `//` lines.
    pub fn lines(&self) -> Range<usize> {
        self.lines.clone()
    }

    /// Whether a leading `!` marks this as the current description.
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// The parsed content of this description.
    pub fn content(&self) -> &DescriptionContent {
        &self.content
    }
}

/// The parsed content of a description.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DescriptionContent {
    /// Markdown text with consecutive lines joined by `\n`. Above a week or
    /// day line, a single space joins text across gaps.
    Text(String),
    /// A reference reusing the description of another exercise line.
    Reuse(DescriptionReuse),
    /// Whitespace only, preventing an earlier description from carrying
    /// forward.
    Empty,
    /// A malformed reuse reference that produced a diagnostic.
    Invalid,
}

/// A reuse reference inside a description, along with its source text and
/// column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescriptionReuse {
    target: Reuse,
    text: String,
    column: u32,
}

impl DescriptionReuse {
    pub(crate) fn new(target: Reuse, text: String, column: u32) -> Self {
        Self {
            target,
            text,
            column,
        }
    }

    /// The referenced exercise line.
    pub fn target(&self) -> &Reuse {
        &self.target
    }

    /// The raw reuse text as written, with surrounding whitespace trimmed.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The 0-based column of the leading `...` on the description's first
    /// line, measured in UTF-16 code units.
    pub fn column(&self) -> u32 {
        self.column
    }
}

/// A private `///` note, which never serves as a description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    line: usize,
    text: String,
}

impl Note {
    /// The index of this note's line within
    /// [`Tree::lines`](crate::Tree::lines).
    pub fn line(&self) -> usize {
        self.line
    }

    /// The note's text after stripping leading indentation, the `///` marker,
    /// and at most one following space or tab.
    pub fn text(&self) -> &str {
        &self.text
    }
}

struct DescriptionLine<'a> {
    index: usize,
    offset: usize,
    text: &'a str,
    after_gap: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gap {
    SeparatesDescriptions,
    JoinsDescriptions,
}

#[derive(Default)]
pub(crate) struct Pending<'a> {
    lines: Vec<DescriptionLine<'a>>,
    notes: Vec<Note>,
    open: bool,
}

impl<'a> Pending<'a> {
    pub(crate) fn description(&mut self, index: usize, offset: usize, text: &'a str) {
        let after_gap = !mem::replace(&mut self.open, true);
        self.lines.push(DescriptionLine {
            index,
            offset,
            text,
            after_gap,
        });
    }

    pub(crate) fn note(&mut self, index: usize, line: &str) {
        self.gap();
        let start = text_start(line, marker_end(line, "///"));
        self.notes.push(Note {
            line: index,
            text: line[start..].to_owned(),
        });
    }

    pub(crate) fn gap(&mut self) {
        self.open = false;
    }

    pub(crate) fn take(&mut self, gap: Gap) -> (Annotations, Vec<SyntaxError>) {
        self.open = false;
        let mut descriptions: Vec<Description> = Vec::new();
        let mut errors = Vec::new();
        for line in self.lines.drain(..) {
            let after = marker_end(line.text, "//");
            let error = match descriptions.last_mut() {
                Some(open) if gap == Gap::JoinsDescriptions || !line.after_gap => {
                    let separator = if line.after_gap { ' ' } else { '\n' };
                    later_line(open, &line, after, separator)
                }
                _ => {
                    let (description, error) = first_line(line.index, line.text, after);
                    descriptions.push(description);
                    error
                }
            };
            errors.extend(error.map(|error| SyntaxError {
                start: line.offset + error.start,
                end: line.offset + error.end,
                ..error
            }));
        }
        for description in &mut descriptions {
            let content = &description.content;
            if matches!(content, DescriptionContent::Text(text) if text.trim().is_empty()) {
                description.content = DescriptionContent::Empty;
            }
        }
        let annotations = Annotations {
            descriptions,
            notes: mem::take(&mut self.notes),
        };
        (annotations, errors)
    }
}

fn first_line(index: usize, line: &str, after: usize) -> (Description, Option<SyntaxError>) {
    let unindented = line[after..].trim_start();
    let marked = unindented.starts_with('!');
    let start = if marked {
        text_start(line, line.len() - unindented.len() + 1)
    } else {
        text_start(line, after)
    };
    let rest = line[start..].trim_start();
    let (content, error) = if rest.starts_with("...") {
        match reuse(line, line.len() - rest.len()) {
            Ok(reuse) => (DescriptionContent::Reuse(reuse), None),
            Err(error) => (DescriptionContent::Invalid, Some(error)),
        }
    } else {
        (DescriptionContent::Text(line[start..].to_owned()), None)
    };
    let description = Description {
        lines: index..index + 1,
        current: marked,
        content,
    };
    (description, error)
}

fn later_line(
    open: &mut Description,
    line: &DescriptionLine<'_>,
    after: usize,
    separator: char,
) -> Option<SyntaxError> {
    open.lines.end = line.index + 1;
    match &mut open.content {
        DescriptionContent::Text(text) => {
            text.push(separator);
            text.push_str(&line.text[text_start(line.text, after)..]);
            None
        }
        DescriptionContent::Reuse(_) => {
            let error = trailing(line.text, after);
            if error.is_some() {
                open.content = DescriptionContent::Invalid;
            }
            error
        }
        DescriptionContent::Empty | DescriptionContent::Invalid => None,
    }
}

fn reuse(line: &str, start: usize) -> Result<DescriptionReuse, SyntaxError> {
    let end = line[start..].find('\\').map_or(line.len(), |at| start + at);
    let mut c = Cursor::new(line, start, end);
    let target = reuse::parse(&mut c)?;
    if let Some(error) = trailing(line, c.pos()) {
        return Err(error);
    }
    let text = line[start..c.pos()].trim_end().to_owned();
    let column = u32::try_from(utf16_len(&line[..start])).unwrap_or(u32::MAX);
    Ok(DescriptionReuse::new(target, text, column))
}

fn trailing(line: &str, from: usize) -> Option<SyntaxError> {
    let rest = line[from..].trim_start();
    (!rest.is_empty())
        .then(|| SyntaxError::at(line, line.len() - rest.len(), DescriptionExpected::ReuseEnd))
}

fn marker_end(line: &str, marker: &str) -> usize {
    line.len() - line.trim_start().len() + marker.len()
}

fn text_start(line: &str, at: usize) -> usize {
    at + usize::from(line[at..].starts_with([' ', '\t']))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exercise::tests::byte_at_column;
    use crate::{Expected, HeaderExpected, LineKind, ReuseExpected, parse};

    fn annotations(source: &str) -> Annotations {
        let parse = parse(source);
        assert_eq!(parse.errors, [], "{source:?}");
        parse
            .tree
            .lines()
            .last()
            .unwrap()
            .annotations()
            .unwrap()
            .clone()
    }

    fn descriptions(source: &str) -> Vec<(Range<usize>, bool, DescriptionContent)> {
        annotations(source)
            .descriptions()
            .iter()
            .map(|d| (d.lines(), d.is_current(), d.content().clone()))
            .collect()
    }

    fn notes(source: &str) -> Vec<(usize, String)> {
        annotations(source)
            .notes()
            .iter()
            .map(|note| (note.line(), note.text().to_owned()))
            .collect()
    }

    fn first_content(source: &str) -> DescriptionContent {
        let parse = parse(source);
        let annotations = parse.tree.lines().last().unwrap().annotations().unwrap();
        annotations.descriptions()[0].content().clone()
    }

    fn written_reuses(source: &str) -> Vec<DescriptionReuse> {
        annotations(source)
            .descriptions()
            .iter()
            .filter_map(|description| match description.content() {
                DescriptionContent::Reuse(reuse) => Some(reuse.clone()),
                _ => None,
            })
            .collect()
    }

    fn reuses(source: &str) -> Vec<String> {
        let reuses = written_reuses(source).into_iter();
        reuses.map(|reuse| reuse.target().to_string()).collect()
    }

    fn errors(source: &str) -> Vec<(usize, usize, String, Expected)> {
        parse(source)
            .errors
            .into_iter()
            .map(|error| (error.line, error.column, error.found, error.expected))
            .collect()
    }

    fn text(text: &str) -> DescriptionContent {
        DescriptionContent::Text(text.to_owned())
    }

    fn reuse_end(line: usize, column: usize, found: &str) -> (usize, usize, String, Expected) {
        let expected = Expected::Description(DescriptionExpected::ReuseEnd);
        (line, column, found.to_owned(), expected)
    }

    #[test]
    fn consecutive_description_lines_are_one_description() {
        assert_eq!(
            descriptions("// Drive with the legs.\n//   Keep the hips low.\nSled Push / 3x8"),
            [(
                0..2,
                false,
                text("Drive with the legs.\n  Keep the hips low.")
            )]
        );
    }

    #[test]
    fn an_empty_or_whitespace_only_line_separates_descriptions() {
        assert_eq!(
            descriptions("// Easy pace.\n\n// Hard pace.\n \t\n// Walk back.\nHill Sprint / 6x1"),
            [
                (0..1, false, text("Easy pace.")),
                (2..3, false, text("Hard pace.")),
                (4..5, false, text("Walk back.")),
            ]
        );
    }

    #[test]
    fn descriptions_attach_to_the_exercise_week_or_day_line_below_them() {
        let source = "// Base block.\n# Base\n// Pull day.\n## Pull\n// Grip.\nFarmer Walk / 3x8\nRing Dip / 3x8";
        let parse = parse(source);
        assert_eq!(parse.errors, []);
        let attached: Vec<_> = parse
            .tree
            .lines()
            .iter()
            .map(|line| {
                let descriptions = line.annotations()?.descriptions().iter();
                Some(descriptions.map(|d| d.content().clone()).collect())
            })
            .collect();
        assert_eq!(
            attached,
            [
                None,
                Some(vec![text("Base block.")]),
                None,
                Some(vec![text("Pull day.")]),
                None,
                Some(vec![text("Grip.")]),
                Some(vec![]),
            ]
        );
    }

    #[test]
    fn notes_attach_to_the_exercise_week_or_day_line_below_them() {
        let source = "/// Four weeks.\n# Base\n/// Swap if sore.\n\n/// Bring chalk.\n## Pull\n/// Straps.\nFarmer Walk / 3x8\nRing Dip / 3x8";
        let parse = parse(source);
        assert_eq!(parse.errors, []);
        let attached: Vec<_> = parse
            .tree
            .lines()
            .iter()
            .map(|line| {
                let notes = line.annotations()?.notes().iter();
                Some(notes.map(|note| (note.line(), note.text())).collect())
            })
            .collect();
        assert_eq!(
            attached,
            [
                None,
                Some(vec![(0, "Four weeks.")]),
                None,
                None,
                None,
                Some(vec![(2, "Swap if sore."), (4, "Bring chalk.")]),
                None,
                Some(vec![(6, "Straps.")]),
                Some(vec![]),
            ]
        );
    }

    #[test]
    fn a_week_or_day_line_joins_the_descriptions_above_it_with_a_space() {
        for heading in ["# Base", "## Pull"] {
            let source = format!("// Build slowly.\n// Sleep well.\n\n \n// Test week.\n{heading}");
            assert_eq!(
                descriptions(&source),
                [(0..5, false, text("Build slowly.\nSleep well. Test week."))]
            );
        }
    }

    #[test]
    fn a_note_does_not_split_the_description_of_a_week_or_day_line() {
        for heading in ["# Base", "## Pull"] {
            let source = format!("// Deload.\n/// Check with the coach.\n// Go easy.\n{heading}");
            assert_eq!(
                descriptions(&source),
                [(0..3, false, text("Deload. Go easy."))]
            );
            assert_eq!(notes(&source), [(1, "Check with the coach.".to_owned())]);
        }
    }

    #[test]
    fn the_mark_empty_and_reuse_rules_apply_to_week_and_day_lines() {
        for heading in ["# Base", "## Pull"] {
            let one = |above: &str| descriptions(&format!("{above}\n{heading}")).remove(0);
            assert_eq!(one("// ! Test week."), (0..1, true, text("Test week.")));
            assert_eq!(one("//\n\n// "), (0..3, false, DescriptionContent::Empty));
            assert_eq!(
                one("// Deload.\n\n// ! ...Sled Push"),
                (0..3, false, text("Deload. ! ...Sled Push"))
            );
            let reuse = format!("//! ...Sled Push[2]\n\n//\n{heading}");
            assert_eq!(reuses(&reuse), ["...Sled Push[2]"]);
            assert!(descriptions(&reuse)[0].1);
            let invalid = format!("// ...Sled Push\n\n// More.\n{heading}");
            assert_eq!(errors(&invalid), [reuse_end(3, 3, "More.")]);
            assert_eq!(first_content(&invalid), DescriptionContent::Invalid);
        }
    }

    #[test]
    fn descriptions_attach_across_blank_lines() {
        assert_eq!(
            descriptions("// Grip.\n\n  \nFarmer Walk / 3x8"),
            [(0..1, false, text("Grip."))]
        );
    }

    #[test]
    fn a_note_ends_the_open_description() {
        let source = "// Grip.\n/// Ask about straps.\n// Breathe.\nFarmer Walk / 3x8";
        assert_eq!(
            descriptions(source),
            [
                (0..1, false, text("Grip.")),
                (2..3, false, text("Breathe."))
            ]
        );
        assert_eq!(notes(source), [(1, "Ask about straps.".to_owned())]);
    }

    #[test]
    fn a_note_keeps_its_text_and_is_never_a_description() {
        let source =
            "/// ...Sled Push [x]\n///\tChalk up.\n  ///Ask first.\n////\n///\nRing Dip / 3x8";
        assert_eq!(descriptions(source), []);
        let expected = [
            (0, "...Sled Push [x]"),
            (1, "Chalk up."),
            (2, "Ask first."),
            (3, "/"),
            (4, ""),
        ];
        assert_eq!(
            notes(source),
            expected.map(|(line, text)| (line, text.to_owned()))
        );
    }

    #[test]
    fn a_line_drops_its_indent_its_marker_and_one_space_or_tab() {
        assert_eq!(
            descriptions("  //  Two spaces. \n\n\t//\tTab.\n\n//None.\nRow / 3x8"),
            [
                (0..1, false, text(" Two spaces. ")),
                (2..3, false, text("Tab.")),
                (4..5, false, text("None.")),
            ]
        );
    }

    #[test]
    fn a_bang_on_the_first_line_marks_the_current_description() {
        assert_eq!(
            descriptions("// Light.\n\n  //  !\tHeavy.\n// ! Not a mark.\nRing Dip / 3x8"),
            [
                (0..1, false, text("Light.")),
                (2..4, true, text("Heavy.\n! Not a mark.")),
            ]
        );
    }

    #[test]
    fn text_may_follow_the_bang_with_no_space() {
        assert_eq!(
            descriptions("//!Brace.\n\n// ![grip](hook.png)\nRing Dip / 3x8"),
            [
                (0..1, true, text("Brace.")),
                (2..3, true, text("[grip](hook.png)")),
            ]
        );
    }

    #[test]
    fn every_marked_description_keeps_its_mark() {
        let source = "// Light.\n\n// ! Heavy.\n\n//! Max.\nRow / 3x8";
        let current: Vec<_> = descriptions(source).into_iter().map(|d| d.1).collect();
        assert_eq!(current, [false, true, true]);
    }

    #[test]
    fn a_description_of_only_whitespace_is_empty() {
        assert_eq!(
            descriptions("//\n//   \n\n// !\n\n//\t! \t\n\n// \nRing Dip / 3x8"),
            [
                (0..2, false, DescriptionContent::Empty),
                (3..4, true, DescriptionContent::Empty),
                (5..6, true, DescriptionContent::Empty),
                (7..8, false, DescriptionContent::Empty),
            ]
        );
    }

    #[test]
    fn a_whitespace_only_line_among_text_lines_is_part_of_the_text() {
        assert_eq!(
            descriptions("//\n// Grip.\n//  \n// Hold.\n//\nRing Dip / 3x8"),
            [(0..5, false, text("\nGrip.\n \nHold.\n"))]
        );
    }

    #[test]
    fn a_description_may_reuse_the_description_of_another_exercise() {
        let source = "// ...Sled Push\n\n// ! ...heavy: Farmer Walk[2:3]\n\n//   ...Ring Dip [3]  \n\n//...Hill Sprint\n\n// Not ...a reuse.\nRow / 3x8";
        assert_eq!(
            reuses(source),
            [
                "...Sled Push",
                "...heavy: Farmer Walk[2:3]",
                "...Ring Dip[3]",
                "...Hill Sprint"
            ]
        );
        let marked: Vec<_> = descriptions(source).into_iter().map(|d| d.1).collect();
        assert_eq!(marked, [false, true, false, false, false]);
    }

    #[test]
    fn a_reuse_keeps_its_text_and_its_column_in_utf16_code_units() {
        let cases = [
            ("// ...Sled Push", "...Sled Push", 3),
            ("//...Sled Push", "...Sled Push", 2),
            (
                "\t //  ! ...  Sled Push[ 2 : 1 ]  ",
                "...  Sled Push[ 2 : 1 ]",
                8,
            ),
            ("\u{2003}// ...🛷 : Sled", "...🛷 : Sled", 4),
        ];
        for (line, text, column) in cases {
            let reuses = written_reuses(&format!("{line}\r\nRow"));
            let found: Vec<_> = reuses.iter().map(|r| (r.text(), r.column())).collect();
            assert_eq!(found, [(text, column)], "{line:?}");
        }
    }

    #[test]
    fn three_dots_that_start_a_later_line_are_text() {
        assert_eq!(
            descriptions("// Grip.\n// ...Sled Push [x]\nRow / 3x8"),
            [(0..2, false, text("Grip.\n...Sled Push [x]"))]
        );
    }

    #[test]
    fn only_whitespace_may_follow_a_reuse_on_its_line() {
        let cases = [
            ("// ...Sled Push [2] now\nRow / 3x8", 20, "now"),
            ("// ...Sled } \nRow / 3x8", 11, "}"),
            ("// ...Sled Push \\\nRow / 3x8", 16, "\\"),
            ("// ...heavy\\: Sled\nRow / 3x8", 11, "\\"),
        ];
        for (source, column, found) in cases {
            assert_eq!(errors(source), [reuse_end(1, column, found)], "{source:?}");
            assert_eq!(first_content(source), DescriptionContent::Invalid);
        }
    }

    #[test]
    fn only_whitespace_may_follow_a_reuse_on_later_lines() {
        let source = "// ...Sled Push\n//\n//   \n// Keep low.\n// ! More.\nRow / 3x8";
        assert_eq!(errors(source), [reuse_end(4, 3, "Keep")]);
        let parse = parse(source);
        let description = &parse.tree.lines()[5].annotations().unwrap().descriptions()[0];
        assert_eq!(
            (description.lines(), description.content()),
            (0..5, &DescriptionContent::Invalid)
        );
        assert_eq!(
            reuses("// ...Sled Push\n//\n// \t\nRow / 3x8"),
            ["...Sled Push"]
        );
    }

    #[test]
    fn a_reuse_error_makes_the_description_invalid_and_is_reported_once() {
        let cases = [
            (
                "// ...Sled [x] more\n// More.\nRow / 3x8",
                (1, 12, "x", ReuseExpected::Day),
            ),
            ("// ...\nRow / 3x8", (1, 6, "", ReuseExpected::ExerciseName)),
            (
                "// ...Sled [2\\]\nRow / 3x8",
                (1, 13, "\\", ReuseExpected::DayEnd),
            ),
        ];
        for (source, (line, column, found, expected)) in cases {
            assert_eq!(
                errors(source),
                [(line, column, found.to_owned(), Expected::Reuse(expected))],
                "{source:?}"
            );
            assert_eq!(first_content(source), DescriptionContent::Invalid);
        }
    }

    #[test]
    fn annotations_after_the_last_line_attach_to_nothing_and_give_no_error() {
        let parse = parse("Row / 3x8\n// ...Sled [x]\n/// Late.\n// Spare.");
        assert_eq!(parse.errors, []);
        let lines = parse.tree.lines();
        let row = lines[0].annotations().unwrap();
        assert_eq!((row.descriptions(), row.notes()), (&[][..], &[][..]));
        assert!(lines[1..].iter().all(|line| line.annotations().is_none()));
    }

    #[test]
    fn errors_in_descriptions_come_before_errors_in_the_line_that_takes_them() {
        assert_eq!(
            errors("// ...Sled [1] x\n\nRow |"),
            [
                reuse_end(1, 15, "x"),
                (
                    3,
                    5,
                    String::new(),
                    Expected::Header(HeaderExpected::ExerciseName)
                ),
            ]
        );
    }

    #[test]
    fn crlf_endings_are_not_part_of_the_text() {
        let source = "// Grip.\r\n// Hold.\r\n\r\n// ...Sled [1] x\r\n/// Late.\r\nRow / 3x8\r\n";
        assert_eq!(errors(source), [reuse_end(4, 15, "x")]);
        let parse = parse(source);
        let annotations = parse.tree.lines()[5].annotations().unwrap();
        let contents: Vec<_> = annotations
            .descriptions()
            .iter()
            .map(Description::content)
            .collect();
        assert_eq!(
            contents,
            [&text("Grip.\nHold."), &DescriptionContent::Invalid]
        );
        assert_eq!(annotations.notes()[0].text(), "Late.");
    }

    fn check_description(source: &str) {
        let parse = parse(source);
        let lines = parse.tree.lines();
        assert_eq!(lines[0].kind(), LineKind::Description, "{source:?}");
        let descriptions = lines[1].annotations().unwrap().descriptions();
        assert_eq!(descriptions.len(), 1, "{source:?}");
        let content = descriptions[0].content();
        let invalid = content == &DescriptionContent::Invalid;
        assert_eq!(parse.errors.len(), usize::from(invalid), "{source:?}");
        let physical = source.split('\n').next().unwrap();
        for error in &parse.errors {
            assert_eq!(error.line, 1, "{source:?}");
            let at = byte_at_column(physical, error.column);
            assert!(physical[at..].starts_with(&error.found), "{source:?}");
        }
        if let DescriptionContent::Reuse(reuse) = content {
            let at = byte_at_column(physical, usize::try_from(reuse.column()).unwrap());
            assert_eq!(physical[at..].trim_end(), reuse.text(), "{source:?}");
            let printed = reuse.target().to_string();
            let target = reuse.target().clone();
            let expected = DescriptionReuse::new(target, printed.clone(), 3);
            let reparsed = parse_description(&format!("// {printed}\nRow"));
            assert_eq!(reparsed, DescriptionContent::Reuse(expected), "{source:?}");
        }
    }

    fn parse_description(source: &str) -> DescriptionContent {
        let parse = parse(source);
        assert_eq!(parse.errors, [], "{source:?}");
        let annotations = parse.tree.lines()[1].annotations().unwrap();
        annotations.descriptions()[0].content().clone()
    }

    #[test]
    fn every_short_description_parses_or_reports_one_error_at_found_text() {
        let alphabet = [
            '.', '!', '[', ']', ':', '1', ' ', '\t', '\\', '}', 'a', ',', 'é',
        ];
        let mut source = String::new();
        for prefix in ["//", "//..."] {
            for len in 0..=5 {
                for mut n in 0..alphabet.len().pow(len) {
                    source.clear();
                    source.push_str(prefix);
                    for _ in 0..len {
                        source.push(alphabet[n % alphabet.len()]);
                        n /= alphabet.len();
                    }
                    source.push_str("\nRow");
                    check_description(&source);
                }
            }
        }
    }
}
