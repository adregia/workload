//! Checks the JSON of the model and of the resolved program against
//! `schemas/program.schema.json` and `schemas/resolved.schema.json`, the
//! schemas that tools outside Rust read them with.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use jsonschema::Validator;
use serde_json::{Map, Value, json};
use workload::model::Program;
use workload::{ExerciseList, resolve};

struct Schema {
    file: &'static str,
    output: fn(&Program) -> workload::json::Value,
}

const PROGRAM: Schema = Schema {
    file: "schemas/program.schema.json",
    output: Program::to_json,
};

const RESOLVED: Schema = Schema {
    file: "schemas/resolved.schema.json",
    output: |program| resolve(program, &ExerciseList::default()).to_json(),
};

const SCHEMAS: [Schema; 2] = [PROGRAM, RESOLVED];

impl Schema {
    fn json(&self) -> Value {
        let path = repository().join(self.file);
        serde_json::from_str(&read(&path)).expect("the schema is JSON")
    }

    fn validator(&self) -> Validator {
        jsonschema::draft202012::new(&self.json()).expect("the schema compiles")
    }

    fn validator_of(&self, definition: &str) -> Validator {
        let mut schema = self.json();
        schema["$ref"] = json!(format!("#/$defs/{definition}"));
        jsonschema::draft202012::new(&schema).expect("the schema compiles")
    }

    fn output(&self, source: &str) -> Value {
        let program = Program::from_tree(&workload::parse(source).tree);
        let printed = (self.output)(&program).to_string();
        serde_json::from_str(&printed).expect("the printed output is JSON")
    }

