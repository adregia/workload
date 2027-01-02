//! Compares Workload against the results of an oracle run: whether both sides
//! accept each program, where both reject it, and whether both resolve it
//! identically. For cases with a completed workout, it also compares the
//! rewritten program text from both sides by resolving each with Workload's
//! resolver and checking that the resulting programs match. `oracle/upstream.js`
//! generates the results file; see "Oracle runs" in the README.

#[path = "../common/mod.rs"]
mod common;
mod selftest;

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use common::{expected_id, match_expectation};
use workload::json::{self, Number, Object, Value};
use workload::model::Program;
use workload::{
    AthleteSettings, CompletedWorkout, Diagnostic, EvaluateExpected, Exercise, ExerciseList,
    ExerciseOrigin,
};

const RESULTS: &str = "WORKLOAD_ORACLE_RESULTS";
const INPUTS: &str = "WORKLOAD_ORACLE_INPUTS";

/// The cases where Workload differs from upstream on purpose, each with the
/// decision behind it. Such a case is still compared and shown in the report,
/// and it fails the comparison only once it stops differing, so that a
/// decision that no longer applies gets removed from here.
const RECORDED_DECISIONS: [Decision; 14] = [
    (
        "front-matter/strict-rejected-interior-syntax",
        "Workload rejects a closed front matter block in strict mode with a single `line.no-front-matter` diagnostic at 1:0 without cascading into its body; upstream has no front matter and reports the interior syntax error on line 3",
    ),
    (
        "inheritance/follow-on-script-error-at-section",
        "Workload reports the reuse that fails; upstream reports another line's script reuse as not found, which follows from that failure",
    ),
    (
        "inheritance/follow-on-script-error-copied-update",
        "Workload reports the reuse that fails; upstream reports another line's script reuse as not found, which follows from that failure",
    ),
    (
        "inheritance/follow-on-script-error-other-exercise",
        "Workload reports the reuse that fails; upstream reports another line's script reuse as not found, which follows from that failure",
    ),
    (
        "inheritance/follow-on-script-error-own-line",
        "Workload reports the reuse that fails; upstream reports another line's script reuse as not found, which follows from that failure",
    ),
    (
        "inheritance/follow-on-script-error-owner-line",
        "Workload reports the reuse that fails; upstream reports another line's script reuse as not found, which follows from that failure",
    ),
    (
        "inheritance/follow-on-script-error-range-to-same-week",
        "Workload reports the reuse that fails; upstream reports another line's script reuse as not found, which follows from that failure",
    ),
    (
        "lines/backslash-then-blank-then-day",
        "Workload accepts a `\\` that only blank lines follow in its day, as upstream does when it reads the program; upstream then fails to read back the day that it stored",
    ),
    (
        "lines/backslash-then-blank-then-week",
        "Workload accepts a `\\` that only blank lines follow in its week, as upstream does when it reads the program; upstream then fails to read back the day that it stored",
    ),
    (
        "lines/backslash-then-end",
        "Workload accepts a `\\` that a line break ends the text after, as upstream does when it reads the program; upstream then fails to read back the day that it stored",
    ),
    (
        "reuse/day-beyond-32-bits",
        "Workload keeps week and day numbers within 32 bits, where upstream reads any number and then finds no such day",
    ),
    (
        "sets/count-1001",
        "Workload keeps its limit of 1000 sets in one set list, which upstream doesn't have",
    ),
    (
        "sets/huge-count",
        "Workload keeps its limit of 1000 sets, where upstream runs out of memory",
    ),
    (
        "sets/rest-beyond-32-bits",
        "Workload keeps seconds within 32 bits, where upstream reads any number",
    ),
];

type Decision = (&'static str, &'static str);

