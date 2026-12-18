//! Self-tests for the oracle comparer, driven by small results files written
//! here, so they need no upstream checkout.

use std::fs;
use std::path::{Path, PathBuf};

use workload::json::Value;

use crate::{Comparison, compare_and_write_report};

const SQUAT: &str = "# Week 1\n## Day 1\nSquat / 2x5 100kg @8\n";
const UNLOADED: &str = "# Week 1\n## Day 1\nSquat / 2x5 0kg @8\n";

fn results_file(name: &str, text: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("oracle-selftest")
        .join(name);
    fs::create_dir_all(&folder).expect("the results folder can be created");
    let path = folder.join("results.json");
    fs::write(&path, text).expect("the results file can be written");
    path
}

fn compare(name: &str, cases: &[String]) -> Comparison {
    let text = format!(
        r#"{{"upstream": {{"commit": "c0ffee", "dirty": false}}, "exercises": ["Squat", "Bench Press"], "cases": [{}]}}"#,
        cases.join(", ")
    );
    compare_and_write_report(&results_file(name, &text)).expect("the results file is well formed")
}

fn cases_report(comparison: &Comparison) -> Vec<&str> {
    let lines = comparison.report.lines();
    lines.take_while(|line| !line.is_empty()).collect()
}

fn case(name: &str, input: &str, error: &str, crash: &str, resolved: &str) -> String {
    let input = Value::from(input);
    format!(
        r#"{{"name": "{name}", "input": {input}, "error": {error}, "crash": {crash}, "resolved": {resolved}}}"#
    )
}

fn accepted(name: &str, input: &str, resolved: &str) -> String {
    case(name, input, "null", "null", resolved)
}

