//! Collects descriptions and notes preceding an exercise, week, or day line,
//! and parses each description.
//!
//! # Rules
//!
//! - **(doc)** Consecutive `//` lines form a single description. Multiple
//!   descriptions may precede a line, separated by empty lines.
//!   **(observed)** Whitespace-only lines separate descriptions as well.
//! - **(doc)** A `///` line is a private note, never a description.
//!   **(observed)** A note between two `//` lines splits them into two
//!   descriptions.
//! - **(doc)** Descriptions attach to the exercise, week, or day line below
//!   them. Notes attach the same way. (Our own choice for notes.)
//!   **(observed)** They attach across blank lines and notes between the last
//!   description and that line.
//! - Descriptions and notes appearing after the final exercise, week, or day
//!   line attach to nothing. (Our own choice.)
//! - **(observed)** No description is a syntax error. Text that doesn't parse
//!   as a mark or a reuse is the description's text.
//!
//! ## Above an exercise line
//!
//! - **(observed)** A line's text begins after its leading indentation, its
//!   marker, and at most one following space or tab. Whitespace at the end of
//!   a line is dropped. The lines of a description then lose the indentation
//!   common to all of them, and a whitespace-only line doesn't count toward
//!   it. Consecutive lines within a description are joined with `\n`, so a
//!   description of two whitespace-only lines is a line break.
//! - **(doc)** `!` marks the current description. **(observed)** It must be
//!   the first non-whitespace character after `//` on the description's first
//!   line, and is stripped along with one following space or tab. Text may
//!   follow `!` directly without whitespace; a `!` on a subsequent line is
//!   ordinary text. Every marked description retains its flag; determining
//!   which description is current is left to the resolver.
//! - **(doc)** An empty `//` prevents an earlier description from carrying
//!   forward. A description whose text is empty (a single `//` with only
//!   whitespace after it, or after its `!`) becomes
//!   [`DescriptionContent::Empty`]. The resolver decides when it counts.
//! - **(doc)** A description that is a single line beginning with `...` reuses
//!   the description of another exercise line, specified with reuse section
//!   syntax. **(observed)** Whitespace may precede `...`, follow it, precede
//!   the bracket, and surround the numbers in the bracket. The reuse may be
//!   marked as current. A description with a further line, with text after
//!   the reuse, with a malformed bracket, or with a `\` isn't a reuse: it's
//!   text as written. (Our own choice for a `\` anywhere in the line.)
//!
//! ## Above a week or day line
//!
//! - **(observed)** Every `//` line above the heading belongs to its single
//!   description, regardless of any blank lines and notes between them. Each
//!   line's text is trimmed of surrounding whitespace, the lines are joined
//!   with `\n`, and the result is trimmed again. (Our own choice for
//!   whitespace at the start of a line that isn't the first.) An empty result
//!   is [`DescriptionContent::Empty`].
//! - **(observed)** A `!` and a `...` have no meaning there: both are text.
//! - **(observed)** Description and note lines each span a single physical
//!   line, as tokenized by the line layer.

use std::mem;
use std::ops::Range;

