#![no_main]

use std::ptr;

use libfuzzer_sys::fuzz_target;
use workload::json::{Object, Value};
use workload::model::Program;
use workload::{Change, CompletedWorkout, ExerciseList, Resolved, ResolvedDay, ResolvedExercise};

const LISTED_SETS: usize = 10_000;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let program = Program::from_tree(&workload::parse(text).tree);
    let resolved = workload::resolve(&program, &ExerciseList::default());
    if printed_sets(&resolved) > LISTED_SETS {
        return;
    }
    let printed = resolved.to_json();
    for (w, week) in resolved.weeks().iter().enumerate() {
        for (d, day) in week.days().iter().enumerate() {
            let identities = identities(&printed, w, d);
            let value = whole_day(w + 1, d + 1, day, &identities);
            let workout = CompletedWorkout::from_json(&value)
                .unwrap_or_else(|error| panic!("{error} in {text:?}"));
            assert_eq!(workout.to_json(), value, "{text:?}");
            let evaluation = workload::evaluate(&resolved, &workout);
            assert_eq!(evaluation.errors, [], "{text:?}");
            for edit in evaluation.edits() {
                let mut exercises = day.exercises().iter();
                let on_day = exercises.any(|exercise| ptr::eq(exercise, edit.exercise()));
                assert!(on_day, "{text:?}");
                let lowered = matches!(edit.change(), Change::LowerWeight(_));
                assert!(!lowered, "{text:?}");
            }
            let past_last_day = whole_day(w + 1, week.days().len() + 1, day, &identities);
            let workout = CompletedWorkout::from_json(&past_last_day)
                .unwrap_or_else(|error| panic!("{error} in {text:?}"));
            let evaluation = workload::evaluate(&resolved, &workout);
            assert!(evaluation.edits().is_empty(), "{text:?}");
            assert_eq!(evaluation.errors.len(), 1, "{text:?}");
        }
    }
});

fn object(fields: Vec<(&str, Value)>) -> Value {
    let fields = fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value));
    Value::Object(Object::new(fields.collect()).expect("no key is repeated"))
}

fn working_reps(exercise: &ResolvedExercise<'_>) -> Vec<u32> {
    let variations = exercise.set_variations();
    let first = variations.first().into_iter();
    first
        .flat_map(|variation| variation.sets().map(|set| set.min_reps()))
        .collect()
}

fn warmup_reps(exercise: &ResolvedExercise<'_>) -> Vec<u32> {
    exercise.warmup().sets().map(|set| set.min_reps()).collect()
}

fn printed_sets(resolved: &Resolved<'_>) -> usize {
    let days = resolved.weeks().iter().flat_map(|week| week.days());
    let exercises = days.flat_map(|day| day.exercises());
    let mut printed = 0;
    for exercise in exercises {
        let variations = exercise.set_variations();
        let working: usize = variations.iter().map(|v| v.sets().count()).sum();
        printed += working + exercise.warmup().sets().count();
        if printed > LISTED_SETS {
            break;
        }
    }
    printed
}

fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    match value.get(key) {
        Some(Value::Array(items)) => items,
        _ => panic!("the resolved program has {key}"),
    }
}

/// The identity of each exercise of a day, as the resolved program prints it.
fn identities(printed: &Value, week: usize, day: usize) -> Vec<Value> {
    let day = &items(&items(printed, "weeks")[week], "days")[day];
    let exercises = items(day, "exercises").iter();
    exercises
        .map(|exercise| exercise.get("exercise").expect("an identity").clone())
        .collect()
}

fn sets(variation: Option<u32>, reps: Vec<u32>) -> impl Iterator<Item = Value> {
    reps.into_iter().enumerate().map(move |(index, reps)| {
        object(vec![
            ("variation", variation.into()),
            ("set", (index + 1).into()),
            ("reps", reps.into()),
            ("weight", Value::Null),
            ("rpe", Value::Null),
        ])
    })
}

/// A workout that lists every warmup set the resolver lists and every set of
/// the first set variation, each done for the reps it's written with.
fn whole_day(week: usize, day: usize, resolved: &ResolvedDay<'_>, identities: &[Value]) -> Value {
    let exercises = resolved.exercises().iter().zip(identities);
    let exercises = exercises.map(|(exercise, identity)| {
        let listed = sets(None, warmup_reps(exercise)).chain(sets(Some(1), working_reps(exercise)));
        object(vec![
            ("exercise", identity.clone()),
            ("sets", Value::Array(listed.collect())),
        ])
    });
    object(vec![
        ("week", week.into()),
        ("day", day.into()),
        ("exercises", Value::Array(exercises.collect())),
    ])
}
