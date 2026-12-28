//! Verifies every Workload example in `docs/guide.md` against the parser,
//! program model, resolver, and progression write-back engine so the guide
//! never drifts from the implementation.

// Tables and end-to-end checks are long by nature; the limit is for the crates themselves.
#![allow(clippy::too_many_lines)]

use std::fs;
use std::path::{Path, PathBuf};

use workload::json;
use workload::model::Program;
use workload::{
    CompletedWorkout, Exercise, ExerciseList, ExerciseOrigin, ParseMode, parse_with_mode, resolve,
    write_back,
};

struct CodeBlock {
    line: usize,
    info: String,
    source: String,
}

fn guide_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guide.md")
}

fn guide_source() -> String {
    let path = guide_path();
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn extract_code_blocks(markdown: &str) -> Vec<CodeBlock> {
    let mut blocks = Vec::new();
    let mut lines = markdown.lines().enumerate();
    while let Some((index, line)) = lines.next() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("```") else {
            continue;
        };
        let start_line = index + 1;
        assert!(
            line.starts_with("```"),
            "docs/guide.md:{start_line}: indented fenced code block is not allowed; put fences at column 0 so every example is verified"
        );
        let info = rest.trim().to_owned();
        let mut body = String::new();
        let mut closed = false;
        for (_, inner) in lines.by_ref() {
            if inner.trim_end() == "```" {
                closed = true;
                break;
            }
            body.push_str(inner);
            body.push('\n');
        }
        assert!(
            closed,
            "docs/guide.md:{start_line}: unclosed fenced code block"
        );
        blocks.push(CodeBlock {
            line: start_line,
            info,
            source: body,
        });
    }
    blocks
}

fn guide_exercise_list() -> ExerciseList {
    let entries = [
        ("Assisted Pull-Up", Some("machine")),
        ("Back Squat", Some("barbell")),
        ("Barbell Row", Some("barbell")),
        ("Bench Press", Some("barbell")),
        ("Box Jump", None),
        ("Cable Fly", Some("cable")),
        ("Cable Row", Some("cable")),
        ("Calf Raise", Some("machine")),
        ("Chest-Supported Row", Some("machine")),
        ("Chin-Up", None),
        ("Dead Hang", None),
        ("Deadlift", Some("barbell")),
        ("Dip", None),
        ("Dumbbell Curl", Some("dumbbell")),
        ("Face Pull", Some("cable")),
        ("Farmer Walk", Some("dumbbell")),
        ("Front Squat", Some("barbell")),
        ("Hammer Curl", Some("dumbbell")),
        ("Incline Dumbbell Press", Some("dumbbell")),
        ("Incline Press", Some("barbell")),
        ("Lat Pulldown", Some("cable")),
        ("Lateral Raise", Some("dumbbell")),
        ("Leg Curl", Some("machine")),
        ("Leg Press", Some("machine")),
        ("Overhead Press", Some("barbell")),
        ("Pause Squat", Some("barbell")),
        ("Plank", None),
        ("Pull-Up", None),
        ("Push Press", Some("barbell")),
        ("Romanian Deadlift", Some("barbell")),
        ("Row", Some("barbell")),
        ("Split Squat", Some("dumbbell")),
        ("Triceps Pushdown", Some("cable")),
        ("Walking Lunge", Some("dumbbell")),
    ];
    let exercises = entries.into_iter().map(|(name, equipment)| {
        let exercise = Exercise::new(name, ExerciseOrigin::BuiltIn);
        match equipment {
            Some(equipment) => exercise.with_default_equipment(equipment),
            None => exercise,
        }
    });
    ExerciseList::new(exercises).with_equipment(["barbell", "cable", "dumbbell", "machine"])
}

