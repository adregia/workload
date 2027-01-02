//! Self-tests for the conformance runner itself, verifying disk-suite error
//! reporting and expectation matching behavior.

use std::fs;
use std::path::Path;

use workload::json;

use crate::check_untouched;

const RULES: &str =
    r#"[{"id": "lines.blank", "rule": "An empty line is blank.", "source": "doc"}]"#;
const CASE: &str = r#"{"rules": ["lines.blank"], "diagnostics": []}"#;

fn suite_failures(name: &str, files: &[(&str, &str)]) -> Vec<String> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("conformance-selftest")
        .join(name);
    if root.exists() {
        fs::remove_dir_all(&root).expect("the old suite folder can be removed");
    }
    for (file, content) in files {
        let path = root.join(file);
        let folder = path.parent().expect("a suite file has a parent folder");
        fs::create_dir_all(folder).expect("the suite folder can be created");
        fs::write(path, content).expect("the suite file can be written");
    }
    crate::suite_failures(&root)
}

fn case_failures(name: &str, input: &str, expectation: &str) -> Vec<String> {
    let files = [
        ("rules.json", RULES),
        ("lines/case.wkl", input),
        ("lines/case.json", expectation),
    ];
    suite_failures(name, &files)
}

fn mismatches(expected: &str, actual: &str) -> Vec<String> {
    let expected = json::parse(expected).expect("the expectation is valid JSON");
    let actual = json::parse(actual).expect("the output is valid JSON");
    let mut messages = Vec::new();
    crate::match_expectation(&expected, &actual, "", &mut messages);
    messages
}

#[track_caller]
fn assert_one(failures: &[String], expected: &str) {
    assert_eq!(failures, [expected]);
}

#[test]
fn a_suite_whose_cases_pass_and_cite_every_rule_has_no_failures() {
    let failures = case_failures("passes", "\n", CASE);
    assert_eq!(failures, [""; 0]);
}

#[test]
fn a_case_name_may_hold_a_dot() {
    let files = [
        ("rules.json", RULES),
        ("sets/2.5kg.wkl", "\n"),
        ("sets/2.5kg.json", CASE),
        ("sets/7.5kg.wkl", "\n"),
    ];
    assert_one(
        &suite_failures("dotted-names", &files),
        "conformance/sets/7.5kg.wkl: no `conformance/sets/7.5kg.json` beside it",
    );
}

#[test]
fn an_expectation_without_its_input_is_reported() {
    let files = [
        ("rules.json", RULES),
        ("a.wkl", "\n"),
        ("a.json", CASE),
        ("b.json", CASE),
    ];
    assert_one(
        &suite_failures("orphan-json", &files),
        "conformance/b.json: no `conformance/b.wkl` beside it",
    );
}

#[test]
fn a_file_that_is_no_part_of_a_case_is_reported_unless_hidden() {
    let files = [
        ("rules.json", RULES),
        ("a.wkl", "\n"),
        ("a.json", CASE),
        ("a/rules.json", CASE),
        ("a/rules.wkl", "\n"),
        ("a/.DS_Store", ""),
        ("notes.txt", ""),
    ];
    assert_one(
        &suite_failures("stray-file", &files),
        "conformance/notes.txt: not a case file; a case is a `.wkl` input and a `.json` expectation with the same name, and may have a `.workout.json` completed workout and a `.settings.json` athlete-settings file",
    );
}

#[test]
fn a_rule_that_no_case_cites_is_reported() {
    let rules = r#"[
        {"id": "lines.blank", "rule": "An empty line is blank.", "source": "doc"},
        {"id": "lines.other", "rule": "Another rule.", "source": "doc"},
        {"id": "lines.third", "rule": "A third rule.", "source": "doc"}
    ]"#;
    let files = [("rules.json", rules), ("a.wkl", "\n"), ("a.json", CASE)];
    assert_one(
        &suite_failures("uncovered-rule", &files),
        "conformance/rules.json: 2 rules are not cited by any case:\n  lines.other\n  lines.third",
    );
}