#[test]
fn workload_matches_the_oracle_results() {
    let Some(results) = env::var_os(RESULTS) else {
        // Written past the test runner's output capture, so it always shows.
        let note = format!("oracle comparison skipped: {RESULTS} is not set\n");
        io::stderr().write_all(note.as_bytes()).ok();
        return;
    };
    let inputs = env::var_os(INPUTS);
    let inputs = inputs.as_deref().map(Path::new);
    let comparison = compare_and_write_report(Path::new(&results), inputs, &RECORDED_DECISIONS)
        .unwrap_or_else(|error| panic!("{error}"));
    io::stderr()
        .write_all(format!("{}\n", comparison.summary).as_bytes())
        .ok();
    assert!(comparison.differences == 0, "{}", comparison.report);
}

struct Comparison {
    report: String,
    summary: String,
    /// How many cases and workouts differ, taken together.
    differences: usize,
}

struct Results {
    commit: String,
    dirty: bool,
    exercises: ExerciseList,
    cases: Vec<Case>,
}

struct Case {
    name: String,
    input: String,
    upstream: Upstream,
    workout: Option<UpstreamWorkout>,
}

enum UpstreamWorkout {
    Text(String),
    Unsupported(String),
    Crashed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkoutOutcome {
    Same,
    Different,
    Unsupported,
    Crashed,
    OutOfScope,
}

impl WorkoutOutcome {
    fn name(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::Different => "different",
            Self::Unsupported => "unsupported by the harness",
            Self::Crashed => "crashed upstream",
            Self::OutOfScope => "out of scope",
        }
    }
}

enum Upstream {
    Accepted(Value),
    Rejected {
        line: usize,
        column: usize,
        message: String,
    },
    Crashed(String),
}

fn compare_and_write_report(
    path: &Path,
    inputs: Option<&Path>,
    decisions: &[Decision],
) -> Result<Comparison, String> {
    let shown = path.display();
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read {shown}: {e}"))?;
    let value = json::parse(&text).map_err(|e| format!("{shown}: invalid JSON at {e}"))?;
    let results = Results::from_json(&value).map_err(|e| format!("{shown}: {e}"))?;
    let comparison = compare(&results, inputs, decisions);
    let report = path.with_extension("report.txt");
    fs::write(&report, &comparison.report)
        .map_err(|e| format!("cannot write {}: {e}", report.display()))?;
    Ok(comparison)
}

fn compare(results: &Results, inputs: Option<&Path>, decisions: &[Decision]) -> Comparison {
    let mut report = String::new();
    let mut different = 0;
    let mut decided = 0;
    let mut workouts = Vec::new();
    for case in &results.cases {
        let mut differences = differences(case, &results.exercises);
        let decision = decisions.iter().find(|(name, _)| *name == case.name);
        let outcome = match (differences.is_empty(), decision) {
            (true, None) => "identical",
            (false, None) => "different",
            (false, Some((_, decision))) => {
                decided += 1;
                differences.insert(0, format!("decision: {decision}"));
                "recorded decision"
            }
            (true, Some(_)) => {
                differences.push("recorded as a decision, but no longer differs".to_owned());
                "different"
            }
        };
        different += usize::from(outcome == "different");
        let mut heading = format!("{}: {outcome}", case.name);
        if let Some(workout) = &case.workout {
            let (written, messages) = workout_differences(case, workout, results, inputs);
            write!(heading, "; workout {}", written.name()).expect("a String accepts writes");
            let messages = messages.into_iter();
            differences.extend(messages.map(|message| format!("workout: {message}")));
            workouts.push(written);
        }
        writeln!(report, "{heading}").expect("a String accepts writes");
        for line in differences.iter().flat_map(|difference| difference.lines()) {
            writeln!(report, "  {line}").expect("a String accepts writes");
        }
    }
    let written = |outcome: WorkoutOutcome| workouts.iter().filter(|w| **w == outcome).count();
    let workout_summary = if workouts.is_empty() {
        String::new()
    } else {
        format!(
            "; {} workouts: {} same, {} different, {} unsupported by the harness, {} crashed upstream, {} out of scope",
            workouts.len(),
            written(WorkoutOutcome::Same),
            written(WorkoutOutcome::Different),
            written(WorkoutOutcome::Unsupported),
            written(WorkoutOutcome::Crashed),
            written(WorkoutOutcome::OutOfScope),
        )
    };
    let count = |kind: fn(&Upstream) -> bool| {
        let cases = results.cases.iter();
        cases.filter(|case| kind(&case.upstream)).count()
    };
    let summary = format!(
        "{} cases ({} accepted, {} rejected, and {} crashed upstream): {} identical, {decided} recorded decisions, {different} different{workout_summary}; upstream commit {}, dirty: {}",
        results.cases.len(),
        count(|upstream| matches!(upstream, Upstream::Accepted(_))),
        count(|upstream| matches!(upstream, Upstream::Rejected { .. })),
        count(|upstream| matches!(upstream, Upstream::Crashed(_))),
        results.cases.len() - different - decided,
        results.commit,
        results.dirty,
    );
    report.push('\n');
    report.push_str(&summary);
    report.push('\n');
    Comparison {
        report,
        summary,
        differences: different + written(WorkoutOutcome::Different),
    }
}

