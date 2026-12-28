use crate::evaluate::tests::{did, session, set, sets};
use crate::model::Program;
use crate::settings::tests::settings;
use crate::workout::tests::workout;
use crate::{Exercise, ExerciseList, ExerciseOrigin, WriteBack, parse, resolve, write_back};

const NAMES: [&str; 5] = [
    "Keg Lift",
    "Log Lift",
    "Sled Drag",
    "Yoke Walk",
    "Atlas Stone",
];

fn exercises() -> ExerciseList {
    let exercises = NAMES.map(|name| Exercise::new(name, ExerciseOrigin::Custom));
    ExerciseList::new(exercises).with_equipment(["sandbag"])
}

fn written(source: &str, completed: &str) -> WriteBack {
    let tree = parse(source).tree;
    let program = Program::from_tree(&tree);
    let resolved = resolve(&program, &exercises());
    let written = write_back(&tree, &resolved, &workout(completed), None);
    assert_untouched(source, &written);
    written
}

fn assert_untouched(source: &str, written: &WriteBack) {
    let text = written.text();
    let (mut before_at, mut after_at) = (0, 0);
    for edit in written.edits() {
        let (before, after) = (edit.before(), edit.after());
        assert!(before.start >= before_at && after.start >= after_at);
        assert_eq!(source[before_at..before.start], text[after_at..after.start]);
        (before_at, after_at) = (before.end, after.end);
    }
    assert_eq!(source[before_at..], text[after_at..]);
}

fn after(source: &str, completed: &str) -> Vec<String> {
    let written = written(source, completed);
    let errors: Vec<_> = written.errors.iter().map(ToString::to_string).collect();
    assert_eq!(errors, NOTHING, "{source}");
    exercise_lines(written.text())
}

fn exercise_lines(text: &str) -> Vec<String> {
    let lines = text.lines().filter(|line| !line.starts_with('#'));
    lines.map(str::to_owned).collect()
}

fn errors(source: &str, completed: &str) -> (Vec<String>, Vec<String>) {
    let written = written(source, completed);
    let errors = written.errors.iter().map(ToString::to_string).collect();
    (errors, exercise_lines(written.text()))
}

fn day(lines: &[&str]) -> String {
    format!("# Base\n## Heavy\n{}\n", lines.join("\n"))
}

fn keg_lift(reps: &[u32]) -> String {
    session(1, 1, &[did("keg lift", &sets("1", reps))])
}

const NOTHING: [&str; 0] = [];

#[test]
fn a_raise_replaces_the_weight_in_place() {
    let source = day(&["Keg Lift / 3x5 100lb / progress: lp(5lb)"]);
    assert_eq!(
        after(&source, &keg_lift(&[5, 5, 5])),
        ["Keg Lift / 3x5 105lb / progress: lp(5lb)"]
    );
}

fn with_weights(variation: &str, done: &[(u32, &str)]) -> String {
    let done = done.iter().zip(1..);
    let done = done.map(|((reps, weight), number)| set(variation, number, *reps, weight, ""));
    done.collect::<Vec<_>>().join(",")
}

fn keg_lift_at(done: &[(u32, &str)]) -> String {
    session(1, 1, &[did("keg lift", &with_weights("1", done))])
}

#[test]
fn a_section_wide_weight_changes_in_place_while_every_set_shares_it() {
    for (written, raised) in [
        ("3x5 / 100lb", "3x5 / 105lb"),
        ("3x5 / 100lb, 60s", "3x5 / 105lb, 60s"),
        ("3x5, 100lb", "3x5, 105lb"),
    ] {
        let source = day(&[&format!("Keg Lift / {written} / progress: lp(5lb)")]);
        let expected = format!("Keg Lift / {raised} / progress: lp(5lb)");
        assert_eq!(after(&source, &keg_lift(&[5, 5, 5])), [expected]);
    }
}

#[test]
fn a_set_with_no_weight_gains_one() {
    let source = day(&["Keg Lift / 2x5 100lb, 1x5 60s / progress: lp(5lb)"]);
    assert_eq!(
        after(&source, &keg_lift(&[5, 5, 5])),
        ["Keg Lift / 2x5 105lb, 1x5 60s 5lb / progress: lp(5lb)"]
    );
}

#[test]
fn sets_that_come_to_differ_split_their_group() {
    let heavier = keg_lift_at(&[(5, "110lb"), (5, ""), (5, "")]);
    for (written, raised) in [
        ("3x5 / 100lb", "1x5 115lb, 2x5 105lb"),
        ("3x5 / 100lb+, 60s", "1x5 115lb+ 60s, 2x5 105lb+ 60s / 60s"),
        (
            "3x5 / 2x3 @8 / 100lb",
            "1x5 115lb, 2x5 105lb / 1x3 115lb @8, 1x3 105lb @8",
        ),
        ("3x5, 100lb 60s", "1x5 115lb 60s, 2x5 105lb 60s, 60s"),
        (
            "3x5 100lb 90s|60s (top) auto @8+",
            "1x5 115lb @8+ 90s|60s auto (top), 2x5 105lb @8+ 90s|60s auto (top)",
        ),
        ("3x5 ?+ 20s+|?", "1x5 115lb+ 20s+|?, 2x5 5lb+ 20s+|?"),
        ("3x3-5+ 100lb", "1x3-5+ 115lb, 2x3-5+ 105lb"),
        ("!3x5, 100lb", "!1x5 115lb, 2x5 105lb"),
        (
            "3x5 / 100lb / 60s, 90lb",
            "1x5 115lb 60s, 2x5 105lb 60s / 60s",
        ),
    ] {
        let source = day(&[&format!("Keg Lift / {written} / progress: lp(5lb)")]);
        let expected = format!("Keg Lift / {raised} / progress: lp(5lb)");
        assert_eq!(after(&source, &heavier), [expected], "{written}");
    }
}

#[test]
fn dp_writes_the_reps_in_place_or_splits_the_group() {
    for (written, done, expected) in [
        ("3x8 60kg", [8, 8, 8], "3x9 60kg"),
        ("3x8 / 60kg", [8, 8, 8], "3x9 / 60kg"),
        ("3x8 60kg", [8, 9, 10], "1x9 60kg, 2x10 60kg"),
        ("3x8-12 60kg", [10, 10, 10], "3x11-12 60kg"),
        ("3x8-12 60kg", [12, 12, 12], "3x8-12 62.5kg"),
        (
            "2x8, 1x8-12+ 60kg",
            [4, 8, 9],
            "1x5-8, 1x8-8, 1x10-12+ 60kg",
        ),
        ("3x10+ 60kg", [10, 11, 12], "3x8+ 62.5kg"),
        ("2x8, 1x8+ 60kg", [8, 8, 9], "2x9, 1x10+ 60kg"),
    ] {
        let source = day(&[&format!(
            "Keg Lift / {written} / progress: dp(2.5kg, 8, 10)"
        )]);
        let expected = format!("Keg Lift / {expected} / progress: dp(2.5kg, 8, 10)");
        assert_eq!(after(&source, &keg_lift(&done)), [expected], "{written}");
    }
}

#[test]
fn a_group_with_a_second_count_and_reps_is_reprinted_when_its_reps_change() {
    let source = day(&["Keg Lift / 2x5 1x3 60kg / progress: dp(2.5kg, 3, 60)"]);
    assert_eq!(
        after(&source, &keg_lift(&[51, 51])),
        ["Keg Lift / 2x52 60kg / progress: dp(2.5kg, 3, 60)"]
    );
}