#[test]
fn a_malformed_rules_file_is_reported() {
    let cases = [
        (
            "not-json",
            "[",
            "conformance/rules.json: invalid JSON at line 1, column 2: expected a JSON value, found the end of the input",
        ),
        (
            "not-an-array",
            "{}",
            "conformance/rules.json: expected an array of rules",
        ),
    ];
    for (name, rules, expected) in cases {
        let failures = suite_failures(&format!("rules-{name}"), &[("rules.json", rules)]);
        assert_one(&failures, expected);
    }
}

#[test]
fn a_malformed_rule_is_reported() {
    let cases = [
        (
            "not-an-object",
            r#""lines.blank""#,
            "[1]: expected an object with `id`, `rule` and `source`",
        ),
        (
            "no-id",
            r#"{"rule": "A rule.", "source": "doc"}"#,
            "[1]: expected a non-empty string `id`",
        ),
        (
            "empty-id",
            r#"{"id": " ", "rule": "A rule.", "source": "doc"}"#,
            "[1]: expected a non-empty string `id`",
        ),
        (
            "no-rule",
            r#"{"id": "lines.b", "source": "doc"}"#,
            "[1]: expected a non-empty string `rule`",
        ),
        (
            "no-source",
            r#"{"id": "lines.b", "rule": "A rule."}"#,
            "[1]: expected a non-empty string `source`",
        ),
        (
            "source-not-a-string",
            r#"{"id": "lines.b", "rule": "A rule.", "source": 7}"#,
            "[1]: expected a non-empty string `source`",
        ),
        (
            "unknown-key",
            r#"{"id": "lines.b", "rule": "A rule.", "source": "doc", "sauce": "doc"}"#,
            "[1]: unknown key `sauce`; a rule has `id`, `rule` and `source`",
        ),
        (
            "duplicate-id",
            r#"{"id": "lines.blank", "rule": "A rule.", "source": "doc"}"#,
            "[1]: duplicate id `lines.blank`",
        ),
    ];
    for (name, rule, expected) in cases {
        let rules =
            format!(r#"[{{"id": "lines.blank", "rule": "A rule.", "source": "doc"}}, {rule}]"#);
        let files = [
            ("rules.json", rules.as_str()),
            ("a.wkl", "\n"),
            ("a.json", CASE),
        ];
        let failures = suite_failures(&format!("rule-{name}"), &files);
        assert_one(&failures, &format!("conformance/rules.json: {expected}"));
    }
}

#[test]
fn a_malformed_expectation_is_reported() {
    let cases = [
        (
            "no-diagnostics",
            r#"{"rules": ["lines.blank"]}"#,
            "missing the required key `diagnostics`",
        ),
        (
            "unknown-key",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "three": {}}"#,
            "unknown key `three`; a case has `rules` and `diagnostics`, and may have `mode`, `tree`, `structure`, `model`, `exercises`, `equipment`, `resolution`, `resolved`, `written`, `print`, `edits`, and `note`",
        ),
        (
            "invalid-mode",
            r#"{"rules": ["lines.blank"], "mode": "relaxed", "diagnostics": []}"#,
            "mode: expected \"strict\" or \"extended\", found \"relaxed\"",
        ),
        (
            "resolved-without-exercises",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "resolved": {}}"#,
            "`resolved` needs `exercises`, the exercise list that the resolver gets",
        ),
        (
            "resolution-without-exercises",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "resolution": []}"#,
            "`resolution` needs `exercises`, the exercise list that the resolver gets",
        ),
        (
            "exercises-without-resolution",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": []}"#,
            "missing the key `resolution`, which a case with `exercises` needs",
        ),
        (
            "exercises-not-an-array",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": "Plank", "resolution": []}"#,
            "exercises: expected an array whose items are each an exercise name or an object with `name` and `equipment`, found \"Plank\"",
        ),
        (
            "exercises-not-names",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": ["Plank", 2], "resolution": []}"#,
            "exercises: expected an array whose items are each an exercise name or an object with `name` and `equipment`, found [\"Plank\",2]",
        ),
        (
            "exercise-object-with-a-third-key",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": [{"name": "Plank", "equipment": null, "kind": 1}], "resolution": []}"#,
            "exercises: expected an array whose items are each an exercise name or an object with `name` and `equipment`, found [{\"name\":\"Plank\",\"equipment\":null,\"kind\":1}]",
        ),
        (
            "exercise-object-without-a-name",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": [{"equipment": "sled", "kind": 1}], "resolution": []}"#,
            "exercises: expected an array whose items are each an exercise name or an object with `name` and `equipment`, found [{\"equipment\":\"sled\",\"kind\":1}]",
        ),
        (
            "exercise-object-with-a-numeric-equipment",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": [{"name": "Plank", "equipment": 2}], "resolution": []}"#,
            "exercises: expected an array whose items are each an exercise name or an object with `name` and `equipment`, found [{\"name\":\"Plank\",\"equipment\":2}]",
        ),
        (
            "print-not-an-array",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "print": {}}"#,
            "print: expected an array, found {}",
        ),
        (
            "print-without-a-piece",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "print": [{"text": "\n", "note": 1}]}"#,
            "print[0]: expected an object with a `piece` and either a string `text` or an `error`, found {\"text\":\"\\n\",\"note\":1}",
        ),
        (
            "print-with-a-third-key",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "print": [{"piece": {}, "text": "", "error": {}}]}"#,
            "print[0]: expected an object with a `piece` and either a string `text` or an `error`, found {\"piece\":{},\"text\":\"\",\"error\":{}}",
        ),
        (
            "edits-not-an-array",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": [], "resolution": [], "edits": {}}"#,
            "edits: expected an array, found {}",
        ),
        (
            "edits-without-errors",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": [], "resolution": [], "edits": [{"edit": {}, "text": null, "note": 1}]}"#,
            "edits[0]: expected an object with an `edit`, a `text`, and `errors`, found {\"edit\":{},\"text\":null,\"note\":1}",
        ),
        (
            "edits-that-cannot-be-read",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": [], "resolution": [], "edits": [{"edit": {"kind": "swap"}, "text": null, "errors": []}]}"#,
            "edits[0].edit: kind: unknown kind \"swap\"; expected `insert-week`, `remove-week`, `move-week`, `insert-day`, `remove-day`, or `move-day`",
        ),
        (
            "edits-without-exercises",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "edits": []}"#,
            "`edits` needs `exercises`, the exercise list that the resolver gets",
        ),
        (
            "note-not-a-string",
            r#"{"rules": ["lines.blank"], "diagnostics": [], "note": 3}"#,
            "note: expected a string, found 3",
        ),
        (
            "rule-id-not-a-string",
            r#"{"rules": ["lines.blank", 3], "diagnostics": []}"#,
            "rules: expected a rule id, found 3",
        ),
    ];
    for (name, expectation, expected) in cases {
        let failures = case_failures(&format!("expectation-{name}"), "\n", expectation);
        assert_one(
            &failures,
            &format!("conformance/lines/case.json: {expected}"),
        );
    }
}

