#![no_main]

use libfuzzer_sys::fuzz_target;
use workload::{Parse, SectionKind};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let parse = workload::parse(text);
    assert_eq!(parse.tree.to_string(), text);
    let segments = check_exercise_lines(&parse);
    assert!(parse.errors.len() <= segments + 1, "{text:?}");
    check_positions(text, &parse);
});

/// Checks that each exercise line's segments join back into its text, and
/// that a parse with no errors has every header and no invalid set list.
/// Returns the number of segments.
fn check_exercise_lines(parse: &Parse) -> usize {
    let mut segments = 0;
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
        segments += 1 + exercise.sections().len();
        let invalid = exercise.header().is_none()
            || exercise
                .sections()
                .iter()
                .any(|section| section.kind() == &SectionKind::InvalidSets);
        assert!(!invalid || !parse.errors.is_empty(), "{text:?}");
    }
    segments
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
