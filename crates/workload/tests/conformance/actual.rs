//! Serializes `workload`'s public API outputs into the JSON shapes that
//! conformance expectations match against. Every key of each shape is always
//! emitted (using `null` for absent values) so cases can explicitly assert
//! absence.

use workload::json::{Object, Value};
use workload::{
    CustomCall, CustomScript, Description, DescriptionContent, Diagnostic, Header, Increment, Line,
    LineEnding, LineKind, LoadUnit, Modifier, Note, Parse, Position, Progress, PropertyValue, Reps,
    Reuse, Section, SectionKind, SetGroup, SetList,
};

type Fields = Vec<(&'static str, Value)>;

pub(crate) fn actual(parse: &Parse) -> Value {
    let lines = array(parse.tree.lines(), line);
    object(vec![
        ("diagnostics", diagnostics(&parse.errors)),
        ("tree", object(vec![("lines", lines)])),
    ])
}

pub(crate) fn diagnostics(diagnostics: &[Diagnostic]) -> Value {
    array(diagnostics, diagnostic)
}

fn diagnostic(diagnostic: &Diagnostic) -> Value {
    object(vec![
        ("line", diagnostic.line.into()),
        ("column", diagnostic.column.into()),
        ("found", diagnostic.found.as_str().into()),
        ("expected", diagnostic.expected.code().into()),
        ("week", diagnostic.week.into()),
    ])
}

fn line(line: &Line) -> Value {
    let kind = match line.kind() {
        LineKind::FrontMatter => "front-matter",
        LineKind::Blank => "blank",
        LineKind::Week => "week",
        LineKind::Day => "day",
        LineKind::Note => "note",
        LineKind::Description => "description",
        LineKind::Exercise => "exercise",
        other => panic!("the conformance suite does not handle line kind {other:?}"),
    };
    let ending = match line.ending() {
        LineEnding::Eof => "eof",
        LineEnding::Lf => "lf",
        LineEnding::CrLf => "crlf",
    };
    let mut fields = vec![
        ("kind", kind.into()),
        ("text", line.text().into()),
        ("ending", ending.into()),
    ];
    if line.kind() == LineKind::FrontMatter {
        fields.push(("frontMatter", line.front_matter().into()));
    }
    if let Some(exercise) = line.exercise() {
        let sections = array(exercise.sections(), |s| section(line.text(), s));
        fields.push(("header", exercise.header().map(header).into()));
        fields.push(("sections", sections));
    }
    if let Some(annotations) = line.annotations() {
        fields.push((
            "descriptions",
            array(annotations.descriptions(), description),
        ));
        fields.push(("notes", array(annotations.notes(), note)));
    }
    object(fields)
}

fn header(header: &Header) -> Value {
    let variants = array(header.variants(), |variant| {
        object(vec![
            ("name", variant.name().into()),
            ("equipment", variant.equipment().into()),
            ("current", variant.is_current().into()),
        ])
    });
    let position = header.position();
    let weeks = position.and_then(Position::weeks).map(|weeks| {
        object(vec![
            ("first", weeks.first().into()),
            ("last", weeks.last().into()),
        ])
    });
    object(vec![
        ("label", header.label().into()),
        ("variants", variants),
        ("order", position.and_then(Position::order).into()),
        ("weeks", weeks.into()),
    ])
}

fn section(line_text: &str, section: &Section) -> Value {
    let (kind, mut fields) = match section.kind() {
        SectionKind::Sets(sets) => ("sets", set_list_fields(sets)),
        SectionKind::Overrides(overrides) => (
            "overrides",
            vec![(
                "groups",
                array(overrides.groups(), |group| array(group, modifier)),
            )],
        ),
        SectionKind::Reuse(reuse) => ("reuse", reuse_fields(reuse)),
        SectionKind::Property(property) => (
            "property",
            vec![
                ("key", property.key().into()),
                ("value", property_value(property.value())),
            ],
        ),
        SectionKind::Empty => ("empty", vec![]),
        SectionKind::Invalid => ("invalid", vec![]),
        other => panic!("the conformance suite does not handle section kind {other:?}"),
    };
    fields.insert(0, ("text", line_text[section.span()].into()));
    tagged(kind, fields)
}

fn set_list_fields(sets: &SetList) -> Fields {
    vec![
        ("current", sets.is_current().into()),
        ("groups", array(sets.groups(), set_group)),
        (
            "wide",
            array(sets.section_wide(), |group| array(group, modifier)),
        ),
    ]
}

fn set_group(group: &SetGroup) -> Value {
    let second = group.second_count_and_reps().map(|(count, second_reps)| {
        object(vec![
            ("count", count.into()),
            ("marked", group.second_count_is_marked().into()),
            ("reps", reps(second_reps)),
        ])
    });
    object(vec![
        ("count", group.count().into()),
        ("reps", reps(group.reps())),
        ("second", second.into()),
        ("modifiers", array(group.modifiers(), modifier)),
    ])
}

fn reps(reps: Reps) -> Value {
    object(vec![
        ("min", reps.min().into()),
        ("max", reps.max().into()),
        ("amrap", reps.is_amrap().into()),
    ])
}

fn modifier(modifier: &Modifier) -> Value {
    match modifier {
        Modifier::Load(load) => tagged(
            "load",
            vec![
                ("amount", load.amount().as_str().into()),
                ("unit", unit(load.unit()).into()),
                ("asks", load.asks().into()),
            ],
        ),
        Modifier::AskLoad => tagged("ask-load", vec![]),
        Modifier::Rpe(rpe) => tagged(
            "rpe",
            vec![
                ("value", rpe.value().map(|value| value.as_str()).into()),
                ("logs", rpe.logs().into()),
            ],
        ),
        Modifier::Rest(seconds) => tagged("rest", vec![("seconds", (*seconds).into())]),
        Modifier::Timer(timer) => tagged(
            "timer",
            vec![
                ("seconds", timer.seconds().into()),
                ("countsUp", timer.counts_up().into()),
                ("rest", timer.rest().into()),
            ],
        ),
        Modifier::Auto => tagged("auto", vec![]),
        Modifier::Label(text) => tagged("label", vec![("text", text.as_str().into())]),
        other => panic!("the conformance suite does not handle modifier {other:?}"),
    }
}

fn unit(unit: LoadUnit) -> &'static str {
    match unit {
        LoadUnit::Pounds => "lb",
        LoadUnit::Kilograms => "kg",
        LoadUnit::Percent => "%",
    }
}

