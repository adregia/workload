#![no_main]

use libfuzzer_sys::fuzz_target;
use workload::{
    Description, DescriptionContent, ExerciseLine, Expected, Line, Parse, ParseMode, PropertyValue,
    SectionKind,
};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for mode in [ParseMode::Strict, ParseMode::Extended] {
        let parse = workload::parse_with_mode(text, mode);
        assert_eq!(parse.tree.to_string(), text);
        let invalid = invalid_headers_and_sections(&parse);
        let line_errors = parse
            .errors
            .iter()
            .filter(|e| matches!(e.expected, Expected::Line(_)));
        let errors = invalid..=invalid + line_errors.count();
        assert!(errors.contains(&parse.errors.len()), "{text:?}");
        check_exercise_lines_join_and_print_back(&parse);
        check_description_reuses_print_back(&parse);
        check_positions(text, &parse);
    }
});

fn exercise_lines(parse: &Parse) -> impl Iterator<Item = (&str, &ExerciseLine)> {
    let lines = parse.tree.lines().iter();
    lines.filter_map(|line| Some((line.text(), line.exercise()?)))
}

fn invalid_headers_and_sections(parse: &Parse) -> usize {
    exercise_lines(parse)
        .map(|(_, exercise)| {
            let sections = exercise.sections().iter();
            let invalid = sections.filter(|section| section.kind() == &SectionKind::Invalid);
            usize::from(exercise.header().is_none()) + invalid.count()
        })
        .sum()
}

fn check_exercise_lines_join_and_print_back(parse: &Parse) {
    for (text, exercise) in exercise_lines(parse) {
        let mut joined = text[exercise.header_span()].to_owned();
        for section in exercise.sections() {
            joined.push('/');
            joined.push_str(&text[section.span()]);
            check_printed(section.kind());
        }
        assert_eq!(joined, text);
    }
}

fn check_printed(kind: &SectionKind) {
    let printed = match kind {
        SectionKind::Sets(sets) => sets.to_string(),
        SectionKind::Overrides(overrides) => overrides.to_string(),
        SectionKind::Reuse(reuse) => reuse.to_string(),
        // A tag list is empty when only named arguments were written, and the
        // model drops those, so it has no printed form that parses back.
        SectionKind::Property(property) if has_no_tags(property.value()) => return,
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

fn has_no_tags(value: &PropertyValue) -> bool {
    matches!(value, PropertyValue::Tags(tags) if tags.numbers().is_empty())
}

fn descriptions(parse: &Parse) -> impl Iterator<Item = &Description> {
    let annotations = parse.tree.lines().iter().filter_map(Line::annotations);
    annotations.flat_map(|annotations| annotations.descriptions())
}

fn check_description_reuses_print_back(parse: &Parse) {
    for description in descriptions(parse) {
        let DescriptionContent::Reuse(reuse) = description.content() else {
            continue;
        };
        let printed = format!("// {}\nR", reuse.target());
        let reparse = workload::parse(&printed);
        assert!(reparse.errors.is_empty(), "{printed:?}");
        let reparsed = reparse.tree.lines()[1]
            .annotations()
            .expect("an exercise line has annotations");
        let DescriptionContent::Reuse(reparsed) = reparsed.descriptions()[0].content() else {
            panic!("{printed:?} is not a reuse");
        };
        assert_eq!(reparsed.target(), reuse.target(), "{printed:?}");
    }
}

fn check_positions(text: &str, parse: &Parse) {
    let positions: Vec<_> = parse.errors.iter().map(|e| (e.line, e.column)).collect();
    assert!(positions.is_sorted(), "{text:?}");
    for error in &parse.errors {
        let physical = text
            .split('\n')
            .nth(error.line - 1)
            .expect("the diagnostic's line exists");
        let at = byte_offset_of_utf16_column(physical, error.column)
            .unwrap_or_else(|| panic!("no character starts at the column in {text:?}"));
        assert!(physical[at..].starts_with(&error.found), "{text:?}");
    }
}

fn byte_offset_of_utf16_column(line: &str, column: usize) -> Option<usize> {
    let mut units = 0;
    for (offset, c) in line.char_indices() {
        if units == column {
            return Some(offset);
        }
        units += c.len_utf16();
    }
    (units == column).then_some(line.len())
}