#[test]
fn a_case_that_cites_no_known_rule_is_reported_and_covers_nothing() {
    let uncovered = "conformance/rules.json: 1 rule is not cited by any case:\n  lines.blank";
    let cases = [
        (
            "not-json",
            r#"{"rules": }"#,
            "invalid JSON at line 1, column 11: expected a JSON value, found `}`",
        ),
        ("not-an-object", "[]", "expected a JSON object"),
        (
            "no-rules",
            r#"{"diagnostics": []}"#,
            "missing the required key `rules`",
        ),
        (
            "empty-rules",
            r#"{"rules": [], "diagnostics": []}"#,
            "rules: expected a non-empty array of rule ids, found []",
        ),
        (
            "unknown-rule",
            r#"{"rules": ["lines.blunk"], "diagnostics": []}"#,
            "rules: `lines.blunk` is not an id in conformance/rules.json",
        ),
    ];
    for (name, expectation, expected) in cases {
        let failures = case_failures(&format!("rules-key-{name}"), "\n", expectation);
        let expected = format!("conformance/lines/case.json: {expected}");
        assert_eq!(failures, [expected.as_str(), uncovered]);
    }
}

#[test]
fn a_note_is_accepted() {
    let expectation = r#"{"rules": ["lines.blank"], "note": "The position is our own choice.", "diagnostics": []}"#;
    assert_eq!(case_failures("note", "\n", expectation), [""; 0]);
}

