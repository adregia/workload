#![no_main]

use std::collections::{HashMap, HashSet};
use std::ptr;

use libfuzzer_sys::fuzz_target;
use workload::model::{Entry, Program};
use workload::{
    Exercise, ExerciseList, ExerciseOrigin, ParseMode, Position, Progress, PropertyValue,
    ResolveExpected, Resolved, ResolvedDay, ResolvedExercise, SectionKind,
};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let row = Exercise::new("Row", ExerciseOrigin::BuiltIn).with_default_equipment("barbell");
    let exercises = ExerciseList::new([row]).with_equipment(["barbell", "band"]);
    for mode in [ParseMode::Strict, ParseMode::Extended] {
        let program = Program::from_tree(&workload::parse_with_mode(text, mode).tree);
        let resolved = workload::resolve(&program, &exercises);
        check_places(text, &program, &exercises, &resolved);
        check_errors(text, &resolved);
        check_sets(text, &resolved);
    }
});

const PRINTED_SETS: usize = 10_000;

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

fn last_progress(entry: &Entry) -> Option<&Progress> {
    let progressions = properties(entry).filter_map(|value| match value {
        PropertyValue::Progress(progress) => Some(progress),
        _ => None,
    });
    progressions.last()
}

fn check_places(
    text: &str,
    program: &Program,
    exercises: &ExerciseList,
    resolved: &Resolved<'_>,
) {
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
                let variants = header.variants().iter();
                let names = variants.clone().map(|v| v.name().to_lowercase());
                let equipment = variants.map(|v| {
                    let default = || exercises.lookup(v.name())?.default_equipment();
                    v.equipment().or_else(default).map(str::to_lowercase)
                });
                let identity = (
                    header.label().map(str::to_lowercase),
                    names.collect::<Vec<_>>(),
                    equipment.collect::<Vec<_>>(),
                );
                assert!(identities.insert(identity.clone()), "{text:?}");
                if last_progress(entry) == Some(&Progress::None) {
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

fn exercises<'a, 'p>(resolved: &'a Resolved<'p>) -> impl Iterator<Item = &'a ResolvedExercise<'p>> {
    let days = resolved.weeks().iter().flat_map(|week| week.days());
    days.flat_map(|day| day.exercises())
}

fn check_sets(text: &str, resolved: &Resolved<'_>) {
    for exercise in exercises(resolved) {
        let variations = exercise.set_variations();
        let current = variations.iter().filter(|v| v.is_current()).count();
        assert_eq!(current, 1, "{text:?}");
        let lists = exercise.set_lists().len();
        assert_eq!(variations.len(), lists.max(1), "{text:?}");
        if lists == 0 {
            assert_eq!(variations[0].sets().count(), 0, "{text:?}");
        }
        for (variation, list) in variations.iter().zip(exercise.set_lists()) {
            let sets: Vec<_> = variation.sets().collect();
            let mut end = 0;
            for group in list.groups() {
                let start = end;
                end += usize::try_from(group.count()).expect("a count fits");
                let amrap = match group.second_count_and_reps() {
                    Some(_) => group.second_count_is_marked(),
                    None => group.reps().is_amrap(),
                };
                for set in &sets[start.min(1000)..end.min(1000)] {
                    assert_eq!(set.is_amrap(), amrap, "{text:?}");
                }
            }
            assert_eq!(sets.len(), end.min(1000), "{text:?}");
        }
        assert!(exercise.warmup().sets().count() <= 1000, "{text:?}");
    }
    let listed = exercises(resolved).flat_map(|exercise| {
        let variations = exercise.set_variations();
        let counts: Vec<_> = variations.iter().map(|v| v.sets().count()).collect();
        counts.into_iter().chain([exercise.warmup().sets().count()])
    });
    let mut total = 0;
    for count in listed {
        total += count;
        if total > PRINTED_SETS {
            return;
        }
    }
    let printed = resolved.to_json().to_string();
    let parsed = workload::json::parse(&printed).expect("the printed JSON parses");
    assert_eq!(parsed.to_string(), printed, "{text:?}");
}

fn check_errors(text: &str, resolved: &Resolved<'_>) {
    let positions: Vec<_> = resolved.errors.iter().map(|e| (e.line, e.column)).collect();
    assert!(positions.is_sorted(), "{text:?}");
    let unknown_names = [
        ResolveExpected::KnownExercise,
        ResolveExpected::KnownEquipment,
    ]
    .map(Into::into);
    let limits = [ResolveExpected::ShorterSetLabel, ResolveExpected::FewerSets].map(Into::into);
    for error in &resolved.errors {
        let is_unknown_name = unknown_names.contains(&error.expected);
        let as_written = is_unknown_name || limits.contains(&error.expected);
        let weeks = 1..=resolved.weeks().len();
        let in_a_week = error.week.is_some_and(|week| weeks.contains(&week));
        assert_eq!(in_a_week, !as_written, "{text:?}");
        assert_eq!(error.week.is_none(), as_written, "{text:?}");
        let physical = text
            .split('\n')
            .nth(error.line - 1)
            .expect("the diagnostic's line exists");
        let at = byte_offset_of_utf16_column(physical, error.column)
            .unwrap_or_else(|| panic!("no character starts at the column in {text:?}"));
        let is_found = if is_unknown_name {
            physical[at..].contains(&error.found)
        } else {
            physical[at..].starts_with(&error.found)
        };
        assert!(is_found, "{text:?}");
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
