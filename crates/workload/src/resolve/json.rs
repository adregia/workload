//! Serializes a [`Resolved`] program to JSON. Encoding helpers follow the
//! schema documented on [`Resolved::to_json`], descending from the resolved
//! program root down to individual sets.
//!
//! The schema is Workload's own. (Our own choice.) Leaf shapes are shared with
//! program JSON, so spans, progressions, and scripts use identical object
//! structures in both.

use std::collections::HashMap;

use super::repeats::identity_of;
use super::sets::ResolvedSet;
use super::{Resolved, ResolvedDay, ResolvedExercise, ResolvedWeek, Warmup, current};
use crate::json::Value;
use crate::model::json::{array, custom_fields, decimal, object, progression, span, tagged, unit};
use crate::model::{Description, Heading};
use crate::{DescriptionContent, Header, Progress, Variant};

type Identity<'a> = (Option<&'a str>, Vec<String>);

impl Resolved<'_> {
    /// Serializes the resolved program to JSON so tooling in any language can
    /// read concrete sets and address individual elements.
    ///
    /// Encoding follows the conventions of
    /// [`Program::to_json`](crate::model::Program::to_json): keys use
    /// camelCase, every key defined for a shape is always present (with `null`
    /// for absent optional values), tagged variants are objects whose first key
    /// is `kind`, and decimals are strings preserving the exact digits as
    /// written. Spans, progressions, state variables, and scripts reuse the
    /// same shapes as program JSON, except that a resolved progression is never
    /// `"none"`. Diagnostics aren't included in the output.
    ///
    /// ```text
    /// Resolved      { weeks: [Week], progressions: [{ exercise: Identity, progression: Progression }] }
    /// Week          { week, name, description, days: [Day] }
    /// Day           { day, name, description, exercises: [Exercise] }
    /// Exercise      { exercise: Identity, span: Span, variants: [{ name, current }], equipment,
    ///                 description, superset, warmup: Warmup, setVariations: [SetVariation],
    ///                 progression, update: { variables: [Variable], script: Script | null } | null }
    /// Identity      { label, names }
    /// SetVariation  { variation, current, sets: [Set] }
    /// Warmup        { kind } and, by kind:
    ///                 "default"   nothing more
    ///                 "none"      nothing more
    ///                 "sets"      sets: [Set]
    /// Set           { set, reps: { min, max, amrap }, load: { amount, unit } | null, asksLoad,
    ///                 rpe: { value, logs } | null, timer: { seconds, countsUp } | null,
    ///                 rest, auto, label }
    /// ```
    ///
    /// - `week`, `day`, `variation`, and `set` are sequential 1-based numbers.
    ///   Only weeks with an explicit week line and days with an explicit day
    ///   line are counted.
    /// - A week's or day's `name` comes from its heading. Its `description` is
    ///   the plain text of its current description, or `null` if none is
    ///   present or if the description is a reuse, empty, or malformed.
    /// - An exercise's `exercise` field is its normalized identity: the `label`
    ///   as written, plus all variant `names` in written order, lowercased as
    ///   the resolver compares them so identities can be compared byte for
    ///   byte. Original variant names appear in `variants`, where exactly one
    ///   entry has `current: true`.
    /// - `span` locates the source exercise line as written, which may reside
    ///   in another week.
    /// - `progression` is either `null` or a 0-based index into `progressions`.
    ///   Because each exercise has at most one progression across the program,
    ///   that table records each exercise's progression once in order of first
    ///   use.
    /// - A set's `rest` is `null` when default rest applies. A `%` `load`
    ///   represents a percentage of 1RM in a working set variation, and a
    ///   percentage of the first working set's load in a warmup.
    ///
    /// Element addresses reference a week, day, exercise, or set by collecting
    /// the corresponding keys along the path: `{ week }`, `{ week, day }`,
    /// `{ week, day, exercise }`, or `{ week, day, exercise, variation, set }`
    /// (with `variation: null` for warmup sets). Both the JSON format and
    /// address shapes are specified in `schemas/resolved.schema.json`.
    pub fn to_json(&self) -> Value {
        let mut progressions = Progressions::default();
        let weeks = (self.weeks().iter().enumerate())
            .map(|(index, resolved)| week(index + 1, resolved, &mut progressions))
            .collect();
        object(vec![
            ("weeks", Value::Array(weeks)),
            ("progressions", Value::Array(progressions.table)),
        ])
    }
}

