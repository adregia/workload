//! Checks `write_back` on every program and every workout in a bound, against
//! the independent model in `reference`. Run it with `just verify-write-back`.
//!
//! The property: after a workout, the rewritten program resolves to exactly
//! what section 10 of `docs/spec.md` says for the exercises performed, and to
//! what it already said for everything else. An exercise reported as an error
//! changes nothing.

// Tables and end-to-end checks are long by nature; the limit is for the crates themselves.
#![allow(clippy::too_many_lines)]

mod reference;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use reference::{Athlete, Done, Effect, Performance, Set, State, after, name_and_label, state};
use workload::json::{Object, Value};
use workload::model::Program;
use workload::{
    AthleteSettings, CompletedWorkout, EvaluateExpected, Exercise, ExerciseList, ExerciseOrigin,
    LoadUnit, parse, resolve, write_back,
};

/// The sets of the first line, `Keg Lift`.
const SETS: [&str; 19] = [
    "2x5 100lb",
    "2x5 / 100lb",
    "2x5, 100lb",
    "2x5",
    "2x5 ?+",
    "1x5 100lb, 1x3 90lb",
    "1x5 100lb, 1x3 / 60s",
    "2x5 100lb+ @9 60s (top)",
    "2x3-5+ 100lb",
    "1x5, 1x3-7 100lb",
    "2x5 1x3 100lb",
    "2x5 100lb / 1x3 90lb",
    "2x5 / !1x3 / 100lb, 60s",
    "2x5, 100lb / 3x3 90lb",
    "2x5 100lb 80% / 60s, 90lb",
    "2x5 100lb / 0x5",
    "100lb / 2x5 / 60s, 90lb / 50%",
    "2x5 80%",
    "2x5 60kg",
];

/// What follows the sets of the first line.
const PROGRESSIONS: [&str; 12] = [
    "",
    " / progress: none",
    " / progress: lp(5lb)",
    " / progress: lp(0lb)",
    " / progress: lp(5lb, 2)",
    " / progress: lp(5lb, 2, 1, 10lb, 2, 1)",
    " / progress: lp(5lb, 1, 0, 10lb)",
    " / progress: lp(2.5kg, 1, 0, 0.3kg) / warmup: 1x5 50%",
    " / progress: dp(5lb, 3, 6)",
    " / progress: dp(5lb, 5, 5)",
    " / progress: sum(8, 5lb)",
    " / progress: lp(5%, 2, 0, 10%, 2)",
];

/// The first line's header, and what follows it on every line.
const HEADERS: [(&str, &str); 3] = [
    ("Keg Lift", ""),
    ("Keg Lift[1-2]", ""),
    ("Keg Lift", " / used: none"),
];

/// The label of exercises that only take up a place in a day and are never
/// performed.
const FILLER: &str = "filler";

/// The second line of the first day, or all its lines after the first.
const SECOND_LINES: [&str; 19] = [
    "",
    "Log Lift / 2x5 100lb",
    "Log Lift / 2x5 / 80lb / progress: lp(5lb, 2)",
    "top: Keg Lift / 2x5 100lb / progress: lp(5lb)",
    "Log Lift / ...Keg Lift",
    "Log Lift / ...Keg Lift / 90lb",
    "Log Lift / ...Keg Lift / 60s",
    "Log Lift / 60s / ...Keg Lift \\\n  / 90lb, @8 ",
    "Log Lift / ...Keg Lift / 3x4",
    "Log Lift / 1x4 / ...Keg Lift / 1x4 70lb",
    "Log Lift / ...Keg Lift / 60%",
    "Log Lift / ...Keg Lift / progress: none",
    "Log Lift / ...Keg Lift / progress: lp(10lb, 2, 1)",
    "Log Lift / ...Keg Lift / 3x4 / progress: dp(5lb, 3, 6)",
    "Log Lift[1-2] / ...Keg Lift",
    "// Slow\nLog Lift[1-3] / 60s / ...Keg Lift / progress: dp(5lb, 3, 5)",
    "Log Lift[1-2] / ...Keg Lift / 90lb",
    "filler: Sled Drag / 1x1\nfiller: Log Lift[1-2] / 1x1\nLog Lift[1-2] / ...Keg Lift / progress: lp(5lb)",
    "Log Lift[1-2] / 2x5 80lb / progress: lp(5lb)",
];