fn rejected(name: &str, input: &str, line: usize, column: usize) -> String {
    let error = format!(r#"{{"message": "No such thing", "line": {line}, "column": {column}}}"#);
    case(name, input, &error, "null", "null")
}

fn one_day(exercises: &str) -> String {
    format!(
        r#"{{"weeks": [{{"week": 1, "name": "Week 1", "description": null, "days": [{{"day": 1, "name": "Day 1", "description": null, "exercises": [{exercises}]}}]}}]}}"#
    )
}

fn squat(load: &str, rpe: &str) -> String {
    let set = |number: u32| {
        format!(
            r#"{{"set": {number}, "reps": {{"min": 5, "max": null, "amrap": false}}, "load": {{"amount": {load}, "unit": "kg"}}, "asksLoad": false, "rpe": {{"value": {rpe}, "logs": false}}, "timer": null, "rest": null, "auto": false, "label": null}}"#
        )
    };
    format!(
        r#"{{"exercise": {{"label": null, "names": ["squat"]}}, "description": null, "superset": null, "warmup": {{"kind": "default"}}, "setVariations": [{{"variation": 1, "sets": [{}, {}]}}], "progression": null, "extra": {{"order": 0, "tags": [], "descriptions": [], "update": false}}}}"#,
        set(1),
        set(2)
    )
}

#[test]
fn a_program_both_sides_resolve_alike_is_identical() {
    let comparison = compare(
        "identical",
        &[accepted("squat", SQUAT, &one_day(&squat("100", "8")))],
    );
    assert_eq!(cases_report(&comparison), ["squat: identical"]);
    assert_eq!(comparison.different, 0);
}

#[test]
fn an_upstream_exercises_extra_fields_are_not_compared() {
    let exercise = r#"{"exercise": {"label": null, "names": ["squat"]}, "extra": {"order": 3, "tags": [7], "update": true}}"#;
    let comparison = compare("extra", &[accepted("squat", SQUAT, &one_day(exercise))]);
    assert_eq!(cases_report(&comparison), ["squat: identical"]);
}

#[test]
fn amounts_and_rpe_values_compare_as_numbers() {
    let comparison = compare(
        "numbers",
        &[
            accepted("same", SQUAT, &one_day(&squat("100.0", "8"))),
            accepted("written-alike", SQUAT, &one_day(&squat(r#""100""#, "8e0"))),
            accepted("heavier", SQUAT, &one_day(&squat("102.5", "8"))),
            accepted("harder", SQUAT, &one_day(&squat("100", "8.5"))),
            accepted("signed-zero", UNLOADED, &one_day(&squat("-0", "8"))),
        ],
    );
    let set = "weeks[0].days[0].exercises[0].setVariations[0].sets[0]";
    let second = "weeks[0].days[0].exercises[0].setVariations[0].sets[1]";
    assert_eq!(
        cases_report(&comparison),
        [
            "same: identical",
            "written-alike: identical",
            "heavier: different",
            &format!("  {set}.load.amount: values differ"),
            "    expected: 102.5",
            "    actual:   100",
            &format!("  {second}.load.amount: values differ"),
            "    expected: 102.5",
            "    actual:   100",
            "harder: different",
            &format!("  {set}.rpe.value: values differ"),
            "    expected: 8.5",
            "    actual:   8",
            &format!("  {second}.rpe.value: values differ"),
            "    expected: 8.5",
            "    actual:   8",
            "signed-zero: identical",
        ]
    );
}

#[test]
fn a_progression_compares_as_the_entry_its_index_points_to() {
    let input = "# Week 1\n## Day 1\nSquat / 3x5 / progress: lp(2.5kg)\nBench Press / 3x5\n";
    let resolved = |kind: &str, amount: &str| {
        one_day(&format!(
            r#"{{"progression": {{"kind": "{kind}", "increase": {{"amount": {amount}, "unit": "kg"}}}}}}, {{"progression": null}}"#
        ))
    };
    let comparison = compare(
        "progression",
        &[
            accepted("same", input, &resolved("lp", "2.5")),
            accepted("other-kind", input, &resolved("dp", "2.5")),
            accepted("other-amount", input, &resolved("lp", "5")),
        ],
    );
    let at = "weeks[0].days[0].exercises[0].progression";
    assert_eq!(
        cases_report(&comparison),
        [
            "same: identical",
            "other-kind: different",
            &format!("  {at}.kind: values differ"),
            r#"    expected: "dp""#,
            r#"    actual:   "lp""#,
            "other-amount: different",
            &format!("  {at}.increase.amount: values differ"),
            "    expected: 5",
            "    actual:   2.5",
        ]
    );
}

#[test]
fn resolved_programs_that_differ_show_the_path_of_each_difference() {
    let resolved = r#"{"weeks": [{"name": "Week 2", "days": [{"exercises": [{"setVariations": [{"sets": [{}]}], "superset": "a"}]}]}]}"#;
    let comparison = compare("resolved", &[accepted("squat", SQUAT, resolved)]);
    let exercise = "weeks[0].days[0].exercises[0]";
    assert_eq!(
        cases_report(&comparison),
        [
            "squat: different",
            "  weeks[0].name: values differ",
            r#"    expected: "Week 2""#,
            r#"    actual:   "Week 1""#,
            &format!("  {exercise}.setVariations[0].sets: expected length 1, actual length 2"),
            "    expected: [{}]",
            &format!("    actual:   {}", workload_sets()),
            &format!("  {exercise}.superset: values differ"),
            r#"    expected: "a""#,
            "    actual:   null",
        ]
    );
}

fn workload_sets() -> String {
    let set = |number: u32| {
        format!(
            r#"{{"set":{number},"reps":{{"min":5,"max":null,"amrap":false}},"load":{{"amount":100,"unit":"kg"}},"asksLoad":false,"rpe":{{"value":8,"logs":false}},"timer":null,"rest":null,"auto":false,"label":null}}"#
        )
    };
    format!("[{},{}]", set(1), set(2))
}

#[test]
fn an_upstream_crash_is_a_difference() {
    let crash = case(
        "squat",
        SQUAT,
        "null",
        r#""the worker ran out of memory""#,
        "null",
    );
    let comparison = compare("crash", &[crash]);
    assert_eq!(
        cases_report(&comparison),
        [
            "squat: different",
            "  upstream crashed: the worker ran out of memory"
        ]
    );
}

#[test]
fn a_program_only_workload_rejects_lists_workloads_errors_by_position_and_id() {
    let input = "# Week 1\n## Day 1\nBench Press / 3x\nSquatt / 3x5\n";
    let comparison = compare("workload-rejects", &[accepted("typos", input, "{}")]);
    assert_eq!(
        cases_report(&comparison),
        [
            "typos: different",
            "  upstream accepts; Workload rejects at 3:15 sets.unit, 4:0 resolve.known-exercise",
        ]
    );
}

#[test]
fn a_program_only_upstream_rejects_shows_where_upstream_rejects_it() {
    let comparison = compare("upstream-rejects", &[rejected("squat", SQUAT, 3, 8)]);
    assert_eq!(
        cases_report(&comparison),
        [
            "squat: different",
            "  upstream rejects at 3:8 (No such thing); Workload accepts",
        ]
    );
}

#[test]
fn a_program_both_reject_matches_when_a_workload_error_sits_where_upstream_rejects() {
    let input = "# Week 1\n## Day 1\nSquat / 3x5\nSquatt / 3x5\nBench Press / 3x\n";
    let comparison = compare(
        "both-reject",
        &[
            rejected("same-place", input, 5, 15),
            rejected("elsewhere", input, 3, 0),
        ],
    );
    assert_eq!(
        cases_report(&comparison),
        [
            "same-place: identical",
            "elsewhere: different",
            "  upstream rejects at 3:0 (No such thing); Workload rejects at 4:0 resolve.known-exercise, 5:15 sets.unit",
        ]
    );
}

#[test]
fn the_report_is_written_beside_the_results_and_ends_with_the_summary() {
    let crash = case("broken", SQUAT, "null", r#""stopped""#, "null");
    let cases = [
        accepted("alike", SQUAT, &one_day(&squat("100", "8"))),
        accepted("unlike", SQUAT, &one_day("")),
        rejected("rejected", SQUAT, 3, 0),
        crash,
    ];
    let text = format!(
        r#"{{"upstream": {{"commit": "0123abc", "dirty": true}}, "exercises": ["Squat"], "cases": [{}]}}"#,
        cases.join(", ")
    );
    let path = results_file("report", &text);
    let comparison = compare_and_write_report(&path).expect("the results file is well formed");
    let summary = "4 cases (2 accepted, 1 rejected, and 1 crashed upstream): 1 identical, 3 different; upstream commit 0123abc, dirty: true";
    assert_eq!(comparison.summary, summary);
    assert_eq!(comparison.different, 3);
    assert!(comparison.report.ends_with(&format!("\n\n{summary}\n")));
    let report = path.with_file_name("results.report.txt");
    let written = fs::read_to_string(report).expect("the report is written");
    assert_eq!(written, comparison.report);
}

#[test]
fn a_malformed_results_file_is_reported() {
    let file = |cases: &str| {
        format!(
            r#"{{"upstream": {{"commit": "c0ffee", "dirty": false}}, "exercises": [], "cases": [{cases}]}}"#
        )
    };
    let crash = case("broken", SQUAT, "null", r#""stopped""#, "null");
    let cases = [
        (
            "not-json",
            "{".to_owned(),
            "invalid JSON at line 1, column 2: expected a key in double quotes, found the end of the input",
        ),
        (
            "no-commit",
            r#"{"upstream": {"dirty": false}}"#.to_owned(),
            "upstream.commit: expected a string",
        ),
        (
            "no-dirty",
            r#"{"upstream": {"commit": "c0ffee"}}"#.to_owned(),
            "upstream.dirty: expected a boolean",
        ),
        (
            "exercise-not-a-name",
            r#"{"upstream": {"commit": "c0ffee", "dirty": false}, "exercises": [3]}"#.to_owned(),
            "exercises: expected an array of exercise names",
        ),
        (
            "no-cases",
            r#"{"upstream": {"commit": "c0ffee", "dirty": false}, "exercises": []}"#.to_owned(),
            "cases: expected an array",
        ),
        (
            "no-name",
            file(r#"{"input": ""}"#),
            "cases[0]: name: expected a string",
        ),
        (
            "no-input",
            file(r#"{"name": "a"}"#),
            "cases[0]: input: expected a string",
        ),
        (
            "two-outcomes",
            file(&case("a", "", "null", r#""stopped""#, "{}")),
            "cases[0]: a: expected exactly one of `error`, `crash`, and `resolved` to be set, and the others null",
        ),
        (
            "error-without-position",
            file(&format!(
                "{crash}, {}",
                case("b", "", r#"{"message": "x", "line": 1}"#, "null", "null")
            )),
            "cases[1]: b: error: expected `message`, `line`, and `column`",
        ),
    ];
    for (name, text, expected) in cases {
        let path = results_file(&format!("malformed-{name}"), &text);
        let error = compare_and_write_report(&path).err();
        let expected = format!("{}: {expected}", path.display());
        assert_eq!(error.as_deref(), Some(expected.as_str()), "{name}");
    }
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle-selftest/absent.json");
    let error = compare_and_write_report(&missing).err().unwrap_or_default();
    assert!(
        error.starts_with(&format!("cannot read {}: ", missing.display())),
        "{error}"
    );
}
