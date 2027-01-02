use super::*;
use crate::json::Object;
use crate::testing::known;
use crate::{ParseMode, json, parse, parse_with_mode};

fn edited_in(mode: ParseMode, source: &str, edit: &str) -> String {
    let edit = StructureEdit::from_json(&json::parse(edit).unwrap()).unwrap();
    let tree = parse_with_mode(source, mode).tree;
    let program = Program::from_tree(&tree);
    let resolved = resolve(&program, &known());
    edit_structure(&tree, &resolved, &edit).unwrap_or_else(|errors| {
        let lines = errors.iter().map(|error| {
            let week = error
                .week
                .map_or(String::new(), |week| format!(" in week {week}"));
            let Diagnostic {
                line,
                column,
                found,
                expected,
                ..
            } = error;
            format!("{line}:{column}{week} {found:?} => {expected:?}")
        });
        lines.collect::<Vec<_>>().join("\n")
    })
}

fn check(source: &str, edits: &[(&str, &str)]) {
    for (edit, expected) in edits {
        let edited = edited_in(ParseMode::Strict, source, edit);
        assert_eq!(edited, *expected, "{edit} in\n{source}");
    }
}

const SPACED: &str = "\n\n// Block one.\n# Base\n\n## Push\n/// Bench first.\n\nBench Press / 3x5\nPush Up / 2x9\n\n\n## Legs\nSquat / 3x5\n  \n# Peak\n## Push\nBench Press / 1x3\n// Loose end.";

#[test]
fn a_block_moves_without_the_blank_lines_around_it() {
    check(
        SPACED,
        &[
            (
                r#"{"kind": "move-week", "week": 1, "to": 2}"#,
                "\n\n# Peak\n## Push\nBench Press / 1x3\n  \n// Block one.\n# Base\n\n## Push\n/// Bench first.\n\nBench Press / 3x5\nPush Up / 2x9\n\n\n## Legs\nSquat / 3x5\n// Loose end.",
            ),
            (
                r#"{"kind": "move-day", "week": 1, "day": 2, "to": 1}"#,
                "\n\n// Block one.\n# Base\n\n## Legs\nSquat / 3x5\n\n\n## Push\n/// Bench first.\n\nBench Press / 3x5\nPush Up / 2x9\n  \n# Peak\n## Push\nBench Press / 1x3\n// Loose end.",
            ),
            (
                r#"{"kind": "move-day", "week": 1, "day": 2, "to": 2}"#,
                SPACED,
            ),
        ],
    );
}