/// What follows the first day.
const TAILS: [&str; 17] = [
    "",
    "## Light\nKeg Lift / 3x3 120lb\n",
    "## Light\nKeg Lift / 1x3\n",
    "## Light\nKeg Lift / 1x4, 2x2-4 70lb\n",
    "## Light\nKeg Lift / 2x5 60%\n",
    "## Light\nKeg Lift / 2x5 50kg\n",
    "## Light\nKeg Lift / ...Keg Lift[1:1]\n",
    "## Light\nKeg Lift / ...Keg Lift[1:1] / 80lb\n",
    "## Light\nKeg Lift / ...Keg Lift[1:1] / 3x4\n",
    "## Light\nLog Lift / ...Keg Lift[1:1]\n",
    "## Light\nLog Lift / 2x2 70lb\n",
    "## Light\nSled Drag / 2x5 100lb / progress: lp(5lb, 2)\nLog Lift / ...Sled Drag\n",
    "# Next\n## Heavy\n",
    "# Next\n## Heavy\nKeg Lift / 2x5 110lb\n",
    "# Next\n## Heavy\nKeg Lift / 2x5 110lb\nLog Lift[1-2] / ...Keg Lift / progress: lp(5lb)\n",
    "# Next\n## Heavy\nSled Drag / 1x1\nKeg Lift / 2x5 110lb\n# Last\n## Heavy\nKeg Lift / 2x4\n",
    "# Next\n## Heavy\nLog Lift / 2x2 70lb\n",
];

/// How a performed exercise went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    /// Every set reached its written reps, or the upper bound of its range.
    AsWritten,
    /// Every set reached only the lower bound of its range.
    LowerBound,
    /// The first set was done 10 heavier than written, in the written unit.
    FirstSetHeavier,
    /// The first set was done 5 lighter, which cancels an increase of 5, or at
    /// 0 if it has no weight.
    FirstSetLighter,
    /// The first set was done at 50kg.
    FirstSetInKilograms,
    /// The first set was done 10 heavier, and the last fell short.
    HeavierAndShort,
    /// The last set fell a rep short of its lower bound.
    LastSetShort,
    /// The last set wasn't recorded.
    LastSetLeftOut,
    /// Every set reached 6 reps.
    SixReps,
    /// Every set was recorded at RPE 9.
    Rpe9,
    /// The last set variation was done as written.
    LastVariation,
}

const STYLES: [Style; 11] = [
    Style::AsWritten,
    Style::LowerBound,
    Style::FirstSetHeavier,
    Style::FirstSetLighter,
    Style::FirstSetInKilograms,
    Style::HeavierAndShort,
    Style::LastSetShort,
    Style::LastSetLeftOut,
    Style::SixReps,
    Style::Rpe9,
    Style::LastVariation,
];

/// The styles used when following sessions in a row.
const SESSION_STYLES: [Style; 4] = [
    Style::AsWritten,
    Style::FirstSetHeavier,
    Style::LastSetShort,
    Style::SixReps,
];