#[test]
fn lp_counters_are_replaced_or_appended_keeping_every_argument_as_written() {
    for (progress, done, weight, expected) in [
        ("lp(5lb, 3)", [5, 5, 5], "100lb", "lp(5lb, 3, 1)"),
        ("lp( 5lb ,3, 1 )", [5, 5, 5], "100lb", "lp( 5lb ,3, 2 )"),
        (
            "lp(5lb, 1, 0, 10lb, 2)",
            [1, 5, 5],
            "100lb",
            "lp(5lb, 1, 0, 10lb, 2, 1)",
        ),
        (
            "lp(5lb, 3, 2, 10lb, 2, 1)",
            [1, 5, 5],
            "90lb",
            "lp(5lb, 3, 0, 10lb, 2, 0)",
        ),
        (
            "lp(5lb, 3, 1, 10lb, 3, 1)",
            [5, 5, 5],
            "100lb",
            "lp(5lb, 3, 2, 10lb, 3, 1)",
        ),
    ] {
        let source = day(&[&format!(
            "Keg Lift / 3x5 100lb / progress: {progress} / warmup: none"
        )]);
        let lines = after(&source, &keg_lift(&done));
        let [line] = lines.as_slice() else {
            panic!("one line");
        };
        let expected = format!("Keg Lift / 3x5 {weight} / progress: {expected} / warmup: none");
        assert_eq!(*line, expected);
    }
}

#[test]
fn a_decrease_lowers_every_set_of_the_exercise() {
    let source = day(&[
        "Keg Lift / 3x5 100lb / 1x5 90lb, 1x3 / progress: lp(5lb, 1, 0, 10lb)",
        "Log Lift / 3x5 100lb",
    ]);
    assert_eq!(
        after(&source, &keg_lift(&[1, 5, 5])),
        [
            "Keg Lift / 3x5 90lb / 1x5 80lb, 1x3 -10lb / progress: lp(5lb, 1, 0, 10lb)",
            "Log Lift / 3x5 100lb",
        ]
    );
}

#[test]
fn sum_gives_each_set_the_weight_used_plus_the_increase() {
    let source = day(&["Keg Lift / 2x10 50lb, 1x10 / progress: sum(20, 10lb)"]);
    let done = keg_lift_at(&[(12, "60lb"), (9, "")]);
    assert_eq!(
        after(&source, &done),
        ["Keg Lift / 1x10 70lb, 1x10 60lb, 1x10 10lb / progress: sum(20, 10lb)"]
    );
    let one_group = day(&["Keg Lift / 2x10 50lb / progress: sum(20, 10lb)"]);
    let same = keg_lift_at(&[(12, "40lb"), (9, "40lb")]);
    assert_eq!(
        after(&one_group, &same),
        ["Keg Lift / 2x10 50lb / progress: sum(20, 10lb)"]
    );
}

#[test]
fn every_line_and_set_variation_of_the_exercise_changes_up_to_the_sets_performed() {
    let source = format!(
        "{}# Next\n## Heavy\nKeg Lift / 5x3 120lb\nLog Lift / 3x5 100lb\n",
        day(&["Keg Lift / 2x3 110lb / 3x3 100lb / progress: lp(5lb)"])
    );
    let done = keg_lift_at(&[(3, "115lb"), (3, "")]);
    assert_eq!(
        after(&source, &done),
        [
            "Keg Lift / 1x3 120lb, 1x3 115lb / 1x3 110lb, 1x3 105lb, 1x3 100lb / progress: lp(5lb)",
            "Keg Lift / 1x3 130lb, 1x3 125lb, 3x3 120lb",
            "Log Lift / 3x5 100lb",
        ]
    );
}

fn log_lift(reps: &[u32]) -> String {
    session(1, 1, &[did("log lift", &sets("1", reps))])
}

#[test]
fn a_line_of_another_exercise_that_reuses_a_changed_line_keeps_its_sets() {
    let raised = "Keg Lift / 3x5 105lb / 3x3 115lb / progress: lp(5lb)";
    for (reusing, kept) in [
        (
            "Log Lift / ...Keg Lift",
            "Log Lift / ...Keg Lift / 3x5 100lb / 3x3 110lb",
        ),
        (
            "Log Lift / ...Keg Lift / 90lb",
            "Log Lift / ...Keg Lift / 90lb",
        ),
        (
            "Log Lift / ...Keg Lift / 3x8",
            "Log Lift / ...Keg Lift / 3x8",
        ),
    ] {
        let source = day(&[
            "Keg Lift / 3x5 100lb / 3x3 110lb / progress: lp(5lb)",
            reusing,
        ]);
        assert_eq!(after(&source, &keg_lift(&[5, 5, 5])), [raised, kept]);
    }
    let source = day(&[
        "Keg Lift / 3x5 / 100lb / progress: lp(5lb)",
        "Log Lift / ...Keg Lift / 3x8",
        "Sled Drag / ...Keg Lift / 60s",
    ]);
    assert_eq!(
        after(&source, &keg_lift(&[5, 5, 5])),
        [
            "Keg Lift / 3x5 / 105lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift / 3x8 100lb",
            "Sled Drag / ...Keg Lift / 100lb / 60s",
        ]
    );
}

#[test]
fn a_line_that_reuses_another_writes_what_differs_after_its_reuse() {
    let raised = keg_lift(&[5, 5, 5]);
    for (target, reusing, expected) in [
        (
            "Keg Lift / 2x5 100lb, 1x5 90lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift",
            "Log Lift / ...Keg Lift / 2x5 100lb, 1x5 90lb",
        ),
        (
            "Keg Lift / 3x5 100lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift / 60s",
            "Log Lift / ...Keg Lift / 100lb / 60s",
        ),
        (
            "Keg Lift / 3x5 100lb / 2x5 / progress: lp(5lb)",
            "Log Lift / ...Keg Lift",
            "Log Lift / ...Keg Lift / 3x5 100lb / 2x5",
        ),
        (
            "Keg Lift / 3x5 100lb / !2x5 90lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift / 80lb",
            "Log Lift / ...Keg Lift / 80lb",
        ),
        (
            "Keg Lift / 3x5 100lb / !2x5 90lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift",
            "Log Lift / ...Keg Lift / 3x5 100lb / !2x5 90lb",
        ),
        (
            "Keg Lift / 1x5, 2x5 100lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift",
            "Log Lift / ...Keg Lift / 1x5, 2x5 100lb",
        ),
    ] {
        let source = day(&[target, reusing]);
        let lines = after(&source, &raised);
        assert_eq!(lines[1], expected, "{target}");
    }
}

#[test]
fn a_line_that_reuses_its_own_exercise_follows_the_line_it_reuses() {
    let source = format!(
        "{}## Light\nKeg Lift / ...Keg Lift[1:1] / 60s\nLog Lift / ...Log Lift[1:1] / 3x6\n",
        day(&[
            "Keg Lift / 3x5 100lb / progress: lp(5lb)",
            "Log Lift / 3x8 / 80lb / progress: lp(5lb)",
        ])
    );
    let done = session(1, 2, &[did("log lift", &sets("1", &[6, 6, 6]))]);
    assert_eq!(
        after(&source, &done),
        [
            "Keg Lift / 3x5 100lb / progress: lp(5lb)",
            "Log Lift / 3x8 / 85lb / progress: lp(5lb)",
            "Keg Lift / ...Keg Lift[1:1] / 60s",
            "Log Lift / ...Log Lift[1:1] / 3x6",
        ]
    );
}

