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
    compare_and_write_report(&results_file(name, &text), None, &[])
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
    assert_eq!(comparison.differences, 0);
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
    let comparison = compare_and_write_report(&results_file("decisions", &text), None, &decisions)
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
    assert_eq!(comparison.differences, 2);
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
    let placed = compare("order", &[accepted("placed", input, &one_day(&as_written))]);
    assert_eq!(cases_report(&placed), ["placed: identical"]);
    let unnumbered = format!("{}, {}", line("squat", 0), line("bench press", 0));
    let kept = compare(
        "no-order",
        &[accepted("kept", input, &one_day(&unnumbered))],
    );
    assert_eq!(cases_report(&kept)[0], "kept: different");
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
    let comparison =
        compare_and_write_report(&path, None, &[]).expect("the results file is well formed");
    let summary = "4 cases (2 accepted, 1 rejected, and 1 crashed upstream): 1 identical, 0 recorded decisions, 3 different; upstream commit 0123abc, dirty: true";
    assert_eq!(comparison.summary, summary);
    assert_eq!(comparison.differences, 3);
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
        let error = compare_and_write_report(&path, None, &[]).err();
        let expected = format!("{}: {expected}", path.display());
        assert_eq!(error.as_deref(), Some(expected.as_str()), "{name}");
    }
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle-selftest/absent.json");
    let error = compare_and_write_report(&missing, None, &[])
        .err()
        .unwrap_or_default();
    assert!(
        error.starts_with(&format!("cannot read {}: ", missing.display())),
        "{error}"
    );
}

const PROGRESSING: &str = "# Week 1\n## Day 1\nSquat / 2x5 100kg / progress: lp(2.5kg)\n";

fn squat_workout(reps_by_set: [u32; 2]) -> String {
    let set = |number: u32, reps: u32| {
        format!(
            r#"{{"variation": 1, "set": {number}, "reps": {reps}, "weight": null, "rpe": null}}"#
        )
    };
    format!(
        r#"{{"week": 1, "day": 1, "exercises": [{{"exercise": {{"label": null, "names": ["squat"], "equipment": ["barbell"]}}, "sets": [{}, {}]}}]}}"#,
        set(1, reps_by_set[0]),
        set(2, reps_by_set[1])
    )
}

fn with_workout(name: &str, input: &str, workout: &str) -> String {
    let input = Value::from(input);
    format!(
        r#"{{"name": "{name}", "input": {input}, "error": null, "crash": null, "resolved": {{}}, "workout": {workout}}}"#
    )
}