fn reuse_fields(reuse: &Reuse) -> Fields {
    vec![
        ("label", reuse.label().into()),
        ("name", reuse.name().into()),
        ("equipment", reuse.equipment().into()),
        ("week", reuse.week().into()),
        ("day", reuse.day().into()),
    ]
}

fn property_value(value: &PropertyValue) -> Value {
    match value {
        PropertyValue::Progress(progress) => {
            tagged("progress", vec![("progression", progression(progress))])
        }
        PropertyValue::Update(call) => tagged("update", custom_fields(call)),
        PropertyValue::Warmup(sets) => {
            let sets = sets.as_ref().map(|sets| object(set_list_fields(sets)));
            tagged("warmup", vec![("sets", sets.into())])
        }
        PropertyValue::Superset(group) => tagged("superset", vec![("name", group.name().into())]),
        PropertyValue::Unused => tagged("unused", vec![]),
        PropertyValue::Tags(tags) => {
            let numbers = array(tags.numbers(), |number| (*number).into());
            tagged("tags", vec![("numbers", numbers)])
        }
        other => panic!("the conformance suite does not handle property value {other:?}"),
    }
}

fn progression(progress: &Progress) -> Value {
    match progress {
        Progress::None => tagged("none", vec![]),
        Progress::Linear(lp) => tagged(
            "lp",
            vec![
                ("increase", increment(lp.increase())),
                ("attemptsNeeded", lp.attempts_needed().into()),
                ("currentAttempt", lp.current_attempt().into()),
                ("decrease", lp.decrease().map(increment).into()),
                ("failedAttemptsNeeded", lp.failed_attempts_needed().into()),
                ("currentFailedAttempt", lp.current_failed_attempt().into()),
            ],
        ),
        Progress::Double(dp) => tagged(
            "dp",
            vec![
                ("increase", increment(dp.increase())),
                ("minReps", dp.min_reps().into()),
                ("maxReps", dp.max_reps().into()),
            ],
        ),
        Progress::Sum(sum) => tagged(
            "sum",
            vec![
                ("repsThreshold", sum.reps_threshold().into()),
                ("increase", increment(sum.increase())),
            ],
        ),
        Progress::Custom(call) => tagged("custom", custom_fields(call)),
        other => panic!("the conformance suite does not handle progression {other:?}"),
    }
}