#[test]
fn a_case_whose_output_differs_is_reported_with_the_path_of_each_difference() {
    let expectation = r##"{
        "rules": ["lines.blank"],
        "diagnostics": [{"line": 2}],
        "tree": {"lines": [{"kind": "week", "text": "# Base", "name": "Base"}, {"kind": "exercise"}]}
    }"##;
    let failures = case_failures("mismatch", "# Base\n\n", expectation);
    let expected = [
        "conformance/lines/case.json: diagnostics: expected length 1, actual length 0\n  expected: [{\"line\":2}]\n  actual:   []",
        "conformance/lines/case.json: tree.lines[0].name: no such key in the output; the keys here are kind, text, ending, descriptions, notes",
        "conformance/lines/case.json: tree.lines[1].kind: values differ\n  expected: \"exercise\"\n  actual:   \"blank\"",
    ];
    assert_eq!(failures, expected);
}

#[test]
fn a_model_expectation_is_matched_against_the_program_built_from_the_tree() {
    let input = "# Base\n// Slow.\nPlank\n";
    let passes = r#"{
        "rules": ["lines.blank"],
        "diagnostics": [],
        "model": {"weeks": [{
            "heading": {"name": "Base", "span": {"start": {"line": 1, "column": 0}}},
            "days": [{"heading": null, "entries": [{"descriptions": [{"content": {"text": "Slow."}}]}]}]
        }]}
    }"#;
    assert_eq!(case_failures("model-passes", input, passes), [""; 0]);
    let differs = r#"{
        "rules": ["lines.blank"],
        "diagnostics": [],
        "tree": {"lines": [{"kind": "week"}, {}, {}]},
        "model": {"weeks": [{"heading": {"name": "Peak", "kind": "week"}, "days": [{"heading": {}}]}]}
    }"#;
    let expected = [
        "conformance/lines/case.json: model.weeks[0].heading.name: values differ\n  expected: \"Peak\"\n  actual:   \"Base\"",
        "conformance/lines/case.json: model.weeks[0].heading.kind: no such key in the output; the keys here are name, span, descriptions, notes",
        "conformance/lines/case.json: model.weeks[0].days[0].heading: values differ\n  expected: {}\n  actual:   null",
    ];
    assert_eq!(case_failures("model-differs", input, differs), expected);
}

