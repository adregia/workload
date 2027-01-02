//! Serializes a [`Program`] to JSON. Encoding helpers follow the schema
//! documented on [`Program::to_json`], descending from the program root to its
//! leaf nodes.
//!
//! The schema is Workload's own. (Our own choice.) Leaf shapes match the
//! conformance suite's tree JSON, so set groups, modifiers, and reuse
//! references use identical object structures in both.

pub(crate) mod decode;

pub use decode::JsonError;

use super::{
    Day, Description, Entry, FrontMatter, Heading, Location, Note, Program, Section, Span, Week,
};
use crate::json::{Object, Value};
use crate::{
    CustomCall, CustomScript, Decimal, DescriptionContent, Header, Increment, LoadUnit, Modifier,
    Position, Progress, PropertyValue, Reps, Reuse, SectionKind, SetGroup, SetList, StateVariable,
    Variant,
};

pub(crate) type Fields = Vec<(&'static str, Value)>;

impl Program {
    /// Serializes the program to JSON so tooling in any language can consume
    /// it.
    ///
    /// Object keys use camelCase, and every key defined for a shape is always
    /// present (using `null` for absent optional values). Tagged variants are
    /// objects whose first key is `kind`. Decimals are encoded as strings
    /// preserving the exact digits as written (such as `"2.50"`) for
    /// platform-independent parsing, while whole numbers are JSON numbers.
    ///
    /// ```text
    /// Program      { frontMatter: FrontMatter | null, weeks: [Week] }
    /// FrontMatter  { span: Span, text }
    /// Week         { heading: Heading | null, days: [Day] }
    /// Day          { heading: Heading | null, entries: [Entry] }
    /// Heading      { name, span: Span, descriptions: [Description], notes: [Note] }
    /// Span         { start: Location, end: Location }
    /// Location     { line, column }
    /// Entry        { span: Span, header: Header | null, headerText, headerSpan: Span,
    ///                sections: [Section], descriptions: [Description], notes: [Note] }
    /// Header       { label, variants: [{ name, equipment, current }], order,
    ///                weeks: { first, last } | null }
    /// Section      { kind, span: Span, text } and, by kind:
    ///                "sets"       current, groups: [SetGroup], wide: [[Modifier]]
    ///                "overrides"  groups: [[Modifier]]
    ///                "reuse"      label, name, equipment, week, day
    ///                "property"   key, value: Value
    ///                "empty"      nothing more
    ///                "invalid"    nothing more
    /// SetGroup     { count, reps: Reps, second: { count, marked, reps: Reps } | null,
    ///                modifiers: [Modifier] }
    /// Reps         { min, max, amrap }
    /// Modifier     { kind } and, by kind:
    ///                "load"       amount, unit: "lb" | "kg" | "%", asks
    ///                "ask-load"   nothing more
    ///                "rpe"        value: Decimal | null, logs
    ///                "rest"       seconds
    ///                "timer"      seconds, countsUp, rest
    ///                "auto"       nothing more
    ///                "label"      text
    /// Value        { kind } and, by kind:
    ///                "progress"   progression: Progression
    ///                "update"     variables: [Variable], script: Script
    ///                "warmup"     sets: { current, groups: [SetGroup],
    ///                             wide: [[Modifier]] } | null
    ///                "superset"   name
    ///                "unused"     nothing more
    ///                "tags"       numbers
    /// Progression  { kind } and, by kind:
    ///                "none"       nothing more
    ///                "lp"         increase: Amount, attemptsNeeded, currentAttempt,
    ///                             decrease: Amount | null, failedAttemptsNeeded,
    ///                             currentFailedAttempt
    ///                "dp"         increase: Amount, minReps, maxReps
    ///                "sum"        repsThreshold, increase: Amount
    ///                "custom"     variables: [Variable], script: Script
    /// Amount       { amount, unit }
    /// Variable     { name, prompts, value: { amount, unit: "lb" | "kg" | "%" | null } }
    /// Script       { kind } and, by kind:
    ///                "block"      text
    ///                "reuse"      label, name, equipment, week, day
    /// Description  { span: Span, current, content: Content }
    /// Content      { kind } and, by kind:
    ///                "text"       text
    ///                "reuse"      column, text, label, name, equipment, week, day
    ///                "empty"      nothing more
    /// Note         { span: Span, text }
    /// ```
    ///
    /// [`Span`] and [`Location`] values use 1-based line numbers and 0-based
    /// columns in UTF-16 code units; a span's `end` is exclusive (immediately
    /// after its last character). Every `text` and `headerText` field preserves
    /// the raw source text including whitespace. Each `amount` field and RPE
    /// `value` is encoded as a decimal string. A load's `amount` may be
    /// negative, and so may a tag and the counts of a progression. A set list's
    /// `wide` contains the modifiers of its groups that have no count and reps,
    /// which are section-wide values, one inner list for each such group. An
    /// `overrides` section's `groups` contains one inner list for each part
    /// between its commas. An RPE's `value` is `null` for `@+`.
    pub fn to_json(&self) -> Value {
        object(vec![
            ("frontMatter", self.front_matter().map(front_matter).into()),
            ("weeks", array(self.weeks(), week)),
        ])
    }
}

fn front_matter(front_matter: &FrontMatter) -> Value {
    object(vec![
        ("span", span(front_matter.span())),
        ("text", front_matter.text().into()),
    ])
}

fn week(week: &Week) -> Value {
    object(vec![
        ("heading", week.heading().map(heading).into()),
        ("days", array(week.days(), day)),
    ])
}

fn day(day: &Day) -> Value {
    object(vec![
        ("heading", day.heading().map(heading).into()),
        ("entries", array(day.entries(), entry)),
    ])
}

fn heading(heading: &Heading) -> Value {
    object(vec![
        ("name", heading.name().into()),
        ("span", span(heading.span())),
        ("descriptions", array(heading.descriptions(), description)),
        ("notes", array(heading.notes(), note)),
    ])
}

pub(crate) fn span(span: Span) -> Value {
    object(vec![
        ("start", location(span.start())),
        ("end", location(span.end())),
    ])
}

fn location(location: Location) -> Value {
    object(vec![
        ("line", location.line().into()),
        ("column", location.column().into()),
    ])
}

fn entry(entry: &Entry) -> Value {
    object(vec![
        ("span", span(entry.span())),
        (
            "header",
            entry.header().map(header_fields).map(object).into(),
        ),
        ("headerText", entry.header_text().into()),
        ("headerSpan", span(entry.header_span())),
        ("sections", array(entry.sections(), section)),
        ("descriptions", array(entry.descriptions(), description)),
        ("notes", array(entry.notes(), note)),
    ])
}

pub(crate) fn header_fields(header: &Header) -> Fields {
    let position = header.position();
    let weeks = position.and_then(Position::weeks).map(|weeks| {
        object(vec![
            ("first", weeks.first().into()),
            ("last", weeks.last().into()),
        ])
    });
    vec![
        ("label", header.label().into()),
        ("variants", array(header.variants(), variant)),
        ("order", position.and_then(Position::order).into()),
        ("weeks", weeks.into()),
    ]
}

fn variant(variant: &Variant) -> Value {
    object(vec![
        ("name", variant.name().into()),
        ("equipment", variant.equipment().into()),
        ("current", variant.is_current().into()),
    ])
}

fn section(section: &Section) -> Value {
    let mut all = vec![
        ("span", span(section.span())),
        ("text", section.text().into()),
    ];
    let (kind, fields) = section_kind(section.kind());
    all.extend(fields);
    tagged(kind, all)
}

pub(crate) fn section_kind(kind: &SectionKind) -> (&'static str, Fields) {
    match kind {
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
    }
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
                ("amount", decimal(load.amount())),
                ("unit", unit(load.unit())),
                ("asks", load.asks().into()),
            ],
        ),
        Modifier::AskLoad => tagged("ask-load", vec![]),
        Modifier::Rpe(rpe) => tagged(
            "rpe",
            vec![
                ("value", rpe.value().map(decimal).into()),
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
    }
}