#[test]
fn an_exercise_that_copies_a_progression_gains_its_own_once_its_counters_differ() {
    let copied = [
        "Log Lift / 3x5 100lb / progress: lp(5lb, 2)",
        "Keg Lift / ...Log Lift",
    ];
    assert_eq!(
        after(&day(&copied), &keg_lift(&[5, 5, 5])),
        [
            "Log Lift / 3x5 100lb / progress: lp(5lb, 2)",
            "Keg Lift / ...Log Lift / progress: lp(5lb, 2, 1)",
        ]
    );
    assert_eq!(
        after(&day(&copied), &log_lift(&[5, 5, 5])),
        [
            "Log Lift / 3x5 100lb / progress: lp(5lb, 2, 1)",
            "Keg Lift / ...Log Lift / progress: lp(5lb, 2)",
        ]
    );
    let raised = [
        "Log Lift / 3x5 100lb / progress: lp(5lb)",
        "Keg Lift / ...Log Lift",
    ];
    assert_eq!(
        after(&day(&raised), &keg_lift(&[5, 5, 5])),
        [
            "Log Lift / 3x5 100lb / progress: lp(5lb)",
            "Keg Lift / ...Log Lift / 105lb",
        ]
    );
    let counted = [
        "base: Log Lift / used: none / 3x5 100lb / progress: lp(5lb, 2, 0, 10lb)",
        "Keg Lift / ...base: Log Lift",
    ];
    assert_eq!(
        after(&day(&counted), &keg_lift(&[5, 5, 5])),
        [
            counted[0],
            "Keg Lift / ...base: Log Lift / progress: lp(5lb, 2, 1, 10lb)",
        ]
    );
    let template = [
        "base: Log Lift / used: none / 3x5 100lb / progress: lp(5lb)",
        "Keg Lift / ...base: Log Lift",
    ];
    assert_eq!(
        after(&day(&template), &keg_lift(&[5, 5, 5])),
        [template[0], "Keg Lift / ...base: Log Lift / 105lb"]
    );
}

#[test]
fn a_copy_repeated_into_an_earlier_week_doesnt_decide_the_progression_copied() {
    let source = "# Base\n## Heavy\n# Next\n## Heavy\nKeg Lift[1-2] / 1x1\nLog Lift[1-2] / ...Keg Lift\n# Last\n## Heavy\nKeg Lift / 2x2 / progress: lp(5lb, 2)\n";
    assert_eq!(after(source, &session(3, 1, &[])), exercise_lines(source));
    let log_lift = session(2, 1, &[did("log lift", &sets("1", &[1]))]);
    assert_eq!(
        after(source, &log_lift),
        [
            "Keg Lift[1-2] / 1x1",
            "Log Lift[1-2] / ...Keg Lift / progress: lp(5lb, 2, 1)",
            "Keg Lift / 2x2 / progress: lp(5lb, 2)",
        ]
    );
    let keg_lift = session(3, 1, &[did("keg lift", &sets("1", &[2, 2]))]);
    assert_eq!(
        after(source, &keg_lift),
        [
            "Keg Lift[1-2] / 1x1",
            "Log Lift[1-2] / ...Keg Lift / progress: lp(5lb, 2)",
            "Keg Lift / 2x2 / progress: lp(5lb, 2, 1)",
        ]
    );
}

#[test]
fn dp_writes_the_bound_that_the_performed_variation_decides_on_every_line() {
    let progress = "progress: dp(5lb, 3, 6)";
    let next = "# Next\n## Heavy\nKeg Lift / 1x4, 1x3-6 50lb";
    let ranged = day(&[&format!("Keg Lift / 2x5-8 100lb / {progress}")]);
    assert_eq!(
        after(&format!("{ranged}{next}"), &keg_lift(&[5, 6])),
        [
            "Keg Lift / 1x6-8 100lb, 1x7-8 100lb / progress: dp(5lb, 3, 6)",
            "Keg Lift / 1x6-4, 1x7-6 50lb",
        ]
    );
    let plain = day(&[&format!("Keg Lift / 2x5 100lb / {progress}")]);
    assert_eq!(
        after(&format!("{plain}{next}"), &keg_lift(&[6, 6])),
        [
            "Keg Lift / 2x3 105lb / progress: dp(5lb, 3, 6)",
            "Keg Lift / 1x3 5lb, 1x3-3 55lb",
        ]
    );
}

#[test]
fn an_entered_weight_replaces_the_weight_of_its_set_on_every_line_before_the_change() {
    let next = "# Next\n## Heavy\nKeg Lift / 2x5 70% / 2x5 80lb+ / 2x5 100lb";
    let entered = keg_lift_at(&[(5, "100lb"), (5, "")]);
    let with_progress = |progress: &str| {
        let line = format!("Keg Lift / 2x5 / progress: {progress}");
        format!("{}{next}", day(&[&line]))
    };
    assert_eq!(
        after(&with_progress("sum(90, 5lb)"), &entered),
        [
            "Keg Lift / 1x5 100lb, 1x5 / progress: sum(90, 5lb)",
            "Keg Lift / 1x5 100lb, 1x5 70% / 1x5 100lb+, 1x5 80lb+ / 2x5 100lb",
        ]
    );
    let one_variation = "# Next\n## Heavy\nKeg Lift / 1x5 70%, 1x5 80lb+";
    let source = format!(
        "{}{one_variation}",
        day(&["Keg Lift / 2x5 / progress: lp(5lb)"])
    );
    assert_eq!(
        after(&source, &entered),
        [
            "Keg Lift / 1x5 105lb, 1x5 5lb / progress: lp(5lb)",
            "Keg Lift / 1x5 105lb, 1x5 85lb+",
        ]
    );
}

const REPEATED: &str = "# Base\n## Heavy\nKeg Lift / 3x5 100lb / progress: lp(5lb)\nLog Lift [1-2] / ...Keg Lift\n# Next\n## Heavy\nKeg Lift / 3x5 120lb\n";

#[test]
fn a_repeated_line_that_needs_other_text_in_other_weeks_becomes_a_line_in_each() {
    assert_eq!(
        after(REPEATED, &keg_lift(&[5, 5, 5])),
        [
            "Keg Lift / 3x5 105lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift / 100lb",
            "Keg Lift / 3x5 125lb",
            "Log Lift / ...Keg Lift / 120lb",
        ]
    );
    let expected = [
        "Keg Lift / 3x5 100lb / progress: lp(5lb)",
        "Log Lift / ...Keg Lift / 105lb",
        "Keg Lift / 3x5 120lb",
        "Log Lift / ...Keg Lift / 125lb",
    ];
    assert_eq!(after(REPEATED, &log_lift(&[5, 5, 5])), expected);
    let in_week_2 = session(2, 1, &[did("log lift", &sets("1", &[5, 5, 5]))]);
    assert_eq!(after(REPEATED, &in_week_2), expected);
}

fn weeks(weeks: &[&[&str]]) -> String {
    let weeks = weeks.iter().zip(1..);
    let weeks = weeks.map(|(lines, week)| format!("# {week}\n## Heavy\n{}\n", lines.join("\n")));
    weeks.collect()
}

const LIGHTER: &str = "Keg Lift / 3x5 100lb";
const HEAVIER: &str = "Keg Lift / 3x5 120lb";

#[test]
fn a_repeated_line_stays_one_while_one_text_suits_every_week() {
    let done = log_lift(&[5, 5, 5]);
    for (line, other_week, expected) in [
        (
            "Log Lift[1-2] / ...Keg Lift / progress: lp(5lb, 2)",
            HEAVIER,
            "Log Lift[1-2] / ...Keg Lift / progress: lp(5lb, 2, 1)",
        ),
        (
            "Log Lift[1-2] / ...Keg Lift / progress: lp(5lb)",
            LIGHTER,
            "Log Lift[1-2] / ...Keg Lift / 105lb / progress: lp(5lb)",
        ),
        (
            "Log Lift[1-2] / ...Keg Lift / progress: sum(15, 5lb)",
            HEAVIER,
            "Log Lift[1-2] / ...Keg Lift / 105lb / progress: sum(15, 5lb)",
        ),
    ] {
        let source = weeks(&[&[LIGHTER, line], &[other_week]]);
        assert_eq!(after(&source, &done), [LIGHTER, expected, other_week]);
    }
}

