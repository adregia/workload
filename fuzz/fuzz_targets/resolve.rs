#![no_main]

use std::collections::{HashMap, HashSet};
use std::ptr;

use libfuzzer_sys::fuzz_target;
use workload::model::{Entry, Program};
use workload::{
    Exercise, ExerciseList, ExerciseOrigin, Position, Progress, PropertyValue, ResolveExpected,
    Resolved, ResolvedDay, SectionKind,
};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let program = Program::from_tree(&workload::parse(text).tree);
    let exercises = ExerciseList::new([Exercise::new("Row", ExerciseOrigin::BuiltIn)]);
    let resolved = workload::resolve(&program, &exercises);
    check_places(text, &program, &resolved);
    check_errors(text, &resolved);
});

fn written_places(program: &Program) -> HashMap<*const Entry, (usize, usize)> {
    let mut places = HashMap::new();
    let weeks = program
        .weeks()
        .iter()
        .filter(|week| week.heading().is_some());
    for (w, week) in weeks.enumerate() {
        let days = week.days().iter().filter(|day| day.heading().is_some());
        for (d, day) in days.enumerate() {
            for entry in day.entries() {
                places.insert(ptr::from_ref(entry), (w, d));
            }
        }
    }
    places
}

fn properties(entry: &Entry) -> impl Iterator<Item = &PropertyValue> {
    let sections = entry.sections().iter();
    sections.filter_map(|section| match section.kind() {
        SectionKind::Property(property) => Some(property.value()),
        _ => None,
    })
}

fn first_progress(entry: &Entry) -> Option<&Progress> {
    properties(entry).find_map(|value| match value {
        PropertyValue::Progress(progress) => Some(progress),
        _ => None,
    })
}

fn check_places(text: &str, program: &Program, resolved: &Resolved<'_>) {
    let written = written_places(program);
    let mut progressions = HashMap::new();
    for (w, week) in resolved.weeks().iter().enumerate() {
        for (d, day) in week.days().iter().enumerate() {
            check_supersets(text, day);
            let mut identities = HashSet::new();
            for exercise in day.exercises() {
                let entry = exercise.entry();
                let template = properties(entry).any(|value| *value == PropertyValue::Unused);
                assert!(!template, "{text:?}");
                let header = entry.header().expect("a placed line has a header");
                let names = header.variants().iter().map(|v| v.name().to_lowercase());
                let identity = (header.label(), names.collect::<Vec<_>>());
                assert!(identities.insert(identity.clone()), "{text:?}");
                let own_or_copied =
                    first_progress(entry).or_else(|| exercise.reused().and_then(first_progress));
                if own_or_copied == Some(&Progress::None) {
                    assert_eq!(exercise.progress(), None, "{text:?}");
                }
                if let Some(progress) = exercise.progress() {
                    assert_ne!(progress, &Progress::None, "{text:?}");
                    let first = progressions.entry(identity).or_insert(progress);
                    assert_eq!(*first, progress, "{text:?}");
                }
                let (written_week, written_day) = written[&ptr::from_ref(entry)];
                let range = header.position().and_then(Position::weeks);
                let number = u32::try_from(w + 1).expect("the week number fits");
                let in_range =
                    range.is_some_and(|range| (range.first()..=range.last()).contains(&number));
                assert!(written_week == w || in_range, "{text:?}");
                assert_eq!(written_day, d, "{text:?}");
                if let Some(target) = exercise.reused() {
                    assert!(!ptr::eq(target, entry), "{text:?}");
                    let kinds = target.sections().iter().map(|section| section.kind());
                    let reuses = kinds.filter(|kind| matches!(kind, SectionKind::Reuse(_)));
                    assert_eq!(reuses.count(), 0, "{text:?}");
                    let variants = target.header().map(|header| header.variants().len());
                    assert_eq!(variants, Some(1), "{text:?}");
                }
            }
        }
    }
}

fn check_supersets(text: &str, day: &ResolvedDay<'_>) {
    let exercises = day.exercises().iter();
    let mut ungrouped: Vec<_> = exercises.filter(|e| e.superset().is_some()).collect();
    for group in day.supersets() {
        let first = ungrouped.first().and_then(|e| e.superset());
        assert_eq!(first, Some(group.name()), "{text:?}");
        let (members, rest) = ungrouped
            .into_iter()
            .partition::<Vec<_>, _>(|e| e.superset() == Some(group.name()));
        let same = members.len() == group.exercises().len()
            && (members.iter().zip(group.exercises())).all(|(a, b)| ptr::eq(*a, *b));
        assert!(same, "{text:?}");
        ungrouped = rest;
    }
    assert!(ungrouped.is_empty(), "{text:?}");
}

fn check_errors(text: &str, resolved: &Resolved<'_>) {
    let positions: Vec<_> = resolved.errors.iter().map(|e| (e.line, e.column)).collect();
    assert!(positions.is_sorted(), "{text:?}");
    for error in &resolved.errors {
        let unknown_name = error.expected == ResolveExpected::KnownExercise.into();
        let weeks = 1..=resolved.weeks().len();
        let in_a_week = error.week.is_some_and(|week| weeks.contains(&week));
        assert_eq!(in_a_week, !unknown_name, "{text:?}");
        assert_eq!(error.week.is_none(), unknown_name, "{text:?}");
        let physical = text
            .split('\n')
            .nth(error.line - 1)
            .expect("the diagnostic's line exists");
        if error.found.starts_with("// ...") {
            assert_eq!(error.column, 0, "{text:?}");
            assert!(physical.trim_start().starts_with("//"), "{text:?}");
            continue;
        }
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
