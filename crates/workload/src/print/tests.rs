use std::collections::BTreeMap;
use std::fs;
use std::path::Path as FilePath;

use super::*;
use crate::json::{self, Object};
use crate::model::Program;
use crate::model::json::tests::inputs;
use crate::testing::known;
use crate::{Progress, PropertyValue, ResolvedDay, ResolvedWeek, parse, resolve};

const PIECES: [(&str, &str); 24] = [
    (
        r#"{"kind": "header", "label": "tempo", "variants": [
            {"name": "Sissy Squat", "equipment": "plate, held", "current": false},
            {"name": "Pistol Squat", "equipment": null, "current": true}
        ], "order": 3, "weeks": {"first": 2, "last": 5}}"#,
        "tempo: Sissy Squat, plate, held | !Pistol Squat [3, 2-5]",
    ),
    (
        r#"{"kind": "header", "label": null, "variants": [
            {"name": "Dip", "equipment": null, "current": false}
        ], "order": null, "weeks": {"first": 1, "last": 1}}"#,
        "Dip [1-1]",
    ),
    (
        r#"{"kind": "header", "label": null, "variants": [
            {"name": "Dip", "equipment": "a:b", "current": false}
        ], "order": 0, "weeks": null}"#,
        ": Dip, a:b [0]",
    ),
    (
        r#"{"kind": "sets", "current": true, "groups": [
            {"count": 2, "reps": {"min": 4, "max": 6, "amrap": true},
             "second": {"count": 1, "marked": true, "reps": {"min": 9, "max": null, "amrap": false}},
             "modifiers": [
                {"kind": "load", "amount": "62.50", "unit": "kg", "asks": true},
                {"kind": "rpe", "value": "7.5", "logs": true},
                {"kind": "timer", "seconds": 20, "countsUp": true, "rest": null},
                {"kind": "auto"},
                {"kind": "label", "text": "ramp up"}
             ]},
            {"count": 1, "reps": {"min": 5, "max": null, "amrap": false},
             "second": {"count": 2, "marked": false, "reps": {"min": 3, "max": null, "amrap": false}},
             "modifiers": []}
        ], "wide": [
            [{"kind": "ask-load"}, {"kind": "rest", "seconds": 45}],
            [{"kind": "rpe", "value": null, "logs": true}]
        ]}"#,
        "!2x4-6+ 1+x9 62.50kg+ @7.5+ 20s+|? auto (ramp up), 1x5 2x3, ?+ 45s, @+",
    ),
    (
        r#"{"kind": "overrides", "groups": [
            [{"kind": "load", "amount": "-5", "unit": "lb", "asks": false}],
            [{"kind": "timer", "seconds": 40, "countsUp": false, "rest": 15}, {"kind": "auto"}]
        ]}"#,
        "-5lb, 40s|15s auto",
    ),
    (
        r#"{"kind": "reuse", "label": "heavy", "name": "Yoke Walk", "equipment": "frame", "week": 2, "day": 1}"#,
        "...heavy: Yoke Walk, frame[2:1]",
    ),
    (
        r#"{"kind": "reuse", "label": null, "name": "Yoke Walk", "equipment": null, "week": 4, "day": null}"#,
        "...Yoke Walk[4:_]",
    ),
    (
        r#"{"kind": "property", "key": "superset", "value": {"kind": "superset", "name": "B 2"}}"#,
        "superset: B 2",
    ),
    (
        r#"{"kind": "property", "key": "warmup", "value": {"kind": "warmup", "sets": null}}"#,
        "warmup: none",
    ),
    (
        r#"{"kind": "property", "key": "warmup", "value": {"kind": "warmup", "sets": {
            "current": false,
            "groups": [{"count": 2, "reps": {"min": 5, "max": null, "amrap": false}, "second": null,
                "modifiers": [{"kind": "load", "amount": "55", "unit": "%", "asks": false}]}],
            "wide": []
        }}}"#,
        "warmup: 2x5 55%",
    ),
    (
        r#"{"kind": "property", "key": "progress", "value": {"kind": "progress", "progression": {"kind": "none"}}}"#,
        "progress: none",
    ),
    (
        r#"{"kind": "property", "key": "progress", "value": {"kind": "progress", "progression": {
            "kind": "lp", "increase": {"amount": "1.25", "unit": "kg"},
            "attemptsNeeded": 2, "currentAttempt": 1, "decrease": {"amount": "7.5", "unit": "%"},
            "failedAttemptsNeeded": 3, "currentFailedAttempt": -1
        }}}"#,
        "progress: lp(1.25kg, 2, 1, 7.5%, 3, -1)",
    ),
    (
        r#"{"kind": "property", "key": "progress", "value": {"kind": "progress", "progression": {
            "kind": "lp", "increase": {"amount": "5", "unit": "lb"},
            "attemptsNeeded": null, "currentAttempt": null, "decrease": null,
            "failedAttemptsNeeded": null, "currentFailedAttempt": null
        }}}"#,
        "progress: lp(5lb)",
    ),
    (
        r#"{"kind": "property", "key": "progress", "value": {"kind": "progress", "progression": {
            "kind": "dp", "increase": {"amount": "2", "unit": "kg"}, "minReps": 6, "maxReps": 9
        }}}"#,
        "progress: dp(2kg, 6, 9)",
    ),
    (
        r#"{"kind": "property", "key": "progress", "value": {"kind": "progress", "progression": {
            "kind": "sum", "repsThreshold": 27, "increase": {"amount": "3", "unit": "%"}
        }}}"#,
        "progress: sum(27, 3%)",
    ),
    (
        r#"{"kind": "line",
            "header": {"label": null, "variants": [{"name": "Dip", "equipment": null, "current": false}],
                "order": null, "weeks": null},
            "sections": [
                {"kind": "reuse", "label": null, "name": "Push Press", "equipment": null, "week": null, "day": 2},
                {"kind": "overrides", "groups": [[{"kind": "rest", "seconds": 75}]]}
            ]}"#,
        "Dip / ...Push Press[2] / 75s",
    ),
    (r#"{"kind": "week", "name": "Peak: 1"}"#, "# Peak: 1"),
    (r#"{"kind": "day", "name": ""}"#, "##"),
    (
        r#"{"kind": "description", "above": "exercise", "current": true,
            "content": {"kind": "text", "text": "Elbows in.\n\n  Slow down."}}"#,
        "// ! Elbows in.\n//\n//   Slow down.",
    ),
    (
        r#"{"kind": "description", "above": "exercise", "current": false,
            "content": {"kind": "reuse", "label": null, "name": "Dip", "equipment": null, "week": 1, "day": 2}}"#,
        "// ...Dip[1:2]",
    ),
    (
        r#"{"kind": "description", "above": "heading", "current": false,
            "content": {"kind": "text", "text": "! Test week\n...then rest"}}"#,
        "// ! Test week\n// ...then rest",
    ),
    (
        r#"{"kind": "description", "above": "exercise", "current": true, "content": {"kind": "empty"}}"#,
        "// !",
    ),
    (
        r#"{"kind": "note", "text": "Try a wider grip"}"#,
        "/// Try a wider grip",
    ),
    (
        r#"{"kind": "set-variations", "variations": [
            {"variation": 1, "current": false, "sets": [
                {"set": 1, "reps": {"min": 5, "max": 7, "amrap": false}, "load": {"amount": "40", "unit": "kg"},
                 "asksLoad": true, "rpe": {"value": "8", "logs": false}, "timer": {"seconds": 30, "countsUp": true},
                 "rest": 60, "auto": true, "label": "top"},
                {"set": 2, "reps": {"min": 5, "max": null, "amrap": false}, "load": null,
                 "asksLoad": true, "rpe": null, "timer": {"seconds": 30, "countsUp": false},
                 "rest": null, "auto": false, "label": null},
                {"set": 3, "reps": {"min": 5, "max": null, "amrap": false}, "load": null,
                 "asksLoad": true, "rpe": null, "timer": {"seconds": 30, "countsUp": false},
                 "rest": null, "auto": false, "label": null},
                {"set": 4, "reps": {"min": 5, "max": null, "amrap": true}, "load": null,
                 "asksLoad": false, "rpe": {"value": null, "logs": true}, "timer": null,
                 "rest": 90, "auto": false, "label": null}
            ]},
            {"variation": 2, "current": true, "sets": []}
        ]}"#,
        "1x5-7 40kg+ @8 30s+|60s auto (top), 2x5 ?+ 30s|?, 1x5+ @+ 90s / !0x1",
    ),
];