#[test]
fn a_line_written_out_keeps_everything_but_its_weeks_and_shared_scripts() {
    for (line, first, second) in [
        (
            "Log Lift [2, 1-2] / ...Keg Lift / 60s / progress: lp(5lb) / warmup: 1x5 / superset: a",
            "Log Lift [2] / ...Keg Lift / 105lb / 60s / progress: lp(5lb) / warmup: 1x5 / superset: a",
            "Log Lift [2] / ...Keg Lift / 125lb / 60s / warmup: 1x5 / superset: a",
        ),
        (
            "Log Lift [1-2] / progress: lp(5lb) / update: custom() {~ reps = 3 ~} \\\n / ...Keg Lift",
            "Log Lift / progress: lp(5lb) / update: custom() {~ reps = 3 ~} \\\n / ...Keg Lift / 105lb",
            "Log Lift / ...Keg Lift / 125lb",
        ),
    ] {
        let source = weeks(&[&[LIGHTER, line], &[HEAVIER, "Sled Drag / 1x1"]]);
        let expected = weeks(&[&[LIGHTER, first], &[HEAVIER, second, "Sled Drag / 1x1"]]);
        let written = written(&source, &log_lift(&[5, 5, 5]));
        assert_eq!(written.errors, [], "{line}");
        assert_eq!(written.text(), expected);
    }
    let bystander = "Log Lift[1-2] / ...Keg Lift / progress: none";
    let source = weeks(&[
        &["Keg Lift / 3x5 100lb / progress: lp(5lb)", bystander],
        &[HEAVIER],
    ]);
    assert_eq!(
        after(&source, &keg_lift(&[5, 5, 5])),
        [
            "Keg Lift / 3x5 105lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift / 100lb / progress: none",
            "Keg Lift / 3x5 125lb",
            "Log Lift / ...Keg Lift / 120lb / progress: none",
        ]
    );
}

#[test]
fn a_line_written_out_takes_its_descriptions_and_the_line_break_there() {
    let line = "Log Lift[1-2] / ...Keg Lift / progress: lp(5lb)";
    let described = format!(
        "# 1\n## Heavy\n{LIGHTER}\n\n// Slow\n/// Mine\n\n// Tall\n{line}\n# 2\r\n## Heavy\r\n{HEAVIER}\r\n\r\n// Far\r\nSled Drag / 1x1"
    );
    let written_text = written(&described, &log_lift(&[5, 5, 5]));
    assert_eq!(written_text.errors, []);
    assert_eq!(
        written_text.text(),
        format!(
            "# 1\n## Heavy\n{LIGHTER}\n\n// Slow\n/// Mine\n\n// Tall\nLog Lift / ...Keg Lift / 105lb / progress: lp(5lb)\n# 2\r\n## Heavy\r\n{HEAVIER}\r\n// Slow\r\n\r\n// Tall\r\nLog Lift / ...Keg Lift / 125lb\r\n\r\n// Far\r\nSled Drag / 1x1"
        )
    );
    let source = format!("# 1\n## Heavy\n{LIGHTER}\n{line}\n# 2\n## Heavy\n{HEAVIER}");
    let at_the_end = written(&source, &log_lift(&[5, 5, 5]));
    let expected = format!("{HEAVIER}\nLog Lift / ...Keg Lift / 125lb");
    assert!(at_the_end.text().ends_with(&expected));
}

#[test]
fn a_line_written_out_keeps_its_place_and_writes_out_the_repeated_lines_it_would_pass() {
    let repeated = "Log Lift[1-3] / ...Keg Lift / progress: lp(5lb)";
    let at_the_start = weeks(&[
        &[repeated, LIGHTER, "Sled Drag[1-3] / 1x1"],
        &["Yoke Walk / 1x2", HEAVIER],
        &[HEAVIER],
    ]);
    let done = log_lift(&[5, 5, 5]);
    assert_eq!(
        after(&at_the_start, &done),
        [
            "Log Lift / ...Keg Lift / 105lb / progress: lp(5lb)",
            LIGHTER,
            "Sled Drag / 1x1",
            "Log Lift / ...Keg Lift / 125lb",
            "Yoke Walk / 1x2",
            HEAVIER,
            "Sled Drag / 1x1",
            "Log Lift / ...Keg Lift / 125lb",
            HEAVIER,
            "Sled Drag / 1x1",
        ]
    );
    let at_the_end = weeks(&[
        &[
            LIGHTER,
            "Yoke Walk / 1x2",
            "Sled Drag[1-2] / 1x1",
            "Atlas Stone / 1x3",
            repeated,
        ],
        &[HEAVIER],
        &["base: Keg Lift / used: none / 1x1", HEAVIER],
    ]);
    assert_eq!(
        after(&at_the_end, &done),
        [
            LIGHTER,
            "Yoke Walk / 1x2",
            "Sled Drag / 1x1",
            "Atlas Stone / 1x3",
            "Log Lift / ...Keg Lift / 105lb / progress: lp(5lb)",
            HEAVIER,
            "Sled Drag / 1x1",
            "Log Lift / ...Keg Lift / 125lb",
            "base: Keg Lift / used: none / 1x1",
            HEAVIER,
            "Log Lift / ...Keg Lift / 125lb",
        ]
    );
}

#[test]
fn a_line_written_out_in_an_earlier_week_shares_its_exercises_progression() {
    let source = weeks(&[
        &[LIGHTER],
        &[HEAVIER, "Log Lift[1-2] / ...Keg Lift"],
        &["Log Lift / 1x2 90lb / progress: lp(5lb)"],
    ]);
    let done = session(2, 1, &[did("log lift", &sets("1", &[5, 5, 5]))]);
    assert_eq!(
        after(&source, &done),
        [
            LIGHTER,
            "Log Lift / ...Keg Lift / 105lb",
            HEAVIER,
            "Log Lift / ...Keg Lift / 125lb",
            "Log Lift / 1x2 95lb / progress: lp(5lb)",
        ]
    );
}

#[test]
fn a_line_that_would_leave_its_days_once_written_out_is_an_error() {
    let source = weeks(&[
        &[LIGHTER],
        &[HEAVIER],
        &[LIGHTER, "Log Lift[1-3] / ...Keg Lift / progress: lp(5lb)"],
        &["Log Lift / 1x2 / used: none"],
    ]);
    let (errors, lines) = errors(&source, &log_lift(&[5, 5, 5]));
    assert_eq!(
        errors,
        ["exercises[0]: expected a repeated line that can be written out in each of its weeks"]
    );
    assert_eq!(lines, exercise_lines(&source));
}

#[test]
fn a_change_that_leaves_a_backslash_to_end_the_header_is_an_error() {
    let heavier = with_weights("1", &[(5, "110lb"), (5, ""), (5, "")]);
    let log = "/ 100lb \\\n / ...Keg Lift / progress: lp(5lb)";
    for source in [
        weeks(&[&[LIGHTER, &format!("Log Lift {log}")]]),
        weeks(&[
            &[LIGHTER, &format!("Log Lift[1-2] {log}")],
            &["Keg Lift / 3x4 120lb"],
        ]),
    ] {
        let done = session(1, 1, &[did("log lift", &heavier)]);
        let (errors, lines) = errors(&source, &done);
        assert_eq!(
            errors,
            [
                "exercises[0]: expected a change that the text can say without changing another line's meaning"
            ]
        );
        assert_eq!(lines, exercise_lines(&source));
    }
}