fn wrote(text: &str) -> String {
    let text = Value::from(text);
    format!(r#"{{"before": "", "text": {text}, "unsupported": null, "crash": null}}"#)
}

fn compare_workouts(name: &str, cases: &[(&str, String, Option<String>)]) -> Comparison {
    let listed: Vec<_> = cases.iter().map(|(_, case, _)| case.clone()).collect();
    let text = format!(
        r#"{{"upstream": {{"commit": "c0ffee", "dirty": false}}, "equipment": ["barbell"], "exercises": [{{"name": "Squat", "equipment": "barbell"}}], "cases": [{}]}}"#,
        listed.join(", ")
    );
    let path = results_file(name, &text);
    let inputs = path.with_file_name("inputs");
    fs::create_dir_all(inputs.join("group")).expect("the inputs folder can be created");
    for (case, _, workout) in cases {
        let file = inputs.join(format!("{case}.workout.json"));
        match workout {
            Some(workout) => fs::write(file, workout).expect("the workout can be written"),
            None => drop(fs::remove_file(file)),
        }
    }
    compare_and_write_report(&path, Some(&inputs), &[]).expect("the results file is well formed")
}

fn workout_case(
    name: &'static str,
    upstream: &str,
    workout: &str,
) -> (&'static str, String, Option<String>) {
    let case = with_workout(name, PROGRESSING, upstream);
    (name, case, Some(workout.to_owned()))
}

#[test]
fn a_workout_compares_the_program_each_side_writes_back_by_meaning() {
    let same = wrote("# Week 1\n## Day 1\nSquat / 2x5 / 102.5kg / progress: lp(2.5kg, 1, 0)\n");
    let lighter = wrote("# Week 1\n## Day 1\nSquat / 2x5 100kg / progress: lp(2.5kg)\n");
    let done = squat_workout([5, 5]);
    let comparison = compare_workouts(
        "workout-meaning",
        &[
            workout_case("group/same", &same, &done),
            workout_case("group/lighter", &lighter, &done),
        ],
    );
    assert_eq!(
        cases_report(&comparison),
        [
            "group/same: identical; workout same",
            "group/lighter: identical; workout different",
            "  workout: weeks[0].days[0].exercises[0].setVariations[0].sets[0].load.amount: values differ",
            "    expected: 100",
            "    actual:   102.5",
            "  workout: weeks[0].days[0].exercises[0].setVariations[0].sets[1].load.amount: values differ",
            "    expected: 100",
            "    actual:   102.5",
            "  workout: upstream wrote:",
            "    \"# Week 1\"",
            "    \"## Day 1\"",
            r#"    "Squat / 2x5 100kg / progress: lp(2.5kg)""#,
            "  workout: Workload wrote:",
            "    \"# Week 1\"",
            "    \"## Day 1\"",
            r#"    "Squat / 2x5 102.5kg / progress: lp(2.5kg)""#,
        ]
    );
    assert_eq!(comparison.differences, 1);
    let summary = "2 cases (2 accepted, 0 rejected, and 0 crashed upstream): 2 identical, 0 recorded decisions, 0 different; 2 workouts: 1 same, 1 different, 0 unsupported by the harness, 0 crashed upstream, 0 out of scope; upstream commit c0ffee, dirty: false";
    assert_eq!(comparison.summary, summary);
}

#[test]
fn a_workout_compares_which_exercise_of_a_line_is_marked_and_not_how_its_named() {
    let input = "# Week 1\n## Day 1\nSquat | !squat, barbell / 2x5 100kg / progress: lp(2.5kg)\n";
    let sets = "/ 2x5 100kg / progress: lp(2.5kg)\n";
    let wrote_day = |line: &str| wrote(&format!("# Week 1\n## Day 1\n{line} {sets}"));
    let nothing_done = r#"{"week": 1, "day": 1, "exercises": []}"#;
    let case = |name: &'static str, line: &str| {
        let case = with_workout(name, input, &wrote_day(line));
        (name, case, Some(nothing_done.to_owned()))
    };
    let comparison = compare_workouts(
        "workout-marks",
        &[
            case("group/renamed", "SQUAT | !Squat, Barbell"),
            case("group/mark-moved", "!Squat | squat, barbell"),
        ],
    );
    let report = cases_report(&comparison);
    assert_eq!(report[0], "group/renamed: identical; workout same");
    assert_eq!(
        report[1..6],
        [
            "group/mark-moved: identical; workout different",
            "  workout: weeks[0].days[0].exercises[0].variants[0]: values differ",
            "    expected: true",
            "    actual:   false",
            "  workout: weeks[0].days[0].exercises[0].variants[1]: values differ",
        ]
    );
    assert!(
        comparison
            .summary
            .contains("2 workouts: 1 same, 1 different,"),
        "{}",
        comparison.summary
    );
}