fn workout_differences(
    case: &Case,
    upstream: &UpstreamWorkout,
    results: &Results,
    inputs: Option<&Path>,
) -> (WorkoutOutcome, Vec<String>) {
    let expected = match upstream {
        UpstreamWorkout::Unsupported(reason) => {
            return (
                WorkoutOutcome::Unsupported,
                vec![format!("unsupported: {reason}")],
            );
        }
        UpstreamWorkout::Crashed(crash) => {
            return (
                WorkoutOutcome::Crashed,
                vec![format!("upstream crashed: {crash}")],
            );
        }
        UpstreamWorkout::Text(text) => text,
    };
    let workout = match read_workout(&case.name, inputs) {
        Ok(workout) => workout,
        Err(error) => return (WorkoutOutcome::Different, vec![error]),
    };
    let settings = match read_settings(&case.name, inputs) {
        Ok(settings) => settings,
        Err(error) => return (WorkoutOutcome::Different, vec![error]),
    };
    let parse = workload::parse(&case.input);
    let program = Program::from_tree(&parse.tree);
    let resolved = workload::resolve(&program, &results.exercises);
    let written = workload::write_back(&parse.tree, &resolved, &workout, settings.as_ref());
    let errors = written.errors.iter();
    let errors: Vec<_> = errors.map(|error| format!("Workload: {error}")).collect();
    if written
        .errors
        .iter()
        .any(|error| out_of_scope(error.expected))
    {
        return (WorkoutOutcome::OutOfScope, errors);
    }
    if !errors.is_empty() {
        return (WorkoutOutcome::Different, errors);
    }
    let texts = vec![
        format!("upstream wrote:\n{}", quoted_lines(expected)),
        format!("Workload wrote:\n{}", quoted_lines(written.text())),
    ];
    let (expected, actual) = match (
        written_program(expected, &results.exercises),
        written_program(written.text(), &results.exercises),
    ) {
        (Ok(expected), Ok(actual)) => (expected, actual),
        (expected, actual) => {
            let rejected = [("upstream's", expected), ("its own", actual)];
            let rejected = rejected.into_iter().filter_map(|(whose, attempt)| {
                let at = attempt.err()?;
                Some(format!("Workload rejects {whose} text at {at}"))
            });
            let messages = rejected.chain(texts).collect();
            return (WorkoutOutcome::Different, messages);
        }
    };
    let mut messages = Vec::new();
    match_expectation(&expected, &actual, "", &mut messages);
    if messages.is_empty() {
        return (WorkoutOutcome::Same, messages);
    }
    messages.extend(texts);
    (WorkoutOutcome::Different, messages)
}

fn out_of_scope(expected: EvaluateExpected) -> bool {
    matches!(
        expected,
        EvaluateExpected::IncreaseInWeight
            | EvaluateExpected::WeightNotPercentage
            | EvaluateExpected::IncreaseInUnit
            | EvaluateExpected::WeightUsedInUnit
            | EvaluateExpected::IncreaseInHalves
            | EvaluateExpected::OneRepMax
            | EvaluateExpected::WeightInRange
            | EvaluateExpected::CopiedProgressionOfOneKind
    )
}