fn run_write_back(source: &str, exercises: &ExerciseList, workout_json: &str) -> String {
    let parsed = parse_with_mode(source, ParseMode::Strict);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let program = Program::from_tree(&parsed.tree);
    assert!(program.structure_errors().is_empty());
    let resolved = resolve(&program, exercises);
    assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);

    let json_value = json::parse(workout_json).expect("workout JSON parses");
    let workout = CompletedWorkout::from_json(&json_value).expect("workout JSON is valid");

    let result = write_back(&parsed.tree, &resolved, &workout, None);
    assert!(
        result.errors.is_empty(),
        "write-back errors: {:?}",
        result.errors
    );
    result.text().to_owned()
}

#[test]
fn guide_examples_parse_and_resolve_cleanly() {
    let markdown = guide_source();
    let blocks = extract_code_blocks(&markdown);
    let exercises = guide_exercise_list();

    let mut strict_count = 0usize;
    let mut extended_count = 0usize;

    for block in &blocks {
        match block.info.as_str() {
            "wkl" => {
                strict_count += 1;
                let parsed = parse_with_mode(&block.source, ParseMode::Strict);
                assert!(
                    parsed.errors.is_empty(),
                    "docs/guide.md:{}: strict example has syntax diagnostics: {:?}",
                    block.line,
                    parsed.errors
                );
                assert_eq!(
                    parsed.tree.to_string(),
                    block.source,
                    "docs/guide.md:{}: lossless round-trip failed",
                    block.line
                );

                let program = Program::from_tree(&parsed.tree);
                let structure = program.structure_errors();
                assert!(
                    structure.is_empty(),
                    "docs/guide.md:{}: strict example has structure errors: {:?}",
                    block.line,
                    structure
                );

                let resolved = resolve(&program, &exercises);
                assert!(
                    resolved.errors.is_empty(),
                    "docs/guide.md:{}: strict example has resolution errors: {:?}",
                    block.line,
                    resolved.errors
                );
                assert!(
                    !resolved.weeks().is_empty(),
                    "docs/guide.md:{}: strict example resolved to no weeks",
                    block.line
                );
            }
            "wkl extended" => {
                extended_count += 1;
                let parsed = parse_with_mode(&block.source, ParseMode::Extended);
                assert!(
                    parsed.errors.is_empty(),
                    "docs/guide.md:{}: extended example has syntax diagnostics: {:?}",
                    block.line,
                    parsed.errors
                );
                assert_eq!(
                    parsed.tree.to_string(),
                    block.source,
                    "docs/guide.md:{}: lossless round-trip failed",
                    block.line
                );

                let program = Program::from_tree(&parsed.tree);
                assert!(
                    program.front_matter().is_some(),
                    "docs/guide.md:{}: extended example has no front matter",
                    block.line
                );
                let structure = program.structure_errors();
                assert!(
                    structure.is_empty(),
                    "docs/guide.md:{}: extended example has structure errors: {:?}",
                    block.line,
                    structure
                );

                let resolved = resolve(&program, &exercises);
                assert!(
                    resolved.errors.is_empty(),
                    "docs/guide.md:{}: extended example has resolution errors: {:?}",
                    block.line,
                    resolved.errors
                );

                let strict = parse_with_mode(&block.source, ParseMode::Strict);
                assert!(
                    !strict.errors.is_empty(),
                    "docs/guide.md:{}: extended example should be rejected in strict mode",
                    block.line
                );
            }
            "sh" | "text" => {}
            other => panic!(
                "docs/guide.md:{}: unrecognized code fence tag `{other}` (use `wkl`, `wkl extended`, `sh`, or `text`)",
                block.line
            ),
        }
    }

    assert!(
        strict_count >= 15,
        "expected at least 15 strict `wkl` examples in docs/guide.md, found {strict_count}"
    );
    assert!(
        extended_count >= 2,
        "expected at least 2 `wkl extended` examples in docs/guide.md, found {extended_count}"
    );
}

