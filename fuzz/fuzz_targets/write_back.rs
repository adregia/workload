#![no_main]

use libfuzzer_sys::fuzz_target;
use workload::json::{Object, Value};
use workload::model::Program;
use workload::{
    AthleteSettings, CompletedWorkout, Exercise, ExerciseList, ExerciseOrigin, LoadUnit, ParseMode, Resolved,
    ResolvedExercise, WriteBack,
};

const LISTED_SETS: usize = 10_000;

/// Workout execution styles used to exercise different write-back paths:
/// successes, failures, group splitting, removing section-wide weight
/// overrides, alternate set variations, partial completion, and RPE checks.
#[derive(Clone, Copy)]
struct Style {
    reps: Reps,
    first_set_weight: Option<&'static str>,
    last_variation: bool,
    without_last_set: bool,
    rpe: Option<&'static str>,
}

#[derive(Clone, Copy)]
enum Reps {
    Written,
    Top,
    None,
}

const AS_WRITTEN: Style = Style {
    reps: Reps::Written,
    first_set_weight: None,
    last_variation: false,
    without_last_set: false,
    rpe: None,
};

const STYLES: [Style; 7] = [
    AS_WRITTEN,
    Style {
        reps: Reps::Top,
        ..AS_WRITTEN
    },
    Style {
        reps: Reps::Top,
        first_set_weight: Some("7.5"),
        ..AS_WRITTEN
    },
    Style {
        reps: Reps::Top,
        first_set_weight: Some("0"),
        last_variation: true,
        ..AS_WRITTEN
    },
    Style {
        reps: Reps::None,
        ..AS_WRITTEN
    },
    Style {
        reps: Reps::Top,
        without_last_set: true,
        ..AS_WRITTEN
    },
    Style {
        reps: Reps::Top,
        rpe: Some("9.5"),
        ..AS_WRITTEN
    },
];

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for mode in [ParseMode::Strict, ParseMode::Extended] {
        let parse = workload::parse_with_mode(text, mode);
        let (tree, parses) = (parse.tree, parse.errors.is_empty());
        let program = Program::from_tree(&tree);
        let unknown = workload::resolve(&program, &ExerciseList::default());
        let resolved = workload::resolve(&program, &known(&unknown.to_json()));
        if printed_sets(&resolved) > LISTED_SETS {
            continue;
        }
        let printed = resolved.to_json();
        let settings = settings(&printed);
        for (w, week) in resolved.weeks().iter().enumerate() {
            for (d, day) in week.days().iter().enumerate() {
                let identities = identities(&printed, w, d);
                for style in STYLES {
                    let value = whole_day(w + 1, d + 1, day.exercises(), &identities, style);
                    let workout = CompletedWorkout::from_json(&value)
                        .unwrap_or_else(|error| panic!("{error} in {text:?}"));
                    assert_eq!(workout.to_json(), value, "{text:?}");
                    for settings in [None, Some(&settings)] {
                        let written = workload::write_back(&tree, &resolved, &workout, settings);
                        for error in &written.errors {
                            let about_exercise = error.path.starts_with("exercises[")
                                && error.path.ends_with(']')
                                && !error.path.contains('.');
                            assert!(
                                error.path.is_empty() || about_exercise,
                                "{error} in {text:?}"
                            );
                        }
                        assert_untouched(text, &written);
                        if parses {
                            let parse = workload::parse_with_mode(written.text(), mode);
                            assert_eq!(parse.errors, [], "{text:?}");
                        }
                    }
                }
                let no_exercises = whole_day(w + 1, d + 1, &[], &[], AS_WRITTEN);
                let workout = CompletedWorkout::from_json(&no_exercises)
                    .unwrap_or_else(|error| panic!("{error} in {text:?}"));
                let written = workload::write_back(&tree, &resolved, &workout, None);
                assert_eq!(written.text(), text, "{text:?}");
                let last = week.days().len() + 1;
                let past_last_day =
                    whole_day(w + 1, last, day.exercises(), &identities, AS_WRITTEN);
                let workout = CompletedWorkout::from_json(&past_last_day)
                    .unwrap_or_else(|error| panic!("{error} in {text:?}"));
                let written = workload::write_back(&tree, &resolved, &workout, None);
                assert_eq!(written.text(), text, "{text:?}");
                assert_eq!(written.errors.len(), 1, "{text:?}");
            }
        }
    }
});

fn known(printed: &Value) -> ExerciseList {
    let mut names = Vec::new();
    let mut equipment = Vec::new();
    for week in items(printed, "weeks") {
        for day in items(week, "days") {
            for exercise in items(day, "exercises") {
                let identity = exercise.get("exercise").expect("an identity");
                names.extend(strings(items(identity, "names")));
                equipment.extend(strings(items(identity, "equipment")));
            }
        }
    }
    let exercises = names.into_iter();
    let exercises = exercises.map(|name| Exercise::new(name, ExerciseOrigin::Custom));
    ExerciseList::new(exercises).with_equipment(equipment)
}