#[test]
fn lp_compares_by_the_effect_of_its_arguments() {
    let program =
        |progress: &str| format!("# Week 1\n## Day 1\nSquat / 2x5 100kg / progress: {progress}\n");
    let failed = squat_workout([0, 0]);
    let cases = [
        ("group/defaults", "lp(2.5kg, 0)", "lp(2.5kg, 1, 0)"),
        (
            "group/no-decrease",
            "lp(2.5kg, 1, 0, 0kg, 3, 2)",
            "lp(2.5kg)",
        ),
        (
            "group/never-lowers",
            "lp(2.5kg, 1, 0, 5kg, 0, 2)",
            "lp(2.5kg)",
        ),
        (
            "group/never-lowers-below-zero",
            "lp(2.5kg, 1, 0, 5kg, -1, 2)",
            "lp(2.5kg)",
        ),
        (
            "group/lowers",
            "lp(2.5kg, 1, 0, 5kg, 3)",
            "lp(2.5kg, 1, 0, 5kg, 3, 1)",
        ),
        (
            "group/counts",
            "lp(2.5kg, 1, 0, 5kg, 3)",
            "lp(2.5kg, 1, 0, 5kg, 3, 0)",
        ),
    ];
    let cases: Vec<_> = (cases.iter())
        .map(|(name, written, upstream)| {
            let upstream = wrote(&program(upstream));
            let case = with_workout(name, &program(written), &upstream);
            (*name, case, Some(failed.clone()))
        })
        .collect();
    let comparison = compare_workouts("workout-lp", &cases);
    let headings: Vec<_> = cases_report(&comparison)
        .into_iter()
        .filter(|line| !line.starts_with(' '))
        .collect();
    assert_eq!(
        headings,
        [
            "group/defaults: identical; workout same",
            "group/no-decrease: identical; workout same",
            "group/never-lowers: identical; workout same",
            "group/never-lowers-below-zero: identical; workout same",
            "group/lowers: identical; workout same",
            "group/counts: identical; workout different",
        ]
    );
}

#[test]
fn a_workout_upstream_couldnt_run_or_workload_leaves_out_is_counted_apart() {
    let unsupported =
        r#"{"before": "", "text": null, "unsupported": "a warmup set", "crash": null}"#;
    let crashed = r#"{"before": "", "text": null, "unsupported": null, "crash": "out of memory"}"#;
    let percent = "# Week 1\n## Day 1\nSquat / 2x5 100kg / progress: lp(5%)\n";
    let done = squat_workout([5, 5]);
    let comparison = compare_workouts(
        "workout-apart",
        &[
            workout_case("group/unsupported", unsupported, &done),
            workout_case("group/crashed", crashed, &done),
            (
                "group/percent",
                with_workout("group/percent", percent, &wrote(percent)),
                Some(done.clone()),
            ),
        ],
    );
    assert_eq!(
        cases_report(&comparison),
        [
            "group/unsupported: identical; workout unsupported by the harness",
            "  workout: unsupported: a warmup set",
            "group/crashed: identical; workout crashed upstream",
            "  workout: upstream crashed: out of memory",
            "group/percent: identical; workout out of scope",
            "  workout: Workload: exercises[0]: expected an increase or decrease in `lb` or `kg`",
        ]
    );
    assert_eq!(comparison.differences, 0);
}

