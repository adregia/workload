//! Lays out the text of a program without changing what it means.
//!
//! # Rules
//!
//! Each of these is our own choice.
//!
//! - Front matter stays as written.
//! - Spaces, tabs, and carriage returns are removed from both ends of a line,
//!   except from its line ending. Physical lines joined by a `\` continuation or
//!   a script block form one line here, so their interior stays as written.
//! - A heading is its marker (`#` or `##`), one space, and its name. A heading
//!   without a name is only its marker.
//! - The header and the sections of an exercise line are separated by ` / `. A
//!   separator next to a `\` continuation stays as written.
//! - Blank lines that follow each other become one empty line, and those at the
//!   start and the end of a program are removed. That can't move a `---` to the
//!   very start, where it would open front matter: an exercise line needs a
//!   week line and a day line above it.
//! - Every line keeps its line ending. A last line without one gets the ending
//!   of the physical line above it, or `\n` when it's the only line.

use workload::{ExerciseLine, Line, LineEnding, LineKind};

use crate::program::ValidProgram;

const SPACES: [char; 2] = [' ', '\t'];

/// A carriage return that ends a line after the spaces around it are removed
/// would turn the line's `\n` into `\r\n`, so it's removed with them.
const LINE_PADDING: [char; 3] = [' ', '\t', '\r'];

pub(crate) fn format(program: &ValidProgram) -> String {
    let tree = program.tree();
    let source = program.source();
    let missing_ending = match source.rsplit_once('\n') {
        Some((above, _)) if above.ends_with('\r') => "\r\n",
        _ => "\n",
    };
    let mut out = String::with_capacity(source.len());
    let mut blank = None;
    for line in tree.lines() {
        let ending = match line.ending() {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
            LineEnding::Eof => missing_ending,
        };
        if line.kind() == LineKind::Blank {
            blank.get_or_insert(ending);
            continue;
        }
        let above = blank.take().filter(|_| !out.is_empty());
        out.push_str(above.unwrap_or_default());
        out.push_str(&laid_out(line));
        out.push_str(ending);
    }
    out
}

fn laid_out(line: &Line) -> String {
    let text = line.text().trim_matches(LINE_PADDING);
    match (line.kind(), line.exercise()) {
        (LineKind::FrontMatter, _) => line.text().to_owned(),
        (LineKind::Week, _) => heading("#", text),
        (LineKind::Day, _) => heading("##", text),
        (_, Some(exercise)) => exercise_line(line.text(), exercise),
        _ => text.to_owned(),
    }
}

fn heading(marker: &str, text: &str) -> String {
    let name = text
        .trim_start_matches('#')
        .trim_start_matches(LINE_PADDING);
    if name.is_empty() {
        marker.to_owned()
    } else {
        format!("{marker} {name}")
    }
}

fn exercise_line(text: &str, exercise: &ExerciseLine) -> String {
    let mut out = text[exercise.header_span()].to_owned();
    for section in exercise.sections() {
        let section = &text[section.span()];
        let written = out.trim_end_matches(SPACES).len();
        if out.trim_end_matches(LINE_PADDING).ends_with('\n') {
            out.push('/');
            out.push_str(section);
        } else {
            out.truncate(written);
            out.push_str(" / ");
            out.push_str(section.trim_start_matches(SPACES));
        }
    }
    out.trim_matches(LINE_PADDING).to_owned()
}
