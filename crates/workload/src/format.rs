//! Lays out the text of a program without changing what it means.
//!
//! # Rules
//!
//! Each of these is our own choice.
//!
//! - A program with syntax or structure errors isn't formatted.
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

use crate::model::{Program, heading_line};
use crate::{Diagnostic, ExerciseLine, Line, LineEnding, LineKind, Tree};

const SPACES: [char; 2] = [' ', '\t'];

/// A carriage return that ends a line after the spaces around it are removed
/// would turn the line's `\n` into `\r\n`, so it's removed with them.
const LINE_PADDING: [char; 3] = [' ', '\t', '\r'];

/// Lays out the program text in `tree` consistently, without changing what the
/// program means. Formatting the result again returns it unchanged. See the
/// module documentation for the rules.
///
/// ```
/// let tree = workload::parse("#Volume\n\n\n##Pull\n  Pendlay Row/4x8  ").tree;
/// let formatted = workload::format(&tree);
/// assert_eq!(formatted.as_deref(), Ok("# Volume\n\n## Pull\nPendlay Row / 4x8\n"));
/// ```
///
/// # Errors
///
/// Returns the syntax and structure errors of a program that has any, in the
/// order that [`Program::parse`] gives them.
pub fn format(tree: &Tree) -> Result<String, Vec<Diagnostic>> {
    let source = tree.to_string();
    let (_, errors) = Program::parse(&source, tree.mode());
    if !errors.is_empty() {
        return Err(errors);
    }
    let missing_ending = match source.rsplit_once('\n') {
        Some((above, _)) if above.ends_with('\r') => LineEnding::CrLf,
        _ => LineEnding::Lf,
    };
    let mut out = String::with_capacity(source.len());
    let mut blank = None;
    for line in tree.lines() {
        let ending = match line.ending() {
            LineEnding::Eof => missing_ending.as_str(),
            written => written.as_str(),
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
    Ok(out)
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
    let name = text.trim_start_matches('#');
    heading_line(marker, name.trim_start_matches(LINE_PADDING))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParseMode, json, parse, parse_with_mode, print};

    fn formatted(source: &str, mode: ParseMode) -> Result<String, Vec<Diagnostic>> {
        format(&parse_with_mode(source, mode).tree)
    }

    #[test]
    fn formatting_changes_only_the_layout() {
        let days = |lines: &str| format!("# Base\n## Push\n{lines}");
        for (rule, program, expected) in [
            ("an empty program stays empty", String::new(), String::new()),
            (
                "an all-blank program becomes empty",
                " \n\r\n\t".to_owned(),
                String::new(),
            ),
            (
                "a heading is its marker, a space, and its name",
                " #Base  \n##\tPush \n###Pull\n## #Legs\n####  Core / Hips\n".to_owned(),
                "# Base\n## Push\n## Pull\n## #Legs\n## Core / Hips\n".to_owned(),
            ),
            (
                "a heading without a name is only its marker",
                "# \n##  \n###\n".to_owned(),
                "#\n##\n##\n".to_owned(),
            ),
            (
                "descriptions and notes lose only what surrounds them",
                days("  //Slow  down. \t\n//\n\t///  Ask,  then / go. \nDip / 3x8\n"),
                days("//Slow  down.\n//\n///  Ask,  then / go.\nDip / 3x8\n"),
            ),
            (
                "sections are separated by a slash between spaces",
                days("Dip/3x8/60s\n\tRow  ,  cable [ 1 ]\t/  2x5 ,1x5+ //  / @8 \nPlank/\n"),
                days("Dip / 3x8 / 60s\nRow  ,  cable [ 1 ] / 2x5 ,1x5+ / / / @8\nPlank /\n"),
            ),
            (
                "a slash inside a script is left alone",
                days("Dip/3x8/update: custom() {~ x = 1/2 ~}/ 60s\n"),
                days("Dip / 3x8 / update: custom() {~ x = 1/2 ~} / 60s\n"),
            ),
            (
                "a script block is verbatim",
                days("  Dip/3x8/update: custom() {~  \n\n\n   x = 1/2  \r\n\t~}  \n"),
                days("Dip / 3x8 / update: custom() {~  \n\n\n   x = 1/2  \r\n\t~}\n"),
            ),
            (
                "a continuation and the separator next to it are verbatim",
                days("  Dip/3x8  \\ \n\t /60s/@8 \\\r\n/  auto \n"),
                days("Dip / 3x8  \\ \n\t /60s / @8 \\\r\n/  auto\n"),
            ),
            (
                "a carriage return next to a continuation is verbatim",
                days("Dip / 3x8 \\\n\r/60s\nRow / 3x8 \\\n \r /60s\n"),
                days("Dip / 3x8 \\\n\r/60s\nRow / 3x8 \\\n \r /60s\n"),
            ),
            (
                "an empty line that a continuation joins isn't a blank line",
                days("Dip / 3x8 \\\n  \n\n\nRow / 3x8 \\\n\n\n"),
                days("Dip / 3x8 \\\n\n\nRow / 3x8 \\\n\n"),
            ),
            (
                "a backslash at the end of a name is part of it",
                days("Dip\\/3x8\nRow\\ \n"),
                days("Dip\\ / 3x8\nRow\\\n"),
            ),
            (
                "blank lines collapse, and none start or end a program",
                "\n \n# Base\n\n\t\n\n## Push\n\nDip\n\n\n".to_owned(),
                "# Base\n\n## Push\n\nDip\n".to_owned(),
            ),
            (
                "every line keeps its ending",
                "# Base \r\n\r\n\n## Push\n\n\r\nDip\r \nRow".to_owned(),
                "# Base\r\n\r\n## Push\n\nDip\nRow\n".to_owned(),
            ),
            (
                "a last line without an ending gets the one above it",
                "# Base\n## Push\r\n Dip / 3x8".to_owned(),
                "# Base\n## Push\r\nDip / 3x8\r\n".to_owned(),
            ),
            (
                "a last line with none above it ends with a line feed",
                "#Base".to_owned(),
                "# Base\n".to_owned(),
            ),
        ] {
            assert_eq!(
                formatted(&program, ParseMode::Strict),
                Ok(expected.clone()),
                "{rule}"
            );
            assert_eq!(
                formatted(&expected, ParseMode::Strict),
                Ok(expected),
                "{rule}"
            );
        }
    }

    #[test]
    fn front_matter_stays_as_written() {
        for (program, expected) in [
            (
                "--- \n\n\n  a:  1 \n---\t\n\n\n #Base\n\n",
                "--- \n\n\n  a:  1 \n---\t\n\n# Base\n",
            ),
            ("---\r\n a \r\n---", "---\r\n a \r\n---\r\n"),
        ] {
            assert_eq!(
                formatted(program, ParseMode::Extended).as_deref(),
                Ok(expected)
            );
            assert_eq!(
                formatted(expected, ParseMode::Extended).as_deref(),
                Ok(expected)
            );
        }
    }

    #[test]
    fn a_program_with_syntax_or_structure_errors_is_not_formatted() {
        let tree = parse("# Volume\nPendlay Row/4x\n## Pull\nFace Pull/3x15 9q\n").tree;
        let errors = format(&tree).expect_err("the program has errors");
        let errors = errors.iter().map(ToString::to_string);
        assert_eq!(
            errors.collect::<Vec<_>>(),
            [
                "line 2, column 0: expected a day line above the exercise line, in the same week, found `Pendlay Row/4x`",
                "line 2, column 14: expected a whole number, found the end of the line",
                "line 4, column 16: expected `x`, `lb`, `kg`, `%`, or `s` after the number, found `q`",
            ]
        );
    }

    #[test]
    fn printed_lines_are_already_formatted() {
        let header = r#"{"label": "a", "variants": [{"name": "Face Pull", "equipment": "cable", "current": false}], "order": null, "weeks": {"first": 1, "last": 2}}"#;
        let sets = r#"{"kind": "sets", "current": false, "groups": [{"count": 3, "reps": {"min": 12, "max": 15, "amrap": false}, "second": null, "modifiers": []}], "wide": []}"#;
        let rest = r#"{"kind": "overrides", "groups": [[{"kind": "rest", "seconds": 45}]]}"#;
        let line =
            format!(r#"{{"kind": "line", "header": {header}, "sections": [{sets}, {rest}]}}"#);
        let pieces = [
            r#"{"kind": "description", "above": "heading", "current": false, "content": {"kind": "text", "text": "Light.\n\nSlow."}}"#,
            r#"{"kind": "week", "name": "Volume"}"#,
            r#"{"kind": "day", "name": ""}"#,
            r#"{"kind": "note", "text": "Elbows high."}"#,
            &line,
        ];
        let lines = pieces.map(|piece| {
            let piece = json::parse(piece).expect("the piece is JSON");
            print(&piece).expect("the piece can be printed") + "\n"
        });
        let program = lines.concat();
        assert_eq!(format(&parse(&program).tree), Ok(program));
    }
}