fn quoted_lines(text: &str) -> String {
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    let lines = lines.map(|line| format!("  {line:?}"));
    lines.collect::<Vec<_>>().join("\n")
}

fn read_workout(name: &str, inputs: Option<&Path>) -> Result<CompletedWorkout, String> {
    let inputs = inputs.ok_or(format!(
        "the case has a workout, so {INPUTS} must name the folder of the inputs"
    ))?;
    let path = inputs.join(format!("{name}.workout.json"));
    let shown = path.display();
    let text = fs::read_to_string(&path).map_err(|e| format!("cannot read {shown}: {e}"))?;
    let value = json::parse(&text).map_err(|e| format!("{shown}: invalid JSON at {e}"))?;
    CompletedWorkout::from_json(&value).map_err(|e| format!("{shown}: {e}"))
}

fn read_settings(name: &str, inputs: Option<&Path>) -> Result<Option<AthleteSettings>, String> {
    let path = inputs.map(|inputs| inputs.join(format!("{name}.settings.json")));
    let Some(path) = path.filter(|path| path.exists()) else {
        return Ok(None);
    };
    let shown = path.display();
    let text = fs::read_to_string(&path).map_err(|e| format!("cannot read {shown}: {e}"))?;
    let value = json::parse(&text).map_err(|e| format!("{shown}: invalid JSON at {e}"))?;
    let settings = AthleteSettings::from_json(&value).map_err(|e| format!("{shown}: {e}"))?;
    Ok(Some(settings))
}

fn written_program(text: &str, exercises: &ExerciseList) -> Result<Value, String> {
    let parse = workload::parse(text);
    let program = Program::from_tree(&parse.tree);
    let structure = program.structure_errors();
    let resolved = workload::resolve(&program, exercises);
    let mut errors: Vec<&Diagnostic> = (parse.errors.iter())
        .chain(&structure)
        .chain(&resolved.errors)
        .collect();
    if !errors.is_empty() {
        errors.sort_by_key(|error| (error.line, error.column));
        return Err(positions(&errors));
    }
    let mut resolved = workload_side(resolved.to_json());
    if let Value::Object(object) = &mut resolved {
        let fields = object
            .fields()
            .iter()
            .filter(|(key, _)| key != "progressions");
        *object = Object::new(fields.cloned().collect()).expect("the keys were unique");
    }
    for_each_exercise(&mut resolved, |exercise| {
        let fields = exercise.fields().iter();
        let fields = fields.filter(|(key, _)| !["span", "sources"].contains(&key.as_str()));
        let mut fields: Vec<_> = fields.cloned().collect();
        for (key, value) in &mut fields {
            match key.as_str() {
                "progression" => *value = by_effect(value),
                "variants" => *value = current_marks(value),
                _ => {}
            }
        }
        *exercise = Object::new(fields).expect("the keys were unique");
    });
    Ok(resolved)
}

fn current_marks(variants: &Value) -> Value {
    let Value::Array(variants) = variants else {
        return variants.clone();
    };
    let marks = variants.iter();
    let marks = marks.map(|variant| variant.get("current").cloned().unwrap_or(Value::Null));
    Value::Array(marks.collect())
}