pub(crate) fn reuse_fields(reuse: &Reuse) -> Fields {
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
    }
}

pub(crate) fn progression(progress: &Progress) -> Value {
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
    }
}

fn increment(increment: &Increment) -> Value {
    object(vec![
        ("amount", decimal(increment.value())),
        ("unit", unit(increment.unit())),
    ])
}

pub(crate) fn custom_fields(call: &CustomCall) -> Fields {
    vec![
        ("variables", array(call.variables(), state_variable)),
        ("script", script(call.script())),
    ]
}

fn state_variable(variable: &StateVariable) -> Value {
    let value = variable.value();
    object(vec![
        ("name", variable.name().into()),
        ("prompts", variable.prompts().into()),
        (
            "value",
            object(vec![
                ("amount", decimal(value.value())),
                ("unit", value.unit().map(unit).into()),
            ]),
        ),
    ])
}

fn script(script: &CustomScript) -> Value {
    match script {
        CustomScript::Block(body) => tagged("block", vec![("text", body.as_str().into())]),
        CustomScript::Reuse(reuse) => tagged("reuse", reuse_fields(reuse)),
    }
}

fn description(description: &Description) -> Value {
    object(vec![
        ("span", span(description.span())),
        ("current", description.is_current().into()),
        ("content", content(description.content())),
    ])
}