#[test]
fn a_print_expectation_is_matched_against_the_printed_piece_and_found_in_the_input() {
    let week = r#"{"kind": "week", "name": "Base"}"#;
    let expectation = |print: &str| {
        format!(r#"{{"rules": ["lines.blank"], "diagnostics": [], "print": [{print}]}}"#)
    };
    let passes = expectation(&format!(
        r##"{{"piece": {week}, "text": "# Base"}}, {{"piece": {{"kind": "week"}}, "error": {{"path": ""}}}}"##
    ));
    assert_eq!(case_failures("print-passes", "# Base\n", &passes), [""; 0]);
    let differs = expectation(&format!(
        r##"{{"piece": {week}, "text": "# Peak"}}, {{"piece": {week}, "error": {{"path": ""}}}}, {{"piece": {{"kind": "week"}}, "error": {{"path": "name"}}}}"##
    ));
    let expected = [
        "conformance/lines/case.json: print[0].text: the input doesn't contain \"# Peak\"",
        "conformance/lines/case.json: print[0].text: values differ\n  expected: \"# Peak\"\n  actual:   \"# Base\"",
        "conformance/lines/case.json: print[1].text: values differ\n  expected: null\n  actual:   \"# Base\"",
        "conformance/lines/case.json: print[1].error: values differ\n  expected: {\"path\":\"\"}\n  actual:   null",
        "conformance/lines/case.json: print[2].error.path: values differ\n  expected: \"name\"\n  actual:   \"\"",
    ];
    assert_eq!(
        case_failures("print-differs", "# Base\n", &differs),
        expected
    );
}

#[test]
fn an_edits_expectation_is_matched_against_the_edited_text_and_the_errors() {
    let edits = |edits: &str| {
        format!(
            r#"{{"rules": ["lines.blank"], "diagnostics": [], "exercises": [], "resolution": [], "edits": [{edits}]}}"#
        )
    };
    let passes = edits(
        r##"{"edit": {"kind": "remove-week", "week": 1}, "text": "# Peak\n", "errors": []}, {"edit": {"kind": "remove-week", "week": 3}, "text": null, "errors": [{"line": 3, "column": 0, "expected": "edit.week-in-program"}]}"##,
    );
    let input = "# Base\n# Peak\n";
    assert_eq!(case_failures("edits-pass", input, &passes), [""; 0]);
    let differs = edits(
        r##"{"edit": {"kind": "remove-week", "week": 1}, "text": "# Base\n", "errors": []}, {"edit": {"kind": "remove-week", "week": 3}, "text": null, "errors": []}"##,
    );
    let expected = [
        "conformance/lines/case.json: edits[0].text: values differ\n  expected: \"# Base\\n\"\n  actual:   \"# Peak\\n\"",
        "conformance/lines/case.json: edits[1].errors: expected length 0, actual length 1\n  expected: []\n  actual:   [{\"line\":3,\"column\":0,\"found\":\"3\",\"expected\":\"edit.week-in-program\",\"week\":null}]",
    ];
    assert_eq!(case_failures("edits-differ", input, &differs), expected);
}

#[test]
fn a_structure_expectation_is_matched_against_the_structure_errors_of_the_program() {
    let input = "Plank\n# Base\n  Hollow Hold\n## Mon\n";
    let passes = r#"{
        "rules": ["lines.blank"],
        "diagnostics": [],
        "structure": [
            {"line": 1, "column": 0, "found": "Plank", "expected": "program.day-line"},
            {"line": 3, "found": "Hollow Hold"}
        ]
    }"#;
    assert_eq!(case_failures("structure-passes", input, passes), [""; 0]);
    let differs = r#"{
        "rules": ["lines.blank"],
        "diagnostics": [],
        "structure": [{"line": 2, "expected": "program.day-line"}]
    }"#;
    let expected = [
        "conformance/lines/case.json: structure: expected length 1, actual length 2\n  expected: [{\"line\":2,\"expected\":\"program.day-line\"}]\n  actual:   [{\"line\":1,\"column\":0,\"found\":\"Plank\",\"expected\":\"program.day-line\",\"week\":null},{\"line\":3,\"column\":2,\"found\":\"Hollow Hold\",\"expected\":\"program.day-line\",\"week\":null}]",
    ];
    assert_eq!(case_failures("structure-differs", input, differs), expected);
}