/// Settings that list every variant of every exercise in the program.
fn settings(printed: &Value) -> AthleteSettings {
    let mut listed: Vec<(Value, Value)> = Vec::new();
    for week in items(printed, "weeks") {
        for day in items(week, "days") {
            for exercise in items(day, "exercises") {
                let identity = exercise.get("exercise").expect("an identity");
                let names = items(identity, "names").iter().cloned();
                for variant in names.zip(items(identity, "equipment").iter().cloned()) {
                    if !listed.contains(&variant) {
                        listed.push(variant);
                    }
                }
            }
        }
    }
    let exercises = listed.into_iter().map(|(name, equipment)| {
        let max = object(vec![("amount", "187.5".into()), ("unit", "lb".into())]);
        object(vec![
            ("name", name),
            ("equipment", equipment),
            ("oneRepMax", max),
            ("rounding", "2.5".into()),
        ])
    });
    let value = object(vec![
        ("unit", "kg".into()),
        ("exercises", Value::Array(exercises.collect())),
    ]);
    AthleteSettings::from_json(&value).expect("the settings are valid")
}

fn strings(items: &[Value]) -> impl Iterator<Item = String> + '_ {
    items.iter().filter_map(|item| match item {
        Value::String(text) => Some(text.clone()),
        _ => None,
    })
}

fn assert_untouched(text: &str, written: &WriteBack) {
    let after = written.text();
    let (mut before_at, mut after_at) = (0, 0);
    for edit in written.edits() {
        let (before, changed) = (edit.before(), edit.after());
        assert!(before.start >= before_at && changed.start >= after_at, "{text:?}");
        assert_eq!(
            text[before_at..before.start],
            after[after_at..changed.start],
            "{text:?}"
        );
        (before_at, after_at) = (before.end, changed.end);
    }
    assert_eq!(text[before_at..], after[after_at..], "{text:?}");
}

fn object(fields: Vec<(&str, Value)>) -> Value {
    let fields = fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value));
    Value::Object(Object::new(fields.collect()).expect("no key is repeated"))
}

fn working_sets(exercise: &ResolvedExercise<'_>, style: Style) -> Vec<Value> {
    let variations = exercise.set_variations();
    let at = match style.last_variation {
        true => variations.len().saturating_sub(1),
        false => 0,
    };
    let sets = variations.get(at).into_iter().flat_map(|variation| variation.sets());
    let listed = sets.enumerate().map(|(index, set)| {
        let reps = match style.reps {
            Reps::Written => set.min_reps(),
            Reps::Top => set.max_reps().unwrap_or(set.min_reps()),
            Reps::None => 0,
        };
        let weight = style.first_set_weight.filter(|_| index == 0).map(|amount| {
            let unit = match set.load().map(|load| load.unit()) {
                Some(LoadUnit::Kilograms) => "kg",
                _ => "lb",
            };
            object(vec![("amount", amount.into()), ("unit", unit.into())])
        });
        object(vec![
            ("variation", (at + 1).into()),
            ("set", (index + 1).into()),
            ("reps", reps.into()),
            ("weight", weight.unwrap_or(Value::Null)),
            ("rpe", style.rpe.map_or(Value::Null, Into::into)),
        ])
    });
    let mut listed: Vec<_> = listed.collect();
    if style.without_last_set {
        listed.pop();
    }
    listed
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

fn identities(printed: &Value, week: usize, day: usize) -> Vec<Value> {
    let day = &items(&items(printed, "weeks")[week], "days")[day];
    let exercises = items(day, "exercises").iter();
    exercises
        .map(|exercise| exercise.get("exercise").expect("an identity").clone())
        .collect()
}

fn warmup_sets(reps: Vec<u32>) -> impl Iterator<Item = Value> {
    reps.into_iter().enumerate().map(move |(index, reps)| {
        object(vec![
            ("variation", Value::Null),
            ("set", (index + 1).into()),
            ("reps", reps.into()),
            ("weight", Value::Null),
            ("rpe", Value::Null),
        ])
    })
}

fn whole_day(
    week: usize,
    day: usize,
    exercises: &[ResolvedExercise<'_>],
    identities: &[Value],
    style: Style,
) -> Value {
    let exercises = exercises.iter().zip(identities);
    let exercises = exercises.map(|(exercise, identity)| {
        let listed = warmup_sets(warmup_reps(exercise)).chain(working_sets(exercise, style));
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
