//! Compares Workload with the results of an oracle run: for each case,
//! whether both sides accept the program, where both reject it, and whether
//! both resolve it the same way. `oracle/upstream.js` writes the results; see
//! "Oracle runs" in the README.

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
use workload::{Diagnostic, Exercise, ExerciseList, ExerciseOrigin};

const RESULTS: &str = "WORKLOAD_ORACLE_RESULTS";

#[test]
fn workload_matches_the_oracle_results() {
    let Some(results) = env::var_os(RESULTS) else {
        // Written past the test runner's output capture, so it always shows.
        let note = format!("oracle comparison skipped: {RESULTS} is not set\n");
        io::stderr().write_all(note.as_bytes()).ok();
        return;
    };
    let comparison =
        compare_and_write_report(Path::new(&results)).unwrap_or_else(|error| panic!("{error}"));
    io::stderr()
        .write_all(format!("{}\n", comparison.summary).as_bytes())
        .ok();
    assert!(comparison.different == 0, "{}", comparison.report);
}

struct Comparison {
    report: String,
    summary: String,
    different: usize,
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

fn compare_and_write_report(path: &Path) -> Result<Comparison, String> {
    let shown = path.display();
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read {shown}: {e}"))?;
    let value = json::parse(&text).map_err(|e| format!("{shown}: invalid JSON at {e}"))?;
    let results = Results::from_json(&value).map_err(|e| format!("{shown}: {e}"))?;
    let comparison = compare(&results);
    let report = path.with_extension("report.txt");
    fs::write(&report, &comparison.report)
        .map_err(|e| format!("cannot write {}: {e}", report.display()))?;
    Ok(comparison)
}

fn compare(results: &Results) -> Comparison {
    let mut report = String::new();
    let mut different = 0;
    for case in &results.cases {
        let differences = differences(case, &results.exercises);
        if differences.is_empty() {
            writeln!(report, "{}: identical", case.name).expect("a String accepts writes");
            continue;
        }
        different += 1;
        writeln!(report, "{}: different", case.name).expect("a String accepts writes");
        for line in differences.iter().flat_map(|difference| difference.lines()) {
            writeln!(report, "  {line}").expect("a String accepts writes");
        }
    }
    let count = |kind: fn(&Upstream) -> bool| {
        let cases = results.cases.iter();
        cases.filter(|case| kind(&case.upstream)).count()
    };
    let summary = format!(
        "{} cases ({} accepted, {} rejected, and {} crashed upstream): {} identical, {different} different; upstream commit {}, dirty: {}",
        results.cases.len(),
        count(|upstream| matches!(upstream, Upstream::Accepted(_))),
        count(|upstream| matches!(upstream, Upstream::Rejected { .. })),
        count(|upstream| matches!(upstream, Upstream::Crashed(_))),
        results.cases.len() - different,
        results.commit,
        results.dirty,
    );
    report.push('\n');
    report.push_str(&summary);
    report.push('\n');
    Comparison {
        report,
        summary,
        different,
    }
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
    for_each_exercise(&mut resolved, |exercise| {
        let fields = exercise.fields().iter().filter(|(key, _)| key != "extra");
        *exercise = Object::new(fields.cloned().collect()).expect("the keys were unique");
    });
    canonical_numbers(&mut resolved);
    resolved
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
                        if let Some((_, rpe)) = fields.find(|(k, _)| *k == "value") {
                            canonical_number(rpe);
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
        let exercise = |item: &Value| match item {
            Value::String(name) => Some(Exercise::new(name.as_str(), ExerciseOrigin::BuiltIn)),
            _ => None,
        };
        let exercises = match value.get("exercises") {
            Some(Value::Array(items)) => items.iter().map(exercise).collect::<Option<Vec<_>>>(),
            _ => None,
        };
        let exercises = exercises.ok_or("exercises: expected an array of exercise names")?;
        let Some(Value::Array(cases)) = value.get("cases") else {
            return Err("cases: expected an array".to_owned());
        };
        let cases = cases.iter().enumerate().map(|(index, case)| {
            Case::from_json(case).map_err(|error| format!("cases[{index}]: {error}"))
        });
        Ok(Self {
            commit,
            dirty,
            exercises: ExerciseList::new(exercises),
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
        Ok(Self {
            name,
            input,
            upstream,
        })
    }
}