#[test]
fn a_resolution_and_a_resolved_expectation_are_matched_against_the_resolver_given_the_exercises() {
    let input = "# Base\n## Mon\nplank / 3x30\nHollow Hold / ...Plank[2]\nBird Dog\n";
    let passes = r#"{
        "rules": ["lines.blank"],
        "diagnostics": [],
        "exercises": ["Plank", "Hollow Hold"],
        "resolution": [
            {"line": 4, "column": 14, "found": "...Plank[2]", "expected": "resolve.day-in-week", "week": 1},
            {"line": 5, "column": 0, "found": "Bird Dog", "expected": "resolve.known-exercise", "week": null}
        ],
        "resolved": {"weeks": [{"week": 1, "days": [{"day": 1, "exercises": [
            {"exercise": {"label": null, "names": ["plank"]}, "setVariations": [{"sets": [{}, {}, {}]}]},
            {"setVariations": [{"sets": []}]},
            {"variants": [{"name": "Bird Dog", "current": true}]}
        ]}]}], "progressions": []}
    }"#;
    assert_eq!(case_failures("resolved-passes", input, passes), [""; 0]);
    let differs = r#"{
        "rules": ["lines.blank"],
        "diagnostics": [],
        "exercises": ["Plank", "Hollow Hold", "Bird Dog"],
        "resolution": [{"week": null}],
        "resolved": {"weeks": [{"name": "Peak"}]}
    }"#;
    let expected = [
        "conformance/lines/case.json: resolution[0].week: values differ\n  expected: null\n  actual:   1",
        "conformance/lines/case.json: resolved.weeks[0].name: values differ\n  expected: \"Peak\"\n  actual:   \"Base\"",
    ];
    assert_eq!(case_failures("resolved-differs", input, differs), expected);
}

#[test]
fn an_exercise_object_takes_its_keys_in_either_order_and_a_null_equipment() {
    let input = "# Base\n## Mon\nPlank / 3x30\nHollow Hold / 2x20\n";
    let expectation = r#"{
        "rules": ["lines.blank"],
        "diagnostics": [],
        "exercises": [
            {"equipment": "mat", "name": "Plank"},
            {"name": "Hollow Hold", "equipment": null}
        ],
        "resolution": [],
        "resolved": {"weeks": [{"days": [{"exercises": [
            {"exercise": {"names": ["plank"], "equipment": ["mat"]}},
            {"exercise": {"names": ["hollow hold"], "equipment": [null]}}
        ]}]}]}
    }"#;
    assert_eq!(
        case_failures("exercise-objects", input, expectation),
        [""; 0]
    );
}

#[test]
fn a_case_without_a_structure_expectation_does_not_check_the_structure() {
    let expectation = r#"{"rules": ["lines.blank"], "diagnostics": []}"#;
    assert_eq!(
        case_failures("no-structure", "Plank\n", expectation),
        [""; 0]
    );
}