#[derive(Default)]
struct Progressions<'a> {
    by_identity: HashMap<Identity<'a>, usize>,
    table: Vec<Value>,
}

impl<'a> Progressions<'a> {
    fn index(&mut self, identity: Identity<'a>, progress: &Progress) -> usize {
        let next = self.table.len();
        let table = &mut self.table;
        *self
            .by_identity
            .entry(identity)
            .or_insert_with_key(|identity| {
                table.push(object(vec![
                    ("exercise", identity_json(identity)),
                    ("progression", progression(progress)),
                ]));
                next
            })
    }
}

fn week<'a>(number: usize, week: &ResolvedWeek<'a>, progressions: &mut Progressions<'a>) -> Value {
    let days = (week.days().iter().enumerate())
        .map(|(index, resolved)| day(index + 1, resolved, progressions))
        .collect();
    object(vec![
        ("week", number.into()),
        ("name", week.heading().name().into()),
        ("description", heading_description(week.heading()).into()),
        ("days", Value::Array(days)),
    ])
}

fn day<'a>(number: usize, day: &ResolvedDay<'a>, progressions: &mut Progressions<'a>) -> Value {
    let exercises = (day.exercises().iter())
        .map(|resolved| exercise(resolved, progressions))
        .collect();
    object(vec![
        ("day", number.into()),
        ("name", day.heading().name().into()),
        ("description", heading_description(day.heading()).into()),
        ("exercises", Value::Array(exercises)),
    ])
}

fn heading_description(heading: &Heading) -> Option<&str> {
    let descriptions = heading.descriptions();
    let description = &descriptions[current(descriptions, Description::is_current)?];
    match description.content() {
        DescriptionContent::Text(text) => Some(text),
        _ => None,
    }
}

fn exercise<'a>(exercise: &ResolvedExercise<'a>, progressions: &mut Progressions<'a>) -> Value {
    let header = exercise.header;
    let identity = identity_of(header);
    let json = identity_json(&identity);
    let progression = (exercise.progress()).map(|progress| progressions.index(identity, progress));
    let set_variations = (exercise.set_variations().iter().enumerate())
        .map(|(index, variation)| {
            object(vec![
                ("variation", (index + 1).into()),
                ("current", variation.is_current().into()),
                ("sets", sets(variation.sets())),
            ])
        })
        .collect();
    object(vec![
        ("exercise", json),
        ("span", span(exercise.entry().span())),
        ("variants", variants(header)),
        ("equipment", header.equipment().into()),
        ("description", exercise.description().into()),
        ("superset", exercise.superset().into()),
        ("warmup", warmup(exercise.warmup())),
        ("setVariations", Value::Array(set_variations)),
        ("progression", progression.into()),
        (
            "update",
            exercise
                .update()
                .map(|call| object(custom_fields(call)))
                .into(),
        ),
    ])
}

fn identity_json((label, names): &Identity<'_>) -> Value {
    object(vec![
        ("label", (*label).into()),
        ("names", array(names, |name| name.as_str().into())),
    ])
}

fn variants(header: &Header) -> Value {
    let variants = header.variants();
    let current = current(variants, Variant::is_current);
    let variants = variants.iter().enumerate();
    let variants = variants.map(|(index, variant)| {
        object(vec![
            ("name", variant.name().into()),
            ("current", (current == Some(index)).into()),
        ])
    });
    Value::Array(variants.collect())
}

fn warmup(warmup: Warmup<'_>) -> Value {
    match warmup {
        Warmup::Default => tagged("default", vec![]),
        Warmup::None => tagged("none", vec![]),
        Warmup::Sets(_) => tagged("sets", vec![("sets", sets(warmup.sets()))]),
    }
}

fn sets<'a>(sets: impl Iterator<Item = ResolvedSet<'a>>) -> Value {
    let sets = sets.enumerate();
    Value::Array(
        sets.map(|(index, resolved)| set(index + 1, &resolved))
            .collect(),
    )
}

