//! Helpers that the unit tests share: they render a source as short lines of
//! text, so that a test is a table of sources and what each one gives.

use std::fmt::Write as _;

use crate::model::{Heading, Program};
use crate::{
    Diagnostic, Exercise, ExerciseList, ExerciseOrigin, Header, ResolvedExercise, SectionKind,
    Warmup, parse, resolve,
};

/// Checks that every source renders as the lines beside it.
pub(crate) fn check(render: fn(&str) -> Vec<String>, cases: &[(&str, &[&str])]) {
    let actual: Vec<_> = (cases.iter())
        .map(|(source, _)| ((*source).to_owned(), render(source)))
        .collect();
    let expected: Vec<_> = (cases.iter())
        .map(|(source, lines)| {
            let lines = lines.iter().map(|line| (*line).to_owned());
            ((*source).to_owned(), lines.collect::<Vec<_>>())
        })
        .collect();
    assert_eq!(actual, expected);
}

/// The byte offset of a UTF-16 column of one physical line.
pub(crate) fn byte_at_column(physical: &str, column: usize) -> usize {
    let mut units = 0;
    for (at, c) in physical.char_indices() {
        if units == column {
            return at;
        }
        units += c.len_utf16();
    }
    assert_eq!(
        units, column,
        "no character starts at this column of {physical:?}"
    );
    physical.len()
}

/// Checks that the errors of a source come in the order of their positions.
pub(crate) fn assert_errors_are_in_source_order(source: &str, errors: &[Diagnostic]) {
    let positions: Vec<_> = errors.iter().map(|e| (e.line, e.column)).collect();
    assert!(positions.is_sorted(), "{source:?}");
}

/// Checks that each error's position is where its found text stands.
pub(crate) fn assert_each_error_points_at_its_found_text(source: &str, errors: &[Diagnostic]) {
    assert_errors_are_in_source_order(source, errors);
    for error in errors {
        let physical = source.split('\n').nth(error.line - 1).unwrap();
        let at = byte_at_column(physical, error.column);
        assert!(physical[at..].starts_with(&error.found), "{source:?}");
    }
}

/// One line for every exercise line of the source (its header, then each
/// section as parsed), followed by one line for every syntax error.
pub(crate) fn parsed(source: &str) -> Vec<String> {
    let parse = parse(source);
    let exercises = parse.tree.lines().iter().filter_map(|line| line.exercise());
    let mut lines: Vec<_> = exercises
        .map(|exercise| {
            let header = exercise.header().map_or("invalid".to_owned(), header);
            let sections = exercise
                .sections()
                .iter()
                .map(|section| match section.kind() {
                    SectionKind::Sets(list) => format!("sets {list}"),
                    SectionKind::Overrides(values) => format!("wide {values}"),
                    SectionKind::Reuse(reuse) => format!("reuse {reuse}"),
                    SectionKind::Property(property) => format!("property {property}"),
                    SectionKind::Empty => "empty".to_owned(),
                    SectionKind::Invalid => "invalid".to_owned(),
                });
            let parts: Vec<_> = [header].into_iter().chain(sections).collect();
            parts.join(" / ")
        })
        .collect();
    lines.extend(parse.errors.iter().map(error));
    lines
}

/// One line for every week, day, or exercise line that has descriptions or
/// notes above it (its line number, then each of them), followed by one line
/// for every syntax error.
pub(crate) fn annotated(source: &str) -> Vec<String> {
    let parse = parse(source);
    let mut lines = Vec::new();
    for (line, number) in parse.tree.lines().iter().zip(1..) {
        let Some(annotations) = line.annotations() else {
            continue;
        };
        let descriptions = annotations.descriptions().iter().map(|description| {
            let mark = if description.is_current() { "!" } else { "" };
            let line_range = description.lines();
            format!(
                "{}..{} {mark}{:?}",
                line_range.start + 1,
                line_range.end + 1,
                description.content()
            )
        });
        let notes = annotations
            .notes()
            .iter()
            .map(|note| format!("note {} {:?}", note.line() + 1, note.text()));
        let parts: Vec<_> = descriptions.chain(notes).collect();
        if !parts.is_empty() {
            lines.push(format!("{number}: {}", parts.join("; ")));
        }
    }
    lines.extend(parse.errors.iter().map(error));
    lines
}

/// The exercises and equipment that [`resolved`] knows.
pub(crate) fn known() -> ExerciseList {
    let exercises = [
        ("Squat", Some("barbell")),
        ("Lunge", Some("barbell")),
        ("Bench Press", Some("barbell")),
        ("Deadlift", Some("barbell")),
        ("Plank", Some("bodyweight")),
        ("Chin Up", Some("bodyweight")),
        ("Push Up", Some("bodyweight")),
        ("Star Jump", None),
    ];
    let exercises = exercises.map(|(name, equipment)| {
        let exercise = Exercise::new(name, ExerciseOrigin::BuiltIn);
        match equipment {
            Some(equipment) => exercise.with_default_equipment(equipment),
            None => exercise,
        }
    });
    ExerciseList::new(exercises).with_equipment(["barbell", "dumbbell", "bodyweight", "trap bar"])
}