fn by_effect(progression: &Value) -> Value {
    if progression.get("kind") != Some(&Value::from("lp")) {
        return progression.clone();
    }
    let count = |key: &str, default: i64| match progression.get(key) {
        Some(Value::Number(number)) => number.as_str().parse().unwrap_or(default),
        _ => default,
    };
    let number = |whole: i64| Value::Number(Number::new(&whole.to_string()).expect("a count"));
    let decrease = progression.get("decrease").filter(|decrease| {
        let amount = decrease.get("amount").map(|amount| match amount {
            Value::Number(amount) => amount.as_str().parse::<f64>().unwrap_or(0.0),
            _ => 0.0,
        });
        amount.is_some_and(|amount| amount > 0.0)
    });
    let failed_needed = count("failedAttemptsNeeded", 1);
    let mut fields = vec![
        ("kind".to_owned(), Value::from("lp")),
        (
            "increase".to_owned(),
            progression.get("increase").cloned().unwrap_or(Value::Null),
        ),
        (
            "attemptsNeeded".to_owned(),
            number(count("attemptsNeeded", 1).max(1)),
        ),
        (
            "currentAttempt".to_owned(),
            number(count("currentAttempt", 0)),
        ),
    ];
    if let (Some(decrease), true) = (decrease, failed_needed > 0) {
        fields.extend([
            ("decrease".to_owned(), decrease.clone()),
            (
                "failedAttemptsNeeded".to_owned(),
                number(failed_needed.max(1)),
            ),
            (
                "currentFailedAttempt".to_owned(),
                number(count("currentFailedAttempt", 0)),
            ),
        ]);
    }
    Value::Object(Object::new(fields).expect("the keys are unique"))
}

fn differences(case: &Case, exercises: &ExerciseList) -> Vec<String> {
    let parse = workload::parse(&case.input);
    let program = Program::from_tree(&parse.tree);
    let structure = program.structure_errors();
    let resolved = workload::resolve(&program, exercises);
    let mut errors: Vec<&Diagnostic> = (parse.errors.iter())
        .chain(&structure)
        .chain(&resolved.errors)
        .collect();
    errors.sort_by_key(|error| (error.line, error.column));
    match &case.upstream {
        Upstream::Crashed(message) => vec![format!("upstream crashed: {message}")],
        Upstream::Accepted(_) if !errors.is_empty() => vec![format!(
            "upstream accepts; Workload rejects at {}",
            positions(&errors)
        )],
        Upstream::Accepted(expected) => {
            let mut messages = Vec::new();
            let actual = workload_side(resolved.to_json());
            match_expectation(&upstream_side(expected), &actual, "", &mut messages);
            messages
        }
        Upstream::Rejected {
            line,
            column,
            message,
        } => {
            let at = format!("{line}:{column} ({message})");
            if errors.is_empty() {
                vec![format!("upstream rejects at {at}; Workload accepts")]
            } else if errors
                .iter()
                .any(|e| (e.line, e.column) == (*line, *column))
            {
                Vec::new()
            } else {
                vec![format!(
                    "upstream rejects at {at}; Workload rejects at {}",
                    positions(&errors)
                )]
            }
        }
    }
}

fn positions(errors: &[&Diagnostic]) -> String {
    let positions = errors.iter().map(|error| {
        let id = expected_id(error.expected);
        format!("{}:{} {id}", error.line, error.column)
    });
    positions.collect::<Vec<_>>().join(", ")
}

fn upstream_side(resolved: &Value) -> Value {
    let mut resolved = resolved.clone();
    for week in items_mut(&mut resolved, "weeks") {
        for day in items_mut(week, "days") {
            place_by_order_number(items_mut(day, "exercises"));
        }
    }
    for_each_exercise(&mut resolved, |exercise| {
        let fields = exercise.fields().iter().filter(|(key, _)| key != "extra");
        *exercise = Object::new(fields.cloned().collect()).expect("the keys were unique");
    });
    canonical_numbers(&mut resolved);
    resolved
}