fn piece(text: &str) -> Value {
    json::parse(text).expect("the test's piece is JSON")
}

#[test]
fn each_kind_of_piece_prints_in_one_layout() {
    for (json, text) in PIECES {
        assert_eq!(print(&piece(json)).as_deref(), Ok(text));
    }
}

fn edited(value: &Value, path: &str, edit: &dyn Fn(&Value) -> Vec<Value>) -> Vec<(String, Value)> {
    let mut all: Vec<_> = edit(value)
        .into_iter()
        .map(|new| (path.to_owned(), new))
        .collect();
    match value {
        Value::Object(object) => {
            for (at, (key, field)) in object.fields().iter().enumerate() {
                let path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                all.extend(edited(field, &path, edit).into_iter().map(|(path, new)| {
                    let mut fields = object.fields().to_vec();
                    fields[at].1 = new;
                    (
                        path,
                        Value::Object(Object::new(fields).expect("no key is repeated")),
                    )
                }));
            }
        }
        Value::Array(items) => {
            for (at, item) in items.iter().enumerate() {
                all.extend(
                    edited(item, &format!("{path}[{at}]"), edit)
                        .into_iter()
                        .map(|(path, new)| {
                            let mut items = items.clone();
                            items[at] = new;
                            (path, Value::Array(items))
                        }),
                );
            }
        }
        _ => {}
    }
    all
}