fn performance(exercise: &str, variations: &[(bool, Vec<Set>)], style: Style) -> Performance {
    let variation = match style {
        Style::LastVariation => variations.len() - 1,
        _ => 0,
    };
    let sets = &variations[variation].1;
    let last = sets.len().saturating_sub(1);
    let sets = sets.iter().enumerate().filter_map(|(index, set)| {
        let as_written = set.max.unwrap_or(set.min);
        let changed_by = |by: i64| {
            let (amount, unit) = set.load.unwrap_or((0, LoadUnit::Pounds));
            // A recorded weight has no sign and is never a percentage.
            let weight = ((amount + by).max(0), unit);
            (index == 0 && unit != LoadUnit::Percent).then_some(weight)
        };
        let done = Done {
            set: index,
            reps: as_written,
            weight: None,
            rpe: None,
        };
        match style {
            Style::AsWritten | Style::LastVariation => Some(done),
            Style::LowerBound => Some(Done {
                reps: set.min,
                ..done
            }),
            Style::FirstSetHeavier => Some(Done {
                weight: changed_by(1000),
                ..done
            }),
            Style::FirstSetLighter => Some(Done {
                weight: changed_by(-500),
                ..done
            }),
            Style::FirstSetInKilograms => Some(Done {
                weight: (index == 0).then_some((5000, LoadUnit::Kilograms)),
                ..done
            }),
            Style::HeavierAndShort => Some(Done {
                reps: if index == last {
                    set.min.saturating_sub(1)
                } else {
                    as_written
                },
                weight: changed_by(1000),
                ..done
            }),
            Style::LastSetShort if index == last => Some(Done {
                reps: set.min.saturating_sub(1),
                ..done
            }),
            Style::LastSetLeftOut if index == last => None,
            Style::LastSetShort | Style::LastSetLeftOut => Some(done),
            Style::SixReps => Some(Done { reps: 6, ..done }),
            Style::Rpe9 => Some(Done {
                rpe: Some(900),
                ..done
            }),
        }
    });
    Performance {
        exercise: exercise.to_owned(),
        variation,
        sets: sets.collect(),
    }
}

fn object(fields: Vec<(&str, Value)>) -> Value {
    let fields = fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value));
    Value::Object(Object::new(fields.collect()).expect("no key is repeated"))
}

fn decimal(hundredths: i64) -> Value {
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
        .as_str()
        .into()
}

fn set_json(variation: usize, done: &Done) -> Value {
    let weight = done.weight.map(|(amount, unit)| {
        let unit = match unit {
            LoadUnit::Kilograms => "kg",
            _ => "lb",
        };
        object(vec![("amount", decimal(amount)), ("unit", unit.into())])
    });
    object(vec![
        ("variation", (variation + 1).into()),
        ("set", (done.set + 1).into()),
        ("reps", done.reps.into()),
        ("weight", weight.unwrap_or(Value::Null)),
        ("rpe", done.rpe.map_or(Value::Null, decimal)),
    ])
}

/// An exercise done in a workout: its name and label, and how it went.
type Entry = ((String, Option<String>), Performance);

fn shown(((name, _), performance): &Entry) -> String {
    let sets = performance.sets.iter().map(|done| {
        let weight = done
            .weight
            .map(|(amount, unit)| format!(" at {}.{:02} {unit}", amount / 100, amount % 100));
        let rpe = done.rpe.map(|rpe| format!(" @{}", rpe / 100));
        let (weight, rpe) = (weight.unwrap_or_default(), rpe.unwrap_or_default());
        format!("set {}: {} reps{weight}{rpe}", done.set + 1, done.reps)
    });
    let sets: Vec<_> = sets.collect();
    let sets = if sets.is_empty() {
        "no sets".to_owned()
    } else {
        sets.join(", ")
    };
    format!(
        "{name}, set variation {} ({sets})",
        performance.variation + 1
    )
}

fn workout((week, day): (usize, usize), entries: &[Entry]) -> CompletedWorkout {
    let exercises = entries.iter().map(|((name, label), performance)| {
        let names = Value::Array(vec![name.as_str().into()]);
        let sets = performance.sets.iter();
        let sets = sets.map(|done| set_json(performance.variation, done));
        let identity = object(vec![
            ("label", label.as_deref().into()),
            ("names", names),
            ("equipment", Value::Array(vec![Value::Null])),
        ]);
        object(vec![
            ("exercise", identity),
            ("sets", Value::Array(sets.collect())),
        ])
    });
    let value = object(vec![
        ("week", (week + 1).into()),
        ("day", (day + 1).into()),
        ("exercises", Value::Array(exercises.collect())),
    ]);
    CompletedWorkout::from_json(&value).expect("the bound's workouts are valid")
}