pub(crate) fn content(content: &DescriptionContent) -> Value {
    match content {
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
    }
}

fn note(note: &Note) -> Value {
    object(vec![
        ("span", span(note.span())),
        ("text", note.text().into()),
    ])
}

pub(crate) fn decimal(decimal: &Decimal) -> Value {
    decimal.as_str().into()
}

pub(crate) fn unit(unit: LoadUnit) -> Value {
    unit.as_str().into()
}

pub(crate) fn object(fields: Fields) -> Value {
    let fields = fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value));
    Value::Object(Object::new(fields.collect()).expect("a shape has no key twice"))
}

pub(crate) fn tagged(kind: &str, fields: Fields) -> Value {
    let mut all = vec![("kind", kind.into())];
    all.extend(fields);
    object(all)
}

pub(crate) fn array<T>(items: &[T], item: impl Fn(&T) -> Value) -> Value {
    Value::Array(items.iter().map(item).collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::{json, parse};

    fn program(source: &str) -> Program {
        let parse = parse(source);
        assert_eq!(parse.errors, [], "{source:?}");
        Program::from_tree(&parse.tree)
    }

    fn expected(text: &str) -> Value {
        json::parse(text).expect("the expectation is valid JSON")
    }

    fn only_entry(program: &Program) -> &Entry {
        &program.weeks()[0].days()[0].entries()[0]
    }

    fn sections(program: &Program) -> Value {
        array(only_entry(program).sections(), section)
    }

    #[test]
    fn every_key_of_the_program_shape_is_present() {
        let source = "// Base block.\n/// Coach's pick.\n# Base\n//! Upper.\n## Push\n/// Felt slow.\n// Brace.\n!main: Bench Press | Floor Press, barbell [1, 2-3] / 3x5 100kg";
        let json = r#"{"frontMatter": null, "weeks": [{
            "heading": {
                "name": "Base",
                "span": {"start": {"line": 3, "column": 0}, "end": {"line": 3, "column": 6}},
                "descriptions": [{
                    "span": {"start": {"line": 1, "column": 0}, "end": {"line": 1, "column": 14}},
                    "current": false,
                    "content": {"kind": "text", "text": "Base block."}
                }],
                "notes": [{
                    "span": {"start": {"line": 2, "column": 0}, "end": {"line": 2, "column": 17}},
                    "text": "Coach's pick."
                }]
            },
            "days": [{
                "heading": {
                    "name": "Push",
                    "span": {"start": {"line": 5, "column": 0}, "end": {"line": 5, "column": 7}},
                    "descriptions": [{
                        "span": {"start": {"line": 4, "column": 0}, "end": {"line": 4, "column": 10}},
                        "current": false,
                        "content": {"kind": "text", "text": "! Upper."}
                    }],
                    "notes": []
                },
                "entries": [{
                    "span": {"start": {"line": 8, "column": 0}, "end": {"line": 8, "column": 62}},
                    "header": {
                        "label": "main",
                        "variants": [
                            {"name": "Bench Press", "equipment": null, "current": true},
                            {"name": "Floor Press", "equipment": "barbell", "current": false}
                        ],
                        "order": 1,
                        "weeks": {"first": 2, "last": 3}
                    },
                    "headerText": "!main: Bench Press | Floor Press, barbell [1, 2-3] ",
                    "headerSpan": {"start": {"line": 8, "column": 0}, "end": {"line": 8, "column": 51}},
                    "sections": [{
                        "kind": "sets",
                        "span": {"start": {"line": 8, "column": 52}, "end": {"line": 8, "column": 62}},
                        "text": " 3x5 100kg",
                        "current": false,
                        "groups": [{
                            "count": 3,
                            "reps": {"min": 5, "max": null, "amrap": false},
                            "second": null,
                            "modifiers": [{"kind": "load", "amount": "100", "unit": "kg", "asks": false}]
                        }], "wide": []
                    }],
                    "descriptions": [{
                        "span": {"start": {"line": 7, "column": 0}, "end": {"line": 7, "column": 9}},
                        "current": false,
                        "content": {"kind": "text", "text": "Brace."}
                    }],
                    "notes": [{
                        "span": {"start": {"line": 6, "column": 0}, "end": {"line": 6, "column": 14}},
                        "text": "Felt slow."
                    }]
                }]
            }]
        }]}"#;
        assert_eq!(program(source).to_json(), expected(json));
    }

    #[test]
    fn a_week_and_a_day_that_were_not_written_have_a_null_heading() {
        assert_eq!(
            program("").to_json(),
            expected(r#"{"frontMatter": null, "weeks": []}"#)
        );
        let json = r#"{"frontMatter": null, "weeks": [{"heading": null, "days": [{"heading": null, "entries": [{
            "span": {"start": {"line": 1, "column": 0}, "end": {"line": 1, "column": 5}},
            "header": {
                "label": null,
                "variants": [{"name": "Plank", "equipment": null, "current": false}],
                "order": null,
                "weeks": null
            },
            "headerText": "Plank",
            "headerSpan": {"start": {"line": 1, "column": 0}, "end": {"line": 1, "column": 5}},
            "sections": [],
            "descriptions": [],
            "notes": []
        }]}]}]}"#;
        assert_eq!(program("Plank").to_json(), expected(json));
    }

    #[test]
    fn an_entry_whose_header_has_an_error_has_a_null_header_and_keeps_its_text() {
        let parse = parse("Lunge | / 2X9");
        assert_eq!(parse.errors.len(), 2);
        let json = r#"{"frontMatter": null, "weeks": [{"heading": null, "days": [{"heading": null, "entries": [{
            "span": {"start": {"line": 1, "column": 0}, "end": {"line": 1, "column": 13}},
            "header": null,
            "headerText": "Lunge | ",
            "headerSpan": {"start": {"line": 1, "column": 0}, "end": {"line": 1, "column": 8}},
            "sections": [{
                "kind": "invalid",
                "span": {"start": {"line": 1, "column": 9}, "end": {"line": 1, "column": 13}},
                "text": " 2X9"
            }],
            "descriptions": [],
            "notes": []
        }]}]}]}"#;
        assert_eq!(Program::from_tree(&parse.tree).to_json(), expected(json));
    }

    #[test]
    fn every_section_kind_has_its_span_text_and_fields() {
        let parse =
            parse("Lunge / 2x9 / 45s / ...legs: Front Squat, dumbbell[2:3] / superset: legs / 2X9");
        assert_eq!(parse.errors.len(), 1);
        let json = r#"[
            {
                "kind": "sets",
                "span": {"start": {"line": 1, "column": 7}, "end": {"line": 1, "column": 12}},
                "text": " 2x9 ",
                "current": false,
                "groups": [{
                    "count": 2,
                    "reps": {"min": 9, "max": null, "amrap": false},
                    "second": null,
                    "modifiers": []
                }], "wide": []
            },
            {
                "kind": "overrides",
                "span": {"start": {"line": 1, "column": 13}, "end": {"line": 1, "column": 18}},
                "text": " 45s ",
                "groups": [[{"kind": "rest", "seconds": 45}]]
            },
            {
                "kind": "reuse",
                "span": {"start": {"line": 1, "column": 19}, "end": {"line": 1, "column": 56}},
                "text": " ...legs: Front Squat, dumbbell[2:3] ",
                "label": "legs",
                "name": "Front Squat",
                "equipment": "dumbbell",
                "week": 2,
                "day": 3
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 57}, "end": {"line": 1, "column": 73}},
                "text": " superset: legs ",
                "key": "superset",
                "value": {"kind": "superset", "name": "legs"}
            },
            {
                "kind": "invalid",
                "span": {"start": {"line": 1, "column": 74}, "end": {"line": 1, "column": 78}},
                "text": " 2X9"
            }
        ]"#;
        assert_eq!(sections(&Program::from_tree(&parse.tree)), expected(json));
    }

    #[test]
    fn a_set_list_has_its_groups_a_second_count_and_reps_and_its_section_wide_values() {
        let json = r#"[{
            "kind": "sets",
            "span": {"start": {"line": 1, "column": 10}, "end": {"line": 1, "column": 29}},
            "text": " !2x3, 3x2 1x5, 40s",
            "current": true,
            "groups": [
                {
                    "count": 2,
                    "reps": {"min": 3, "max": null, "amrap": false},
                    "second": null,
                    "modifiers": []
                },
                {
                    "count": 3,
                    "reps": {"min": 2, "max": null, "amrap": false},
                    "second": {"count": 1, "marked": false, "reps": {"min": 5, "max": null, "amrap": false}},
                    "modifiers": []
                }
            ], "wide": [[{"kind": "rest", "seconds": 40}]]
        }]"#;
        assert_eq!(
            sections(&program("Box Jump / !2x3, 3x2 1x5, 40s")),
            expected(json)
        );
    }

    #[test]
    fn every_modifier_has_its_kind_and_fields_and_a_decimal_keeps_its_digits() {
        let source =
            "Hip Thrust / 4x6-8+ 102.50kg+ ?+ @9.5+ 75s 20s+|? auto (heavy) / 15s|30s 62.5%";
        let json = r#"[
            {
                "kind": "sets",
                "span": {"start": {"line": 1, "column": 12}, "end": {"line": 1, "column": 63}},
                "text": " 4x6-8+ 102.50kg+ ?+ @9.5+ 75s 20s+|? auto (heavy) ",
                "current": false,
                "groups": [{
                    "count": 4,
                    "reps": {"min": 6, "max": 8, "amrap": true},
                    "second": null,
                    "modifiers": [
                        {"kind": "load", "amount": "102.50", "unit": "kg", "asks": true},
                        {"kind": "ask-load"},
                        {"kind": "rpe", "value": "9.5", "logs": true},
                        {"kind": "rest", "seconds": 75},
                        {"kind": "timer", "seconds": 20, "countsUp": true, "rest": null},
                        {"kind": "auto"},
                        {"kind": "label", "text": "heavy"}
                    ]
                }], "wide": []
            },
            {
                "kind": "overrides",
                "span": {"start": {"line": 1, "column": 64}, "end": {"line": 1, "column": 78}},
                "text": " 15s|30s 62.5%",
                "groups": [[
                    {"kind": "timer", "seconds": 15, "countsUp": false, "rest": 30},
                    {"kind": "load", "amount": "62.5", "unit": "%", "asks": false}
                ]]
            }
        ]"#;
        assert_eq!(sections(&program(source)), expected(json));
    }

    #[test]
    fn every_property_value_has_its_kind_and_fields() {
        let source = "Curl / warmup: none / warmup: 1x10 40%, 1x5 60% / superset: arms / used: none / id: tags(7, 31)";
        let json = r#"[
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 6}, "end": {"line": 1, "column": 20}},
                "text": " warmup: none ",
                "key": "warmup",
                "value": {"kind": "warmup", "sets": null}
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 21}, "end": {"line": 1, "column": 48}},
                "text": " warmup: 1x10 40%, 1x5 60% ",
                "key": "warmup",
                "value": {"kind": "warmup", "sets": {"current": false, "groups": [
                    {
                        "count": 1,
                        "reps": {"min": 10, "max": null, "amrap": false},
                        "second": null,
                        "modifiers": [{"kind": "load", "amount": "40", "unit": "%", "asks": false}]
                    },
                    {
                        "count": 1,
                        "reps": {"min": 5, "max": null, "amrap": false},
                        "second": null,
                        "modifiers": [{"kind": "load", "amount": "60", "unit": "%", "asks": false}]
                    }
                ], "wide": []}}
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 49}, "end": {"line": 1, "column": 65}},
                "text": " superset: arms ",
                "key": "superset",
                "value": {"kind": "superset", "name": "arms"}
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 66}, "end": {"line": 1, "column": 78}},
                "text": " used: none ",
                "key": "used",
                "value": {"kind": "unused"}
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 79}, "end": {"line": 1, "column": 95}},
                "text": " id: tags(7, 31)",
                "key": "id",
                "value": {"kind": "tags", "numbers": [7, 31]}
            }
        ]"#;
        assert_eq!(sections(&program(source)), expected(json));
    }

    #[test]
    fn every_built_in_progression_has_its_kind_and_fields() {
        let source = "Press / progress: lp(2.5kg, 3, 2, 5%, 2, 1) / progress: lp(1.25kg) / progress: dp(5lb, 6, 10) / progress: sum(40, 2.5kg) / progress: none";
        let json = r#"[
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 7}, "end": {"line": 1, "column": 44}},
                "text": " progress: lp(2.5kg, 3, 2, 5%, 2, 1) ",
                "key": "progress",
                "value": {"kind": "progress", "progression": {
                    "kind": "lp",
                    "increase": {"amount": "2.5", "unit": "kg"},
                    "attemptsNeeded": 3,
                    "currentAttempt": 2,
                    "decrease": {"amount": "5", "unit": "%"},
                    "failedAttemptsNeeded": 2,
                    "currentFailedAttempt": 1
                }}
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 45}, "end": {"line": 1, "column": 67}},
                "text": " progress: lp(1.25kg) ",
                "key": "progress",
                "value": {"kind": "progress", "progression": {
                    "kind": "lp",
                    "increase": {"amount": "1.25", "unit": "kg"},
                    "attemptsNeeded": null,
                    "currentAttempt": null,
                    "decrease": null,
                    "failedAttemptsNeeded": null,
                    "currentFailedAttempt": null
                }}
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 68}, "end": {"line": 1, "column": 94}},
                "text": " progress: dp(5lb, 6, 10) ",
                "key": "progress",
                "value": {"kind": "progress", "progression": {
                    "kind": "dp",
                    "increase": {"amount": "5", "unit": "lb"},
                    "minReps": 6,
                    "maxReps": 10
                }}
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 95}, "end": {"line": 1, "column": 121}},
                "text": " progress: sum(40, 2.5kg) ",
                "key": "progress",
                "value": {"kind": "progress", "progression": {
                    "kind": "sum",
                    "repsThreshold": 40,
                    "increase": {"amount": "2.5", "unit": "kg"}
                }}
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 122}, "end": {"line": 1, "column": 137}},
                "text": " progress: none",
                "key": "progress",
                "value": {"kind": "progress", "progression": {"kind": "none"}}
            }
        ]"#;
        assert_eq!(sections(&program(source)), expected(json));
    }

    #[test]
    fn a_custom_call_has_its_variables_and_a_script_of_either_kind() {
        let source = "Press / progress: custom(bump: 2.5kg, misses+: 0, pct: 10%) {~ state.misses = 0 ~} / update: custom() {...hinge: Deadlift, trap bar} / progress: custom(goal: 12) {~~}";
        let json = r#"[
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 7}, "end": {"line": 1, "column": 83}},
                "text": " progress: custom(bump: 2.5kg, misses+: 0, pct: 10%) {~ state.misses = 0 ~} ",
                "key": "progress",
                "value": {"kind": "progress", "progression": {
                    "kind": "custom",
                    "variables": [
                        {"name": "bump", "prompts": false, "value": {"amount": "2.5", "unit": "kg"}},
                        {"name": "misses", "prompts": true, "value": {"amount": "0", "unit": null}},
                        {"name": "pct", "prompts": false, "value": {"amount": "10", "unit": "%"}}
                    ],
                    "script": {"kind": "block", "text": " state.misses = 0 "}
                }}
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 84}, "end": {"line": 1, "column": 133}},
                "text": " update: custom() {...hinge: Deadlift, trap bar} ",
                "key": "update",
                "value": {
                    "kind": "update",
                    "variables": [],
                    "script": {"kind": "reuse", "label": "hinge", "name": "Deadlift", "equipment": "trap bar", "week": null, "day": null}
                }
            },
            {
                "kind": "property",
                "span": {"start": {"line": 1, "column": 134}, "end": {"line": 1, "column": 166}},
                "text": " progress: custom(goal: 12) {~~}",
                "key": "progress",
                "value": {"kind": "progress", "progression": {
                    "kind": "custom",
                    "variables": [{"name": "goal", "prompts": false, "value": {"amount": "12", "unit": null}}],
                    "script": {"kind": "block", "text": ""}
                }}
            }
        ]"#;
        assert_eq!(sections(&program(source)), expected(json));
    }

    #[test]
    fn every_description_content_has_its_kind_and_a_description_spans_its_lines() {
        let source = "//\n  \n// ...Front Squat\n\n//! Stay upright.\n//   Elbows high.\n\n// ...Squat[2:1] twice\nPause Squat / 3x3";
        let parse = parse(source);
        assert_eq!(parse.errors, []);
        let json = r#"[
            {
                "span": {"start": {"line": 1, "column": 0}, "end": {"line": 1, "column": 2}},
                "current": false,
                "content": {"kind": "empty"}
            },
            {
                "span": {"start": {"line": 3, "column": 0}, "end": {"line": 3, "column": 17}},
                "current": false,
                "content": {"kind": "reuse", "column": 3, "text": "...Front Squat", "label": null, "name": "Front Squat", "equipment": null, "week": null, "day": null}
            },
            {
                "span": {"start": {"line": 5, "column": 0}, "end": {"line": 6, "column": 17}},
                "current": true,
                "content": {"kind": "text", "text": "Stay upright.\n  Elbows high."}
            },
            {
                "span": {"start": {"line": 8, "column": 0}, "end": {"line": 8, "column": 22}},
                "current": false,
                "content": {"kind": "text", "text": "...Squat[2:1] twice"}
            }
        ]"#;
        let program = Program::from_tree(&parse.tree);
        let descriptions = array(only_entry(&program).descriptions(), description);
        assert_eq!(descriptions, expected(json));
    }

    pub(crate) fn inputs(folder: &Path, found: &mut Vec<PathBuf>) {
        for item in fs::read_dir(folder).expect("the folder can be read") {
            let path = item.expect("the folder entry can be read").path();
            if path.is_dir() {
                inputs(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "wkl") {
                found.push(path);
            }
        }
    }

    #[test]
    fn the_model_of_every_conformance_input_prints_as_json_that_parses_back() {
        let mut found = Vec::new();
        inputs(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance"),
            &mut found,
        );
        assert!(!found.is_empty());
        for path in found {
            let source = fs::read_to_string(&path).expect("the input can be read");
            let value = Program::from_tree(&parse(&source).tree).to_json();
            let printed = value.to_string();
            assert_eq!(json::parse(&printed), Ok(value), "{}", path.display());
        }
    }

    fn depth(value: &Value) -> usize {
        match value {
            Value::Array(items) => 1 + items.iter().map(depth).max().unwrap_or(0),
            Value::Object(object) => {
                1 + (object.fields().iter().map(|(_, field)| depth(field)).max()).unwrap_or(0)
            }
            _ => 0,
        }
    }

    #[test]
    fn the_json_of_a_model_nests_no_deeper_than_the_reader_accepts() {
        let source = "pull: Row | Seal Row [1-2] / 2x5 80kg+ / progress: custom(step: 5lb) {~ step += 1 ~}\n";
        let value = Program::from_tree(&parse(source).tree).to_json();
        assert!(depth(&value) > 8, "{}", depth(&value));
        assert!(depth(&value) <= json::MAX_DEPTH);
    }

    #[test]
    fn front_matter_serializes_with_its_span_and_raw_body() {
        let source = "---\ntitle: Hypertrophy\n---\n# Base\n";
        let parsed = crate::parse_with_mode(source, crate::ParseMode::Extended);
        assert_eq!(parsed.errors, []);
        let json = r#"{
            "frontMatter": {
                "span": {"start": {"line": 1, "column": 0}, "end": {"line": 3, "column": 3}},
                "text": "title: Hypertrophy\n"
            },
            "weeks": [{
                "heading": {
                    "name": "Base",
                    "span": {"start": {"line": 4, "column": 0}, "end": {"line": 4, "column": 6}},
                    "descriptions": [],
                    "notes": []
                },
                "days": []
            }]
        }"#;
        assert_eq!(Program::from_tree(&parsed.tree).to_json(), expected(json));
    }
}