#[test]
fn an_exercise_that_changes_nothing_isnt_blamed_for_the_line_it_reuses() {
    let raised = "Keg Lift / 3x5 100lb / progress: lp(5lb)";
    let source = weeks(&[
        &[raised],
        &[HEAVIER],
        &[LIGHTER, "Log Lift[1-3] / ...Keg Lift / progress: lp(5lb)"],
        &["Log Lift / 1x2 / used: none"],
    ]);
    let both = [
        did("log lift", &sets("1", &[5, 5, 1])),
        did("keg lift", &sets("1", &[5, 5, 5])),
    ];
    let (errors, lines) = errors(&source, &session(1, 1, &both));
    assert_eq!(
        errors,
        ["exercises[1]: expected a repeated line that can be written out in each of its weeks"]
    );
    assert_eq!(lines, exercise_lines(&source));
}

#[test]
fn a_program_with_errors_isnt_written_back() {
    for source in [
        day(&[
            "Keg Lift / 3x5 100lb / progress: lp(5lb)",
            "Farmer Walk / 3x5",
        ]),
        day(&["Keg Lift / 3x5 100lb / progress: lp(5lb) / 3x"]),
        "Keg Lift / 3x5 100lb / progress: lp(5lb)\n# Base\n## Heavy\n".to_owned(),
    ] {
        let (errors, lines) = errors(&source, &keg_lift(&[5, 5, 5]));
        assert_eq!(errors, ["expected a program with no errors"], "{source}");
        assert_eq!(lines, exercise_lines(&source));
    }
}

#[test]
fn errors_come_in_the_order_of_the_workout_and_leave_the_other_exercises_written() {
    let source = day(&[
        "Keg Lift / 3x5 100lb / progress: lp(5lb)",
        "Log Lift / 3x5 50% / progress: lp(5lb)",
        "Sled Drag / 3x5 100lb / progress: lp(5lb)",
    ]);
    let done = session(
        1,
        1,
        &[
            did("yoke walk", &sets("1", &[5])),
            did("log lift", &sets("1", &[5, 5, 5])),
            did("keg lift", &sets("1", &[5, 5, 5])),
            did("sled drag", &sets("4", &[5])),
        ],
    );
    let (errors, lines) = errors(&source, &done);
    assert_eq!(
        errors,
        [
            "exercises[0].exercise: expected an exercise that the day has",
            "exercises[1]: expected a weight, not a percentage, on a set whose weight changes",
            "exercises[3].sets[0].variation: expected a set variation that the exercise has",
        ]
    );
    assert_eq!(
        lines,
        [
            "Keg Lift / 3x5 105lb / progress: lp(5lb)",
            "Log Lift / 3x5 50% / progress: lp(5lb)",
            "Sled Drag / 3x5 100lb / progress: lp(5lb)",
        ]
    );
}

#[test]
fn a_set_elsewhere_that_cant_take_the_change_leaves_the_exercise_out() {
    let huge = "9".repeat(38);
    let past_digits = "9".repeat(40);
    for (other, expected) in [
        (
            "3x5 50%",
            "a weight, not a percentage, on a set whose weight changes",
        ),
        (
            "3x5 45kg",
            "an increase or decrease in the unit of the weights it changes",
        ),
        (
            &*format!("3x5 {past_digits}lb"),
            "weights small enough to compute",
        ),
        (&*format!("3x5 {huge}lb"), "weights small enough to compute"),
    ] {
        let source = format!(
            "{}# Next\n## Heavy\nKeg Lift / {other}\n",
            day(&["Keg Lift / 3x5 0lb / progress: lp(1lb)"])
        );
        let done = keg_lift_at(&[(5, &format!("{huge}lb")), (5, ""), (5, "")]);
        let (errors, lines) = errors(&source, &done);
        assert_eq!(
            errors,
            [format!("exercises[0]: expected {expected}")],
            "{other}"
        );
        assert_eq!(lines, exercise_lines(&source));
    }
    let source = format!(
        "{}# Next\n## Heavy\nKeg Lift / 2x10 50%\n",
        day(&["Keg Lift / 2x10 50lb / progress: sum(20, 10lb)"])
    );
    let (errors, _) = errors(&source, &keg_lift(&[10, 10]));
    assert_eq!(
        errors,
        ["exercises[0]: expected a weight, not a percentage, on a set whose weight changes"]
    );
}

#[test]
fn each_edit_names_the_bytes_it_replaces_in_both_texts() {
    let source = "# Base\r\n## Heavy\r\nLog Lift / 3x5 \\\r\n  / 80lb\r\nKeg Lift / 3x5 100lb / progress: lp(5lb, 2)";
    let written = written(source, &keg_lift(&[5, 5, 5]));
    assert_eq!(written.errors, []);
    assert_eq!(
        written.text(),
        "# Base\r\n## Heavy\r\nLog Lift / 3x5 \\\r\n  / 80lb\r\nKeg Lift / 3x5 100lb / progress: lp(5lb, 2, 1)"
    );
    let edits: Vec<_> = (written.edits().iter())
        .map(|edit| (edit.before(), edit.after()))
        .collect();
    let end = source.len() - 1;
    assert_eq!(edits, [(end..end, end..end + 3)]);
}

#[test]
fn a_change_reaches_only_as_many_sets_elsewhere_as_were_performed() {
    for (progress, done) in [("dp(2.5kg, 8, 10)", [8, 8]), ("sum(16, 2.5kg)", [8, 8])] {
        let source = format!(
            "{}## Light\nKeg Lift / 3x8 60kg\n",
            day(&[&format!("Keg Lift / 2x8 60kg / progress: {progress}")])
        );
        let lines = after(
            &source,
            &keg_lift_at(&[(done[0], "60kg"), (done[1], "60kg")]),
        );
        let expected = if progress.starts_with("dp") {
            ["2x9 60kg", "2x9 60kg, 1x8 60kg"]
        } else {
            ["2x8 62.5kg", "2x8 62.5kg, 1x8 60kg"]
        };
        assert_eq!(
            lines,
            [
                format!("Keg Lift / {} / progress: {progress}", expected[0]),
                format!("Keg Lift / {}", expected[1]),
            ]
        );
    }
}

#[test]
fn a_reusing_line_whose_own_exercise_changes_changes_its_own_weight() {
    let source = day(&[
        "Keg Lift / 3x5 100lb / progress: lp(5lb)",
        "Log Lift / ...Keg Lift / 90lb",
    ]);
    assert_eq!(
        after(&source, &log_lift(&[5, 5, 5])),
        [
            "Keg Lift / 3x5 100lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift / 95lb",
        ]
    );
}

#[test]
fn a_set_past_those_performed_keeps_what_it_has() {
    let source = format!(
        "{}## Light\nKeg Lift / 3x5 ?+\n",
        day(&["Keg Lift / 2x5 / progress: lp(5lb)"])
    );
    assert_eq!(
        after(&source, &keg_lift(&[5, 5])),
        [
            "Keg Lift / 2x5 5lb / progress: lp(5lb)",
            "Keg Lift / 2x5 5lb+, 1x5 ?+",
        ]
    );
}