#[test]
fn a_value_of_another_type_is_an_error_at_its_path() {
    let retyped = |value: &Value| {
        vec![match value {
            Value::Bool(_) => 1_u32.into(),
            _ => true.into(),
        }]
    };
    for (json, _) in PIECES {
        for (path, wrong) in edited(&piece(json), "", &retyped) {
            let error = print(&wrong).expect_err("the piece is rejected");
            assert_eq!(error.path, path, "{wrong}");
        }
    }
}

#[test]
fn a_key_that_is_missing_or_unknown_is_an_error() {
    let rekeyed = |value: &Value| {
        let Value::Object(object) = value else {
            return Vec::new();
        };
        let fields = object.fields();
        let mut more = fields.to_vec();
        more.push(("span".to_owned(), Value::Null));
        [more, fields[1..].to_vec()]
            .into_iter()
            .map(|fields| Value::Object(Object::new(fields).expect("no key is repeated")))
            .collect()
    };
    for (json, _) in PIECES {
        for (path, reshaped) in edited(&piece(json), "", &rekeyed) {
            let error = print(&reshaped).expect_err("the piece is rejected");
            assert!(error.path.starts_with(&path), "{reshaped} {error}");
        }
    }
}

fn refused(json: &str) -> (String, String) {
    let error = print(&piece(json)).expect_err("the piece is rejected");
    (error.path, error.message)
}