fn increment(increment: &Increment) -> Value {
    object(vec![
        ("amount", increment.value().as_str().into()),
        ("unit", unit(increment.unit()).into()),
    ])
}

fn custom_fields(call: &CustomCall) -> Fields {
    let variables = array(call.variables(), |variable| {
        let value = variable.value();
        let value = object(vec![
            ("amount", value.value().as_str().into()),
            ("unit", value.unit().map(unit).into()),
        ]);
        object(vec![
            ("name", variable.name().into()),
            ("prompts", variable.prompts().into()),
            ("value", value),
        ])
    });
    vec![("variables", variables), ("script", script(call.script()))]
}

fn script(script: &CustomScript) -> Value {
    match script {
        CustomScript::Block(body) => tagged("block", vec![("text", body.as_str().into())]),
        CustomScript::Reuse(reuse) => tagged("reuse", reuse_fields(reuse)),
        other => panic!("the conformance suite does not handle script {other:?}"),
    }
}

fn description(description: &Description) -> Value {
    let lines = description.lines();
    let content = match description.content() {
        DescriptionContent::Text(text) => tagged("text", vec![("text", text.as_str().into())]),
        DescriptionContent::Reuse(reuse) => {
            let mut fields = vec![
                ("column", reuse.column().into()),
                ("text", reuse.text().into()),
            ];
            fields.extend(reuse_fields(reuse.target()));
            tagged("reuse", fields)
        }
        DescriptionContent::Empty => tagged("empty", vec![]),
        other => panic!("the conformance suite does not handle description content {other:?}"),
    };
    object(vec![
        (
            "lines",
            object(vec![
                ("start", lines.start.into()),
                ("end", lines.end.into()),
            ]),
        ),
        ("current", description.is_current().into()),
        ("content", content),
    ])
}

fn note(note: &Note) -> Value {
    object(vec![
        ("line", note.line().into()),
        ("text", note.text().into()),
    ])
}

fn object(fields: Fields) -> Value {
    let fields = fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value));
    Value::Object(Object::new(fields.collect()).expect("a shape has no key twice"))
}

fn tagged(kind: &str, fields: Fields) -> Value {
    let mut all = vec![("kind", kind.into())];
    all.extend(fields);
    object(all)
}