/// Upstream's evaluator keeps each line's order number without placing the
/// line by it, so this places a day's lines the way Workload's resolver does
/// (see `resolve/repeats.rs`): each numbered line goes to the 1-based place
/// its number names, among the others in the order upstream returns them.
fn place_by_order_number(day: &mut [Value]) {
    let order_of = |exercise: &Value| {
        let order = exercise.get("extra").and_then(|extra| extra.get("order"));
        let order = match order {
            Some(Value::Number(order)) => order.as_u64(),
            _ => None,
        };
        order.and_then(|order| usize::try_from(order).ok())
    };
    let mut numbered = Vec::new();
    let mut unnumbered = Vec::new();
    for (index, exercise) in day.iter().enumerate() {
        match order_of(exercise) {
            Some(order) if order > 0 => numbered.push((order, index)),
            _ => unnumbered.push(index),
        }
    }
    numbered.sort_unstable();
    let mut unnumbered = unnumbered.into_iter();
    let mut placed = Vec::with_capacity(day.len());
    for (order, index) in numbered {
        let next = placed.len();
        let at = (order - 1).clamp(next, next + unnumbered.len());
        placed.extend(unnumbered.by_ref().take(at - next));
        placed.push(index);
    }
    placed.extend(unnumbered);
    let lines: Vec<_> = placed.iter().map(|&index| day[index].clone()).collect();
    day.clone_from_slice(&lines);
}

fn workload_side(mut resolved: Value) -> Value {
    let table = match resolved.get("progressions") {
        Some(Value::Array(table)) => table.clone(),
        _ => Vec::new(),
    };
    for_each_exercise(&mut resolved, |exercise| {
        let mut fields = exercise.iter_mut();
        let Some((_, progression)) = fields.find(|(key, _)| *key == "progression") else {
            return;
        };
        if let Value::Number(index) = progression {
            let index = index.as_u64().and_then(|index| usize::try_from(index).ok());
            let entry = index.and_then(|index| table.get(index));
            let entry = entry.and_then(|entry| entry.get("progression"));
            *progression = entry
                .expect("a progression index points into the table")
                .clone();
        }
    });
    canonical_numbers(&mut resolved);
    resolved
}

fn for_each_exercise(resolved: &mut Value, mut change: impl FnMut(&mut Object)) {
    for week in items_mut(resolved, "weeks") {
        for day in items_mut(week, "days") {
            for exercise in items_mut(day, "exercises") {
                if let Value::Object(exercise) = exercise {
                    change(exercise);
                }
            }
        }
    }
}

fn items_mut<'a>(value: &'a mut Value, key: &str) -> &'a mut [Value] {
    let Value::Object(object) = value else {
        return &mut [];
    };
    match object.iter_mut().find(|(k, _)| *k == key) {
        Some((_, Value::Array(items))) => items,
        _ => &mut [],
    }
}

fn canonical_numbers(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(canonical_numbers),
        Value::Object(object) => {
            for (key, field) in object.iter_mut() {
                match (key, field) {
                    ("amount", amount) => canonical_number(amount),
                    ("rpe", Value::Object(rpe)) => {
                        let mut fields = rpe.iter_mut();
                        if let Some((_, number)) = fields.find(|(k, _)| *k == "value") {
                            canonical_number(number);
                        }
                    }
                    (_, field) => canonical_numbers(field),
                }
            }
        }
        _ => {}
    }
}

fn canonical_number(value: &mut Value) {
    let text = match value {
        Value::Number(number) => number.as_str(),
        Value::String(text) => text.as_str(),
        _ => return,
    };
    let unsigned_zero = |number: f64| if number == 0.0 { 0.0 } else { number };
    let number = text.parse::<f64>().ok().map(unsigned_zero);
    if let Some(number) = number.and_then(|number| Number::new(&number.to_string())) {
        *value = Value::Number(number);
    }
}