fn set(number: usize, set: &ResolvedSet<'_>) -> Value {
    let reps = object(vec![
        ("min", set.min_reps().into()),
        ("max", set.max_reps().into()),
        ("amrap", set.is_amrap().into()),
    ]);
    let load = set.load().map(|load| {
        object(vec![
            ("amount", decimal(load.amount())),
            ("unit", unit(load.unit())),
        ])
    });
    let rpe = set.rpe().map(|rpe| {
        object(vec![
            ("value", decimal(rpe.value())),
            ("logs", rpe.logs().into()),
        ])
    });
    let timer = set.timer().map(|timer| {
        object(vec![
            ("seconds", timer.seconds().into()),
            ("countsUp", timer.counts_up().into()),
        ])
    });
    object(vec![
        ("set", number.into()),
        ("reps", reps),
        ("load", load.into()),
        ("asksLoad", set.asks_load().into()),
        ("rpe", rpe.into()),
        ("timer", timer.into()),
        ("rest", set.rest().into()),
        ("auto", set.is_auto().into()),
        ("label", set.label().into()),
    ])
}

#[cfg(test)]
mod tests {
    use crate::json::Value;
    use crate::model::Program;
    use crate::{ExerciseList, parse, resolve};

    fn json(source: &str) -> Value {
        let program = Program::from_tree(&parse(source).tree);
        resolve(&program, &ExerciseList::default()).to_json()
    }

    fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
        let Some(Value::Array(items)) = value.get(key) else {
            return &[];
        };
        items
    }

    fn of_each(source: &str, level: &str, key: &str) -> Vec<String> {
        let json = json(source);
        let weeks = items(&json, "weeks").iter();
        let days = weeks.flat_map(|week| items(week, "days"));
        let things: Vec<&Value> = match level {
            "week" => items(&json, "weeks").iter().collect(),
            "day" => days.collect(),
            _ => days.flat_map(|day| items(day, "exercises")).collect(),
        };
        let values = things
            .into_iter()
            .map(|thing| thing.get(key).map(Value::to_string));
        values.map(|value| value.unwrap_or_default()).collect()
    }

    #[test]
    fn the_json_numbers_weeks_days_variations_and_sets_from_1_and_keeps_the_documented_order() {
        let source = "// Easy start\n# Base\n// !Push hard\n## Heavy\n\
                      heavy: Keg LOAD | !Log Press, sandbag [1-2] / 2x5+ 100kg @8 / !1x3 / warmup: 1x5 40% / progress: lp(5lb) / update: custom() {~ n ~} / superset: a\n\
                      # Build\n## Heavy\n\
                      Yoke Walk / 1x1 30s+|? auto (top)\n";
        let reps = |min: u32, amrap: bool| format!(r#"{{"min":{min},"max":null,"amrap":{amrap}}}"#);
        let set = |number: u32, reps: String, load: &str, rpe: &str| {
            format!(
                r#"{{"set":{number},"reps":{reps},"load":{load},"asksLoad":false,"rpe":{rpe},"timer":null,"rest":null,"auto":false,"label":null}}"#
            )
        };
        let heavy = |description: &str| {
            let kg = r#"{"amount":"100","unit":"kg"}"#;
            let rpe = r#"{"value":"8","logs":false}"#;
            let warmup = set(1, reps(5, false), r#"{"amount":"40","unit":"%"}"#, "null");
            let first = [
                set(1, reps(5, false), kg, rpe),
                set(2, reps(5, true), kg, rpe),
            ];
            let second = set(1, reps(3, false), "null", "null");
            format!(
                r#"{{"exercise":{{"label":"heavy","names":["keg load","log press"]}},"span":{{"start":{{"line":5,"column":0}},"end":{{"line":5,"column":145}}}},"variants":[{{"name":"Keg LOAD","current":false}},{{"name":"Log Press","current":true}}],"equipment":"sandbag","description":{description},"superset":"a","warmup":{{"kind":"sets","sets":[{warmup}]}},"setVariations":[{{"variation":1,"current":false,"sets":[{}]}},{{"variation":2,"current":true,"sets":[{second}]}}],"progression":0,"update":{{"variables":[],"script":{{"kind":"block","text":" n "}}}}}}"#,
                first.join(",")
            )
        };
        let yoke = r#"{"exercise":{"label":null,"names":["yoke walk"]},"span":{"start":{"line":8,"column":0},"end":{"line":8,"column":33}},"variants":[{"name":"Yoke Walk","current":true}],"equipment":null,"description":null,"superset":null,"warmup":{"kind":"default"},"setVariations":[{"variation":1,"current":true,"sets":[{"set":1,"reps":{"min":1,"max":null,"amrap":false},"load":null,"asksLoad":false,"rpe":null,"timer":{"seconds":30,"countsUp":true},"rest":null,"auto":true,"label":"top"}]}],"progression":null,"update":null}"#;
        let progression = r#"{"exercise":{"label":"heavy","names":["keg load","log press"]},"progression":{"kind":"lp","increase":{"amount":"5","unit":"lb"},"attemptsNeeded":null,"currentAttempt":null,"decrease":null,"failedAttemptsNeeded":null,"currentFailedAttempt":null}}"#;
        let expected = format!(
            r#"{{"weeks":[{{"week":1,"name":"Base","description":"Easy start","days":[{{"day":1,"name":"Heavy","description":"Push hard","exercises":[{}]}}]}},{{"week":2,"name":"Build","description":null,"days":[{{"day":1,"name":"Heavy","description":null,"exercises":[{},{yoke}]}}]}}],"progressions":[{progression}]}}"#,
            heavy("null"),
            heavy("null"),
        );
        assert_eq!(json(source).to_string(), expected);
    }

    #[test]
    fn the_progression_table_holds_each_exercises_progression_once_in_the_order_of_first_use() {
        let source = "# Base\n## Heavy\n\
                      Sled Drag\n\
                      Log Press / progress: dp(5lb, 8, 12)\n\
                      Keg Load / progress: lp(5lb)\n\
                      Yoke Walk / progress: none\n\
                      # Build\n## Heavy\n\
                      Keg Load\n\
                      Log Press / progress: none\n\
                      Sled Drag / progress: sum(30, 5lb)\n";
        assert_eq!(
            of_each(source, "exercise", "progression"),
            ["0", "1", "2", "null", "2", "null", "0"]
        );
        let json = json(source);
        let table: Vec<_> = items(&json, "progressions")
            .iter()
            .map(|entry| {
                let exercise = entry.get("exercise").and_then(|e| e.get("names"));
                let kind = entry.get("progression").and_then(|p| p.get("kind"));
                format!("{} {}", exercise.unwrap(), kind.unwrap())
            })
            .collect();
        assert_eq!(
            table,
            [
                r#"["sled drag"] "sum""#,
                r#"["log press"] "dp""#,
                r#"["keg load"] "lp""#
            ]
        );
    }

    #[test]
    fn a_heading_description_is_its_text_and_null_for_a_reuse_an_empty_or_a_malformed_one() {
        let source = "# Base\n// ...Keg Load\n## Heavy\n//\n## Light\n// ...Keg [x\n## Spare\n## Last\n// !One\n\n// Two\n## Extra\n";
        assert_eq!(
            of_each(source, "day", "description"),
            ["null", "null", "null", "null", r#""One Two""#]
        );
        assert_eq!(of_each(source, "week", "description"), ["null"]);
    }

    #[test]
    fn exactly_one_variant_is_current_the_first_marked_one_or_else_the_first() {
        let source =
            "# Base\n## Heavy\nKeg Load | Log Press\nYoke Walk | !Sled Drag | !Tyre Flip\n";
        let current = |variants: &str| {
            let names = [
                "Keg Load",
                "Log Press",
                "Yoke Walk",
                "Sled Drag",
                "Tyre Flip",
            ];
            let marked = names.into_iter().filter(|name| {
                variants.contains(&format!(r#"{{"name":"{name}","current":true}}"#))
            });
            marked.collect::<Vec<_>>()
        };
        let variants = of_each(source, "exercise", "variants");
        let marked: Vec<_> = variants.iter().map(|v| current(v)).collect();
        assert_eq!(marked, [vec!["Keg Load"], vec!["Sled Drag"]]);
    }

    #[test]
    fn a_warmup_is_the_default_none_or_its_sets() {
        let source =
            "# Base\n## Heavy\nKeg Load / 3x5\nLog Press / warmup: none\nYoke Walk / warmup: 2x1\n";
        let warmups = of_each(source, "exercise", "warmup");
        assert_eq!(
            warmups[..2],
            [r#"{"kind":"default"}"#, r#"{"kind":"none"}"#]
        );
        assert!(warmups[2].starts_with(r#"{"kind":"sets","sets":[{"set":1,"#));
        let json = json(source);
        let day = &items(&items(&json, "weeks")[0], "days")[0];
        let exercises = items(day, "exercises").iter();
        let warmups = exercises.filter_map(|exercise| exercise.get("warmup"));
        let counts: Vec<_> = warmups.map(|warmup| items(warmup, "sets").len()).collect();
        assert_eq!(counts, [0, 0, 2]);
    }
}