fn array<T>(items: &[T], item: impl Fn(&T) -> Value) -> Value {
    Value::Array(items.iter().map(item).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use workload::json;

    fn output(input: &str) -> Value {
        actual(&workload::parse(input))
    }

    fn assert_output(input: &str, expected: &str) {
        let expected = json::parse(expected).expect("the expectation is valid JSON");
        let mut messages = Vec::new();
        crate::match_expectation(&expected, &output(input), "", &mut messages);
        assert!(messages.is_empty(), "{}", messages.join("\n"));
    }

    fn first_line_sections(input: &str, sections: &str) {
        let expected =
            format!(r#"{{"diagnostics": [], "tree": {{"lines": [{{"sections": {sections}}}]}}}}"#);
        assert_output(input, &expected);
    }

    #[test]
    fn every_key_of_a_shape_is_present() {
        let expected = r##"{
            "diagnostics": [],
            "tree": {"lines": [
                {"kind": "week", "text": "# Base", "ending": "crlf", "descriptions": [], "notes": []},
                {"kind": "note", "text": "/// Film it.", "ending": "lf"},
                {"kind": "blank", "text": "", "ending": "lf"},
                {"kind": "description", "text": "// ! Brace.", "ending": "lf"},
                {
                    "kind": "exercise", "text": "!top: Row | Chin Up, cable [2, 1-4] / !3x8-10+ 60s", "ending": "eof",
                    "header": {
                        "label": "top",
                        "variants": [
                            {"name": "Row", "equipment": null, "current": true},
                            {"name": "Chin Up", "equipment": "cable", "current": false}
                        ],
                        "order": 2,
                        "weeks": {"first": 1, "last": 4}
                    },
                    "sections": [{
                        "kind": "sets", "text": " !3x8-10+ 60s", "current": true,
                        "groups": [{
                            "count": 3,
                            "reps": {"min": 8, "max": 10, "amrap": true},
                            "second": null,
                            "modifiers": [{"kind": "rest", "seconds": 60}]
                        }],
                        "wide": []
                    }],
                    "descriptions": [{
                        "lines": {"start": 3, "end": 4},
                        "current": true,
                        "content": {"kind": "text", "text": "Brace."}
                    }],
                    "notes": [{"line": 1, "text": "Film it."}]
                }
            ]}
        }"##;
        let input = "# Base\r\n/// Film it.\n\n// ! Brace.\n!top: Row | Chin Up, cable [2, 1-4] / !3x8-10+ 60s";
        let expected = json::parse(expected).expect("the expectation is valid JSON");
        assert_eq!(output(input), expected);
    }

    #[test]
    fn a_header_with_no_optional_part_has_null_for_each() {
        let header = r#"{"label": null, "variants": [{"name": "Row", "equipment": null, "current": false}],
            "order": null, "weeks": null}"#;
        let expected =
            format!(r#"{{"tree": {{"lines": [{{"header": {header}, "sections": []}}]}}}}"#);
        assert_output("Row", &expected);
    }

    #[test]
    fn every_modifier_has_its_kind_and_fields() {
        first_line_sections(
            "Row / 3x8 72.5kg+ ?+ @8.5+ 90s 30s+|? auto (top) 3x4 / 20s|40s 80%",
            r#"[
                {"kind": "sets", "groups": [{
                    "second": {"count": 3, "marked": false, "reps": {"min": 4, "max": null, "amrap": false}},
                    "modifiers": [
                        {"kind": "load", "amount": "72.5", "unit": "kg", "asks": true},
                        {"kind": "ask-load"},
                        {"kind": "rpe", "value": "8.5", "logs": true},
                        {"kind": "rest", "seconds": 90},
                        {"kind": "timer", "seconds": 30, "countsUp": true, "rest": null},
                        {"kind": "auto"},
                        {"kind": "label", "text": "top"}
                    ]
                }]},
                {"kind": "overrides", "groups": [[
                    {"kind": "timer", "seconds": 20, "countsUp": false, "rest": 40},
                    {"kind": "load", "amount": "80", "unit": "%", "asks": false}
                ]]}
            ]"#,
        );
    }

    #[test]
    fn every_built_in_progression_has_its_kind_and_fields() {
        first_line_sections(
            "Row / progress: lp(5lb, 2, 1, 10%, 3, 0) / progress: lp(-2.5kg) / progress: dp(2.5kg, 8, 12) / progress: sum(30, 5lb) / progress: none",
            r#"[
                {"kind": "property", "key": "progress", "value": {"kind": "progress", "progression": {
                    "kind": "lp", "increase": {"amount": "5", "unit": "lb"}, "attemptsNeeded": 2,
                    "currentAttempt": 1, "decrease": {"amount": "10", "unit": "%"},
                    "failedAttemptsNeeded": 3, "currentFailedAttempt": 0
                }}},
                {"value": {"progression": {
                    "kind": "lp", "increase": {"amount": "-2.5", "unit": "kg"}, "attemptsNeeded": null,
                    "currentAttempt": null, "decrease": null,
                    "failedAttemptsNeeded": null, "currentFailedAttempt": null
                }}},
                {"value": {"progression": {
                    "kind": "dp", "increase": {"amount": "2.5", "unit": "kg"}, "minReps": 8, "maxReps": 12
                }}},
                {"value": {"progression": {
                    "kind": "sum", "repsThreshold": 30, "increase": {"amount": "5", "unit": "lb"}
                }}},
                {"value": {"progression": {"kind": "none"}}}
            ]"#,
        );
    }

    #[test]
    fn a_custom_call_has_its_variables_and_a_script_tagged_by_kind() {
        first_line_sections(
            "Row / progress: custom(step: 5lb, tries+: 0) {~ state.tries += 1 ~} / update: custom() {...main: Squat, band} / progress: custom() {~~}",
            r#"[
                {"key": "progress", "value": {"kind": "progress", "progression": {
                    "kind": "custom",
                    "variables": [
                        {"name": "step", "prompts": false, "value": {"amount": "5", "unit": "lb"}},
                        {"name": "tries", "prompts": true, "value": {"amount": "0", "unit": null}}
                    ],
                    "script": {"kind": "block", "text": " state.tries += 1 "}
                }}},
                {"key": "update", "value": {
                    "kind": "update",
                    "variables": [],
                    "script": {"kind": "reuse", "label": "main", "name": "Squat", "equipment": "band", "week": null, "day": null}
                }},
                {"value": {"progression": {"kind": "custom", "variables": [], "script": {"kind": "block", "text": ""}}}}
            ]"#,
        );
    }

    #[test]
    fn every_other_property_has_its_kind_and_fields() {
        first_line_sections(
            "Row / warmup: none / warmup: 1x5 50% / superset: arms / used: none / id: tags(1, 2)",
            r#"[
                {"key": "warmup", "value": {"kind": "warmup", "sets": null}},
                {"key": "warmup", "value": {"kind": "warmup", "sets": {"current": false, "groups": [{
                    "count": 1, "modifiers": [{"kind": "load", "amount": "50", "unit": "%"}]
                }]}}},
                {"key": "superset", "value": {"kind": "superset", "name": "arms"}},
                {"key": "used", "value": {"kind": "unused"}},
                {"key": "id", "value": {"kind": "tags", "numbers": [1, 2]}}
            ]"#,
        );
    }

    #[test]
    fn a_reuse_section_and_an_invalid_section_have_their_kinds() {
        let expected = r#"{
            "tree": {"lines": [{"sections": [
                {"kind": "reuse", "text": " ...Squat, band[3] ", "label": null, "name": "Squat", "equipment": "band", "week": null, "day": 3},
                {"kind": "invalid", "text": " 3x"}
            ]}]}
        }"#;
        assert_output("Lunge / ...Squat, band[3] / 3x", expected);
    }

    #[test]
    fn every_description_content_has_its_kind() {
        let expected = r#"{
            "diagnostics": [],
            "tree": {"lines": [{}, {}, {}, {}, {}, {"descriptions": [
                {"lines": {"start": 0, "end": 1}, "current": false, "content": {"kind": "empty"}},
                {"content": {"kind": "reuse", "label": null, "name": "Row", "equipment": null, "week": null, "day": null}},
                {"content": {"kind": "text", "text": "...Row[1] now"}}
            ]}]}
        }"#;
        assert_output("//\n\n// ...Row\n\n// ...Row[1] now\nCurl", expected);
    }
}