impl Results {
    fn from_json(value: &Value) -> Result<Self, String> {
        let upstream = value.get("upstream");
        let commit = match upstream.and_then(|upstream| upstream.get("commit")) {
            Some(Value::String(commit)) => commit.clone(),
            _ => return Err("upstream.commit: expected a string".to_owned()),
        };
        let dirty = match upstream.and_then(|upstream| upstream.get("dirty")) {
            Some(Value::Bool(dirty)) => *dirty,
            _ => return Err("upstream.dirty: expected a boolean".to_owned()),
        };
        let exercise = |item: &Value| {
            let Some(Value::String(name)) = item.get("name") else {
                return None;
            };
            let exercise = Exercise::new(name.as_str(), ExerciseOrigin::BuiltIn);
            match item.get("equipment") {
                Some(Value::String(equipment)) => {
                    Some(exercise.with_default_equipment(equipment.as_str()))
                }
                Some(Value::Null) => Some(exercise),
                _ => None,
            }
        };
        let exercises = match value.get("exercises") {
            Some(Value::Array(items)) => items.iter().map(exercise).collect::<Option<Vec<_>>>(),
            _ => None,
        };
        let exercises = exercises
            .ok_or("exercises: expected an array of exercises, each with `name` and `equipment`")?;
        let name = |item: &Value| match item {
            Value::String(name) => Some(name.clone()),
            _ => None,
        };
        let equipment = match value.get("equipment") {
            Some(Value::Array(items)) => items.iter().map(name).collect::<Option<Vec<_>>>(),
            _ => None,
        };
        let equipment = equipment.ok_or("equipment: expected an array of equipment names")?;
        let Some(Value::Array(cases)) = value.get("cases") else {
            return Err("cases: expected an array".to_owned());
        };
        let cases = cases.iter().enumerate().map(|(index, case)| {
            Case::from_json(case).map_err(|error| format!("cases[{index}]: {error}"))
        });
        Ok(Self {
            commit,
            dirty,
            exercises: ExerciseList::new(exercises).with_equipment(equipment),
            cases: cases.collect::<Result<_, _>>()?,
        })
    }
}

impl Case {
    fn from_json(value: &Value) -> Result<Self, String> {
        let text = |key: &str| match value.get(key) {
            Some(Value::String(text)) => Ok(text.clone()),
            _ => Err(format!("{key}: expected a string")),
        };
        let name = text("name")?;
        let input = text("input")?;
        let outcome = (
            value.get("error"),
            value.get("crash"),
            value.get("resolved"),
        );
        let upstream = match outcome {
            (Some(error @ Value::Object(_)), Some(Value::Null), Some(Value::Null)) => {
                let position = |key: &str| match error.get(key) {
                    Some(Value::Number(number)) => number.as_u64().and_then(|n| n.try_into().ok()),
                    _ => None,
                };
                let message = match error.get("message") {
                    Some(Value::String(message)) => Some(message.clone()),
                    _ => None,
                };
                let (Some(line), Some(column), Some(message)) =
                    (position("line"), position("column"), message)
                else {
                    return Err(format!(
                        "{name}: error: expected `message`, `line`, and `column`"
                    ));
                };
                Upstream::Rejected {
                    line,
                    column,
                    message,
                }
            }
            (Some(Value::Null), Some(Value::String(crash)), Some(Value::Null)) => {
                Upstream::Crashed(crash.clone())
            }
            (Some(Value::Null), Some(Value::Null), Some(resolved @ Value::Object(_))) => {
                Upstream::Accepted(resolved.clone())
            }
            _ => {
                return Err(format!(
                    "{name}: expected exactly one of `error`, `crash`, and `resolved` to be set, and the others null"
                ));
            }
        };
        let workout = match value.get("workout") {
            None | Some(Value::Null) => None,
            Some(workout) => Some(
                UpstreamWorkout::from_json(workout)
                    .map_err(|error| format!("{name}: workout: {error}"))?,
            ),
        };
        Ok(Self {
            name,
            input,
            upstream,
            workout,
        })
    }
}

impl UpstreamWorkout {
    fn from_json(value: &Value) -> Result<Self, String> {
        let field = |key: &str| match value.get(key) {
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(Value::Null) => Ok(None),
            _ => Err(format!("{key}: expected a string or null")),
        };
        match (field("text")?, field("unsupported")?, field("crash")?) {
            (Some(text), None, None) => Ok(Self::Text(text)),
            (None, Some(reason), None) => Ok(Self::Unsupported(reason)),
            (None, None, Some(crash)) => Ok(Self::Crashed(crash)),
            _ => Err(
                "expected exactly one of `text`, `unsupported`, and `crash` to be set, and the others null"
                    .to_owned(),
            ),
        }
    }
}
