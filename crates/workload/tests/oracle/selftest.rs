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
        r#"{{"upstream": {{"commit": "c0ffee", "dirty": false}}, "equipment": ["barbell", "dumbbell"], "exercises": [{{"name": "Squat", "equipment": "barbell"}}, {{"name": "Bench Press", "equipment": "barbell"}}], "cases": [{}]}}"#,
        cases.join(", ")
    );
    compare_and_write_report(&results_file(name, &text), &[])
        .expect("the results file is well formed")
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
            "  upstream accepts; Workload rejects at 3:16 number.whole-number, 4:0 resolve.known-exercise",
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
            rejected("same-place", input, 5, 16),
            rejected("elsewhere", input, 3, 0),
        ],
    );
    assert_eq!(
        cases_report(&comparison),
        [
            "same-place: identical",
            "elsewhere: different",
            "  upstream rejects at 3:0 (No such thing); Workload rejects at 4:0 resolve.known-exercise, 5:16 number.whole-number",
        ]
    );
}

#[test]
fn a_recorded_decision_is_counted_apart_until_its_case_no_longer_differs() {
    let cases = [
        accepted("decided", SQUAT, &one_day("")),
        accepted("settled", SQUAT, &one_day(&squat("100", "8"))),
        accepted("open", SQUAT, &one_day("")),
    ];
    let text = format!(
        r#"{{"upstream": {{"commit": "c0ffee", "dirty": false}}, "equipment": [], "exercises": [{{"name": "Squat", "equipment": null}}], "cases": [{}]}}"#,
        cases.join(", ")
    );
    let decisions = [
        ("decided", "Workload keeps its own rule here"),
        ("settled", "Workload kept its own rule here"),
    ];
    let comparison = compare_and_write_report(&results_file("decisions", &text), &decisions)
        .expect("the results file is well formed");
    let report: Vec<_> = cases_report(&comparison);
    assert_eq!(report[0], "decided: recorded decision");
    assert_eq!(report[1], "  decision: Workload keeps its own rule here");
    let settled = report.iter().position(|line| *line == "settled: different");
    let settled = settled.expect("a decision that no longer differs is a difference");
    assert_eq!(
        report[settled + 1],
        "  recorded as a decision, but no longer differs"
    );
    assert!(report.contains(&"open: different"));
    assert_eq!(comparison.different, 2);
    let summary = "3 cases (3 accepted, 0 rejected, and 0 crashed upstream): 0 identical, 1 recorded decisions, 2 different; upstream commit c0ffee, dirty: false";
    assert_eq!(comparison.summary, summary);
}

#[test]
fn upstreams_lines_are_placed_by_their_order_numbers_before_they_are_compared() {
    let line = |name: &str, order: u32| {
        format!(
            r#"{{"exercise": {{"label": null, "names": ["{name}"]}}, "setVariations": [{{"variation": 1, "sets": [{{"set": 1}}]}}], "extra": {{"order": {order}}}}}"#
        )
    };
    let input = "# Week 1\n## Day 1\nSquat[2] / 1x5\nBench Press / 1x5\n";
    let as_written = format!("{}, {}", line("squat", 2), line("bench press", 0));
    let comparison = compare("order", &[accepted("placed", input, &one_day(&as_written))]);
    assert_eq!(cases_report(&comparison), ["placed: identical"]);
    let unnumbered = format!("{}, {}", line("squat", 0), line("bench press", 0));
    let comparison = compare(
        "no-order",
        &[accepted("kept", input, &one_day(&unnumbered))],
    );
    assert_eq!(cases_report(&comparison)[0], "kept: different");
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
        r#"{{"upstream": {{"commit": "0123abc", "dirty": true}}, "equipment": [], "exercises": [{{"name": "Squat", "equipment": null}}], "cases": [{}]}}"#,
        cases.join(", ")
    );
    let path = results_file("report", &text);
    let comparison = compare_and_write_report(&path, &[]).expect("the results file is well formed");
    let summary = "4 cases (2 accepted, 1 rejected, and 1 crashed upstream): 1 identical, 0 recorded decisions, 3 different; upstream commit 0123abc, dirty: true";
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
            r#"{{"upstream": {{"commit": "c0ffee", "dirty": false}}, "equipment": [], "exercises": [], "cases": [{cases}]}}"#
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
            "exercises: expected an array of exercises, each with `name` and `equipment`",
        ),
        (
            "no-cases",
            r#"{"upstream": {"commit": "c0ffee", "dirty": false}, "equipment": [], "exercises": []}"#.to_owned(),
            "cases: expected an array",
        ),
        (
            "no-equipment",
            r#"{"upstream": {"commit": "c0ffee", "dirty": false}, "exercises": []}"#.to_owned(),
            "equipment: expected an array of equipment names",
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
        let error = compare_and_write_report(&path, &[]).err();
        let expected = format!("{}: {expected}", path.display());
        assert_eq!(error.as_deref(), Some(expected.as_str()), "{name}");
    }
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle-selftest/absent.json");
    let error = compare_and_write_report(&missing, &[])
        .err()
        .unwrap_or_default();
    assert!(
        error.starts_with(&format!("cannot read {}: ", missing.display())),
        "{error}"
    );
}