    fn outputs(&self) -> Vec<(PathBuf, Value)> {
        let mut paths = fixtures();
        inputs(&repository().join("conformance"), &mut paths);
        assert!(paths.len() > 2, "no conformance inputs were found");
        paths
            .into_iter()
            .map(|path| {
                let json = self.output(&read(&path));
                (path, json)
            })
            .collect()
    }
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn shown(path: &Path) -> String {
    let path = path.strip_prefix(repository()).unwrap_or(path);
    path.display().to_string()
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn fixtures() -> Vec<PathBuf> {
    let folder = repository().join("crates/workload/tests/schema");
    ["every-construct.wkl", "every-resolved-kind.wkl"]
        .map(|name| folder.join(name))
        .into()
}

fn inputs(folder: &Path, found: &mut Vec<PathBuf>) {
    let mut items: Vec<_> = fs::read_dir(folder)
        .expect("the folder can be read")
        .map(|item| item.expect("the folder entry can be read").path())
        .collect();
    items.sort();
    for path in items {
        if path.is_dir() {
            inputs(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "wkl") {
            found.push(path);
        }
    }
}

fn failures(validator: &Validator, case: &str, instance: &Value) -> Vec<String> {
    validator
        .iter_errors(instance)
        .map(|error| format!("{case}: at {:?}: {error}", error.instance_path().as_str()))
        .collect()
}

#[test]
fn each_schema_is_a_valid_draft_2020_12_schema() {
    for schema in SCHEMAS {
        if let Err(error) = jsonschema::draft202012::meta::validate(&schema.json()) {
            panic!(
                "{}: at {:?}: {error}",
                schema.file,
                error.instance_path().as_str()
            );
        }
    }
}

#[test]
fn the_output_of_every_input_matches_its_schema() {
    for schema in SCHEMAS {
        let validator = schema.validator();
        let failed: Vec<String> = (schema.outputs().iter())
            .flat_map(|(path, json)| {
                let case = format!("{}, {}", schema.file, shown(path));
                failures(&validator, &case, json)
            })
            .collect();
        assert!(failed.is_empty(), "\n{}", failed.join("\n"));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Kind {
    definition: String,
    kind: String,
}

type SchemaLocation = String;

fn declared_kinds(schema: &Value) -> BTreeMap<SchemaLocation, Kind> {
    let definitions = schema["$defs"].as_object().expect("the schema has $defs");
    let mut kinds = BTreeMap::new();
    for (definition, shape) in definitions {
        let Some(branches) = shape.get("oneOf").and_then(Value::as_array) else {
            continue;
        };
        for (branch, branch_shape) in branches.iter().enumerate() {
            let Some(kind) = branch_shape["properties"]["kind"]["const"].as_str() else {
                assert!(
                    branch_shape.get("$ref").is_some(),
                    "{definition} branch {branch} fixes no kind and names no definition"
                );
                continue;
            };
            kinds.insert(
                format!("/$defs/{definition}/oneOf/{branch}"),
                Kind {
                    definition: definition.clone(),
                    kind: kind.to_owned(),
                },
            );
        }
    }
    kinds
}

#[test]
fn every_kind_each_schema_declares_appears_in_some_output() {
    for schema in SCHEMAS {
        let declared = declared_kinds(&schema.json());
        assert!(!declared.is_empty(), "{} declares no kinds", schema.file);
        let validator = schema.validator();
        // A `oneOf` keeps the annotations of the one branch that matched, so
        // each `properties` annotation under a branch says that an output
        // object matched that branch.
        let mut seen = BTreeSet::new();
        for (path, json) in schema.outputs() {
            let evaluation = validator.evaluate(&json);
            assert!(evaluation.flag().valid, "{}", shown(&path));
            for annotation in evaluation.iter_annotations() {
                if let Some(branch) = annotation.schema_location.strip_suffix("/properties") {
                    if let Some(kind) = declared.get(branch) {
                        seen.insert(kind.clone());
                    }
                }
            }
        }
        let unseen: Vec<String> = declared
            .values()
            .filter(|kind| !seen.contains(kind))
            .map(|Kind { definition, kind }| format!("{definition} {kind:?}"))
            .collect();
        let fixtures: Vec<_> = fixtures().iter().map(|path| shown(path)).collect();
        assert!(
            unseen.is_empty(),
            "no output exercises these branches of {}; extend {}:\n{}",
            schema.file,
            fixtures.join(" or "),
            unseen.join("\n")
        );
    }
}

#[test]
fn a_definition_both_schemas_have_is_the_same_in_both() {
    let program = PROGRAM.json();
    let resolved = RESOLVED.json();
    let definitions = |schema: &Value| schema["$defs"].as_object().cloned().unwrap_or_default();
    let (program, resolved) = (definitions(&program), definitions(&resolved));
    let shared: Vec<_> = program
        .keys()
        .filter(|name| resolved.contains_key(*name))
        .collect();
    assert!(shared.len() > 5, "the schemas share {shared:?}");
    let differ: Vec<_> = shared
        .into_iter()
        .filter(|name| program[*name] != resolved[*name])
        .collect();
    assert!(differ.is_empty(), "these definitions differ: {differ:?}");
}

fn addresses(output: &Value) -> Vec<(&'static str, Value)> {
    let items = |value: &Value, key: &str| value[key].as_array().cloned().unwrap_or_default();
    let mut found = Vec::new();
    for week in items(output, "weeks") {
        let week_number = &week["week"];
        found.push(("WeekAddress", json!({ "week": week_number })));
        for day in items(&week, "days") {
            let day_number = &day["day"];
            let at_day = json!({ "week": week_number, "day": day_number });
            found.push(("DayAddress", at_day));
            for exercise in items(&day, "exercises") {
                let identity = &exercise["exercise"];
                let at_exercise =
                    json!({ "week": week_number, "day": day_number, "exercise": identity });
                found.push(("ExerciseAddress", at_exercise));
                let warmup = (None, items(&exercise["warmup"], "sets"));
                let variations = items(&exercise, "setVariations").into_iter();
                let variations =
                    variations.map(|v| (Some(v["variation"].clone()), items(&v, "sets")));
                for (variation, sets) in variations.chain([warmup]) {
                    for set in sets {
                        let at_set = json!({
                            "week": week_number,
                            "day": day_number,
                            "exercise": identity,
                            "variation": variation,
                            "set": set["set"],
                        });
                        found.push(("SetAddress", at_set));
                    }
                }
            }
        }
    }
    found
}

#[test]
fn every_address_built_from_an_output_is_valid_and_unique_in_its_program() {
    let any_address = RESOLVED.validator_of("Address");
    let kinds = ["WeekAddress", "DayAddress", "ExerciseAddress", "SetAddress"];
    let by_kind: BTreeMap<_, _> = kinds
        .into_iter()
        .map(|kind| (kind, RESOLVED.validator_of(kind)))
        .collect();
    let mut seen_kinds = BTreeSet::new();
    let mut failed = Vec::new();
    for (path, output) in RESOLVED.outputs() {
        let mut unique = BTreeSet::new();
        for (kind, address) in addresses(&output) {
            seen_kinds.insert(kind);
            let case = format!("{} {kind} {address}", shown(&path));
            failed.extend(failures(&by_kind[kind], &case, &address));
            failed.extend(failures(&any_address, &case, &address));
            if !unique.insert(address.to_string()) {
                failed.push(format!("{case}: not unique"));
            }
        }
    }
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
    assert_eq!(seen_kinds, BTreeSet::from(kinds));
}

#[test]
fn an_address_holds_exactly_the_keys_of_its_kind() {
    let any_address = RESOLVED.validator_of("Address");
    let identity = json!({ "label": null, "names": ["keg lift"] });
    let rejected = [
        json!({}),
        json!({ "week": 0 }),
        json!({ "week": 1, "set": 1 }),
        json!({ "week": 1, "day": 1, "exercise": { "label": null, "names": [] } }),
        json!({ "week": 1, "day": 1, "exercise": identity, "set": 1 }),
        json!({ "week": 1, "day": 1, "exercise": identity, "variation": 1 }),
        json!({ "week": 1, "day": 1, "exercise": identity, "variation": 1, "set": 1, "order": 2 }),
    ];
    let accepted: Vec<_> = (rejected.iter())
        .filter(|address| any_address.is_valid(address))
        .collect();
    assert!(accepted.is_empty(), "accepted {accepted:?}");
}

enum Change {
    Remove,
    Add(Value),
    Set(Value),
}

use Change::{Add, Remove, Set};

fn object<'a>(instance: &'a mut Value, pointer: &str) -> &'a mut Map<String, Value> {
    instance
        .pointer_mut(pointer)
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| panic!("{pointer} is an object in the output"))
}

fn change(instance: &mut Value, pointer: &str, change: Change) {
    let (parent, key) = pointer.rsplit_once('/').expect("the pointer has a key");
    match change {
        Remove => {
            let removed = object(instance, parent).remove(key);
            assert!(removed.is_some(), "{pointer} is in the output");
        }
        Add(value) => {
            let replaced = object(instance, parent).insert(key.to_owned(), value);
            assert!(replaced.is_none(), "{pointer} is not in the output");
        }
        Set(value) => match instance.pointer_mut(pointer) {
            Some(old) => *old = value,
            None => panic!("{pointer} is in the output"),
        },
    }
}

fn assert_rejects(schema: &Schema, source: &str, cases: Vec<(&str, &str, &str, Change)>) {
    let validator = schema.validator();
    let valid = schema.output(source);
    let failed = failures(&validator, "the unchanged output", &valid);
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
    let mut accepted = Vec::new();
    for (case, parent, key, how) in cases {
        let pointer = format!("{parent}/{key}");
        let mut instance = valid.clone();
        change(&mut instance, &pointer, how);
        if validator.is_valid(&instance) {
            accepted.push(format!("{case}: at {pointer:?}: the schema accepted it"));
        }
    }
    assert!(
        accepted.is_empty(),
        "{}:\n{}",
        schema.file,
        accepted.join("\n")
    );
}

#[test]
fn the_program_schema_rejects_a_changed_shape() {
    let entry = "/weeks/0/days/0/entries/0";
    let section = &format!("{entry}/sections/0");
    let group = &format!("{section}/groups/0");
    let load = &format!("{group}/modifiers/0");
    let increase = &format!("{entry}/sections/1/value/progression/increase");
    let tags = &format!("{entry}/sections/2/value/numbers");
    let cases = vec![
        ("a removed key", entry, "headerText", Remove),
        ("a removed null", entry, "header/equipment", Remove),
        ("an added key", entry, "extra", Add(json!(null))),
        ("an added key in a variant", load, "extra", Add(json!(1))),
        ("a number for a string", entry, "headerText", Set(json!(7))),
        ("a number for a decimal", load, "amount", Set(json!(120.5))),
        ("a null for an array", entry, "notes", Set(json!(null))),
        ("a comma decimal", load, "amount", Set(json!("2,5"))),
        ("an exponent", load, "amount", Set(json!("1e3"))),
        ("no whole part", load, "amount", Set(json!(".5"))),
        ("no fraction digits", load, "amount", Set(json!("5."))),
        ("a plus sign", load, "amount", Set(json!("+5"))),
        ("two points", load, "amount", Set(json!("1.2.3"))),
        ("an empty decimal", increase, "amount", Set(json!(""))),
        ("a trailing newline", increase, "amount", Set(json!("5\n"))),
        ("a unit not known", increase, "unit", Set(json!("st"))),
        ("line 0", entry, "span/start/line", Set(json!(0))),
        ("a negative count", group, "count", Set(json!(-1))),
        ("a count past u32", group, "count", Set(json!(1_u64 << 32))),
        ("a fractional count", group, "count", Set(json!(2.5))),
        ("a negative tag", tags, "0", Set(json!(-3))),
        ("an unknown kind", load, "kind", Set(json!("tempo"))),
        ("an unknown section", section, "kind", Set(json!("notes"))),
    ];
    let source = "# Base\n## Monday\nFront Squat / 5x3 120.5kg / progress: lp(2.5kg) / id: tags(3)";
    assert_rejects(&PROGRAM, source, cases);
}

#[test]
fn the_resolved_schema_rejects_a_changed_shape() {
    let week = "/weeks/0";
    let exercise = "/weeks/0/days/0/exercises/0";
    let variation = &format!("{exercise}/setVariations/0");
    let set = &format!("{variation}/sets/0");
    let warmup = &format!("{exercise}/warmup");
    let entry = "/progressions/0";
    let cases = vec![
        ("a removed key", exercise, "equipment", Remove),
        ("a removed null", set, "timer", Remove),
        ("an added key", exercise, "order", Add(json!(1))),
        ("an added key in a set", set, "extra", Add(json!(null))),
        ("an added key in a warmup", warmup, "extra", Add(json!(1))),
        ("a number for a string", week, "name", Set(json!(7))),
        (
            "a number for a decimal",
            set,
            "load/amount",
            Set(json!(100.5)),
        ),
        ("a string for a number", set, "set", Set(json!("1"))),
        ("set 0", set, "set", Set(json!(0))),
        ("week 0", week, "week", Set(json!(0))),
        ("a negative rest", set, "rest", Set(json!(-1))),
        (
            "a fractional index",
            exercise,
            "progression",
            Set(json!(0.5)),
        ),
        (
            "an unknown warmup kind",
            warmup,
            "kind",
            Set(json!("partial")),
        ),
        (
            "a none progression",
            entry,
            "progression",
            Set(json!({ "kind": "none" })),
        ),
        ("no variants", exercise, "variants", Set(json!([]))),
        (
            "two current variants",
            exercise,
            "variants",
            Set(
                json!([{ "name": "Keg Lift", "current": true }, { "name": "Log Lift", "current": true }]),
            ),
        ),
        (
            "no current variant",
            exercise,
            "variants",
            Set(json!([{ "name": "Keg Lift", "current": false }])),
        ),
        (
            "two current set variations",
            exercise,
            "setVariations",
            Set(
                json!([{ "variation": 1, "current": true, "sets": [] }, { "variation": 2, "current": true, "sets": [] }]),
            ),
        ),
        (
            "no current set variation",
            exercise,
            "setVariations",
            Set(json!([{ "variation": 1, "current": false, "sets": [] }])),
        ),
        ("no names", exercise, "exercise/names", Set(json!([]))),
        ("an unknown unit", set, "load/unit", Set(json!("st"))),
    ];
    let source = "# Base\n## Monday\nKeg Lift / 2x5 100kg @8 / warmup: 1x5 / progress: lp(2.5kg)";
    assert_rejects(&RESOLVED, source, cases);
}
