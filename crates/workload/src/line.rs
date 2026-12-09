//! Splits program text into classified logical lines that print back to the
//! same text.
//!
//! # Rules
//!
//! - A physical line ends at `\n` or `\r\n`. `\r` alone is ordinary text.
//!   (Our own choice.)
//! - **(doc)** The first physical line of a logical line decides its kind,
//!   tested in this order: empty or whitespace-only is [`LineKind::Blank`],
//!   `///` is [`LineKind::Note`], `//` is [`LineKind::Description`], `##` is
//!   [`LineKind::Day`], `#` is [`LineKind::Week`], and anything else is
//!   [`LineKind::Exercise`]. No space is needed after a marker.
//!   **(observed)** Whitespace may come before a marker.
//!   **(pending)** Whitespace means Unicode `White_Space`.
//! - **(observed)** Week, day and description lines are one physical line
//!   each: a `\` or `{~` in them is ordinary text.
//!   **(pending)** The same holds for note lines.
//! - **(doc)** An exercise line whose last character before its line break is
//!   `\` joins the next physical line, whatever that line starts with. The
//!   `\` and the line break stay in the logical line's text.
//!   **(observed)** Whitespace may follow the `\`, and a `\` with no
//!   following line is not an error.
//!   **(observed)** A heading on the next line is joined like any other
//!   line, and an empty next line is accepted.
//! - **(doc)** In an exercise line, `{~` opens a script block and the first
//!   following `~}` closes it. Every line break inside the block belongs to
//!   the same logical line, and a trailing `\` inside the block has no
//!   special meaning. One logical line may hold several blocks. After a
//!   block closes, the rest of the physical line follows the continuation
//!   and script block rules again.
//!   **(pending)** `~}` closes a block even inside a script comment or string.
//! - An unclosed script block runs to the end of the input and gives exactly
//!   one [`Diagnostic`], at its `{~`. (Our own choice.)
//! - **(observed)** A diagnostic's line is the physical line number,
//!   counted from 1, and its column is counted from 0 at the start of that
//!   physical line.
//!   **(pending)** The column counts Unicode scalar values.

use std::fmt;

use crate::diagnostic::{Diagnostic, Expected};

/// Splits `source` into classified logical lines. Problems logged in
/// [`Parse::errors`].
pub fn parse(source: &str) -> Parse {
    let mut lines = Vec::new();
    let mut errors = Vec::new();
    let mut start = 0;
    while start < source.len() {
        let physical_end = physical_line_end(source, start);
        let kind = classify(split_ending(&source[start..physical_end]).0);
        let end = match kind {
            LineKind::Exercise => match exercise_line_end(source, start) {
                Ok(end) => end,
                Err(UnclosedBlock { open }) => {
                    errors.push(Diagnostic::at(
                        source,
                        open,
                        "{~",
                        Expected::ScriptBlockClose,
                    ));
                    source.len()
                }
            },
            _ => physical_end,
        };
        let (text, ending) = split_ending(&source[start..end]);
        lines.push(Line {
            kind,
            text: text.to_owned(),
            ending,
        });
        start = end;
    }
    Parse {
        tree: Tree { lines },
        errors,
    }
}

fn physical_line_end(source: &str, start: usize) -> usize {
    source[start..]
        .find('\n')
        .map_or(source.len(), |at| start + at + 1)
}

fn exercise_line_end(source: &str, start: usize) -> Result<usize, UnclosedBlock> {
    let bytes = source.as_bytes();
    let mut state = State::Text;
    let mut i = start;
    while i < bytes.len() {
        i += match (state, &bytes[i..]) {
            (State::Text, [b'{', b'~', ..]) => {
                state = State::Script { open: i };
                2
            }
            (State::Script { .. }, [b'~', b'}', ..]) => {
                state = State::Text;
                2
            }
            (State::Text, [b'\n', ..]) => {
                let joined = &source[start..i];
                let physical = joined.rsplit_once('\n').map_or(joined, |(_, last)| last);
                if !physical.trim_end().ends_with('\\') {
                    return Ok(i + 1);
                }
                1
            }
            _ => 1,
        };
    }
    match state {
        State::Text => Ok(source.len()),
        State::Script { open } => Err(UnclosedBlock { open }),
    }
}

struct UnclosedBlock {
    open: usize,
}

#[derive(Clone, Copy)]
enum State {
    Text,
    Script { open: usize },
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

/// Returns the tree and every problem found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parse {
    /// The logical lines, covering the whole input.
    pub tree: Tree,
    /// Problems in source order.
    pub errors: Vec<Diagnostic>,
}

/// The logical lines of a source text, in order.
///
/// Printing it with [`fmt::Display`] reproduces the source byte for byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    lines: Vec<Line>,
}

impl Tree {
    /// The logical lines.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }
}

impl fmt::Display for Tree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.lines
            .iter()
            .try_for_each(|line| write!(f, "{}{}", line.text, line.ending.as_str()))
    }
}

/// One or more physical lines joined by continuations or
/// script blocks (a logical line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    kind: LineKind,
    text: String,
    ending: LineEnding,
}

impl Line {
    /// What the line holds.
    pub fn kind(&self) -> LineKind {
        self.kind
    }

    /// The whole logical line without its final line break. Line breaks
    /// inside it, after a `\` or inside a script block, are kept verbatim.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The line break that ends the line.
    pub fn ending(&self) -> LineEnding {
        self.ending
    }
}

/// What a logical line holds, decided by the start of its first physical
/// line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// Empty or whitespace only.
    Blank,
    /// Starts with `#`, after optional whitespace.
    Week,
    /// Starts with `##`, after optional whitespace.
    Day,
    /// Starts with `///`, after optional whitespace.
    Note,
    /// Starts with `//`, after optional whitespace.
    Description,
    /// Anything else.
    Exercise,
}