#[test]
fn an_increase_of_0_writes_the_weight_used_and_gives_a_set_with_none_a_weight_of_0() {
    let heavier = [
        set("1", 1, 5, "110lb", ""),
        set("1", 2, 5, "", ""),
        set("1", 3, 5, "", ""),
    ];
    let heavier = session(1, 1, &[did("keg lift", &heavier.join(","))]);
    let source = day(&["Keg Lift / 3x5 100lb / progress: lp(0lb)"]);
    assert_eq!(
        after(&source, &heavier),
        ["Keg Lift / 1x5 110lb, 2x5 100lb / progress: lp(0lb)"]
    );
    assert_eq!(
        after(&source, &keg_lift(&[5, 5, 5])),
        exercise_lines(&source)
    );
    let unweighted = day(&["Keg Lift / 3x5 / progress: lp(0lb)"]);
    assert_eq!(
        after(&unweighted, &keg_lift(&[5, 5, 5])),
        ["Keg Lift / 3x5 0lb / progress: lp(0lb)"]
    );
}

#[test]
fn set_groups_are_edited_only_while_the_text_edited_so_far_still_parses() {
    use super::patch::{apply, own_lists};
    use crate::exercise::{LineEnd, parse as parse_line};
    let text = "Keg Lift / 3x5 / 100lb";
    let (line, errors) = parse_line(text, LineEnd::Break);
    assert_eq!(errors, []);
    let target = super::own_meaning("Keg Lift / 3x6 / 105lb").expect("the line parses");
    let edits = own_lists(text, &line, &target, &super::own_meaning);
    assert_eq!(apply(text, &edits), "Keg Lift / 3x6 / 105lb");
    let weight_only = own_lists(text, &line, &target, &|_| None);
    assert_eq!(apply(text, &weight_only), "Keg Lift / 3x5 / 105lb");
}

#[test]
fn a_workout_on_a_week_or_day_the_program_doesnt_have_changes_nothing() {
    let source = day(&["Keg Lift / 3x5 100lb / progress: lp(5lb)"]);
    let done = &[did("keg lift", &sets("1", &[5, 5, 5]))];
    let cases = [
        (
            session(2, 1, done),
            "week: expected a week that the program has",
        ),
        (session(1, 2, done), "day: expected a day that the week has"),
    ];
    for (completed, expected) in cases {
        let (errors, lines) = errors(&source, &completed);
        assert_eq!(errors, [expected]);
        assert_eq!(lines, exercise_lines(&source));
    }
}

#[test]
fn edits_that_meet_at_one_place_are_made_in_the_order_of_the_text() {
    let reused = "Keg Lift / 2x5 / 3x5 / progress: lp(5lb)";
    let reusing = day(&[reused, "Log Lift / ...Keg Lift/80lb"]);
    assert_eq!(
        after(&reusing, &log_lift(&[5, 5])),
        [
            reused,
            "Log Lift / ...Keg Lift / 2x5 85lb / 2x5 85lb, 1x5 80lb"
        ]
    );
    let own = day(&["Keg Lift / 2x5/100lb / 3x5 / progress: lp(5lb)"]);
    assert_eq!(
        after(&own, &keg_lift(&[5, 5])),
        ["Keg Lift / 2x5 105lb / 2x5 105lb, 1x5 100lb / progress: lp(5lb)"]
    );
    let counted = "Keg Lift / 2x5 / 3x5 / progress: lp(5lb, 2, 1)";
    for end in [" ", " \\"] {
        let source = day(&[counted, &format!("Log Lift / ...Keg Lift / 80lb{end}")]);
        let raised = "Log Lift / ...Keg Lift / 2x5 85lb / 2x5 85lb, 1x5 80lb";
        assert_eq!(
            after(&source, &log_lift(&[5, 5])),
            [
                counted.to_owned(),
                format!("{raised} / progress: lp(5lb, 2, 0){end}")
            ],
            "{end:?}"
        );
    }
}

#[test]
fn an_edit_inside_what_another_replaced_applies_right_after_it() {
    use super::patch::splice;
    let edits = vec![(1..4, "X"), (2..2, "Y"), (3..5, "Z"), (1..1, "W")];
    let (text, made) = splice("abcdef", edits);
    assert_eq!(text, "aWXYZf");
    assert_eq!(
        made,
        [(1..1, 1..2), (1..4, 2..3), (4..4, 3..4), (4..5, 4..5)]
    );
}

const TWO_DAYS: [&str; 6] = [
    "# Base\n## Heavy",
    "Keg Lift / 3x5 100lb",
    "Log Lift / ...Keg Lift",
    "## Light",
    "Sled Drag / 3x5 100lb / progress: lp(5lb, 2)",
    "Log Lift / ...Sled Drag",
];

fn two_days(first: &str) -> String {
    let mut lines = TWO_DAYS;
    lines[1] = first;
    format!("{}\n", lines.join("\n"))
}

fn changed(source: &str, completed: &str) -> Vec<(usize, String)> {
    let source_lines = source.lines();
    let written_text = written(source, completed);
    assert_eq!(written_text.errors, [], "{source}");
    let lines = source_lines.zip(written_text.text().lines()).enumerate();
    let changed = lines.filter(|(_, (before, after))| before != after);
    changed
        .map(|(index, (_, after))| (index, after.to_owned()))
        .collect()
}

#[test]
fn a_progression_is_copied_from_the_reuse_that_supplies_it() {
    let sled_drag = session(1, 2, &[did("sled drag", &sets("1", &[5, 5, 5]))]);
    let counted = "Sled Drag / 3x5 100lb / progress: lp(5lb, 2, 1)";
    for first in [TWO_DAYS[1], "Keg Lift / used: none / 3x5 100lb"] {
        let source = two_days(first);
        assert_eq!(changed(&source, &session(1, 1, &[])), [], "{first}");
        assert_eq!(changed(&source, &session(1, 2, &[])), [], "{first}");
        assert_eq!(
            changed(&source, &sled_drag),
            [
                (5, counted.to_owned()),
                (
                    6,
                    "Log Lift / ...Sled Drag / progress: lp(5lb, 2)".to_owned()
                )
            ],
            "{first}"
        );
        assert_eq!(changed(&source, &log_lift(&[5, 5, 5])), [], "{first}");
        let on_the_line_that_copies = session(1, 2, &[did("log lift", &sets("1", &[5, 5, 5]))]);
        assert_eq!(
            changed(&source, &on_the_line_that_copies),
            [(
                6,
                "Log Lift / ...Sled Drag / progress: lp(5lb, 2, 1)".to_owned()
            )],
            "{first}"
        );
    }
}

#[test]
fn a_reusing_line_keeps_whether_its_weight_is_asked_for() {
    let raised = "Keg Lift / 3x5 105lb+ / progress: lp(5lb)";
    let plain = day(&[
        "Keg Lift / 3x5 100lb+ / progress: lp(5lb)",
        "Log Lift / ...Keg Lift",
    ]);
    assert_eq!(
        after(&plain, &keg_lift(&[5, 5, 5])),
        [raised, "Log Lift / ...Keg Lift / 100lb+"]
    );
    let timed = day(&[
        "Keg Lift / 3x5 100lb+ / progress: lp(5lb)",
        "Log Lift / 60s / ...Keg Lift",
    ]);
    assert_eq!(
        after(&timed, &keg_lift(&[5, 5, 5])),
        [raised, "Log Lift / 60s / ...Keg Lift / 3x5 100lb+ 60s"]
    );
    let partly_asked = day(&[
        "Keg Lift / 1x5 100lb+, 2x5 100lb / progress: lp(5lb)",
        "Log Lift / ...Keg Lift",
    ]);
    assert_eq!(
        after(&partly_asked, &keg_lift(&[5, 5, 5])),
        [
            "Keg Lift / 1x5 105lb+, 2x5 105lb / progress: lp(5lb)",
            "Log Lift / ...Keg Lift / 1x5 100lb+, 2x5 100lb"
        ]
    );
}