use crate::reuse::{self, Reuse};
use crate::scan::{Cursor, Trimmed, is_padding, utf16_len};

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
    /// Markdown text with consecutive lines joined by `\n`.
    Text(String),
    /// A reference reusing the description of another exercise line.
    Reuse(DescriptionReuse),
    /// No text at all, preventing an earlier description from carrying
    /// forward.
    Empty,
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
    pub(crate) fn description(&mut self, index: usize, text: &'a str) {
        let after_gap = !mem::replace(&mut self.open, true);
        self.lines.push(DescriptionLine {
            index,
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

    pub(crate) fn take(&mut self, gap: Gap) -> Annotations {
        self.open = false;
        let lines = mem::take(&mut self.lines);
        let descriptions = match gap {
            Gap::JoinsDescriptions => above_heading(&lines).into_iter().collect(),
            Gap::SeparatesDescriptions => lines
                .chunk_by(|_, next| !next.after_gap)
                .map(above_exercise)
                .collect(),
        };
        Annotations {
            descriptions,
            notes: mem::take(&mut self.notes),
        }
    }
}

fn above_heading(lines: &[DescriptionLine<'_>]) -> Option<Description> {
    let (first, last) = lines.first().zip(lines.last())?;
    let texts: Vec<_> = (lines.iter())
        .map(|line| line.text[marker_end(line.text, "//")..].unpadded())
        .collect();
    Some(Description {
        lines: first.index..last.index + 1,
        current: false,
        content: text_or_empty(texts.join("\n").unpadded()),
    })
}

fn above_exercise(lines: &[DescriptionLine<'_>]) -> Description {
    let first = lines[0].text;
    let after = marker_end(first, "//");
    let unindented = first[after..].trim_start_matches(is_padding);
    let current = unindented.starts_with('!');
    let start = if current {
        text_start(first, first.len() - unindented.len() + 1)
    } else {
        text_start(first, after)
    };
    let range = lines[0].index..lines[lines.len() - 1].index + 1;
    let reuse = if lines.len() == 1 {
        reuse(first, start)
    } else {
        None
    };
    let content = reuse.map_or_else(
        || {
            let after_mark = if current {
                first.len() - unindented.len() + 1
            } else {
                after
            };
            let later = lines[1..].iter().map(|line| {
                let text = line.text;
                text[marker_end(text, "//")..].before_padding()
            });
            let first = first[after_mark..].before_padding();
            let texts: Vec<_> = [first].into_iter().chain(later).collect();
            text_or_empty(&unindented_lines(&texts).join("\n"))
        },
        DescriptionContent::Reuse,
    );
    Description {
        lines: range,
        current,
        content,
    }
}

/// The lines without the indentation common to all of them. A line that
/// contains only whitespace is empty, and doesn't count.
fn unindented_lines<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let indent = |line: &str| line.chars().take_while(|&c| is_padding(c)).count();
    let written = lines.iter().filter(|line| !line.is_empty());
    let shared = written.map(|line| indent(line)).min().unwrap_or(0);
    let unindent = |line: &'a str| {
        let mut characters = line.chars();
        characters.by_ref().take(shared).for_each(drop);
        characters.as_str()
    };
    lines.iter().map(|line| unindent(line)).collect()
}

fn text_or_empty(text: &str) -> DescriptionContent {
    if text.is_empty() {
        DescriptionContent::Empty
    } else {
        DescriptionContent::Text(text.to_owned())
    }
}

/// The reuse that a week's or day's description parses as: one line of reuse
/// syntax, after an optional `!`.
pub(crate) fn reuse_in_heading(text: &str) -> Option<Reuse> {
    let unmarked = text.strip_prefix('!').unwrap_or(text);
    let single_line = !text.contains('\n');
    let reuse = reuse(text, text.len() - unmarked.len()).filter(|_| single_line)?;
    Some(reuse.target().clone())
}

fn reuse(line: &str, start: usize) -> Option<DescriptionReuse> {
    let written = line[start..].unpadded();
    if !written.starts_with("...") || written.contains('\\') {
        return None;
    }
    let start = line.len() - line[start..].trim_start_matches(is_padding).len();
    let mut c = Cursor::new(line, start, line.len());
    let target = reuse::parse(&mut c, false).ok()?;
    if !c.rest().unpadded().is_empty() {
        return None;
    }
    let column = u32::try_from(utf16_len(&line[..start])).unwrap_or(u32::MAX);
    Some(DescriptionReuse::new(target, written.to_owned(), column))
}

fn marker_end(line: &str, marker: &str) -> usize {
    line.len() - line.after_spaces().len() + marker.len()
}

fn text_start(line: &str, at: usize) -> usize {
    at + line[at..]
        .chars()
        .next()
        .filter(|&c| is_padding(c))
        .map_or(0, char::len_utf8)
}

#[cfg(test)]
mod tests {
    use crate::testing::{annotated, check};

    #[test]
    fn consecutive_description_lines_are_one_description_and_blank_lines_separate_descriptions() {
        check(
            annotated,
            &[
                (
                    "// Drive with the legs.\n//   Keep the hips low.\nSled Push / 3x8",
                    &["3: 1..3 Text(\"Drive with the legs.\\n  Keep the hips low.\")"],
                ),
                (
                    "// Easy pace.\n\n// Hard pace.\n \t\n// Walk back.\nHill Sprint / 6x1",
                    &[
                        "6: 1..2 Text(\"Easy pace.\"); 3..4 Text(\"Hard pace.\"); 5..6 Text(\"Walk back.\")",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_note_is_never_a_description_and_ends_the_open_one() {
        check(
            annotated,
            &[
                (
                    "// Grip.\n/// Ask about straps.\n// Breathe.\nRow / 3x8",
                    &[
                        "4: 1..2 Text(\"Grip.\"); 3..4 Text(\"Breathe.\"); note 2 \"Ask about straps.\"",
                    ],
                ),
                (
                    "/// ...Sled Push [x]\n///\tChalk up.\n  ///Ask first.\n////\n///\nRow / 3x8",
                    &[
                        "6: note 1 \"...Sled Push [x]\"; note 2 \"Chalk up.\"; note 3 \"Ask first.\"; note 4 \"/\"; note 5 \"\"",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn descriptions_and_notes_attach_to_the_exercise_week_or_day_line_below_them() {
        check(
            annotated,
            &[
                (
                    "// Base block.\n/// Four weeks.\n# Base\n// Pull day.\n\n/// Bring chalk.\n## Pull\n// Grip.\n\n  \n/// Straps.\nFarmer Walk / 3x8\nRing Dip / 3x8",
                    &[
                        "3: 1..2 Text(\"Base block.\"); note 2 \"Four weeks.\"",
                        "7: 4..5 Text(\"Pull day.\"); note 6 \"Bring chalk.\"",
                        "12: 8..9 Text(\"Grip.\"); note 11 \"Straps.\"",
                    ],
                ),
                ("Row / 3x8\n// ...Sled [x]\n/// Late.\n// Spare.", &[]),
            ],
        );
    }

    #[test]
    fn a_line_drops_its_indent_its_marker_one_space_or_tab_and_its_trailing_whitespace() {
        check(
            annotated,
            &[
                (
                    "  //  Two spaces. \n\n\t//\tTab.\t\n\n//None.\nRow / 3x8",
                    &["6: 1..2 Text(\"Two spaces.\"); 3..4 Text(\"Tab.\"); 5..6 Text(\"None.\")"],
                ),
                (
                    "//\n// Grip.\n//  \n// Hold.\n//\nRow / 3x8",
                    &["6: 1..6 Text(\"\\nGrip.\\n\\nHold.\\n\")"],
                ),
                (
                    "// Grip.\r\n// Hold.\r\n\r\n// Next.\r\n/// Late.\r\nRow / 3x8\r\n",
                    &["6: 1..3 Text(\"Grip.\\nHold.\"); 4..5 Text(\"Next.\"); note 5 \"Late.\""],
                ),
            ],
        );
    }

    #[test]
    fn a_bang_first_on_the_first_line_marks_the_current_description() {
        check(
            annotated,
            &[
                (
                    "// Light.\n\n  //  !\tHeavy.\n// ! Not a mark.\nRow / 3x8",
                    &["5: 1..2 Text(\"Light.\"); 3..5 !Text(\"Heavy.\\n! Not a mark.\")"],
                ),
                (
                    "//!Brace.\n\n// ![grip](hook.png)\n\n//! Max.\nRow / 3x8",
                    &[
                        "6: 1..2 !Text(\"Brace.\"); 3..4 !Text(\"[grip](hook.png)\"); 5..6 !Text(\"Max.\")",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_description_with_no_text_is_empty() {
        check(
            annotated,
            &[
                (
                    "//\n\n// !\n\n//\t! \t\n\n// \nRow / 3x8",
                    &["8: 1..2 Empty; 3..4 !Empty; 5..6 !Empty; 7..8 Empty"],
                ),
                ("//\n//   \nRow / 3x8", &["3: 1..3 Text(\"\\n\")"]),
            ],
        );
    }

    #[test]
    fn a_single_line_of_reuse_syntax_reuses_the_description_of_another_exercise() {
        check(
            annotated,
            &[
                (
                    "// ...Sled Push\n\n// ! ...heavy: Farmer Walk, straps[2:3]\n\n//   ...Ring Dip [3]  \n\n//...Hill Sprint\n\n// Not ...a reuse.\nRow / 3x8",
                    &[
                        "10: 1..2 Reuse(DescriptionReuse { target: Reuse { label: None, name: \"Sled Push\", equipment: None, week: None, day: None }, text: \"...Sled Push\", column: 3 }); 3..4 !Reuse(DescriptionReuse { target: Reuse { label: Some(\"heavy\"), name: \"Farmer Walk\", equipment: Some(\"straps\"), week: Some(2), day: Some(3) }, text: \"...heavy: Farmer Walk, straps[2:3]\", column: 5 }); 5..6 Reuse(DescriptionReuse { target: Reuse { label: None, name: \"Ring Dip\", equipment: None, week: None, day: Some(3) }, text: \"...Ring Dip [3]\", column: 5 }); 7..8 Reuse(DescriptionReuse { target: Reuse { label: None, name: \"Hill Sprint\", equipment: None, week: None, day: None }, text: \"...Hill Sprint\", column: 2 }); 9..10 Text(\"Not ...a reuse.\")",
                    ],
                ),
                (
                    "\t //  ! ...  Sled Push[ 2 : 1 ]  \nRow / 3x8",
                    &[
                        "2: 1..2 !Reuse(DescriptionReuse { target: Reuse { label: None, name: \"Sled Push\", equipment: None, week: Some(2), day: Some(1) }, text: \"...  Sled Push[ 2 : 1 ]\", column: 8 })",
                    ],
                ),
                (
                    " \t// ...🛷 : Sled\nRow / 3x8",
                    &[
                        "2: 1..2 Reuse(DescriptionReuse { target: Reuse { label: Some(\"🛷\"), name: \"Sled\", equipment: None, week: None, day: None }, text: \"...🛷 : Sled\", column: 5 })",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn anything_else_that_starts_with_three_dots_is_text() {
        check(
            annotated,
            &[
                (
                    "// Grip.\n// ...Sled Push [x]\nRow / 3x8",
                    &["3: 1..3 Text(\"Grip.\\n...Sled Push [x]\")"],
                ),
                (
                    "// ...Sled Push [2] now\nRow / 3x8",
                    &["2: 1..2 Text(\"...Sled Push [2] now\")"],
                ),
                ("// ...Sled } \nRow / 3x8", &["2: 1..2 Text(\"...Sled }\")"]),
                (
                    "// ...Sled Push \\\nRow / 3x8",
                    &["2: 1..2 Text(\"...Sled Push \\\\\")"],
                ),
                (
                    "// ...Sled Push\n// Keep low.\nRow / 3x8",
                    &["3: 1..3 Text(\"...Sled Push\\nKeep low.\")"],
                ),
                (
                    "// ...Sled Push\n//\nRow / 3x8",
                    &["3: 1..3 Text(\"...Sled Push\\n\")"],
                ),
                ("// ...\nRow / 3x8", &["2: 1..2 Text(\"...\")"]),
                (
                    "// ...Sled [2\nRow / 3x8",
                    &["2: 1..2 Text(\"...Sled [2\")"],
                ),
                (
                    "// ...Sled [1] x\n\nRow |",
                    &[
                        "3: 1..2 Text(\"...Sled [1] x\")",
                        "3:5 \"\" => Header(ExerciseName)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn above_a_week_or_day_line_every_description_line_is_one_trimmed_text() {
        check(
            annotated,
            &[
                (
                    "// Build slowly.\n//   Sleep well.  \n\n \n/// Aside.\n// Test week.\n# Peak",
                    &[
                        "7: 1..7 Text(\"Build slowly.\\nSleep well.\\nTest week.\"); note 5 \"Aside.\"",
                    ],
                ),
                ("//! Mark.\n## Pull", &["2: 1..2 Text(\"! Mark.\")"]),
                (
                    "// ...Sled Push\n# Peak",
                    &["2: 1..2 Text(\"...Sled Push\")"],
                ),
                ("//\n\n//  \n# Peak", &["4: 1..4 Empty"]),
                ("//\n// Text.\n//\n## Pull", &["4: 1..4 Text(\"Text.\")"]),
            ],
        );
    }

    #[test]
    fn a_description_of_one_line_is_trimmed_at_both_ends() {
        check(
            annotated,
            &[
                (
                    "//   Brace hard.  \nRow / 3x8",
                    &["2: 1..2 Text(\"Brace hard.\")"],
                ),
                (
                    "//\u{a0}\u{feff}Brace hard.\u{a0}\nRow / 3x8",
                    &["2: 1..2 Text(\"Brace hard.\")"],
                ),
                (
                    "// !   Brace hard.\nRow / 3x8",
                    &["2: 1..2 !Text(\"Brace hard.\")"],
                ),
                (
                    "//\u{a0}! Brace hard.\nRow / 3x8",
                    &["2: 1..2 !Text(\"Brace hard.\")"],
                ),
                (
                    "//   Brace hard.  \n//   Breathe.\u{a0}\nRow / 3x8",
                    &["3: 1..3 Text(\"Brace hard.\\nBreathe.\")"],
                ),
                (
                    "//\u{a0}Brace hard.\n//\u{a0}\u{a0}Breathe.\nRow / 3x8",
                    &["3: 1..3 Text(\"Brace hard.\\n\\u{a0}Breathe.\")"],
                ),
                ("// \u{a0}\nRow / 3x8", &["2: 1..2 Empty"]),
                (
                    "//\u{a0}...Sled Push\u{a0}\nRow / 3x8",
                    &[
                        "2: 1..2 Reuse(DescriptionReuse { target: Reuse { label: None, name: \"Sled Push\", equipment: None, week: None, day: None }, text: \"...Sled Push\", column: 3 })",
                    ],
                ),
                (
                    "\u{a0}// Brace hard.\nRow / 3x8",
                    &["1:9 \" \" => Property(KeyColon)"],
                ),
                (
                    "//\u{a0} Brace hard.\u{85}\n# Base",
                    &["2: 1..2 Text(\"Brace hard.\\u{85}\")"],
                ),
            ],
        );
    }

    #[test]
    fn the_lines_of_a_description_lose_the_indentation_that_they_share() {
        check(
            annotated,
            &[
                ("//   a\n//  b\nRow / 3x8", &["3: 1..3 Text(\" a\\nb\")"]),
                ("// a\n//   b\nRow / 3x8", &["3: 1..3 Text(\"a\\n  b\")"]),
                (
                    "//  a\n//\n//  b\nRow / 3x8",
                    &["4: 1..4 Text(\"a\\n\\nb\")"],
                ),
                ("//\ta\n//\tb\nRow / 3x8", &["3: 1..3 Text(\"a\\nb\")"]),
                ("//  a  \n//  b  \nRow / 3x8", &["3: 1..3 Text(\"a\\nb\")"]),
                ("// ! a\n//   b\nRow / 3x8", &["3: 1..3 !Text(\"a\\n  b\")"]),
                ("//   a\n//   \nRow / 3x8", &["3: 1..3 Text(\"a\\n\")"]),
                ("//  a\n//\u{a0} b\nRow / 3x8", &["3: 1..3 Text(\"a\\nb\")"]),
                ("//a\n// b\nRow / 3x8", &["3: 1..3 Text(\"a\\n b\")"]),
                (
                    "//   a  x\n//   b\nRow / 3x8",
                    &["3: 1..3 Text(\"a  x\\nb\")"],
                ),
            ],
        );
    }
}
