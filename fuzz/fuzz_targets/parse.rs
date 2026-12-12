#![no_main]

use libfuzzer_sys::fuzz_target;
use workload::{Parse, SectionKind};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let parse = workload::parse(text);
    assert_eq!(parse.tree.to_string(), text);
    let invalid = check_exercise_lines(&parse);
    assert_eq!(parse.errors.len(), invalid, "{text:?}");
    check_positions(text, &parse);
});

/// Checks that each exercise line's segments join back into its text, and
/// that each valid section prints as text that parses back to it. Returns
/// the number of invalid segments: headers and sections with an error or an
/// unclosed script block.
fn check_exercise_lines(parse: &Parse) -> usize {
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
        assert_eq!(joined, text);
        invalid += usize::from(exercise.header().is_none());
        for section in exercise.sections() {
            invalid += usize::from(section.kind() == &SectionKind::Invalid);
            check_printed(section.kind());
        }
    }
    invalid
}

/// Checks that a valid section prints as text that parses back to it.
fn check_printed(kind: &SectionKind) {
    let printed = match kind {
        SectionKind::Sets(sets) => sets.to_string(),
        SectionKind::Overrides(overrides) => overrides.to_string(),
        SectionKind::Reuse(reuse) => reuse.to_string(),
        SectionKind::Property(property) => property.to_string(),
        _ => return,
    };
    let parse = workload::parse(&format!("R/{printed}"));
    assert!(parse.errors.is_empty(), "{printed:?}");
    let line = parse.tree.lines()[0]
        .exercise()
        .expect("a line that starts with a name is an exercise line");
    assert_eq!(line.sections()[0].kind(), kind, "{printed:?}");
}

/// Checks that each diagnostic's line and column (which counts UTF-16
/// units) match where a character starts, and that its found text is there.
fn check_positions(text: &str, parse: &Parse) {
    for error in &parse.errors {
        let physical = text
            .split('\n')
            .nth(error.line - 1)
            .expect("the diagnostic's line exists");
        let mut units = 0;
        let mut at = physical.len();
        for (offset, c) in physical.char_indices() {
            if units == error.column {
                at = offset;
                break;
            }
            units += c.len_utf16();
        }
        if at == physical.len() {
            assert_eq!(units, error.column, "{text:?}");
        }
        assert!(physical[at..].starts_with(&error.found), "{text:?}");
    }
}