/// What `each` returns for every exercise of the resolved program, by week and
/// day.
pub(crate) fn exercises<T>(
    source: &str,
    each: impl Fn(&ResolvedExercise<'_>) -> T,
) -> Vec<Vec<Vec<T>>> {
    let program = Program::from_tree(&parse(source).tree);
    let resolved = resolve(&program, &known());
    let weeks = resolved.weeks().iter();
    weeks
        .map(|week| {
            let days = week.days().iter();
            days.map(|day| day.exercises().iter().map(&each).collect())
                .collect()
        })
        .collect()
}

/// One line for every described heading and every exercise of the resolved
/// program, followed by one line for every error of any kind.
pub(crate) fn resolved(source: &str) -> Vec<String> {
    let parse = parse(source);
    let program = Program::from_tree(&parse.tree);
    let resolved = resolve(&program, &known());
    let mut lines = Vec::new();
    for (week, number) in resolved.weeks().iter().zip(1..) {
        lines.extend(described(&format!("{number}"), week.heading()));
        for (day, day_number) in week.days().iter().zip(1..) {
            let at = format!("{number}.{day_number}");
            lines.extend(described(&at, day.heading()));
            let exercises = day.exercises().iter();
            lines.extend(exercises.map(|exercise| format!("{at} {}", self::exercise(exercise))));
        }
    }
    let mut errors: Vec<_> = (parse.errors.iter())
        .chain(&program.structure_errors())
        .chain(&resolved.errors)
        .map(|error| ((error.line, error.column), self::error(error)))
        .collect();
    errors.sort();
    lines.extend(errors.into_iter().map(|(_, error)| error));
    lines
}

fn described(at: &str, heading: &Heading) -> Option<String> {
    let description = heading.descriptions().first()?;
    Some(format!("{at} // {:?}", description.content()))
}

fn header(header: &Header) -> String {
    let mut label = header.label().map(|label| format!("{label}: "));
    let variants = header.variants().iter().map(|variant| {
        let mark = if variant.is_current() { "!" } else { "" };
        let label = label.take().unwrap_or_default();
        let equipment = variant
            .equipment()
            .map_or(String::new(), |e| format!(", {e}"));
        format!("{mark}{label}{}{equipment}", variant.name())
    });
    let mut text = variants.collect::<Vec<_>>().join(" | ");
    if let Some(position) = header.position() {
        let order = position.order().map(|order| order.to_string());
        let weeks = position
            .weeks()
            .map(|w| format!("{}-{}", w.first(), w.last()));
        let parts: Vec<_> = [order, weeks].into_iter().flatten().collect();
        write!(text, " [{}]", parts.join(", ")).expect("a String accepts writes");
    }
    text
}

fn exercise(exercise: &ResolvedExercise<'_>) -> String {
    let mut text = exercise.entry().header_text().trim().to_owned();
    let variations = exercise.set_variations();
    let lists = exercise
        .set_lists()
        .iter()
        .zip(&variations)
        .map(|(list, variation)| {
            let mark = if variation.is_current() && variations.len() > 1 {
                "*"
            } else {
                ""
            };
            format!("{mark}{list}")
        });
    let lists: Vec<_> = lists.collect();
    let mut add = |part: String| write!(text, " | {part}").expect("a String accepts writes");
    add(if lists.is_empty() {
        "no sets".to_owned()
    } else {
        lists.join(" / ")
    });
    if let Some(reused) = exercise.reused() {
        add(format!("from {}", reused.header_text().trim()));
    }
    if let Some(progress) = exercise.progress() {
        add(format!("progress {progress}"));
    }
    if let Some(update) = exercise.update() {
        add(format!("update {update}"));
    }
    match exercise.warmup() {
        Warmup::Default => {}
        Warmup::None => add("warmup none".to_owned()),
        Warmup::Sets(warmup_lists) => {
            let warmup_lists = warmup_lists.as_slice().iter().map(ToString::to_string);
            let warmup_lists: Vec<_> = warmup_lists.collect();
            add(format!("warmup {}", warmup_lists.join(", ")));
        }
    }
    if let Some(superset) = exercise.superset() {
        add(format!("superset {superset}"));
    }
    if let Some(description) = exercise.description() {
        add(format!("// {description:?}"));
    }
    text
}

fn error(error: &Diagnostic) -> String {
    let week = error
        .week
        .map_or(String::new(), |week| format!(" in week {week}"));
    format!(
        "{}:{}{week} {:?} => {:?}",
        error.line, error.column, error.found, error.expected
    )
}
