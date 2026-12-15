//! Checks the model's JSON against `schemas/program.schema.json`, the
//! schema that tools outside Rust read the program with.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use jsonschema::Validator;
use serde_json::{Map, Value, json};
use workload::model::Program;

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

fn schema() -> Value {
    let path = repository().join("schemas/program.schema.json");
    serde_json::from_str(&read(&path)).expect("the schema is JSON")
}

fn validator() -> Validator {
    jsonschema::draft202012::new(&schema()).expect("the schema compiles")
}

fn model_json(source: &str) -> Value {
    let printed = Program::from_tree(&workload::parse(source).tree)
        .to_json()
        .to_string();
    serde_json::from_str(&printed).expect("the printed model is JSON")
}

fn outputs() -> Vec<(PathBuf, Value)> {
    let mut paths = vec![every_construct()];
    inputs(&repository().join("conformance"), &mut paths);
    assert!(paths.len() > 1, "no conformance inputs were found");
    paths
        .into_iter()
        .map(|path| {
            let json = model_json(&read(&path));
            (path, json)
        })
        .collect()
}

fn every_construct() -> PathBuf {
    repository().join("crates/workload/tests/schema/every-construct.wkl")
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
fn the_schema_is_a_valid_draft_2020_12_schema() {
    let schema = schema();
    if let Err(error) = jsonschema::draft202012::meta::validate(&schema) {
        panic!(
            "schemas/program.schema.json: at {:?}: {error}",
            error.instance_path().as_str()
        );
    }
}

#[test]
fn the_model_of_every_input_matches_the_schema() {
    let validator = validator();
    let failed: Vec<String> = outputs()
        .iter()
        .flat_map(|(path, json)| failures(&validator, &shown(path), json))
        .collect();
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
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
            let kind = branch_shape["properties"]["kind"]["const"]
                .as_str()
                .unwrap_or_else(|| panic!("{definition} branch {branch} fixes no kind"));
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
fn every_kind_the_schema_declares_appears_in_some_output() {
    let schema = schema();
    let declared = declared_kinds(&schema);
    assert!(!declared.is_empty(), "the schema declares no kinds");
    let validator = validator();
    // A `oneOf` keeps the annotations of the one branch that matched, so
    // each `properties` annotation under a branch says that an output
    // object matched that branch.
    let mut seen = BTreeSet::new();
    for (path, json) in outputs() {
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
    assert!(
        unseen.is_empty(),
        "no output exercises these schema branches; extend {}:\n{}",
        shown(&every_construct()),
        unseen.join("\n")
    );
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

#[test]
fn the_schema_rejects_a_changed_shape() {
    let validator = validator();
    let valid = model_json(
        "# Base\n## Monday\nFront Squat / 5x3 120.5kg / progress: lp(2.5kg) / id: tags(3)",
    );
    let failed = failures(&validator, "the unchanged output", &valid);
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));

    let entry = "/weeks/0/days/0/entries/0";
    let section = &format!("{entry}/sections/0");
    let group = &format!("{section}/groups/0");
    let load = &format!("{group}/modifiers/0");
    let increase = &format!("{entry}/sections/1/value/progression/increase");
    let tags = &format!("{entry}/sections/2/value/numbers");
    let cases = [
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
    let mut accepted = Vec::new();
    for (case, parent, key, how) in cases {
        let pointer = format!("{parent}/{key}");
        let mut instance = valid.clone();
        change(&mut instance, &pointer, how);
        if validator.is_valid(&instance) {
            accepted.push(format!("{case}: at {pointer:?}: the schema accepted it"));
        }
    }
    assert!(accepted.is_empty(), "\n{}", accepted.join("\n"));
}