#[test]
fn a_set_variation_with_no_sets_keeps_its_place_when_its_line_is_reprinted() {
    let reusing = day(&[
        "Keg Lift / 2x5 100lb / 0x5 / progress: dp(5lb, 5, 10)",
        "Log Lift / ...Keg Lift",
    ]);
    assert_eq!(
        after(&reusing, &keg_lift(&[5, 5])),
        [
            "Keg Lift / 2x6 100lb / 0x5 / progress: dp(5lb, 5, 10)",
            "Log Lift / ...Keg Lift / 2x5 100lb / 0x1"
        ]
    );
    let own = day(&["Keg Lift / 3x5 / 0x5, 100lb / progress: lp(5lb)"]);
    let done = with_weights("1", &[(5, "110lb"), (5, ""), (5, "")]);
    assert_eq!(
        after(&own, &session(1, 1, &[did("keg lift", &done)])),
        ["Keg Lift / 1x5 115lb, 2x5 105lb / 0x1 / progress: lp(5lb)"]
    );
}

#[test]
fn a_plan_that_breaks_a_line_no_outcome_answers_for_fails_every_outcome() {
    use super::patch::LineEdit;
    use super::{Failures, Plan, Slot, Text, instances};
    use crate::evaluate::evaluate;
    let source = day(&[
        "Keg Lift / 3x5 100lb / progress: lp(5lb)",
        "Log Lift / 3x5 80lb",
    ]);
    let tree = parse(&source).tree;
    let program = Program::from_tree(&tree);
    let resolved = resolve(&program, &exercises());
    let completed = workout(&keg_lift(&[5, 5, 5]));
    let evaluation = evaluate(&resolved, &completed, None).expect("the program has the day");
    let text = Text::new(&tree);
    let instances = instances(&text, &resolved);
    let failed_at = |range: std::ops::Range<usize>, rogue: &str| {
        let plan = Plan::new(&text, &instances, &evaluation.outcomes);
        let mut plan = plan.ok().expect("the change is in scope");
        plan.own_lists();
        assert!(plan.check().is_ok());
        let edit = LineEdit {
            range,
            text: rogue.to_owned(),
        };
        plan.edits.push((3, edit));
        let Err(Failures(failed)) = plan.check() else {
            panic!("{rogue} keeps the plan");
        };
        failed.into_keys().collect::<Vec<_>>()
    };
    let failed = |rogue: &str| failed_at(11..14, rogue);
    assert_eq!(failed("4x5"), [Slot(0)], "another meaning");
    assert_eq!(failed("3x5 / progress: lp("), [Slot(0)], "an error");
    assert_eq!(failed_at(4..8, "Tilt"), [Slot(0)], "another header");
}

#[test]
fn a_removed_override_section_leaves_a_header_that_ends_in_a_backslash_whole() {
    let keg = Exercise::new("Keg Lift\\", ExerciseOrigin::Custom);
    let list = ExerciseList::new([keg]);
    let done = with_weights("1", &[(5, "110lb"), (5, "100lb"), (5, "100lb")]);
    let completed = workout(&session(1, 1, &[did("keg lift\\\\", &done)]));
    for (line, expected) in [
        (
            "Keg Lift\\ / 100lb / 3x5 / progress: lp(5lb)",
            "Keg Lift\\ / 1x5 115lb, 2x5 105lb / progress: lp(5lb)",
        ),
        (
            "Keg Lift\\  / 100lb / 3x5 / progress: lp(5lb)",
            "Keg Lift\\ / 1x5 115lb, 2x5 105lb / progress: lp(5lb)",
        ),
        (
            "Keg Lift\\ / 3x5 \\\n / 100lb / progress: lp(5lb)",
            "Keg Lift\\ / 1x5 115lb, 2x5 105lb / progress: lp(5lb)",
        ),
    ] {
        let source = day(&[line]);
        let tree = parse(&source).tree;
        let program = Program::from_tree(&tree);
        let resolved = resolve(&program, &list);
        let written = write_back(&tree, &resolved, &completed, None);
        assert_untouched(&source, &written);
        assert_eq!(written.errors, [], "{line}");
        assert_eq!(exercise_lines(written.text()), [expected], "{line}");
    }
}

#[test]
fn write_back_preserves_front_matter_in_extended_mode() {
    let source =
        "---\ntitle: Block A\n---\n# Base\n## Mon\nPlank / 3x30 10lb / progress: lp(5lb)\n";
    let expected =
        "---\ntitle: Block A\n---\n# Base\n## Mon\nPlank / 3x30 15lb / progress: lp(5lb)\n";
    let parsed = crate::parse_with_mode(source, crate::ParseMode::Extended);
    assert_eq!(parsed.errors, []);
    let program = Program::from_tree(&parsed.tree);
    let list = ExerciseList::new([Exercise::new("Plank", ExerciseOrigin::Custom)]);
    let resolved = resolve(&program, &list);
    let done = with_weights("1", &[(30, "10lb"), (30, "10lb"), (30, "10lb")]);
    let completed = workout(&session(1, 1, &[did("plank", &done)]));
    let written = write_back(&parsed.tree, &resolved, &completed, None);
    assert_eq!(written.errors, []);
    assert_eq!(written.text(), expected);
    assert_untouched(source, &written);
}

const IN_POUNDS: &str = r#"{"unit":"lb","exercises":[{"name":"keg lift","equipment":null,"oneRepMax":{"amount":"300","unit":"lb"},"rounding":"10"}]}"#;
const NOT_LISTED: &str = r#"{"unit":"lb","exercises":[]}"#;
const LISTED_WITH_NULLS: &str = r#"{"unit":"lb","exercises":[{"name":"keg lift","equipment":null,"oneRepMax":null,"rounding":null}]}"#;

fn settled(source: &str, completed: &str, given: &str) -> (Vec<String>, Vec<String>) {
    let tree = parse(source).tree;
    let program = Program::from_tree(&tree);
    let resolved = resolve(&program, &exercises());
    let given = settings(given);
    let written = write_back(&tree, &resolved, &workout(completed), Some(&given));
    assert_untouched(source, &written);
    let errors = written.errors.iter().map(ToString::to_string).collect();
    (errors, exercise_lines(written.text()))
}

fn settled_line(line: &str, done: &[(u32, &str)]) -> String {
    let (errors, lines) = settled(&day(&[line]), &keg_lift_at(done), IN_POUNDS);
    assert_eq!(errors, NOTHING, "{line}");
    lines.join("\n")
}

#[test]
fn with_settings_a_percentage_is_taken_of_the_one_rep_max() {
    let cases = [
        ("1x5 100lb", "lp(5%)", 5, "1x5 115lb"),
        ("1x5 60%", "lp(5lb)", 5, "1x5 185lb"),
        ("1x5 60%", "lp(5lb, 1, 0, 5lb, 1, 0)", 0, "1x5 175lb"),
        ("1x5 60%", "lp(5lb, 1, 0, 5%, 1, 0)", 0, "1x5 55%"),
        ("1x5 100lb", "lp(5lb, 1, 0, 5%, 1, 0)", 0, "1x5 85lb"),
        ("1x5", "lp(5lb, 1, 0, 5%, 1, 0)", 0, "1x5 -5%"),
    ];
    for (planned, progress, reps, expected) in cases {
        let line = |sets: &str| format!("Keg Lift / {sets} / progress: {progress}");
        assert_eq!(settled_line(&line(planned), &[(reps, "")]), line(expected));
    }
}