#[test]
fn a_workout_that_cant_be_compared_is_a_difference() {
    let same = wrote("# Week 1\n## Day 1\nSquat / 2x5 102.5kg / progress: lp(2.5kg)\n");
    let broken = wrote("# Week 1\n## Day 1\nSquat / 2x5 102.5kg / progress: lp(2.5kg) / 3x\n");
    let done = squat_workout([5, 5]);
    let elsewhere = done.replace(r#""day": 1"#, r#""day": 2"#);
    let comparison = compare_workouts(
        "workout-broken",
        &[
            (
                "group/missing",
                with_workout("group/missing", PROGRESSING, &same),
                None,
            ),
            workout_case("group/not-json", &same, "{"),
            workout_case("group/not-a-workout", &same, "{}"),
            workout_case("group/elsewhere", &same, &elsewhere),
            workout_case("group/broken", &broken, &done),
        ],
    );
    let report = cases_report(&comparison);
    let headings: Vec<_> = report
        .iter()
        .filter(|line| !line.starts_with(' '))
        .collect();
    assert_eq!(
        headings,
        [
            &"group/missing: identical; workout different",
            &"group/not-json: identical; workout different",
            &"group/not-a-workout: identical; workout different",
            &"group/elsewhere: identical; workout different",
            &"group/broken: identical; workout different",
        ]
    );
    let detail = |heading: &str| {
        let at = report
            .iter()
            .position(|line| *line == heading)
            .expect("the case is reported");
        report[at + 1]
    };
    assert!(
        detail("group/missing: identical; workout different")
            .starts_with("  workout: cannot read ")
    );
    assert!(
        detail("group/not-json: identical; workout different").contains(": invalid JSON at line 1")
    );
    assert!(
        detail("group/not-a-workout: identical; workout different")
            .ends_with("not-a-workout.workout.json: missing key `week`")
    );
    assert_eq!(
        detail("group/elsewhere: identical; workout different"),
        "  workout: Workload: day: expected a day that the week has"
    );
    assert_eq!(
        detail("group/broken: identical; workout different"),
        "  workout: Workload rejects upstream's text at 3:46 number.whole-number"
    );
    let path = results_file(
        "workout-no-inputs",
        &format!(
            r#"{{"upstream": {{"commit": "c0ffee", "dirty": false}}, "equipment": ["barbell"], "exercises": [{{"name": "Squat", "equipment": "barbell"}}], "cases": [{}]}}"#,
            with_workout("lost", PROGRESSING, &same)
        ),
    );
    let without_inputs =
        compare_and_write_report(&path, None, &[]).expect("the results file is well formed");
    assert_eq!(
        cases_report(&without_inputs)[1],
        "  workout: the case has a workout, so WORKLOAD_ORACLE_INPUTS must name the folder of the inputs"
    );
}

#[test]
fn a_malformed_workout_result_is_reported() {
    let file = |workout: &str| {
        format!(
            r#"{{"upstream": {{"commit": "c0ffee", "dirty": false}}, "equipment": [], "exercises": [], "cases": [{}]}}"#,
            with_workout("a", SQUAT, workout)
        )
    };
    let both = r#"{"text": "x", "unsupported": "y", "crash": null}"#;
    let number = r#"{"text": 3, "unsupported": null, "crash": null}"#;
    for (name, workout, expected) in [
        (
            "two-answers",
            both,
            "cases[0]: a: workout: expected exactly one of `text`, `unsupported`, and `crash` to be set, and the others null",
        ),
        (
            "number-text",
            number,
            "cases[0]: a: workout: text: expected a string or null",
        ),
    ] {
        let path = results_file(&format!("malformed-workout-{name}"), &file(workout));
        let error = compare_and_write_report(&path, None, &[]).err();
        let expected = format!("{}: {expected}", path.display());
        assert_eq!(error.as_deref(), Some(expected.as_str()), "{name}");
    }
}

#[test]
fn a_workout_is_compared_with_the_settings_beside_it() {
    let program =
        |weight: &str| format!("# Week 1\n## Day 1\nSquat / 2x5 {weight} / progress: lp(5%)\n");
    let results = |name: &str| {
        let case = with_workout(name, &program("100kg"), &wrote(&program("110kg")));
        let text = format!(
            r#"{{"upstream": {{"commit": "c0ffee", "dirty": false}}, "equipment": ["barbell"], "exercises": [{{"name": "Squat", "equipment": "barbell"}}], "cases": [{case}]}}"#
        );
        results_file(&name.replace('/', "-"), &text)
    };
    let compare = |name: &str, settings: &str| {
        let path = results(name);
        let inputs = path.with_file_name("inputs");
        fs::create_dir_all(inputs.join("group")).expect("the inputs folder can be created");
        let write = |suffix: &str, text: &str| {
            let file = inputs.join(format!("{name}{suffix}"));
            fs::write(file, text).expect("the input can be written");
        };
        write(".workout.json", &squat_workout([5, 5]));
        write(".settings.json", settings);
        let comparison = compare_and_write_report(&path, Some(&inputs), &[]);
        let comparison = comparison.expect("the results file is well formed");
        let report = cases_report(&comparison).into_iter();
        report.map(str::to_owned).collect::<Vec<_>>()
    };
    let settings = r#"{"unit": "kg", "exercises": [{"name": "squat", "equipment": "barbell", "oneRepMax": {"amount": "200", "unit": "kg"}, "rounding": null}]}"#;
    assert_eq!(
        compare("group/settled", settings),
        ["group/settled: identical; workout same"]
    );
    let broken = compare("group/broken-settings", "{}");
    assert_eq!(
        broken[0],
        "group/broken-settings: identical; workout different"
    );
    assert!(broken[1].ends_with("missing key `unit`"), "{broken:?}");
}