#[test]
fn a_removal_drops_the_blank_lines_on_one_side() {
    check(
        SPACED,
        &[
            (
                r#"{"kind": "remove-week", "week": 1}"#,
                "\n\n# Peak\n## Push\nBench Press / 1x3\n// Loose end.",
            ),
            (
                r#"{"kind": "remove-week", "week": 2}"#,
                "\n\n// Block one.\n# Base\n\n## Push\n/// Bench first.\n\nBench Press / 3x5\nPush Up / 2x9\n\n\n## Legs\nSquat / 3x5\n// Loose end.",
            ),
            (
                r#"{"kind": "remove-day", "week": 1, "day": 1}"#,
                "\n\n// Block one.\n# Base\n\n## Legs\nSquat / 3x5\n  \n# Peak\n## Push\nBench Press / 1x3\n// Loose end.",
            ),
            (
                r#"{"kind": "remove-day", "week": 2, "day": 1}"#,
                "\n\n// Block one.\n# Base\n\n## Push\n/// Bench first.\n\nBench Press / 3x5\nPush Up / 2x9\n\n\n## Legs\nSquat / 3x5\n  \n# Peak\n// Loose end.",
            ),
        ],
    );
    check(
        "\n# Only\n## Push\nPush Up / 2x9\n",
        &[(r#"{"kind": "remove-week", "week": 1}"#, "\n")],
    );
}

#[test]
fn an_insertion_copies_the_blank_lines_between_two_others() {
    check(
        SPACED,
        &[
            (
                r#"{"kind": "insert-week", "at": 3, "name": "Rest", "days": ["Walk", "Swim"]}"#,
                "\n\n// Block one.\n# Base\n\n## Push\n/// Bench first.\n\nBench Press / 3x5\nPush Up / 2x9\n\n\n## Legs\nSquat / 3x5\n  \n# Peak\n## Push\nBench Press / 1x3\n  \n# Rest\n\n## Walk\n\n\n## Swim\n// Loose end.",
            ),
            (
                r#"{"kind": "insert-day", "week": "every", "at": 1, "name": "Walk"}"#,
                "\n\n// Block one.\n# Base\n\n## Walk\n\n\n## Push\n/// Bench first.\n\nBench Press / 3x5\nPush Up / 2x9\n\n\n## Legs\nSquat / 3x5\n  \n# Peak\n## Walk\n\n\n## Push\nBench Press / 1x3\n// Loose end.",
            ),
        ],
    );
    check(
        "# Base\r\n## Push\r\nPush Up / 2x9",
        &[
            (
                r#"{"kind": "insert-week", "at": 2, "name": "Rest", "days": ["Walk", "Swim"]}"#,
                "# Base\r\n## Push\r\nPush Up / 2x9\r\n# Rest\r\n## Walk\r\n## Swim",
            ),
            (
                r#"{"kind": "insert-day", "week": 1, "at": 1, "name": ""}"#,
                "# Base\r\n##\r\n## Push\r\nPush Up / 2x9",
            ),
        ],
    );
    check(
        "# Base",
        &[
            (
                r#"{"kind": "insert-day", "week": 1, "at": 1, "name": "Push"}"#,
                "# Base\n## Push",
            ),
            (
                r#"{"kind": "insert-week", "at": 1, "name": "Rest", "days": []}"#,
                "# Rest\n# Base",
            ),
        ],
    );
}

#[test]
fn a_repeated_line_shows_on_an_inserted_day() {
    let source = "# 1\n## A\nSquat [1-3] / 1x5\n# 2\n# 3\n## A\n";
    let edit = r#"{"kind": "insert-day", "week": 2, "at": 1, "name": "New"}"#;
    let edited = edited_in(ParseMode::Strict, source, edit);
    assert_eq!(edited, source.replace("# 2", "# 2\n## New"));
    let program = Program::from_tree(&parse(&edited).tree);
    let resolved = resolve(&program, &known());
    assert_eq!(resolved.weeks()[1].days()[0].exercises().len(), 1);
}

#[test]
fn a_program_without_weeks_gets_one() {
    let edit = r#"{"kind": "insert-week", "at": 1, "name": "Base", "days": ["Push"]}"#;
    check("", &[(edit, "# Base\n## Push\n")]);
    check("\n  ", &[(edit, "\n  \n# Base\n## Push\n")]);
    check("\n// Soon.\n", &[(edit, "\n# Base\n## Push\n// Soon.\n")]);
    let front_matter = "---\ntitle: Off season\n---";
    let edited = edited_in(ParseMode::Extended, front_matter, edit);
    assert_eq!(edited, format!("{front_matter}\n# Base\n## Push"));
    let back = r#"{"kind": "remove-week", "week": 1}"#;
    assert_eq!(edited_in(ParseMode::Extended, &edited, back), front_matter);
}

#[test]
fn an_address_outside_the_program_is_an_error() {
    let source = "# Base\n## Push\n## Legs\n  # Peak\n## Push\n";
    let week = r#"6:0 "9" => Edit(WeekInProgram)"#;
    let position = r#"6:0 "9" => Edit(PositionInRange)"#;
    check(
        source,
        &[
            (r#"{"kind": "remove-week", "week": 9}"#, week),
            (r#"{"kind": "move-week", "week": 9, "to": 1}"#, week),
            (r#"{"kind": "move-week", "week": 1, "to": 9}"#, position),
            (
                r#"{"kind": "insert-week", "at": 9, "name": "Rest", "days": []}"#,
                position,
            ),
            (r#"{"kind": "remove-day", "week": 9, "day": 1}"#, week),
            (
                r#"{"kind": "remove-day", "week": 2, "day": 2}"#,
                r#"4:2 in week 2 "2" => Edit(DayInWeek)"#,
            ),
            (
                r#"{"kind": "remove-day", "week": "every", "day": 3}"#,
                r#"6:0 "3" => Edit(DayInWeek)"#,
            ),
            (
                r#"{"kind": "insert-day", "week": 1, "at": 4, "name": "Pull"}"#,
                r#"1:0 in week 1 "4" => Edit(PositionInRange)"#,
            ),
            (
                r#"{"kind": "insert-day", "week": "every", "at": 9, "name": "Pull"}"#,
                position,
            ),
            (
                r#"{"kind": "move-day", "week": 1, "day": 3, "to": 1}"#,
                r#"1:0 in week 1 "3" => Edit(DayInWeek)"#,
            ),
            (
                r#"{"kind": "move-day", "week": "every", "day": 1, "to": 2}"#,
                r#"4:2 in week 2 "2" => Edit(PositionInRange)"#,
            ),
        ],
    );
    let tree = parse(source).tree;
    let program = Program::from_tree(&tree);
    let resolved = resolve(&program, &known());
    let zero = StructureEdit::RemoveWeek { week: 0 };
    let errors = edit_structure(&tree, &resolved, &zero).unwrap_err();
    assert_eq!(errors[0].expected, EditExpected::WeekInProgram.into());
}

#[test]
fn a_name_must_fit_on_a_heading_line() {
    check(
        "# Base\n",
        &[
            (
                r#"{"kind": "insert-week", "at": 1, "name": "Rest ", "days": ["Walk", "Two\nlines"]}"#,
                "1:0 \"Rest \" => Edit(HeadingName)\n1:0 \"Two\\nlines\" => Edit(HeadingName)",
            ),
            (
                r#"{"kind": "insert-day", "week": 1, "at": 1, "name": " A"}"#,
                r#"1:0 " A" => Edit(HeadingName)"#,
            ),
        ],
    );
}

#[test]
fn a_program_with_errors_is_not_edited() {
    let edit = r#"{"kind": "remove-week", "week": 1}"#;
    let refused = r#"1:0 "" => Edit(ProgramWithoutErrors)"#;
    check("# Base\n## Push\nPush Up / 2x\n", &[(edit, refused)]);
    check("# Base\nPush Up / 2x9\n", &[(edit, refused)]);
    check("# Base\n## Push\nKeg Toss / 2x9\n", &[(edit, refused)]);
}

#[test]
fn a_week_range_follows_its_weeks() {
    let source = "# 1\n## A\nSquat [2,  1 - 3] / 1x5\nLunge [1-9] / 1x5\nPlank [0-2] / 1x5\nDeadlift [2-2, 4] / 1x5\nPush Up [3-1] / 1x5\nBench Press [6-9] / 1x5\nChin Up [2-9] / 1x5\n# 2\n## A\n# 3\n## A\n# 4\n## A\n";
    check(
        source,
        &[
            (
                r#"{"kind": "insert-week", "at": 2, "name": "New", "days": []}"#,
                "# 1\n## A\nSquat [2,  1 - 4] / 1x5\nLunge [1-10] / 1x5\nPlank [0-3] / 1x5\nDeadlift [3-3, 4] / 1x5\nPush Up [3-1] / 1x5\nBench Press [7-10] / 1x5\nChin Up [3-10] / 1x5\n# New\n# 2\n## A\n# 3\n## A\n# 4\n## A\n",
            ),
            (
                r#"{"kind": "remove-week", "week": 2}"#,
                "# 1\n## A\nSquat [2,  1 - 2] / 1x5\nLunge [1-8] / 1x5\nPlank / 1x5\nDeadlift [4] / 1x5\nPush Up [3-1] / 1x5\nBench Press [5-8] / 1x5\nChin Up [2-8] / 1x5\n# 3\n## A\n# 4\n## A\n",
            ),
        ],
    );
    check(
        "# 1\n## A\nSquat [1-1] / 1x5\n",
        &[(
            r#"{"kind": "insert-week", "at": 1, "name": "New", "days": []}"#,
            "# New\n# 1\n## A\nSquat [2-2] / 1x5\n",
        )],
    );
    check(
        "# 1\n## A\nSquat [2-2] / 1x5\n# 2\n## A\n",
        &[(
            r#"{"kind": "remove-week", "week": 2}"#,
            "# 1\n## A\nSquat / 1x5\n",
        )],
    );
    check(
        "# 1\n## A\nSquat [2-9] / 1x5\n# 2\n## A\n",
        &[(
            r#"{"kind": "remove-week", "week": 2}"#,
            "# 1\n## A\nSquat [2-8] / 1x5\n",
        )],
    );
}

#[test]
fn a_week_number_too_large_to_store_stays_as_written() {
    let source = "# 1\n## A\nSquat [1-4294967295] / 1x5\nLunge [1-22222222222222222222] / 1x5\nPlank [4294967295-4294967296] / 1x5\n// ...Squat[4294967295:1]\nPush Up / 1x9\n// ...Lunge[99999999999:1]\nChin Up / 1x5\n# 2\n## A\nDeadlift [2-4294967295] / 1x5\n";
    check(
        source,
        &[
            (
                r#"{"kind": "insert-week", "at": 2, "name": "New", "days": []}"#,
                &source.replace("# 2", "# New\n# 2").replace("[2-", "[3-"),
            ),
            (
                r#"{"kind": "insert-day", "week": 2, "at": 2, "name": "New"}"#,
                &format!("{source}## New\n"),
            ),
            (
                r#"{"kind": "remove-week", "week": 2}"#,
                source.split_once("# 2").unwrap().0,
            ),
        ],
    );
    check(
        "# 1\n## A\nSquat [1-4294967294] / 1x5\n# 2\n## A\n",
        &[
            (
                r#"{"kind": "insert-week", "at": 3, "name": "New", "days": []}"#,
                "# 1\n## A\nSquat [1-4294967295] / 1x5\n# 2\n## A\n# New\n",
            ),
            (
                r#"{"kind": "remove-week", "week": 2}"#,
                "# 1\n## A\nSquat [1-4294967293] / 1x5\n",
            ),
        ],
    );
}

#[test]
fn a_week_range_keeps_to_the_weeks_that_it_had() {
    let repeated = "# 1\n## A\nSquat [1-2] / 1x5\n# 2\n## A\n# 3\n## A\nLunge / 1x5\n";
    check(
        repeated,
        &[
            (
                r#"{"kind": "move-week", "week": 3, "to": 2}"#,
                r#"3:0 "Squat [1-2]" => Edit(WeeksInOneRange)"#,
            ),
            (
                r#"{"kind": "move-week", "week": 3, "to": 1}"#,
                "# 3\n## A\nLunge / 1x5\n# 1\n## A\nSquat [2-3] / 1x5\n# 2\n## A\n",
            ),
        ],
    );
    check(
        "# 1\n## A\nSquat [1-2] / 1x5\n# 2\n## A\n# 3\n## A\nSquat / 1x8\n# 4\n",
        &[
            (
                r#"{"kind": "move-week", "week": 3, "to": 2}"#,
                "# 1\n## A\nSquat [1-3] / 1x5\n# 3\n## A\nSquat / 1x8\n# 2\n## A\n# 4\n",
            ),
            (
                r#"{"kind": "move-week", "week": 4, "to": 2}"#,
                "# 1\n## A\nSquat [1-3] / 1x5\n# 4\n# 2\n## A\n# 3\n## A\nSquat / 1x8\n",
            ),
        ],
    );
    check(
        "# 1\n## A\nLunge / 1x5\n# 2\n## A\nSquat [2-9] / 1x5\n# 3\n## A\n",
        &[(
            r#"{"kind": "move-week", "week": 1, "to": 3}"#,
            "# 2\n## A\nSquat [1-2] / 1x5\n# 3\n## A\n# 1\n## A\nLunge / 1x5\n",
        )],
    );
    check(
        "# 1\n## A\nSquat [1-2] / 1x5\n# 2\n## A\n## B\nLunge / 1x5\n",
        &[(
            r#"{"kind": "remove-day", "week": 2, "day": 1}"#,
            "# 1\n## A\nSquat / 1x5\n# 2\n## B\nLunge / 1x5\n",
        )],
    );
}

#[test]
fn a_week_range_leaves_out_a_week_with_its_own_line() {
    check(
        "# 1\n## A\nLunge [1-3] / 1x5\n# 2\n## A\n# 3\n## A\nLunge / 1x8\n# 4\n## A\nPlank / 1x5\n",
        &[
            (
                r#"{"kind": "move-week", "week": 4, "to": 3}"#,
                "# 1\n## A\nLunge [1-2] / 1x5\n# 2\n## A\n# 4\n## A\nPlank / 1x5\n# 3\n## A\nLunge / 1x8\n",
            ),
            (
                r#"{"kind": "move-week", "week": 4, "to": 2}"#,
                r#"3:0 "Lunge [1-3]" => Edit(WeeksInOneRange)"#,
            ),
        ],
    );
    check(
        "# 1\n## A\nLunge [1-2] / 1x5\n# 2\n## A\nLunge / 1x8\n# 3\n## A\nPlank / 1x5\n",
        &[(
            r#"{"kind": "move-week", "week": 3, "to": 2}"#,
            "# 1\n## A\nLunge / 1x5\n# 3\n## A\nPlank / 1x5\n# 2\n## A\nLunge / 1x8\n",
        )],
    );
}

#[test]
fn a_week_range_from_0_is_one_from_week_1() {
    check(
        "# 1\n## A\nSquat [0-1] / 1x5\nLunge [1-1] / 1x5\nPlank [0-2] / 1x5\nDeadlift [0-9] / 1x5\n# 2\n## A\n",
        &[
            (
                r#"{"kind": "insert-week", "at": 1, "name": "New", "days": ["A"]}"#,
                "# New\n## A\n# 1\n## A\nSquat [2-2] / 1x5\nLunge [2-2] / 1x5\nPlank [2-3] / 1x5\nDeadlift [2-10] / 1x5\n# 2\n## A\n",
            ),
            (
                r#"{"kind": "insert-week", "at": 2, "name": "New", "days": ["A"]}"#,
                "# 1\n## A\nSquat [0-1] / 1x5\nLunge [1-1] / 1x5\nPlank [0-3] / 1x5\nDeadlift [0-10] / 1x5\n# New\n## A\n# 2\n## A\n",
            ),
            (
                r#"{"kind": "remove-week", "week": 1}"#,
                "# 2\n## A\nPlank / 1x5\nDeadlift [0-8] / 1x5\n",
            ),
        ],
    );
}

#[test]
fn a_repeated_line_stays_on_one_day_number() {
    let source = "# 1\n## A\nLunge / 1x5\n## B\nSquat [1-2] / 1x5\n# 2\n## A\n## B\n";
    check(
        source,
        &[
            (
                r#"{"kind": "remove-day", "week": 1, "day": 1}"#,
                r#"5:0 in week 2 "Squat [1-2]" => Edit(RepeatKept)"#,
            ),
            (
                r#"{"kind": "remove-day", "week": "every", "day": 1}"#,
                "# 1\n## B\nSquat [1-2] / 1x5\n# 2\n## B\n",
            ),
        ],
    );
}

#[test]
fn a_day_does_not_get_an_equal_repeated_line() {
    check(
        "# 1\n## A\nSquat [1-2] / 1x5\n## B\nSquat [1-2] / 1x5\n# 2\n## A\n## B\n",
        &[(
            r#"{"kind": "move-day", "week": 2, "day": 1, "to": 2}"#,
            "3:0 in week 2 \"Squat [1-2]\" => Edit(RepeatKept)\n5:0 in week 2 \"Squat [1-2]\" => Edit(RepeatKept)",
        )],
    );
    check(
        "# 1\n## A\nSquat [1-2] / 1x5\n## B\nSquat [1-2] / 1x5\n# 2\n## A\n",
        &[(
            r#"{"kind": "insert-day", "week": 2, "at": 1, "name": "New"}"#,
            r#"3:0 in week 2 "Squat [1-2]" => Edit(RepeatKept)"#,
        )],
    );
}

#[test]
fn a_repeated_line_moves_when_it_loses_its_day() {
    let source = "# 1\n## A\nLunge / 1x5\n\n// Slow.\n/// Belt.\n\nSquat [1-3] / 1x5\nPlank [1-2] / 1x5\n\nPush Up [1-3] / 1x9\n# 2\n## A\n// Two.\nChin Up / 1x5\n# 3\n## A";
    check(
        source,
        &[
            (
                r#"{"kind": "remove-week", "week": 1}"#,
                "# 2\n## A\n// Two.\nChin Up / 1x5\n// Slow.\n/// Belt.\n\nSquat [1-2] / 1x5\nPlank / 1x5\nPush Up [1-2] / 1x9\n# 3\n## A",
            ),
            (
                r#"{"kind": "move-week", "week": 1, "to": 2}"#,
                "# 2\n## A\n// Two.\nChin Up / 1x5\n// Slow.\n/// Belt.\n\nSquat [1-3] / 1x5\nPlank [1-2] / 1x5\nPush Up [1-3] / 1x9\n# 1\n## A\nLunge / 1x5\n# 3\n## A",
            ),
        ],
    );
}

#[test]
fn a_repeated_line_moves_above_the_first_line_shown_after_it() {
    check(
        "# 1\n## A\nSquat [1-3] / 1x5\nPlank [1-3] / 1x5 / used: none\nLunge / 1x5\n# 2\n## A\n// Two.\nChin Up / 1x5\n# 3\n## A\nPush Up / ...Plank\n",
        &[(
            r#"{"kind": "remove-day", "week": 1, "day": 1}"#,
            "# 1\n# 2\n## A\nSquat [2-3] / 1x5\n// Two.\nChin Up / 1x5\nPlank [2-3] / 1x5 / used: none\n# 3\n## A\nPush Up / ...Plank\n",
        )],
    );
    check(
        "# 1\r\n## A\r\nSquat [1-2] / 1x5\r\n# 2\r\n## A",
        &[(
            r#"{"kind": "remove-week", "week": 1}"#,
            "# 2\r\n## A\r\nSquat / 1x5",
        )],
    );
    check(
        "# 1\r\n## A\r\n# 2\r\n## A\r\nSquat [1-2] / 1x5\r\nPlank [1-2] / 1x5",
        &[(
            r#"{"kind": "remove-week", "week": 2}"#,
            "# 1\r\n## A\r\nSquat / 1x5\r\nPlank / 1x5",
        )],
    );
}

#[test]
fn repeated_lines_that_move_to_one_day_keep_their_order() {
    check(
        "# 1\n## A\nLunge / 1x5\nPlank [1-3] / 1x5\n# 2\n## A\nSquat [1-3] / 1x5\n# 3\n## A\n",
        &[(
            r#"{"kind": "move-week", "week": 3, "to": 1}"#,
            "# 3\n## A\nSquat [1-3] / 1x5\nPlank [1-3] / 1x5\n# 1\n## A\nLunge / 1x5\n# 2\n## A\n",
        )],
    );
    check(
        "# 1\n## A\nSquat [2, 1-2] / 1x5\nPlank [1, 1-2] / 1x5\n# 2\n## A\n",
        &[(
            r#"{"kind": "remove-week", "week": 1}"#,
            "# 2\n## A\nSquat [2] / 1x5\nPlank [1] / 1x5\n",
        )],
    );
}

#[test]
fn a_repeated_line_that_inherits_a_value_moves_to_a_later_week() {
    check(
        "# 1\n## A\n## B\nLunge / 1x8 / progress: lp(5lb)\n# 2\n## A\nLunge [1-3] / 1x5\n# 3\n## A\n",
        &[(
            r#"{"kind": "move-week", "week": 2, "to": 3}"#,
            "# 1\n## A\n## B\nLunge / 1x8 / progress: lp(5lb)\n# 3\n## A\nLunge [1-3] / 1x5\n# 2\n## A\n",
        )],
    );
}

#[test]
fn a_set_reuse_gets_the_numbers_of_its_target() {
    let source = "# 1\n## A\nSquat / 1x5\n## B\nLunge / ...Squat[1]\nPlank / ...Squat [ 1 : 1 ] / 60s\nPush Up / ...Squat[1:_]\nBench Press / ...Squat[_:1]\nDeadlift / ...Squat[2:1] / ...Squat\n# 2\n## A\nSquat / 1x8\n";
    check(
        source,
        &[
            (
                r#"{"kind": "insert-week", "at": 1, "name": "New", "days": []}"#,
                "# New\n# 1\n## A\nSquat / 1x5\n## B\nLunge / ...Squat[1]\nPlank / ...Squat [ 2 : 1 ] / 60s\nPush Up / ...Squat[2:_]\nBench Press / ...Squat[_:1]\nDeadlift / ...Squat[2:1] / ...Squat\n# 2\n## A\nSquat / 1x8\n",
            ),
            (
                r#"{"kind": "move-day", "week": 1, "day": 1, "to": 2}"#,
                "# 1\n## B\nLunge / ...Squat[2]\nPlank / ...Squat [ 1 : 2 ] / 60s\nPush Up / ...Squat[1:_]\nBench Press / ...Squat[_:2]\nDeadlift / ...Squat[2:1] / ...Squat\n## A\nSquat / 1x5\n# 2\n## A\nSquat / 1x8\n",
            ),
        ],
    );
}

#[test]
fn a_set_reuse_follows_a_target_that_another_week_keeps() {
    let source = "# 1\n## A\nSquat [1-2] / 1x5\n# 2\n## A\n## B\nLunge / ...Squat\nPlank / ...Squat[2:1] / 60s\n";
    check(
        source,
        &[(
            r#"{"kind": "remove-day", "week": 2, "day": 1}"#,
            "# 1\n## A\nSquat / 1x5\n# 2\n## B\nLunge / ...Squat[1:1]\nPlank / ...Squat[1:1] / 60s\n",
        )],
    );
}

#[test]
fn a_repeated_set_reuse_moves_with_its_line() {
    check(
        "# 1\n## A\nLunge [1-3] / ...Squat[2:2]\n# 2\n## A\n## B\nSquat / 1x5\n# 3\n## A\n",
        &[(
            r#"{"kind": "remove-week", "week": 1}"#,
            "# 2\n## A\nLunge [1-2] / ...Squat[1:2]\n## B\nSquat / 1x5\n# 3\n## A\n",
        )],
    );
}

#[test]
fn a_set_reuse_on_a_template_gets_the_numbers_of_its_target() {
    let source = "# 1\n## A\nSquat / 1x5\n# 2\n## A\nSquat / 1x8\nLunge / ...Squat / used: none\nPlank / ...Squat[2:1] / used: none\nPush Up / used: none / ...Squat[2:_]\n";
    check(
        source,
        &[
            (
                r#"{"kind": "insert-week", "at": 1, "name": "New", "days": ["A"]}"#,
                "# New\n## A\n# 1\n## A\nSquat / 1x5\n# 2\n## A\nSquat / 1x8\nLunge / ...Squat / used: none\nPlank / ...Squat[3:1] / used: none\nPush Up / used: none / ...Squat[3:_]\n",
            ),
            (
                r#"{"kind": "remove-week", "week": 1}"#,
                "# 2\n## A\nSquat / 1x8\nLunge / ...Squat / used: none\nPlank / ...Squat[1:1] / used: none\nPush Up / used: none / ...Squat[1:_]\n",
            ),
        ],
    );
    check(
        "# 1\n## A\nLunge / ...Squat[2:1] / used: none\nPlank / ...Squat[2:_] / used: none\n# 2\n## A\nSquat / 1x5\n# 3\n## A\nSquat / 1x8\n",
        &[(
            r#"{"kind": "remove-week", "week": 2}"#,
            "3:8 in week 1 \"...Squat[2:1]\" => Edit(ReuseTargetKept)\n4:8 in week 1 \"...Squat[2:_]\" => Edit(ReuseTargetKept)",
        )],
    );
}

#[test]
fn a_template_keeps_its_days_and_values() {
    let repeated =
        "# 1\n## A\n## B\nSquat [1-2] / 1x5 / used: none\n# 2\n## A\n## B\n# 3\n## A\n## B\n";
    check(
        repeated,
        &[
            (
                r#"{"kind": "remove-day", "week": 2, "day": 1}"#,
                r#"4:0 in week 2 "Squat [1-2]" => Edit(RepeatKept)"#,
            ),
            (
                r#"{"kind": "move-week", "week": 3, "to": 2}"#,
                r#"4:0 "Squat [1-2]" => Edit(WeeksInOneRange)"#,
            ),
            (
                r#"{"kind": "remove-week", "week": 1}"#,
                "# 2\n## A\n## B\nSquat / 1x5 / used: none\n# 3\n## A\n## B\n",
            ),
        ],
    );
    check(
        "# 1\n## A\n// Deep.\nSquat / 1x5 / used: none\n# 2\n## A\nSquat / 1x8 / used: none\n",
        &[(
            r#"{"kind": "remove-week", "week": 1}"#,
            r#"7:0 in week 2 "Squat" => Edit(SameMeaning)"#,
        )],
    );
}

#[test]
fn a_set_reuse_of_several_lines_needs_one_day_number() {
    check(
        "# 1\n## A\nSquat / 1x5\n## B\n## C\nLunge [1-2] / ...Squat[1]\n# 2\n## A\nSquat / 1x8\n## B\n## C\n",
        &[
            (
                r#"{"kind": "move-day", "week": 2, "day": 1, "to": 2}"#,
                r#"6:0 in week 2 "Lunge [1-2]" => Edit(SameMeaning)"#,
            ),
            (
                r#"{"kind": "move-day", "week": "every", "day": 1, "to": 2}"#,
                "# 1\n## B\n## A\nSquat / 1x5\n## C\nLunge [1-2] / ...Squat[2]\n# 2\n## B\n## A\nSquat / 1x8\n## C\n",
            ),
        ],
    );
}

#[test]
fn a_set_reuse_without_a_target_is_an_error() {
    let source = "# 1\n## A\nSquat / 1x5\n# 2\n## A\nSquat / 1x8\nLunge / ...Squat[1:1]\nPlank /  ...Squat[1:1] / used: none\n# 3\n## A\nPush Up / ...Squat[2:1]\n";
    check(
        source,
        &[
            (
                r#"{"kind": "remove-week", "week": 1}"#,
                "7:8 in week 2 \"...Squat[1:1]\" => Edit(ReuseTargetKept)\n8:9 in week 2 \"...Squat[1:1]\" => Edit(ReuseTargetKept)",
            ),
            (
                r#"{"kind": "remove-week", "week": 2}"#,
                r#"11:10 in week 3 "...Squat[2:1]" => Edit(ReuseTargetKept)"#,
            ),
        ],
    );
}

#[test]
fn a_lost_set_reuse_is_quoted_without_its_line_continuation() {
    check(
        "# 1\n## A\nSquat / 1x1\n# 2\n## A\nPlank / 60s / ...Squat[1:1] \\\n  / 2x2\n",
        &[(
            r#"{"kind": "remove-week", "week": 1}"#,
            r#"6:14 in week 2 "...Squat[1:1]" => Edit(ReuseTargetKept)"#,
        )],
    );
}

#[test]
fn a_set_reuse_does_not_take_an_equal_line_for_its_target() {
    let source = "# 1\n## A\nSquat / 1x5\n## B\nSquat / 1x5\nLunge / ...Squat[1]\nPlank / ...Squat[1] / used: none\n";
    check(
        source,
        &[
            (
                r#"{"kind": "remove-day", "week": 1, "day": 1}"#,
                "6:8 in week 1 \"...Squat[1]\" => Edit(ReuseTargetKept)\n7:8 in week 1 \"...Squat[1]\" => Edit(ReuseTargetKept)",
            ),
            (
                r#"{"kind": "move-day", "week": 1, "day": 1, "to": 2}"#,
                "# 1\n## B\nSquat / 1x5\nLunge / ...Squat[2]\nPlank / ...Squat[2] / used: none\n## A\nSquat / 1x5\n",
            ),
        ],
    );
}

#[test]
fn a_description_reuse_does_not_take_an_equal_line_for_its_target() {
    let source = "# 1\n## A\n// Deep.\nSquat / 1x5\n## B\n// Deep.\nSquat / 1x5\n# 2\n## A\n// Deep.\nSquat / 1x5\n# 3\n## A\n// ...Squat[1:1]\nPlank / 1x5\n";
    check(
        source,
        &[
            (
                r#"{"kind": "remove-week", "week": 1}"#,
                "14:3 \"...Squat[1:1]\" => Edit(ReuseTargetKept)",
            ),
            (
                r#"{"kind": "remove-day", "week": 1, "day": 1}"#,
                "14:3 \"...Squat[1:1]\" => Edit(ReuseTargetKept)",
            ),
            (
                r#"{"kind": "move-day", "week": 1, "day": 1, "to": 2}"#,
                "# 1\n## B\n// Deep.\nSquat / 1x5\n## A\n// Deep.\nSquat / 1x5\n# 2\n## A\n// Deep.\nSquat / 1x5\n# 3\n## A\n// ...Squat[1:2]\nPlank / 1x5\n",
            ),
            (
                r#"{"kind": "move-week", "week": 2, "to": 1}"#,
                "# 2\n## A\n// Deep.\nSquat / 1x5\n# 1\n## A\n// Deep.\nSquat / 1x5\n## B\n// Deep.\nSquat / 1x5\n# 3\n## A\n// ...Squat[2:1]\nPlank / 1x5\n",
            ),
        ],
    );
}

#[test]
fn a_description_reuse_keeps_its_target_when_no_description_would_change() {
    check(
        "# 1\n## A\n// Deep.\nLunge / 1x5\n# 2\n## A\nLunge / 1x5\n# 3\n## A\nLunge / 1x5\n// ...Lunge[2:1]\nPlank / 1x5\n",
        &[(
            r#"{"kind": "remove-week", "week": 2}"#,
            r#"11:3 "...Lunge[2:1]" => Edit(ReuseTargetKept)"#,
        )],
    );
    check(
        "# 1\n## A\nLunge / 1x5\n# 2\n## A\nLunge / 1x8\n# 3\n## A\n// ...Lunge[1:1]\nPlank / 1x5\n",
        &[(
            r#"{"kind": "remove-week", "week": 1}"#,
            r#"9:3 "...Lunge[1:1]" => Edit(ReuseTargetKept)"#,
        )],
    );
    check(
        "# 1\n## A\nLunge / 1x5\n## B\nLunge / 1x8\n# 2\n## A\n// ...Lunge[1:1]\nPlank / 1x5\n",
        &[
            (
                r#"{"kind": "remove-day", "week": 1, "day": 1}"#,
                r#"8:3 "...Lunge[1:1]" => Edit(ReuseTargetKept)"#,
            ),
            (
                r#"{"kind": "move-day", "week": 1, "day": 1, "to": 2}"#,
                "# 1\n## B\nLunge / 1x8\n## A\nLunge / 1x5\n# 2\n## A\n// ...Lunge[1:2]\nPlank / 1x5\n",
            ),
        ],
    );
}

#[test]
fn a_description_reuse_counts_the_days_up_to_its_target() {
    check(
        "# 1\n## A\n// Up.\nSquat / 1x8\n## B\n// Deep.\nSquat / 1x5\n// ...Squat\nLunge / 1x5\n// ...Squat[2]\nPlank / 1x5\n// ...Squat[ 1 : 2 ]\nPush Up / 1x9\n",
        &[(
            r#"{"kind": "move-day", "week": 1, "day": 1, "to": 2}"#,
            "# 1\n## B\n// Deep.\nSquat / 1x5\n// ...Squat[2]\nLunge / 1x5\n// ...Squat[1]\nPlank / 1x5\n// ...Squat[ 1 : 1 ]\nPush Up / 1x9\n## A\n// Up.\nSquat / 1x8\n",
        )],
    );
    check(
        "# 1\n## A\nSquat / 1x5\n## B\nSquat / 1x8\n## C\n// ...Squat\nLunge [1-2] / 1x5\n# 2\n## A\nSquat / 1x5\n## B\nSquat / 1x8\n## C\n",
        &[
            (
                r#"{"kind": "move-day", "week": "every", "day": 1, "to": 2}"#,
                "# 1\n## B\nSquat / 1x8\n## A\nSquat / 1x5\n## C\n// ...Squat[2]\nLunge [1-2] / 1x5\n# 2\n## B\nSquat / 1x8\n## A\nSquat / 1x5\n## C\n",
            ),
            (
                r#"{"kind": "remove-day", "week": 2, "day": 3}"#,
                "# 1\n## A\nSquat / 1x5\n## B\nSquat / 1x8\n## C\n// ...Squat\nLunge [1-2] / 1x5\n# 2\n## A\nSquat / 1x5\n## B\nSquat / 1x8\n",
            ),
            (
                r#"{"kind": "move-day", "week": 1, "day": 1, "to": 2}"#,
                r#"8:0 in week 1 "Lunge [1-2]" => Edit(SameMeaning)"#,
            ),
        ],
    );
}

#[test]
fn a_description_reuse_follows_a_target_that_another_week_keeps() {
    check(
        "# 1\n## A\n// Deep.\nSquat [1-2] / 1x5\n# 2\n## A\n## B\n// ...Squat\nLunge / 1x5\n// ...Squat[1]\nPlank / 1x5\n// ! ...Squat[ 2 : 1 ] \nPush Up / 1x9\n",
        &[
            (
                r#"{"kind": "remove-day", "week": 2, "day": 1}"#,
                "# 1\n## A\n// Deep.\nSquat / 1x5\n# 2\n## B\n// ...Squat[1:1]\nLunge / 1x5\n// ...Squat[1:1]\nPlank / 1x5\n// ! ...Squat[ 1 : 1 ] \nPush Up / 1x9\n",
            ),
            (
                r#"{"kind": "remove-week", "week": 1}"#,
                "# 2\n## A\n// Deep.\nSquat / 1x5\n## B\n// ...Squat\nLunge / 1x5\n// ...Squat[1]\nPlank / 1x5\n// ! ...Squat[ 1 : 1 ] \nPush Up / 1x9\n",
            ),
        ],
    );
}

#[test]
fn a_description_with_the_text_of_a_reuse_is_not_renumbered() {
    check(
        "# 1\n## A\n// ...Squat[1:1]\n\n// Deep.\nSquat / 1x5\n// ...Squat[1:1]\nPlank / 1x5\n",
        &[(
            r#"{"kind": "insert-week", "at": 1, "name": "New", "days": ["A"]}"#,
            "# New\n## A\n# 1\n## A\n// ...Squat[1:1]\n\n// Deep.\nSquat / 1x5\n// ...Squat[2:1]\nPlank / 1x5\n",
        )],
    );
}

#[test]
fn a_description_reuse_gets_the_week_of_its_target() {
    let source = "# 1\n## A\n// Deep.\nSquat / 1x5\n# 2\n## A\nLunge / 1x5\n# 3\n## A\n// ! ...Squat[ 1 : 1 ]\nPlank / 1x5\n// ...Lunge[3:1]\nPush Up / 1x9\n// ...Squat[1:1]\n\n// Two.\nChin Up / 1x5\n// ...Squat[0:1]\nDeadlift / 1x5 / used: none\n";
    check(
        source,
        &[
            (
                r#"{"kind": "move-week", "week": 1, "to": 2}"#,
                "# 2\n## A\nLunge / 1x5\n# 1\n## A\n// Deep.\nSquat / 1x5\n# 3\n## A\n// ! ...Squat[ 2 : 1 ]\nPlank / 1x5\n// ...Lunge[3:1]\nPush Up / 1x9\n// ...Squat[1:1]\n\n// Two.\nChin Up / 1x5\n// ...Squat[0:1]\nDeadlift / 1x5 / used: none\n",
            ),
            (
                r#"{"kind": "remove-week", "week": 1}"#,
                r#"10:5 "...Squat[ 1 : 1 ]" => Edit(ReuseTargetKept)"#,
            ),
        ],
    );
}

#[test]
fn a_line_that_would_mean_something_else_is_an_error() {
    check(
        "# 1\n## A\n// Deep.\nSquat / 1x5 / progress: lp(5lb)\n// Up.\nPlank / 1x5\nLunge / 1x5 / warmup: 1x5\n# 2\n## A\nSquat / 1x5\nPlank / 1x5\n  Lunge / 1x5 / 60s\nPush Up / 1x9\n",
        &[(
            r#"{"kind": "remove-week", "week": 1}"#,
            "10:0 in week 2 \"Squat\" => Edit(SameMeaning)\n11:0 in week 2 \"Plank\" => Edit(SameMeaning)\n12:2 in week 2 \"Lunge\" => Edit(SameMeaning)",
        )],
    );
    check(
        "# 1\n## A\nSquat / 1x5\nLunge [1-2] / ...Squat\n# 2\n## A\nSquat / 1x8\n",
        &[(
            r#"{"kind": "insert-week", "at": 2, "name": "New", "days": ["A"]}"#,
            r#"4:0 "Lunge [1-2]" => Edit(SameMeaning)"#,
        )],
    );
    check(
        "# 1\n## A\nSquat [1-2] / 1x5\n// ...Squat\n# 2\n## A\n",
        &[(
            r#"{"kind": "remove-week", "week": 1}"#,
            r#"3:0 "Squat [1-2]" => Edit(SameMeaning)"#,
        )],
    );
}

#[test]
fn a_line_that_would_run_on_is_an_error() {
    let source = "# 1\n## A\nSquat / 1x5 / superset: legs \\\n";
    check(
        source,
        &[(
            r#"{"kind": "insert-week", "at": 2, "name": "New", "days": []}"#,
            r#"3:0 in week 1 "Squat" => Edit(SameMeaning)"#,
        )],
    );
    let template = source.replace("1x5", "1x5 / used: none");
    check(
        &template,
        &[(
            r#"{"kind": "insert-week", "at": 2, "name": "New", "days": []}"#,
            r#"3:0 in week 1 "Squat" => Edit(SameMeaning)"#,
        )],
    );
}

fn changed(source: &str, edit: &str, edited: &str) -> Vec<(usize, Option<usize>)> {
    let tree = parse(source).tree;
    let program = Program::from_tree(&tree);
    let resolved = resolve(&program, &known());
    let text = Text::new(&tree);
    let original = Original::new(source, &text);
    let edit = StructureEdit::from_json(&json::parse(edit).unwrap()).unwrap();
    let mut outline = Outline::new(&tree);
    apply(&edit, &mut outline, &original).unwrap();
    let places = references::Places::new(&resolved, &outline);
    let edited = Program::from_tree(&parse(edited).tree);
    let edited = resolve(&edited, &known());
    let line_was = |entry: &Entry| {
        let name = entry.header().unwrap().variants()[0].name();
        let mut lines = source.lines();
        lines
            .position(|line| line.starts_with(name))
            .unwrap_or(usize::MAX)
    };
    let changed = proof::changed(&text, &resolved, &edited, &places, &line_was);
    changed.into_iter().collect()
}

#[test]
fn the_proof_finds_every_difference() {
    let source = "// Go.\n# 1\n// Up.\n## A\nSquat [1-2] / 1x5\nLunge / 1x5\n# 2\n## A\n## B\n";
    let edit = r#"{"kind": "remove-day", "week": 2, "day": 2}"#;
    let none: &[(usize, Option<usize>)] = &[];
    let cases = [
        (
            "// Go.\n# 1\n// Up.\n## A\nSquat [1-2] / 1x5\nLunge / 1x5\n# 2\n## A\n",
            none,
        ),
        (
            "# 1\n// Up.\n## A\nSquat [1-2] / 1x5\nLunge / 1x5\n# 2\n## A\n",
            &[(1, Some(0))],
        ),
        (
            "// Go.\n# 1\n// Up.\n## C\nSquat [1-2] / 1x5\nLunge / 1x5\n# 2\n## A\n",
            &[(3, Some(0))],
        ),
        (
            "// Go.\n# 1\n// Up.\n## A\nSquat [1-2] / 1x5\nLunge / 1x5\n",
            &[(4, Some(1)), (6, Some(1)), (7, Some(1))],
        ),
        (
            "// Go.\n# 1\n// Up.\n## A\nSquat / 1x5\nLunge / 1x5\n# 2\n## A\n",
            &[(4, Some(1))],
        ),
        (
            "// Go.\n# 1\n// Up.\n## A\nSquat [1-2] / 1x5\nLunge / 1x6\n# 2\n## A\n",
            &[(5, Some(0))],
        ),
        (
            "// Go.\n# 1\n// Up.\n## A\nLunge / 1x5\nSquat [1-2] / 1x5\n# 2\n## A\n",
            &[(4, Some(0)), (5, Some(0))],
        ),
        (
            "// Go.\n# 1\n// Up.\n## A\nSquat [1-2] / 1x5\nLunge / 1x5\n# 2\n## A\nPlank / 1x5\n",
            &[(7, Some(1))],
        ),
    ];
    for (edited, expected) in cases {
        assert_eq!(changed(source, edit, edited), expected, "{edited}");
    }
}

#[test]
fn the_proof_compares_the_lines_that_description_reuses_find() {
    let source = "# 1\n## A\nSquat / 1x5\nLunge / 1x5\n// ...Squat\nPlank / 1x5\n# 2\n## A\n## B\n";
    let edit = r#"{"kind": "remove-day", "week": 2, "day": 2}"#;
    let edited = source.replace("## B\n", "");
    assert_eq!(changed(source, edit, &edited), []);
    for other in ["// ...Lunge\n", ""] {
        let edited = edited.replace("// ...Squat\n", other);
        assert_eq!(changed(source, edit, &edited), [(5, Some(0))], "{edited}");
    }
}

#[test]
fn the_proof_compares_templates_but_not_their_order() {
    let source = "# 1\n## A\nSquat / 1x5 / used: none\nLunge / 1x5 / used: none\nPlank / ...Squat\n# 2\n## A\n## B\n";
    let edit = r#"{"kind": "remove-day", "week": 2, "day": 2}"#;
    let none: &[(usize, Option<usize>)] = &[];
    let cases = [
        (
            "# 1\n## A\nLunge / 1x5 / used: none\nSquat / 1x5 / used: none\nPlank / ...Squat\n# 2\n## A\n",
            none,
        ),
        (
            "# 1\n## A\nSquat / 1x5 / used: none\nPlank / ...Squat\n# 2\n## A\n",
            &[(3, Some(0))],
        ),
        (
            "# 1\n## A\nSquat / 1x5 / used: none\nLunge / 1x6 / used: none\nPlank / ...Squat\n# 2\n## A\n",
            &[(3, Some(0))],
        ),
        (
            "# 1\n## A\nSquat / 1x5 / used: none\nLunge / 1x5 / used: none\nPlank / ...Squat\n# 2\n## A\nChin Up / 1x5 / used: none\n",
            &[(6, Some(1))],
        ),
    ];
    for (edited, expected) in cases {
        assert_eq!(changed(source, edit, edited), expected, "{edited}");
    }
}

fn with(fields: &[(String, Value)], (key, value): (&str, Value)) -> Value {
    let mut fields = fields.to_vec();
    fields.push((key.to_owned(), value));
    Value::Object(Object::new(fields).unwrap())
}

#[test]
fn an_edit_reads_from_json() {
    let read = |text: &str| StructureEdit::from_json(&json::parse(text).unwrap());
    let edits = [
        (
            r#"{"kind": "insert-week", "at": 3, "name": "Rest", "days": ["Walk"]}"#,
            StructureEdit::InsertWeek {
                at: 3,
                name: "Rest".to_owned(),
                days: vec!["Walk".to_owned()],
            },
        ),
        (
            r#"{"week": 2, "kind": "remove-week"}"#,
            StructureEdit::RemoveWeek { week: 2 },
        ),
        (
            r#"{"kind": "move-week", "week": 2, "to": 4}"#,
            StructureEdit::MoveWeek { week: 2, to: 4 },
        ),
        (
            r#"{"kind": "insert-day", "week": 1, "at": 2, "name": "Walk"}"#,
            StructureEdit::InsertDay {
                weeks: Weeks::One(1),
                at: 2,
                name: "Walk".to_owned(),
            },
        ),
        (
            r#"{"kind": "remove-day", "week": "every", "day": 2}"#,
            StructureEdit::RemoveDay {
                weeks: Weeks::Every,
                day: 2,
            },
        ),
        (
            r#"{"kind": "move-day", "week": 1, "day": 3, "to": 1}"#,
            StructureEdit::MoveDay {
                weeks: Weeks::One(1),
                day: 3,
                to: 1,
            },
        ),
    ];
    for (text, edit) in &edits {
        assert_eq!(read(text).as_ref(), Ok(edit), "{text}");
    }
    for (text, _) in edits {
        let Value::Object(edit) = json::parse(text).unwrap() else {
            panic!("an edit is an object");
        };
        let mut wrong = vec![with(edit.fields(), ("other", Value::Null))];
        for (key, _) in edit.fields() {
            let others = edit.fields().iter().filter(|(other, _)| other != key);
            let others: Vec<_> = others.cloned().collect();
            wrong.push(with(&others, (key, Value::Null)));
            wrong.push(Value::Object(Object::new(others).unwrap()));
        }
        for value in wrong {
            assert!(StructureEdit::from_json(&value).is_err(), "{value}");
        }
    }
    let errors = [
        ("[]", ": expected an object, found an array"),
        (r#"{"kind": 1}"#, "kind: expected a string, found a number"),
        (
            r#"{"kind": "copy-week"}"#,
            "kind: unknown kind \"copy-week\"; expected `insert-week`, `remove-week`, `move-week`, `insert-day`, `remove-day`, or `move-day`",
        ),
        (r#"{"kind": "remove-week"}"#, ": missing key `week`"),
        (
            r#"{"kind": "remove-week", "week": 0}"#,
            "week: expected a number from 1, found 0",
        ),
        (
            r#"{"kind": "remove-day", "week": "all", "day": 1}"#,
            "week: expected a week number or `\"every\"`, found a string",
        ),
        (
            r#"{"kind": "insert-week", "at": 1, "name": "Rest", "days": ["Walk", null]}"#,
            "days[1]: expected a string, found null",
        ),
    ];
    for (text, expected) in errors {
        let error = read(text).unwrap_err();
        assert_eq!(format!("{}: {}", error.path, error.message), expected);
    }
}