#[test]
fn with_settings_a_raise_adds_what_the_weight_used_differs_from_the_loadable_weight() {
    let line = |sets: &str| format!("Keg Lift / {sets} / progress: lp(5lb)");
    let raised = |sets: &str, used: &str| settled_line(&line(sets), &[(5, used)]);
    assert_eq!(raised("1x5 103lb", ""), line("1x5 108lb"));
    assert_eq!(raised("1x5 103lb", "110lb"), line("1x5 118lb"));
    assert_eq!(raised("1x5 4lb", "110lb"), line("1x5 115lb"));
    assert_eq!(raised("1x5", "110lb"), line("1x5 115lb"));
    assert_eq!(raised("1x5", ""), line("1x5 5lb"));
}

#[test]
fn with_settings_sum_starts_from_the_loadable_weight_and_a_set_left_out_takes_the_increase() {
    let line = |sets: &str| format!("Keg Lift / {sets} / progress: sum(5, 5%)");
    assert_eq!(
        settled_line(&line("3x5 103lb"), &[(5, ""), (5, "50kg")]),
        line("1x5 115lb, 1x5 57kg, 1x5 5%")
    );
    assert_eq!(
        settled_line(&line("1x5 103lb"), &[(4, "")]),
        line("1x5 103lb")
    );
}

#[test]
fn with_settings_only_the_performed_sets_change_and_a_weight_that_stays_keeps_its_text() {
    let source = |first: &str, second: &str, progress: &str| {
        let first = format!("Keg Lift / {first} / progress: {progress}");
        format!("# Base\n## Heavy\n{first}\n## Light\nKeg Lift / {second}\n")
    };
    let changed = |first: &str, second: &str, progress: &str| {
        let completed = keg_lift_at(&[(5, "")]);
        settled(&source(first, second, progress), &completed, IN_POUNDS).1
    };
    assert_eq!(
        changed("1x5 100lb", "3x5 60%", "lp(5lb)")[1],
        "Keg Lift / 1x5 185lb, 2x5 60%"
    );
    assert_eq!(
        changed("1x5 100lb", "3x5 60%", "sum(5, 5lb)")[1],
        "Keg Lift / 1x5 105lb, 2x5 60%"
    );
    assert_eq!(
        changed("1x5 100.0lb", "1x5 50.50lb", "lp(0lb)"),
        [
            "Keg Lift / 1x5 100.0lb / progress: lp(0lb)",
            "Keg Lift / 1x5 50.50lb"
        ]
    );
}

#[test]
fn an_exercise_the_settings_do_not_list_has_no_one_rep_max_and_loads_every_weight() {
    let line = |sets: &str, progress: &str| format!("Keg Lift / {sets} / progress: {progress}");
    let given = |sets: &str, progress: &str, reps: u32, used: &str| {
        let source = day(&[&line(sets, progress)]);
        settled(&source, &keg_lift_at(&[(reps, used)]), NOT_LISTED)
    };
    let any_weight = line("1x5 103lb", "lp(5lb)");
    for settings in [NOT_LISTED, LISTED_WITH_NULLS] {
        let (errors, lines) = settled(&day(&[&any_weight]), &keg_lift_at(&[(5, "")]), settings);
        assert_eq!(errors, NOTHING);
        assert_eq!(lines, [line("1x5 108lb", "lp(5lb)")]);
    }
    let (errors, lines) = given("1x5 103lb", "lp(5lb)", 5, "110lb");
    assert_eq!(errors, NOTHING);
    assert_eq!(lines, [line("1x5 115lb", "lp(5lb)")]);
    let lowers = "lp(5lb, 1, 0, 5%, 1, 0)";
    let adds = "sum(5, 5%)";
    for (sets, progress, reps, used) in [
        ("1x5 60%", "lp(5lb)", 5, ""),
        ("1x5 100lb", "lp(5%)", 5, ""),
        ("1x5 100lb", adds, 5, "100lb"),
        ("1x5 60%", "sum(5, 5lb)", 5, ""),
        ("1x5 100lb", lowers, 0, ""),
        ("1x5 60%", "lp(5lb, 1, 0, 5lb, 1, 0)", 0, ""),
    ] {
        let (refusal, unchanged) = given(sets, progress, reps, used);
        let expected =
            "exercises[0]: expected a one-rep max for the exercise in the athlete's settings";
        assert_eq!(refusal, [expected], "{sets} {progress}");
        assert_eq!(unchanged, [line(sets, progress)]);
    }
    let elsewhere = "# Base\n## Heavy\nKeg Lift / 1x5 100lb / progress: lp(5lb)\n## Light\nKeg Lift / 1x5 60%\n";
    let (refusal, _) = settled(elsewhere, &keg_lift_at(&[(5, "")]), NOT_LISTED);
    assert_eq!(refusal.len(), 1, "another line needs the one-rep max");
}

#[test]
fn with_settings_a_weight_too_large_to_write_is_an_error() {
    let line = format!("Keg Lift / 1x5 1{}lb / progress: lp(5lb)", "0".repeat(15));
    let (errors, lines) = settled(&day(&[&line]), &keg_lift_at(&[(5, "")]), IN_POUNDS);
    assert_eq!(
        errors,
        ["exercises[0]: expected weights small enough to compute"]
    );
    assert_eq!(lines, [line]);
}

#[test]
fn settings_are_read_for_the_marked_variant_in_the_athletes_unit() {
    let given = r#"{"unit":"kg","exercises":[
        {"name":"keg lift","equipment":null,"oneRepMax":{"amount":"100","unit":"kg"},"rounding":null},
        {"name":"log lift","equipment":null,"oneRepMax":{"amount":"441","unit":"lb"},"rounding":"5"}
    ]}"#;
    let sets = with_weights("1", &[(5, "56kg")]);
    let both = r#""names":["keg lift","log lift"],"equipment":[null,null]"#;
    let done = did("keg lift", &sets).replace(r#""names":["keg lift"],"equipment":[null]"#, both);
    let completed = session(1, 1, &[done]);
    let raised = |header: &str| {
        let source = day(&[&format!("{header} / 1x5 52kg / progress: lp(10%)")]);
        settled(&source, &completed, given)
    };
    // 441lb is 200kg, and 52kg loads as 50kg: 52 + (56 - 50) + 20.
    let marked = raised("Keg Lift | !Log Lift");
    assert_eq!(marked.0, NOTHING);
    assert_eq!(
        marked.1,
        ["Keg Lift | !Log Lift / 1x5 78kg / progress: lp(10%)"]
    );
    // With none marked, the first counts: 52 + (56 - 52) + 10.
    let first = raised("Keg Lift | Log Lift");
    assert_eq!(first.0, NOTHING);
    assert_eq!(
        first.1,
        ["Keg Lift | Log Lift / 1x5 66kg / progress: lp(10%)"]
    );
}

#[test]
fn a_reusing_line_cant_mix_weights_and_percentages_over_a_section_wide_weight() {
    let log_lift = session(1, 1, &[did("log lift", &sets("1", &[8]))]);
    let given = IN_POUNDS.replace("keg lift", "log lift");
    let reusing = "Log Lift / ...Keg Lift / 60%";
    let wide = "Keg Lift / 2x5 / 100lb / progress: sum(8, 2%)";
    let (refusal, unchanged) = settled(&day(&[wide, reusing]), &log_lift, &given);
    let expected = "exercises[0]: expected a change that the text can say without changing another line's meaning";
    assert_eq!(refusal, [expected]);
    assert_eq!(unchanged, [wide, reusing]);
    let in_group = "Keg Lift / 2x5 100lb / progress: sum(8, 2%)";
    let (errors, lines) = settled(&day(&[in_group, reusing]), &log_lift, &given);
    assert_eq!(errors, NOTHING);
    assert_eq!(
        lines,
        [in_group, "Log Lift / ...Keg Lift / 1x5 186lb, 1x5 2%"]
    );
}