fn settings(athlete: Athlete) -> AthleteSettings {
    let unit = athlete.unit.to_string();
    let exercises = ["keg lift", "log lift", "sled drag"].map(|name| {
        let max = object(vec![
            ("amount", athlete.max.to_string().into()),
            ("unit", unit.as_str().into()),
        ]);
        object(vec![
            ("name", name.into()),
            ("equipment", Value::Null),
            ("oneRepMax", max),
            ("rounding", athlete.step.to_string().into()),
        ])
    });
    let value = object(vec![
        ("unit", unit.as_str().into()),
        ("exercises", Value::Array(exercises.to_vec())),
    ]);
    AthleteSettings::from_json(&value).expect("the bound's settings are valid")
}

/// How often each kind of outcome was reached, so that a check that stops
/// reaching one fails instead of passing on nothing.
#[derive(Debug, Default)]
struct Tally {
    programs: usize,
    invalid: usize,
    workouts: usize,
    effects: BTreeMap<Effect, usize>,
    /// How often each kind of violation occurs, and its shortest case.
    violations: BTreeMap<&'static str, (usize, String)>,
    /// The programs without errors.
    valid: Vec<String>,
}

impl Tally {
    fn add(&mut self, other: Self) {
        self.programs += other.programs;
        self.invalid += other.invalid;
        self.workouts += other.workouts;
        self.valid.extend(other.valid);
        for (effect, count) in other.effects {
            *self.effects.entry(effect).or_default() += count;
        }
        for (kind, (count, report)) in other.violations {
            self.violation(kind, count, report);
        }
    }

    fn violation(&mut self, kind: &'static str, count: usize, report: String) {
        let first = || (0, report.clone());
        let (total, shortest) = self.violations.entry(kind).or_insert_with(first);
        *total += count;
        if (report.len(), &report) < (shortest.len(), shortest) {
            *shortest = report;
        }
    }
}

fn exercises() -> ExerciseList {
    let names = ["Keg Lift", "Log Lift", "Sled Drag"];
    ExerciseList::new(names.map(|name| Exercise::new(name, ExerciseOrigin::Custom)))
}

/// The state of each text written for one program, or its errors. Many workouts
/// write the same text.
struct States<'l> {
    list: &'l ExerciseList,
    by_text: HashMap<String, Result<State, String>>,
}

impl States<'_> {
    fn of(&mut self, text: &str) -> &Result<State, String> {
        if !self.by_text.contains_key(text) {
            let state = state_of(text, self.list);
            self.by_text.insert(text.to_owned(), state);
        }
        &self.by_text[text]
    }
}

fn state_of(text: &str, list: &ExerciseList) -> Result<State, String> {
    let parsed = parse(text);
    let program = Program::from_tree(&parsed.tree);
    let resolved = resolve(&program, list);
    if parsed.errors.is_empty() && resolved.errors.is_empty() {
        Ok(state(&program, &resolved))
    } else {
        Err(format!("{:?} {:?}", parsed.errors, resolved.errors))
    }
}

/// Checks every workout of one program. Returns the programs written, for
/// following sessions in a row, or `None` for a program with errors.
fn check_program(
    text: &str,
    styles: &[Style],
    list: &ExerciseList,
    athlete: Option<Athlete>,
    tally: &mut Tally,
) -> Option<Vec<String>> {
    let parsed = parse(text);
    let program = Program::from_tree(&parsed.tree);
    let resolved = resolve(&program, list);
    let is_valid = parsed.errors.is_empty()
        && program.structure_errors().is_empty()
        && resolved.errors.is_empty();
    if !is_valid {
        tally.invalid += 1;
        return None;
    }
    tally.programs += 1;
    tally.valid.push(text.to_owned());
    let before = state(&program, &resolved);
    let settings = athlete.map(settings);
    let mut next = Vec::new();
    let mut states = States {
        list,
        by_text: HashMap::new(),
    };
    for (week, resolved_week) in resolved.weeks().iter().enumerate() {
        for (day, resolved_day) in resolved_week.days().iter().enumerate() {
            let place = (week, day);
            let mut workouts: Vec<Vec<Entry>> = vec![Vec::new()];
            let on_day = before.iter().filter(|i| (i.week, i.day) == place);
            for (exercise, instance) in resolved_day.exercises().iter().zip(on_day) {
                let named = name_and_label(exercise);
                if named.1.as_deref() == Some(FILLER) {
                    continue;
                }
                let done = styles.iter().filter(|style| {
                    **style != Style::LastVariation || instance.variations.len() > 1
                });
                let done: Vec<_> = done
                    .map(|&style| performance(&instance.exercise, &instance.variations, style))
                    .map(|performance| (named.clone(), performance))
                    .collect();
                workouts = (workouts.into_iter())
                    .flat_map(|others| {
                        let with = done.iter().map({
                            let others = others.clone();
                            move |entry| [&others[..], std::slice::from_ref(entry)].concat()
                        });
                        with.chain([others]).collect::<Vec<_>>()
                    })
                    .collect();
            }
            for entries in &workouts {
                let done = workout(place, entries);
                let written = write_back(&parsed.tree, &resolved, &done, settings.as_ref());
                tally.workouts += 1;
                let entries = (&entries[..], athlete);
                check_workout(text, &before, place, entries, &written, &mut states, tally);
                next.push(written.text().to_owned());
            }
        }
    }
    Some(next)
}