fn classify(physical: &str) -> LineKind {
    let unindented = physical.trim_start();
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

/// The line break that ends a logical line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    /// No line break. Only the last line, when the source does not end with
    /// a line break.
    Eof,
    /// `\n`.
    Lf,
    /// `\r\n`.
    CrLf,
}

impl LineEnding {
    fn as_str(self) -> &'static str {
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

    fn assert_lines(source: &str, expected: &[(LineKind, &str, LineEnding)]) {
        let parse = parse(source);
        assert_eq!(parse.errors, []);
        let actual: Vec<_> = parse
            .tree
            .lines()
            .iter()
            .map(|line| (line.kind(), line.text(), line.ending()))
            .collect();
        assert_eq!(actual, expected);
        assert_eq!(parse.tree.to_string(), source);
    }

    fn unclosed_at(line: usize, column: usize) -> Diagnostic {
        Diagnostic {
            line,
            column,
            found: "{~".to_owned(),
            expected: Expected::ScriptBlockClose,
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
            "Sled Push \\\n  far \\\r\n  slow\nPlank",
            &[
                (Exercise, "Sled Push \\\n  far \\\r\n  slow", Lf),
                (Exercise, "Plank", Eof),
            ],
        );
    }

    #[test]
    fn whitespace_after_backslash_still_continues() {
        assert_lines(
            "Sled Push \\ \t\n  far \\  \r\n  slow\nPlank",
            &[
                (Exercise, "Sled Push \\ \t\n  far \\  \r\n  slow", Lf),
                (Exercise, "Plank", Eof),
            ],
        );
    }

    #[test]
    fn a_blank_continued_line_ends_the_logical_line() {
        assert_lines(
            "Row \\\n\n# Base\nLunge \\\r\n \t\r\n## Pull\n",
            &[
                (Exercise, "Row \\\n", Lf),
                (Week, "# Base", Lf),
                (Exercise, "Lunge \\\r\n \t", CrLf),
                (Day, "## Pull", Lf),
            ],
        );
    }

    #[test]
    fn backslash_with_no_following_line_is_not_an_error() {
        assert_lines("Plank \\", &[(Exercise, "Plank \\", Eof)]);
        assert_lines("Plank \\\n", &[(Exercise, "Plank \\", Lf)]);
        assert_lines("Plank \\\r\n", &[(Exercise, "Plank \\", CrLf)]);
    }

    #[test]
    fn script_block_spans_lines() {
        assert_lines(
            "Farmer Walk {~\n  laps += 1\r\n~} done\nPlank\n",
            &[
                (Exercise, "Farmer Walk {~\n  laps += 1\r\n~} done", Lf),
                (Exercise, "Plank", Lf),
            ],
        );
    }

    #[test]
    fn two_script_blocks_on_one_line() {
        assert_lines(
            "Farmer Walk {~ a\n~} then {~\nb ~}\nPlank",
            &[
                (Exercise, "Farmer Walk {~ a\n~} then {~\nb ~}", Lf),
                (Exercise, "Plank", Eof),
            ],
        );
    }

    #[test]
    fn continuation_after_a_block_closes() {
        assert_lines(
            "Farmer Walk {~\n~} \\\nheavy\nPlank",
            &[
                (Exercise, "Farmer Walk {~\n~} \\\nheavy", Lf),
                (Exercise, "Plank", Eof),
            ],
        );
    }

    #[test]
    fn backslash_inside_a_block_has_no_special_meaning() {
        assert_lines(
            "Farmer Walk {~ a \\\n~}\nPlank {~ b \\~}\nSit-up",
            &[
                (Exercise, "Farmer Walk {~ a \\\n~}", Lf),
                (Exercise, "Plank {~ b \\~}", Lf),
                (Exercise, "Sit-up", Eof),
            ],
        );
    }

    #[test]
    fn a_block_needs_a_close_after_its_open() {
        let parse = parse("Plank {~}\nSit-up");
        assert_eq!(parse.errors, [unclosed_at(1, 6)]);
        assert_eq!(parse.tree.lines().len(), 1);
    }

    #[test]
    fn markers_need_no_space_and_longer_markers_win() {
        assert_lines(
            "///n\n//d\n##D\n#W\n/x\nx#\n",
            &[
                (Note, "///n", Lf),
                (Description, "//d", Lf),
                (Day, "##D", Lf),
                (Week, "#W", Lf),
                (Exercise, "/x", Lf),
                (Exercise, "x#", Lf),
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
    fn whitespace_only_lines_are_blank() {
        assert_lines(
            "\n  \n\t \r\n# Base",
            &[
                (Blank, "", Lf),
                (Blank, "  ", Lf),
                (Blank, "\t ", CrLf),
                (Week, "# Base", Eof),
            ],
        );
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
        assert_lines(
            "Row \\\n# Base\nLunge {~\n// c\n~}\n# Peak",
            &[
                (Exercise, "Row \\\n# Base", Lf),
                (Exercise, "Lunge {~\n// c\n~}", Lf),
                (Week, "# Peak", Eof),
            ],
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
    fn error_column_counts_characters_after_crlf() {
        let parse = parse("Plank\r\nDéveloppé {~ x");
        assert_eq!(parse.errors, [unclosed_at(2, 10)]);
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

    fn check_lossless(source: &str) {
        let parse = parse(source);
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

        assert!(parse.errors.len() <= 1, "{source:?}");
        for error in &parse.errors {
            let physical = source.split('\n').nth(error.line - 1).unwrap();
            let (at, _) = physical.char_indices().nth(error.column).unwrap();
            assert!(physical[at..].starts_with("{~"), "{source:?}");
        }
    }
}