#[test]
fn a_piece_whose_text_would_read_back_as_something_else_is_an_error() {
    let header = |label: &str, name: &str| {
        format!(
            r#"{{"kind": "header", "label": {label}, "variants": [{{"name": "Dip", "equipment": null, "current": false}}, {{"name": "{name}", "equipment": null, "current": false}}], "order": null, "weeks": null}}"#
        )
    };
    let superset = |name: &str| {
        format!(
            r#"{{"kind": "property", "key": "superset", "value": {{"kind": "superset", "name": "{name}"}}}}"#
        )
    };
    let description = |fields: &str| format!(r#"{{"kind": "description", {fields}}}"#);
    let variations =
        |items: &str| format!(r#"{{"kind": "set-variations", "variations": [{items}]}}"#);
    for (json, path) in [
        (header("null", "Dip #2"), ""),
        (header(r#""""#, "Row"), "label"),
        (header("null", "Row "), "variants[1].name"),
        (header("null", r"Row\nCurl"), "variants[1].name"),
        (superset("B / 9s"), "value.name"),
        (superset(r"B\nCurl"), "value.name"),
        (superset("B (2)"), ""),
        (superset(""), ""),
        (r#"{"kind": "overrides", "groups": []}"#.to_owned(), "kind"),
        (
            r#"{"kind": "week", "name": "Peak\n## Day"}"#.to_owned(),
            "name",
        ),
        (r#"{"kind": "week", "name": "Peak\r"}"#.to_owned(), "name"),
        (
            r#"{"kind": "note", "text": "Left\nRight"}"#.to_owned(),
            "text",
        ),
        (r#"{"kind": "note", "text": "Left\r"}"#.to_owned(), "text"),
        (
            description(r#""above": "heading", "current": true, "content": {"kind": "empty"}"#),
            "current",
        ),
        (
            description(
                r#""above": "exercise", "current": false, "content": {"kind": "text", "text": "! Left"}"#,
            ),
            "current",
        ),
        (
            description(
                r#""above": "exercise", "current": false, "content": {"kind": "text", "text": " Left"}"#,
            ),
            "content.text",
        ),
        (
            description(
                r#""above": "exercise", "current": false, "content": {"kind": "text", "text": "...Dip"}"#,
            ),
            "content.kind",
        ),
        (
            description(
                r#""above": "exercise", "current": false, "content": {"kind": "reuse", "label": null, "name": "Dip", "equipment": null, "week": 2, "day": null}"#,
            ),
            "content.kind",
        ),
        (variations(""), "variations"),
        (
            variations(r#"{"variation": 2, "current": true, "sets": []}"#),
            "variations[0].variation",
        ),
        (
            variations(r#"{"variation": 1, "current": false, "sets": []}"#),
            "variations[0].current",
        ),
        (
            variations(
                r#"{"variation": 1, "current": true, "sets": []}, {"variation": 2, "current": true, "sets": []}"#,
            ),
            "variations[0].current",
        ),
    ] {
        assert_eq!(refused(&json).0, path, "{json}");
    }
}

#[test]
fn an_error_says_what_the_text_would_be() {
    let message = |json: &str| refused(json).1;
    assert_eq!(
        message(r#"{"kind": "note", "text": "Left\r"}"#),
        r#"does not match the text, which gives "Left"; the text would be "/// Left\r""#
    );
    assert_eq!(
        message(
            r#"{"kind": "sets", "current": false, "groups": [], "wide": [[{"kind": "label", "text": "a (b)"}]]}"#
        ),
        r#"expected `)` to close the set label, found " "; the text would be "(a (b))""#
    );
}

#[test]
fn a_kind_that_is_not_printed_is_an_error_that_names_those_that_are() {
    let progress = r#"{"kind": "property", "key": "progress", "value": {"kind": "progress", "progression": {"kind": "custom"}}}"#;
    for (json, path, message) in [
        (
            r#"{"kind": "program"}"#,
            "kind",
            "`program` can't be printed here; expected `header`, `sets`, `overrides`, `reuse`, `property`, `line`, `week`, `day`, `description`, `note`, or `set-variations`",
        ),
        (
            r#"{"kind": "line", "header": {"label": null, "variants": [], "order": null, "weeks": null}, "sections": [{"kind": "empty"}]}"#,
            "sections[0].kind",
            "`empty` can't be printed here; expected `sets`, `overrides`, `reuse`, or `property`",
        ),
        (
            r#"{"kind": "property", "key": "used", "value": {"kind": "unused"}}"#,
            "value.kind",
            "`unused` can't be printed here; expected `progress`, `warmup`, or `superset`",
        ),
        (
            progress,
            "value.progression.kind",
            "`custom` can't be printed here; expected `none`, `lp`, `dp`, or `sum`",
        ),
        (
            r#"{"kind": "overrides", "groups": [[{"kind": "tempo"}]]}"#,
            "groups[0][0].kind",
            "`tempo` can't be printed here; expected `load`, `ask-load`, `rpe`, `rest`, `timer`, `auto`, or `label`",
        ),
        (
            r#"{"kind": "description", "above": "exercise", "current": false, "content": {"kind": "html"}}"#,
            "content.kind",
            "`html` can't be printed here; expected `text`, `reuse`, or `empty`",
        ),
        (
            r#"{"kind": "description", "above": "day", "current": false, "content": {"kind": "empty"}}"#,
            "above",
            "expected `exercise` or `heading`, found `day`",
        ),
        (
            r#"{"kind": "overrides", "groups": [[{"kind": "load", "amount": "5", "unit": "st", "asks": false}]]}"#,
            "groups[0][0].unit",
            "expected `lb`, `kg`, or `%`, found `st`",
        ),
    ] {
        assert_eq!(refused(json), (path.to_owned(), message.to_owned()));
    }
}

#[test]
fn a_null_argument_of_lp_before_a_later_one_is_an_error_at_its_path() {
    let arguments = [
        ("attemptsNeeded", "2", "2"),
        ("currentAttempt", "1", "1"),
        ("decrease", r#"{"amount": "5", "unit": "%"}"#, "5%"),
        ("failedAttemptsNeeded", "3", "3"),
        ("currentFailedAttempt", "0", "0"),
    ];
    let mut gaps = 0;
    for pattern in 0..32_u32 {
        let given = |at: usize| pattern >> at & 1 == 1;
        let fields = arguments.iter().enumerate().map(|(at, (key, json, _))| {
            let json = if given(at) { json } else { "null" };
            format!(r#""{key}": {json}"#)
        });
        let fields = fields.collect::<Vec<_>>().join(", ");
        let lp = format!(
            r#"{{"kind": "property", "key": "progress", "value": {{"kind": "progress", "progression": {{"kind": "lp", "increase": {{"amount": "5", "unit": "lb"}}, {fields}}}}}}}"#
        );
        let gap = (0..5).find(|&at| !given(at) && (at..5).any(given));
        let Some(gap) = gap else {
            let texts = arguments.iter().enumerate();
            let texts = texts.filter(|&(at, _)| given(at));
            let texts: String = texts.map(|(_, (_, _, text))| format!(", {text}")).collect();
            assert_eq!(print(&piece(&lp)), Ok(format!("progress: lp(5lb{texts})")));
            continue;
        };
        let later = (gap..5).find(|&at| given(at)).expect("a later argument");
        let path = format!("value.progression.{}", arguments[gap].0);
        let message = format!(
            "is null, but `{}`, a later argument of `lp`, isn't",
            arguments[later].0
        );
        assert_eq!(refused(&lp), (path, message));
        gaps += 1;
    }
    assert_eq!(gaps, 26);
}

#[test]
fn a_number_that_its_field_cannot_hold_is_an_error_at_its_path() {
    for token in ["1e2", "1.5", "-0", "4294967296", "-2147483649"] {
        let replaced = |value: &Value| match value {
            Value::Number(_) => vec![piece(token)],
            _ => Vec::new(),
        };
        for (json, _) in PIECES {
            for (path, wrong) in edited(&piece(json), "", &replaced) {
                let error = print(&wrong).expect_err("the piece is rejected");
                assert_eq!(error.path, path, "{wrong}");
                let found = format!(", found {token}");
                assert!(error.message.ends_with(&found), "{wrong} {error}");
            }
        }
    }
}

#[test]
fn a_set_variation_and_a_set_count_from_1() {
    let variations = |variation: u32, set: u32| {
        format!(
            r#"{{"kind": "set-variations", "variations": [{{"variation": {variation}, "current": true, "sets": [{{"set": {set}, "reps": {{"min": 5, "max": null, "amrap": false}}, "load": null, "asksLoad": false, "rpe": null, "timer": null, "rest": null, "auto": false, "label": null}}]}}]}}"#
        )
    };
    let message = "expected a number from 1, found 0".to_owned();
    for (json, path) in [
        (variations(0, 1), "variations[0].variation"),
        (variations(1, 0), "variations[0].sets[0].set"),
    ] {
        assert_eq!(refused(&json), (path.to_owned(), message.clone()));
    }
}

#[test]
fn a_note_with_no_text_prints_as_its_marker_alone() {
    let note = piece(r#"{"kind": "note", "text": ""}"#);
    assert_eq!(print(&note).as_deref(), Ok("///"));
}

#[test]
fn a_note_with_a_line_break_is_an_error_that_gives_the_text_of_its_first_line() {
    let (path, message) = refused(r#"{"kind": "note", "text": "Brace\nCurl / 2x5"}"#);
    assert_eq!(path, "text");
    assert_eq!(
        message,
        r#"does not match the text, which gives "Brace"; the text would be "/// Brace\nCurl / 2x5""#
    );
}

#[test]
fn a_syntax_error_is_the_reason_only_where_the_value_that_differs_failed_to_parse() {
    let superset = |name: &str| {
        format!(
            r#"{{"kind": "property", "key": "superset", "value": {{"kind": "superset", "name": "{name}"}}}}"#
        )
    };
    let line = |name: &str, sections: &[&str]| {
        let sections = sections.join(", ");
        format!(
            r#"{{"kind": "line", "header": {{"label": null, "variants": [{{"name": "{name}", "equipment": null, "current": false}}], "order": null, "weeks": null}}, "sections": [{sections}]}}"#
        )
    };
    let labeled = |label: &str| {
        format!(
            r#"{{"kind": "set-variations", "variations": [{{"variation": 1, "current": true, "sets": [{{"set": 1, "reps": {{"min": 5, "max": null, "amrap": false}}, "load": null, "asksLoad": false, "rpe": null, "timer": null, "rest": null, "auto": false, "label": "{label}"}}]}}]}}"#
        )
    };
    let warmup = r#"{"kind": "property", "key": "warmup", "value": {"kind": "warmup", "sets": {"current": false, "groups": [], "wide": [[{"kind": "auto"}]]}}}"#;
    let invalid = &superset("B (2)");
    let syntax = r#"expected a superset group name, found "(""#;
    let gives = |value: &str| format!("does not match the text, which gives {value}");
    for (json, path, reason) in [
        (
            r#"{"kind": "week", "name": "Peak\nRow / 3x"}"#.to_owned(),
            "name",
            gives(r#""Peak""#),
        ),
        (superset("A / 3x"), "value.name", gives(r#""A""#)),
        (superset("A / 3x8"), "value.name", gives(r#""A""#)),
        (invalid.clone(), "", syntax.to_owned()),
        (
            line("Row ", &[invalid]),
            "header.variants[0].name",
            gives(r#""Row""#),
        ),
        (line("Row", &[invalid]), "sections[0]", syntax.to_owned()),
        (
            line("Row", &[warmup, invalid]),
            "sections[0].value.sets",
            gives("null"),
        ),
        (
            line("Row", &[&superset("A"), invalid]),
            "sections[1]",
            syntax.to_owned(),
        ),
        (
            line("Row #2", &[invalid]),
            "header",
            r##"expected a name without `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `|`, or `!`, found "#""##
                .to_owned(),
        ),
        (
            labeled("a (b)"),
            "variations",
            r#"expected `)` to close the set label, found " ""#.to_owned(),
        ),
        (
            labeled(r"a)\nRow / 3x ("),
            "variations[0].sets[0].label",
            gives(r#""a""#),
        ),
    ] {
        let (at, message) = refused(&json);
        let (found, _) = message
            .split_once("; the text would be ")
            .expect("the message quotes the text");
        assert_eq!((at.as_str(), found), (path, reason.as_str()), "{json}");
    }
}

#[test]
fn a_text_that_prints_changes_nothing_around_it() {
    const INSERTED: [&str; 20] = [
        "/", "\n", "\r", "\\", " \\", "#", "//", "!", "|", ":", ",", "[1]", "{~", "~}", "(", ")",
        "...", " ", "\u{a0}", "0",
    ];
    let inserted = |value: &Value| {
        let Value::String(text) = value else {
            return Vec::new();
        };
        let both_ends =
            |inserted: &&str| [format!("{inserted}{text}"), format!("{text}{inserted}")];
        INSERTED
            .iter()
            .flat_map(both_ends)
            .map(Value::String)
            .collect()
    };
    let mut printed = 0;
    for (json, _) in PIECES {
        for (_, piece) in edited(&piece(json), "", &inserted) {
            let Ok(text) = print(&piece) else { continue };
            let line = match kind(&piece, &Path::Root).expect("a piece has a kind") {
                "header" | "line" => format!("{text} / 3x3"),
                "week" | "day" | "description" | "note" => format!("{text}\nRow / 3x3"),
                _ => format!("Row / {text} / 3x3"),
            };
            let parse = parse(&format!("Row / 1x1\n{line}\nRow / 2x2\n"));
            assert_eq!(parse.errors, [], "{text:?}");
            let [first, .., spliced, last] = parse.tree.lines() else {
                panic!("{text:?}")
            };
            assert_eq!(
                (first.text(), last.text()),
                ("Row / 1x1", "Row / 2x2"),
                "{text:?}"
            );
            let sections = spliced.exercise().expect("an exercise line").sections();
            let texts = sections
                .last()
                .map(|section| &spliced.text()[section.span()]);
            assert_eq!(texts, Some(" 3x3"), "{text:?}");
            printed += 1;
        }
    }
    assert!(printed > 300, "{printed}");
}

fn displayed(section: &Section) -> Option<String> {
    match section.kind() {
        SectionKind::Sets(list) => Some(list.to_string()),
        SectionKind::Overrides(values) => Some(values.to_string()),
        SectionKind::Reuse(reuse) => Some(reuse.to_string()),
        SectionKind::Property(property) => match property.value() {
            PropertyValue::Progress(Progress::Custom(_)) => None,
            PropertyValue::Progress(_) | PropertyValue::Warmup(_) | PropertyValue::Superset(_) => {
                Some(property.to_string())
            }
            _ => None,
        },
        _ => None,
    }
}

fn pieces(line: &Line) -> Vec<(Value, Option<String>)> {
    let mut pieces = Vec::new();
    if let Some((exercise, header)) = line
        .exercise()
        .and_then(|line| Some((line, line.header()?)))
    {
        let printed = exercise.sections().iter();
        let printed =
            printed.filter_map(|section| Some((section_piece(section), displayed(section)?)));
        let (sections, mut texts): (Vec<_>, Vec<_>) = printed.unzip();
        pieces.extend(
            sections
                .iter()
                .cloned()
                .zip(texts.iter().cloned().map(Some)),
        );
        texts.insert(0, header.to_string());
        let nested = ("header", encode::object(header_fields(header)));
        let piece = tagged("line", vec![nested, ("sections", Value::Array(sections))]);
        pieces.push((piece, Some(texts.join(" / "))));
        pieces.push((
            tagged("header", header_fields(header)),
            Some(header.to_string()),
        ));
    }
    let (heading, above) = match line.kind() {
        LineKind::Week => (Some("week"), "heading"),
        LineKind::Day => (Some("day"), "heading"),
        _ => (None, "exercise"),
    };
    let name = heading_name(line.text());
    pieces.extend(heading.map(|kind| (tagged(kind, vec![("name", name.into())]), None)));
    let annotations = line.annotations();
    let descriptions = annotations
        .map_or(&[][..], Annotations::descriptions)
        .iter();
    pieces.extend(descriptions.map(|description| {
        let fields = vec![
            ("above", above.into()),
            ("current", description.is_current().into()),
            ("content", content_piece(description)),
        ];
        (tagged("description", fields), None)
    }));
    let notes = annotations.map_or(&[][..], Annotations::notes).iter();
    pieces.extend(notes.map(|note| (tagged("note", vec![("text", note.text().into())]), None)));
    pieces
}

#[test]
fn every_piece_of_every_conformance_input_prints_and_reads_back_as_itself() {
    let mut found = Vec::new();
    let folder = FilePath::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    inputs(&folder, &mut found);
    let mut counts = BTreeMap::new();
    for path in found {
        let source = fs::read_to_string(&path).expect("the input can be read");
        let tree = parse(&source).tree;
        let mut pieces: Vec<_> = tree.lines().iter().flat_map(pieces).collect();
        let program = Program::from_tree(&tree);
        let known = known();
        let resolved = resolve(&program, &known);
        let days = resolved.weeks().iter().flat_map(ResolvedWeek::days);
        pieces.extend(days.flat_map(ResolvedDay::exercises).map(|exercise| {
            let variations = set_variations(&exercise.set_variations());
            (
                tagged("set-variations", vec![("variations", variations)]),
                None,
            )
        }));
        for (piece, displayed) in pieces {
            let text = print(&piece)
                .unwrap_or_else(|error| panic!("{}: {piece}: {error}", path.display()));
            assert_eq!(displayed.unwrap_or_else(|| text.clone()), text);
            let kind = kind(&piece, &Path::Root)
                .expect("a piece has a kind")
                .to_owned();
            *counts.entry(kind).or_insert(0) += 1;
        }
    }
    let least = [
        ("day", 1500),
        ("description", 200),
        ("header", 1800),
        ("line", 1800),
        ("note", 5),
        ("overrides", 70),
        ("property", 270),
        ("reuse", 200),
        ("set-variations", 1700),
        ("sets", 1400),
        ("week", 1300),
    ];
    assert_eq!(counts.len(), least.len(), "{counts:?}");
    for (kind, count) in least {
        assert!(counts[kind] >= count, "{kind}: {counts:?}");
    }
}