#[test]
fn an_object_matches_when_its_keys_are_a_subset_of_the_output() {
    assert_eq!(mismatches(r#"{"a": 1}"#, r#"{"b": 2, "a": 1}"#), [""; 0]);
    assert_eq!(mismatches("{}", r#"{"a": {"b": [1, 2]}}"#), [""; 0]);
    assert_one(
        &mismatches(r#"{"a": {"c": 1}}"#, r#"{"a": {"b": 1, "d": 2}}"#),
        "a.c: no such key in the output; the keys here are b, d",
    );
}

#[test]
fn an_array_matches_only_at_the_same_length() {
    assert_eq!(
        mismatches(r#"[{}, {"a": 1}]"#, r#"[{"z": 0}, {"a": 1, "b": 2}]"#),
        [""; 0]
    );
    assert_one(
        &mismatches(r#"{"a": [1]}"#, r#"{"a": [1, 2]}"#),
        "a: expected length 1, actual length 2\n  expected: [1]\n  actual:   [1,2]",
    );
    assert_one(
        &mismatches(r#"{"a": [1, [3]]}"#, r#"{"a": [1, [4]]}"#),
        "a[1][0]: values differ\n  expected: 3\n  actual:   4",
    );
}

#[test]
fn any_other_value_matches_only_when_equal() {
    assert_eq!(
        mismatches(r#"[null, true, 1, "a"]"#, r#"[null, true, 1, "a"]"#),
        [""; 0]
    );
    let cases = [
        ("null", "0"),
        ("3", "4"),
        ("9007199254740993", "9007199254740992"),
        ("null", "{}"),
        ("{}", "[]"),
        ("[]", "{}"),
        ("true", "false"),
        (r#""1""#, "1"),
        (r#""Row""#, r#""Row ""#),
    ];
    for (expected, actual) in cases {
        let message = format!(": values differ\n  expected: {expected}\n  actual:   {actual}");
        assert_one(&mismatches(expected, actual), &message);
    }
}

const PROGRESSING: &str = "# Base\n## Mon\nPlank / 3x30 10lb / progress: lp(5lb)\n";

const DONE: &str = r#"{"week": 1, "day": 1, "exercises": [{"exercise": {"label": null, "names": ["plank"], "equipment": [null]}, "sets": [
    {"variation": 1, "set": 1, "reps": 30, "weight": null, "rpe": null},
    {"variation": 1, "set": 2, "reps": 30, "weight": null, "rpe": null},
    {"variation": 1, "set": 3, "reps": 30, "weight": null, "rpe": null}
]}]}"#;

fn written_case(name: &str, expectation: &str, workout: Option<&str>) -> Vec<String> {
    let mut files = vec![
        ("rules.json", RULES),
        ("lines/case.wkl", PROGRESSING),
        ("lines/case.json", expectation),
    ];
    files.extend(workout.map(|workout| ("lines/case.workout.json", workout)));
    suite_failures(name, &files)
}

fn expecting_written(text: &str) -> String {
    format!(
        r#"{{"rules": ["lines.blank"], "diagnostics": [], "exercises": ["Plank"], "resolution": [], "written": {}}}"#,
        json::Value::from(text)
    )
}

#[test]
fn a_case_with_a_workout_expects_the_exact_text_written_back() {
    let raised = "# Base\n## Mon\nPlank / 3x30 15lb / progress: lp(5lb)\n";
    assert_eq!(
        written_case("written-passes", &expecting_written(raised), Some(DONE)),
        [""; 0]
    );
    assert_eq!(
        written_case(
            "written-differs",
            &expecting_written(PROGRESSING),
            Some(DONE)
        ),
        [format!(
            "conformance/lines/case.json: written: the text differs\n  expected: {PROGRESSING:?}\n  actual:   {raised:?}"
        )]
    );
    let elsewhere = DONE.replace(r#""day": 1"#, r#""day": 2"#);
    assert_eq!(
        written_case(
            "written-errors",
            &expecting_written(PROGRESSING),
            Some(&elsewhere)
        ),
        ["conformance/lines/case.json: write-back: day: expected a day that the week has"]
    );
}

#[test]
fn a_malformed_write_back_case_is_reported() {
    let at = "conformance/lines/case.json";
    let without_written = r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": ["Plank"], "resolution": []}"#;
    assert_eq!(
        written_case("written-missing", without_written, Some(DONE)),
        [format!(
            "{at}: missing the key `written`, which a case with a `.workout.json` workout needs"
        )]
    );
    assert_eq!(
        written_case("workout-missing", &expecting_written(PROGRESSING), None),
        [format!(
            "{at}: `written` needs a `.workout.json` workout beside the case"
        )]
    );
    assert_eq!(
        written_case(
            "workout-not-json",
            &expecting_written(PROGRESSING),
            Some("{")
        ),
        [format!(
            "{at}: the `.workout.json` workout: invalid JSON at line 1, column 2: expected a key in double quotes, found the end of the input"
        )]
    );
    assert_eq!(
        written_case(
            "workout-not-a-workout",
            &expecting_written(PROGRESSING),
            Some("{}")
        ),
        [format!(
            "{at}: the `.workout.json` workout: missing key `week`"
        )]
    );
    let number = r#"{"rules": ["lines.blank"], "diagnostics": [], "exercises": ["Plank"], "resolution": [], "written": 3}"#;
    assert_eq!(
        written_case("written-number", number, Some(DONE)),
        [format!("{at}: written: expected a string, found 3")]
    );
    let without_exercises = format!(
        r#"{{"rules": ["lines.blank"], "diagnostics": [], "written": {}}}"#,
        json::Value::from(PROGRESSING)
    );
    assert_eq!(
        written_case("written-without-exercises", &without_exercises, Some(DONE)),
        [format!(
            "{at}: `written` needs `exercises`, the exercise list that the resolver gets"
        )]
    );
    let files = [
        ("rules.json", RULES),
        ("lines/a.wkl", "\n"),
        ("lines/a.json", CASE),
        ("lines/b.workout.json", DONE),
    ];
    assert_eq!(
        suite_failures("workout-alone", &files),
        ["conformance/lines/b.workout.json: no `conformance/lines/b.wkl` beside it"]
    );
}

#[test]
fn edits_are_in_the_order_of_the_text_and_leave_the_rest_as_the_input_has_it() {
    let (input, text) = ("Plank / 3x5 100lb", "Plank / 3x5 105lb+");
    assert_eq!(
        check_untouched(input, text, &[(12..15, 12..15), (17..17, 17..18)]),
        Ok(())
    );
    assert_eq!(check_untouched(input, input, &[]), Ok(()));
    let differs = |at: &str, input_stretch: &str, written_stretch: &str| {
        Err(format!(
            "written: before the edit of {at}, the text differs from the input\n  input:   {input_stretch:?}\n  written: {written_stretch:?}"
        ))
    };
    assert_eq!(
        check_untouched(input, text, &[(17..17, 17..18)]),
        differs("17..17 into 17..18", input, "Plank / 3x5 105lb")
    );
    assert_eq!(
        check_untouched(input, text, &[(12..15, 12..15)]),
        differs("17..17 into 18..18", "lb", "lb+")
    );
    assert_eq!(
        check_untouched("abXcd", "aYbcd", &[(2..3, 1..2)]),
        differs("2..3 into 1..2", "ab", "a"),
        "each stretch is compared on its own"
    );
    let backwards = std::ops::Range { start: 15, end: 12 };
    for (edits, at) in [
        (vec![(12..15, 12..15), (5..6, 5..6)], "5..6 into 5..6"),
        (
            vec![(12..15, 12..15), (14..17, 15..18)],
            "14..17 into 15..18",
        ),
        (vec![(12..15, 12..19)], "17..17 into 18..18"),
        (vec![(backwards, 12..15)], "15..12 into 12..15"),
    ] {
        let message = format!(
            "written: the edit of {at} is out of order, overlaps the one before it, or is out of bounds"
        );
        assert_eq!(check_untouched(input, text, &edits), Err(message));
    }
}

#[test]
fn a_case_with_settings_passes_them_to_write_back() {
    const PERCENTAGE: &str = "# Base\n## Mon\nPlank / 3x30 10lb / progress: lp(5%)\n";
    const SETTINGS: &str = r#"{"unit": "lb", "exercises": [{"name": "plank", "equipment": null, "oneRepMax": {"amount": "60", "unit": "lb"}, "rounding": null}]}"#;
    let raised = expecting_written(&PERCENTAGE.replace("10lb", "13lb"));
    let run = |name: &str, settings: &str, workout: Option<&str>| {
        let mut files = vec![
            ("rules.json", RULES),
            ("lines/case.wkl", PERCENTAGE),
            ("lines/case.json", &raised),
            ("lines/case.settings.json", settings),
        ];
        files.extend(workout.map(|workout| ("lines/case.workout.json", workout)));
        suite_failures(name, &files)
    };
    assert_eq!(run("settings-pass", SETTINGS, Some(DONE)), [""; 0]);
    let at = "conformance/lines/case.json";
    assert_eq!(
        run("settings-invalid", "{}", Some(DONE))[0],
        format!("{at}: the `.settings.json` settings: missing key `unit`")
    );
    let without_workout = run("settings-without-workout", SETTINGS, None);
    let expected = format!(
        "{at}: the `.settings.json` settings need a `.workout.json` workout beside the case"
    );
    assert!(without_workout.contains(&expected), "{without_workout:?}");
    let alone = [
        ("rules.json", RULES),
        ("lines/a.wkl", "\n"),
        ("lines/a.json", CASE),
        ("lines/b.settings.json", SETTINGS),
    ];
    assert_eq!(
        suite_failures("settings-alone", &alone),
        ["conformance/lines/b.settings.json: no `conformance/lines/b.wkl` beside it"]
    );
}