#[test]
fn guide_progression_before_and_after_examples_match_write_back() {
    let markdown = guide_source();
    let blocks = extract_code_blocks(&markdown);
    let exercises = guide_exercise_list();

    let find_block = |needle: &str| -> &CodeBlock {
        blocks
            .iter()
            .find(|b| b.info == "wkl" && b.source.contains(needle))
            .unwrap_or_else(|| panic!("missing guide block containing `{needle}`"))
    };

    // Linear progression (lp) before -> after
    let lp_before =
        find_block("Overhead Press / 3x5 45kg / 180s / progress: lp(2.5kg, 2, 0, 5kg, 2, 0)");
    let lp_after =
        find_block("Overhead Press / 3x5 45kg / 180s / progress: lp(2.5kg, 2, 1, 5kg, 2, 0)");
    let lp_workout = r#"{
        "week": 1,
        "day": 1,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["back squat"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 5, "weight": { "amount": "100", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 5, "weight": { "amount": "100", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 5, "weight": { "amount": "100", "unit": "kg" }, "rpe": null }
                ]
            },
            {
                "exercise": { "label": null, "names": ["overhead press"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 5, "weight": { "amount": "45", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 5, "weight": { "amount": "45", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 5, "weight": { "amount": "45", "unit": "kg" }, "rpe": null }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(&lp_before.source, &exercises, lp_workout),
        lp_after.source,
        "lp before/after mismatch in docs/guide.md"
    );

    // Linear progression (lp) with @+ RPE trap before -> after
    let lp_rpe_before =
        find_block("Bench Press / 3x5 70kg @+ / 180s / progress: lp(2.5kg, 1, 0, 5kg, 1, 0)");
    let lp_rpe_after =
        find_block("Bench Press / 3x5 65kg @+ / 180s / progress: lp(2.5kg, 1, 0, 5kg, 1, 0)");
    let lp_rpe_workout = r#"{
        "week": 1,
        "day": 1,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["bench press"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": "7" },
                    { "variation": 1, "set": 2, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": "7" },
                    { "variation": 1, "set": 3, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": "7" }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(&lp_rpe_before.source, &exercises, lp_rpe_workout),
        lp_rpe_after.source,
        "lp @+ RPE trap before/after mismatch in docs/guide.md"
    );

    // Double progression (dp) before -> after (single-rep uses recorded + 1; range can rise or fall)
    let dp_before = find_block("Bench Press / 3x8 70kg 120s / progress: dp(2.5kg, 8, 12)");
    let dp_after = find_block("Bench Press / 3x11 70kg 120s / progress: dp(2.5kg, 8, 12)");
    let dp_workout = r#"{
        "week": 1,
        "day": 1,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["bench press"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 10, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 10, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 10, "weight": { "amount": "70", "unit": "kg" }, "rpe": null }
                ]
            },
            {
                "exercise": { "label": null, "names": ["incline dumbbell press"], "equipment": ["dumbbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 10, "weight": { "amount": "22", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 10, "weight": { "amount": "22", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 6, "weight": { "amount": "22", "unit": "kg" }, "rpe": null }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(&dp_before.source, &exercises, dp_workout),
        dp_after.source,
        "dp before/after mismatch in docs/guide.md"
    );

    // Rep-sum progression (sum) before -> after
    let sum_before = find_block("Chin-Up / 3x8+ 10kg / 120s / progress: sum(30, 2.5kg)");
    let sum_after = find_block("Chin-Up / 3x8+ 12.5kg / 120s / progress: sum(30, 2.5kg)");
    let sum_workout = r#"{
        "week": 1,
        "day": 1,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["chin-up"], "equipment": [null] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 11, "weight": { "amount": "10", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 10, "weight": { "amount": "10", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 10, "weight": { "amount": "10", "unit": "kg" }, "rpe": null }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(&sum_before.source, &exercises, sum_workout),
        sum_after.source,
        "sum before/after mismatch in docs/guide.md"
    );

    // Known limitations: custom progression stays unchanged while lp + update: still runs lp
    let custom_before =
        find_block("Bench Press / 3x5 70kg / progress: lp(2.5kg) / update: custom()");
    let custom_after =
        find_block("Bench Press / 3x5 72.5kg / progress: lp(2.5kg) / update: custom()");
    let custom_workout = r#"{
        "week": 1,
        "day": 2,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["back squat"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 5, "weight": { "amount": "100", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 5, "weight": { "amount": "100", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 5, "weight": { "amount": "100", "unit": "kg" }, "rpe": null }
                ]
            },
            {
                "exercise": { "label": null, "names": ["bench press"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": null }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(&custom_before.source, &exercises, custom_workout),
        custom_after.source,
        "custom/update before/after mismatch in docs/guide.md"
    );
}

#[test]
fn guide_prose_write_back_claims_match_engine() {
    let exercises = guide_exercise_list();

    // Raises start from the weight lifted, not the weight written.
    let lp_heavier = "# Week 1\n## Strength\nBench Press / 3x5 70kg / progress: lp(2.5kg)\n";
    let lp_heavier_workout = r#"{
        "week": 1,
        "day": 1,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["bench press"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 5, "weight": { "amount": "75", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 5, "weight": { "amount": "75", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 5, "weight": { "amount": "75", "unit": "kg" }, "rpe": null }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(lp_heavier, &exercises, lp_heavier_workout),
        "# Week 1\n## Strength\nBench Press / 3x5 77.5kg / progress: lp(2.5kg)\n"
    );

    // dp with a rep range can lower the lower bound and sets a skipped set to 1-upper.
    let dp_range = "# Week 1\n## Upper\nBench Press / 3x8-12 70kg / progress: dp(2.5kg, 8, 12)\n";
    let dp_low_workout = r#"{
        "week": 1,
        "day": 1,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["bench press"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": null }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(dp_range, &exercises, dp_low_workout),
        "# Week 1\n## Upper\nBench Press / 3x6-12 70kg / progress: dp(2.5kg, 8, 12)\n"
    );
    let dp_skipped_workout = r#"{
        "week": 1,
        "day": 1,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["bench press"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 10, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 10, "weight": { "amount": "70", "unit": "kg" }, "rpe": null }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(dp_range, &exercises, dp_skipped_workout),
        "# Week 1\n## Upper\nBench Press / 2x11-12 70kg, 1x1-12 70kg / progress: dp(2.5kg, 8, 12)\n"
    );

    // sum with a skipped set meeting the threshold sets the skipped set's weight to increase alone.
    let sum_skipped = "# Week 1\n## Pull\nBench Press / 3x8+ 70kg / progress: sum(30, 2.5kg)\n";
    let sum_skipped_workout = r#"{
        "week": 1,
        "day": 1,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["bench press"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 15, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 15, "weight": { "amount": "70", "unit": "kg" }, "rpe": null }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(sum_skipped, &exercises, sum_skipped_workout),
        "# Week 1\n## Pull\nBench Press / 2x8+ 72.5kg, 1x8+ 2.5kg / progress: sum(30, 2.5kg)\n"
    );

    // A reusing line whose copied lp counters diverge gains its own progress: section.
    let copied_lp = "# Week 1\n## Strength\nMain / 3x5 / progress: lp(2.5kg, 2, 0, 5kg, 2, 0) / used: none\nBench Press / ...Main / 70kg\n";
    let copied_lp_workout = r#"{
        "week": 1,
        "day": 1,
        "exercises": [
            {
                "exercise": { "label": null, "names": ["bench press"], "equipment": ["barbell"] },
                "sets": [
                    { "variation": 1, "set": 1, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 2, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": null },
                    { "variation": 1, "set": 3, "reps": 5, "weight": { "amount": "70", "unit": "kg" }, "rpe": null }
                ]
            }
        ]
    }"#;
    assert_eq!(
        run_write_back(copied_lp, &exercises, copied_lp_workout),
        "# Week 1\n## Strength\nMain / 3x5 / progress: lp(2.5kg, 2, 0, 5kg, 2, 0) / used: none\nBench Press / ...Main / 70kg / progress: lp(2.5kg, 2, 1, 5kg, 2, 0)\n"
    );
}

#[test]
#[should_panic(expected = "indented fenced code block")]
fn extractor_rejects_indented_code_fences() {
    let markdown = "- Item:\n  ```wkl\n  # Week 1\n  ## Day 1\n  ```\n";
    let _ = extract_code_blocks(markdown);
}

#[test]
fn guide_complete_program_resolves_as_described() {
    let markdown = guide_source();
    let blocks = extract_code_blocks(&markdown);
    let exercises = guide_exercise_list();

    let full = blocks
        .iter()
        .find(|b| b.info == "wkl extended" && b.source.contains("Coach Alvarez"))
        .expect("missing Putting It All Together example in docs/guide.md");

    let parsed = parse_with_mode(&full.source, ParseMode::Extended);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let program = Program::from_tree(&parsed.tree);
    assert!(program.structure_errors().is_empty());
    let resolved = resolve(&program, &exercises);
    assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
    assert_eq!(resolved.weeks().len(), 2);

    // Week 1: Lower, Upper, Templates (templates omitted from resolved day)
    let w1 = &resolved.weeks()[0];
    assert_eq!(w1.days().len(), 3);
    assert_eq!(w1.days()[2].heading().name(), "Templates");
    assert!(w1.days()[2].exercises().is_empty());

    // Week 2: Lower starts with Box Jump [1], followed by repeated lower lifts
    let w2 = &resolved.weeks()[1];
    assert_eq!(w2.days().len(), 2);
    let w2_lower_names: Vec<&str> = w2.days()[0]
        .exercises()
        .iter()
        .map(|e| e.entry().header().unwrap().variants()[0].name())
        .collect();
    assert_eq!(
        w2_lower_names,
        vec![
            "Box Jump",
            "Back Squat",
            "Romanian Deadlift",
            "Split Squat",
            "Plank",
        ]
    );
    let w2_lower_supersets = w2.days()[0].supersets();
    assert_eq!(w2_lower_supersets.len(), 1);
    assert_eq!(w2_lower_supersets[0].name(), "Finisher");

    // Week 2 Upper: Push Press reused Overhead Press's description from Week 1
    let push_press = w2.days()[1]
        .exercises()
        .iter()
        .find(|e| e.entry().header().unwrap().variants()[0].name() == "Push Press")
        .expect("Push Press in Week 2 Upper");
    assert_eq!(
        push_press.description(),
        Some("Drive the bar straight overhead and lock out with ribs stacked.")
    );
}

#[test]
fn guide_description_inheritance_and_clearing_match_prose() {
    let markdown = guide_source();
    let blocks = extract_code_blocks(&markdown);
    let exercises = guide_exercise_list();

    let block = blocks
        .iter()
        .find(|b| b.info == "wkl" && b.source.contains("Alternate cue: pause one second"))
        .expect("missing description inheritance example in docs/guide.md");

    let parsed = parse_with_mode(&block.source, ParseMode::Strict);
    assert!(parsed.errors.is_empty());
    let program = Program::from_tree(&parsed.tree);
    let resolved = resolve(&program, &exercises);
    assert!(resolved.errors.is_empty());

    let w1_push = &resolved.weeks()[0].days()[0];
    let w1_bench = w1_push
        .exercises()
        .iter()
        .find(|e| e.entry().header().unwrap().variants()[0].name() == "Bench Press")
        .expect("missing `Bench Press` in Week 1 Push");
    assert_eq!(
        w1_bench.description(),
        Some("Keep scapulae retracted throughout the movement.")
    );

    let w2_push = &resolved.weeks()[1].days()[0];
    let by_name = |name: &str| {
        w2_push
            .exercises()
            .iter()
            .find(|e| e.entry().header().unwrap().variants()[0].name() == name)
            .unwrap_or_else(|| panic!("missing `{name}` in Week 2 Push"))
    };
    assert_eq!(
        by_name("Overhead Press").description(),
        Some("Drive elbows slightly forward on the press.")
    );
    assert_eq!(by_name("Bench Press").description(), Some(""));
    assert_eq!(
        by_name("Push Press").description(),
        Some("Drive elbows slightly forward on the press.")
    );
}