/// Whether a line of the exercise that reuses a line with a section-wide
/// weight comes to hold weights and percentages. That weight wins over a
/// percentage in a set list, so the reusing line can't express it.
fn mixes_loads_over_a_wide_weight(before: &State, after: &State, exercise: &str) -> bool {
    before.iter().zip(after).any(|(before, after)| {
        let loads = after.variations.iter().flat_map(|(_, sets)| sets);
        let loads: Vec<_> = loads.filter_map(|set| set.load).collect();
        let is_percentage = |(_, unit): &(i64, LoadUnit)| *unit == LoadUnit::Percent;
        let is_mixed = loads.iter().any(is_percentage) && !loads.iter().all(is_percentage);
        before.exercise == exercise && before.reuses_wide_weight && is_mixed
    })
}

fn check_workout(
    text: &str,
    before: &State,
    place: (usize, usize),
    (entries, athlete): (&[Entry], Option<Athlete>),
    written: &workload::WriteBack,
    states: &mut States<'_>,
    tally: &mut Tally,
) {
    let mut expected = before.clone();
    let mut problems: Vec<(&'static str, String)> = Vec::new();
    // Exercises that share a line are refused together.
    let has_inexpressible_mix = athlete.is_some()
        && entries.iter().any(|(_, performance)| {
            let (state, _) = after(before, place, performance, athlete);
            mixes_loads_over_a_wide_weight(before, &state, &performance.exercise)
        });
    for (index, (_, performance)) in entries.iter().enumerate() {
        let path = format!("exercises[{index}]");
        let error = written.errors.iter().find(|error| error.path == path);
        let (state, effect) = after(&expected, place, performance, athlete);
        *tally.effects.entry(effect).or_default() += 1;
        match (error, effect) {
            (None, Effect::OutOfScope) => {
                let problem = "an exercise that is out of scope isn't reported";
                problems.push((problem, path));
            }
            (None, _) => expected = state,
            (Some(_), Effect::OutOfScope) => {}
            (Some(error), _)
                if error.expected == EvaluateExpected::WritableChange && has_inexpressible_mix => {}
            (Some(error), _) => {
                let problem = match error.expected {
                    EvaluateExpected::WritableChange | EvaluateExpected::OneTextPerLine => {
                        "a change that the text can say is refused"
                    }
                    _ => "an exercise that is in scope is reported out of scope",
                };
                problems.push((problem, error.to_string()));
            }
        }
    }
    if written.errors.len() > entries.len() {
        problems.push(("the program is rejected", format!("{:?}", written.errors)));
    }
    match states.of(written.text()) {
        Err(errors) => problems.push(("the rewritten program has errors", errors.clone())),
        Ok(now) => {
            let performed = |exercise: &str| entries.iter().any(|(_, p)| p.exercise == exercise);
            if now.len() != expected.len() {
                problems.push(("the rewritten program has other lines", String::new()));
            }
            for (found, wanted) in now.iter().zip(&expected) {
                let differs = (
                    &found.exercise,
                    &found.kept,
                    &found.variations,
                    &found.progression,
                ) != (
                    &wanted.exercise,
                    &wanted.kept,
                    &wanted.variations,
                    &wanted.progression,
                );
                if differs {
                    let kind = if performed(&wanted.exercise) {
                        "a performed exercise doesn't change as section 10 says"
                    } else {
                        "an exercise that wasn't performed changes"
                    };
                    problems.push((kind, format!("expected {wanted:?}\n     found {found:?}")));
                }
            }
        }
    }
    if expected == *before && written.text() != text {
        problems.push((
            "a workout that changes nothing edits the text",
            String::new(),
        ));
    }
    let templates = |program: &str| -> Vec<String> {
        let lines = program.lines().filter(|line| line.contains("used: none"));
        lines.map(str::to_owned).collect()
    };
    if templates(text) != templates(written.text()) {
        problems.push(("a template changes", String::new()));
    }
    for (kind, problem) in problems {
        let done: Vec<_> = entries.iter().map(shown).collect();
        let (week, day) = (place.0 + 1, place.1 + 1);
        let report = format!(
            "{text}\n  after week {week}, day {day}, with {athlete:?}, done: {}\n  \
             became\n\n{}\n  {problem}\n",
            done.join("; "),
            written.text()
        );
        tally.violation(kind, 1, report);
    }
}

fn programs(
    first_line_sets: &[&str],
    progressions: &[&str],
    second_lines: &[&str],
    tails: &[&str],
) -> Vec<String> {
    // `break-it.py` in the `verify-write-back` skill sets this to check only
    // every nth program. A pass counts only without it.
    let every = std::env::var("WRITE_BACK_EVERY").map_or(1, |every| {
        every.parse().expect("WRITE_BACK_EVERY is a whole number")
    });
    let mut programs = Vec::new();
    for (header, template) in HEADERS {
        for sets in first_line_sets {
            for progression in progressions {
                for second in second_lines {
                    for tail in tails {
                        let second = match *second {
                            "" => String::new(),
                            line => format!("{line}\n"),
                        };
                        programs.push(format!(
                            "# Base\n## Heavy\n{header} / {sets}{template}{progression}\n{second}{tail}"
                        ));
                    }
                }
            }
        }
    }
    programs.into_iter().step_by(every).collect()
}

/// Checks every program on every core, following each for `sessions` sessions
/// in a row. Each distinct program text is checked once.
fn check(
    programs: Vec<String>,
    styles: &[Style],
    sessions: usize,
    athlete: Option<Athlete>,
) -> Tally {
    let total = Mutex::new(Tally::default());
    let mut seen: HashSet<String> = programs.iter().cloned().collect();
    let mut programs = programs;
    for session in 1..=sessions {
        let (next, at) = (Mutex::new(Vec::new()), AtomicUsize::new(0));
        thread::scope(|scope| {
            for _ in 0..thread::available_parallelism().map_or(4, Into::into) {
                scope.spawn(|| {
                    let (list, mut tally, mut found) =
                        (exercises(), Tally::default(), HashSet::new());
                    while let Some(text) = programs.get(at.fetch_add(1, Ordering::Relaxed)) {
                        let written = check_program(text, styles, &list, athlete, &mut tally);
                        if session < sessions {
                            found.extend(written.into_iter().flatten());
                        }
                    }
                    total.lock().expect("no thread panics").add(tally);
                    next.lock().expect("no thread panics").extend(found);
                });
            }
        });
        let next = next.into_inner().expect("no thread panics");
        programs = next
            .into_iter()
            .filter(|text| seen.insert(text.clone()))
            .collect();
    }
    total.into_inner().expect("no thread panics")
}

fn assert_holds(name: &str, tally: &Tally) {
    println!(
        "{name}: {} programs ({} more in the bound have errors), {} workouts\n  \
         effects: {:?}",
        tally.programs, tally.invalid, tally.workouts, tally.effects,
    );
    for (kind, (count, _)) in &tally.violations {
        println!("  VIOLATED {count} times: {kind}");
    }
    for effect in [
        Effect::Nothing,
        Effect::Counts,
        Effect::Raises,
        Effect::Lowers,
        Effect::AddsReps,
        Effect::SetsWeights,
    ] {
        let reached = tally.effects.get(&effect).copied().unwrap_or(0);
        assert!(reached > 0, "{name}: no workout reaches {effect:?}");
    }
    let mut shown = String::new();
    for (kind, (_, report)) in &tally.violations {
        shown.push_str(&format!("\n=== {kind}; the shortest case:\n\n{report}"));
    }
    assert!(tally.violations.is_empty(), "{name} fails\n{shown}");
}

#[test]
#[ignore = "takes too long without optimizations; run `just verify-write-back`"]
fn one_session_changes_exactly_what_the_spec_says() {
    let programs = programs(&SETS, &PROGRESSIONS, &SECOND_LINES, &TAILS);
    let tally = check(programs, &STYLES, 1, None);
    let options = [&SETS[..], &PROGRESSIONS, &SECOND_LINES, &TAILS].concat();
    for option in options {
        let mut valid = tally.valid.iter();
        let reached = valid.any(|text| text.contains(option));
        assert!(reached, "every program with {option:?} has errors");
    }
    assert_holds("one session", &tally);
}

#[test]
#[ignore = "takes too long without optimizations; run `just verify-write-back`"]
fn sessions_in_a_row_change_exactly_what_the_spec_says() {
    let sets = [
        "2x5 100lb",
        "2x5 / 100lb",
        "1x5 100lb, 1x3 / 60s",
        "2x5 / !1x3 / 100lb, 60s",
    ];
    let progressions = [
        " / progress: lp(5lb, 2, 0, 10lb, 2)",
        " / progress: dp(5lb, 4, 6)",
        " / progress: sum(8, 5lb)",
    ];
    let second_lines = [
        "",
        "Log Lift / ...Keg Lift",
        "Log Lift / ...Keg Lift / 90lb",
        "Log Lift / ...Keg Lift / 3x4 / progress: lp(10lb, 2)",
    ];
    let tails = [
        "",
        "## Light\nKeg Lift / 3x3 120lb\n",
        "## Light\nKeg Lift / ...Keg Lift[1:1] / 60s\n",
    ];
    let programs = programs(&sets, &progressions, &second_lines, &tails);
    assert_holds(
        "sessions in a row",
        &check(programs, &SESSION_STYLES, 3, None),
    );
}

#[test]
#[ignore = "takes too long without optimizations; run `just verify-write-back`"]
fn a_session_with_settings_changes_exactly_what_the_spec_says() {
    let progressions = [
        " / progress: lp(5lb, 1, 0, 2.5kg)",
        " / progress: lp(0.3kg, 1, 0, 3%)",
        " / progress: lp(7%, 1, 0, 0.3lb)",
        " / progress: lp(0%, 2, 0, 5%, 2, 0)",
        " / progress: dp(2.5%, 3, 5)",
        " / progress: sum(8, 2.5kg)",
        " / progress: sum(8, 2.5%)",
    ];
    let second_lines = [
        "",
        "Log Lift / ...Keg Lift",
        "Log Lift / ...Keg Lift / 60%",
        "Log Lift[1-2] / 2x5 81.5% / progress: lp(1kg)",
    ];
    let tails = [
        "",
        "## Light\nKeg Lift / 1x3\n",
        "## Light\nKeg Lift / 1x4 33.3%, 2x2-4 7.25lb\n",
        "## Light\nKeg Lift / 3x5 61.3kg\n",
        "## Light\nKeg Lift / ...Keg Lift[1:1] / 77.7%\n",
        "# Next\n## Heavy\nKeg Lift / 2x5 110lb\n",
    ];
    let programs = programs(&SETS, &progressions, &second_lines, &tails);
    let athletes = [
        (LoadUnit::Pounds, 201.5, 10.0),
        (LoadUnit::Kilograms, 91.5, 2.5),
        // Every written weight rounds to 0.
        (LoadUnit::Pounds, 135.5, 1000.0),
    ];
    for (unit, max, step) in athletes {
        let athlete = Athlete { unit, max, step };
        let tally = check(programs.clone(), &STYLES, 1, Some(athlete));
        let out_of_scope = tally.effects.get(&Effect::OutOfScope);
        assert_eq!(out_of_scope, None, "settings leave nothing out of scope");
        assert_holds(&format!("with {athlete:?}"), &tally);
    }
}
