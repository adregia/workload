//! Validates serialized program models, resolved programs, completed workouts,
//! athlete settings, pieces of program text, and structure edits against their
//! JSON Schemas under `schemas/` (the schemas consumed by tooling outside Rust).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use jsonschema::Validator;
use serde_json::{Map, Value, json};
use workload::model::Program;
use workload::{
    AthleteSettings, CompletedWorkout, Exercise, ExerciseList, ExerciseOrigin, ParseMode,
    StructureEdit, resolve, write_back,
};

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

const COMPLETED_WORKOUT: &str = "schemas/completed-workout.schema.json";
const ATHLETE_SETTINGS: &str = "schemas/athlete-settings.schema.json";
const BUILDER: &str = "schemas/builder.schema.json";

fn schema_json(file: &str) -> Value {
    let path = repository().join(file);
    serde_json::from_str(&read(&path)).expect("the schema is JSON")
}

impl Schema {
    fn json(&self) -> Value {
        schema_json(self.file)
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
        files_ending(&repository().join("conformance"), ".wkl", &mut paths);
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

fn files_ending(folder: &Path, suffix: &str, found: &mut Vec<PathBuf>) {
    let mut items: Vec<_> = fs::read_dir(folder)
        .expect("the folder can be read")
        .map(|item| item.expect("the folder entry can be read").path())
        .collect();
    items.sort();
    for path in items {
        if path.is_dir() {
            files_ending(&path, suffix, found);
        } else if path.to_string_lossy().ends_with(suffix) {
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
    for file in SCHEMAS.map(|schema| schema.file).into_iter().chain([
        COMPLETED_WORKOUT,
        ATHLETE_SETTINGS,
        BUILDER,
    ]) {
        if let Err(error) = jsonschema::draft202012::meta::validate(&schema_json(file)) {
            panic!("{file}: at {:?}: {error}", error.instance_path().as_str());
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

fn unseen_kinds(schema: &Value, instances: &[(PathBuf, Value)]) -> Vec<String> {
    let declared = declared_kinds(schema);
    assert!(!declared.is_empty(), "the schema declares no kinds");
    let validator = jsonschema::draft202012::new(schema).expect("the schema compiles");
    // A `oneOf` retains annotations only from its matching branch, so each
    // `properties` annotation under a branch confirms that an object matched it.
    let mut seen = BTreeSet::new();
    for (path, json) in instances {
        let evaluation = validator.evaluate(json);
        assert!(evaluation.flag().valid, "{}", shown(path));
        for annotation in evaluation.iter_annotations() {
            if let Some(branch) = annotation.schema_location.strip_suffix("/properties") {
                if let Some(kind) = declared.get(branch) {
                    seen.insert(kind.clone());
                }
            }
        }
    }
    (declared.values())
        .filter(|kind| !seen.contains(kind))
        .map(|Kind { definition, kind }| format!("{definition} {kind:?}"))
        .collect()
}

#[test]
fn every_kind_each_schema_declares_appears_in_some_output() {
    for schema in SCHEMAS {
        let unseen = unseen_kinds(&schema.json(), &schema.outputs());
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
fn a_definition_that_two_schemas_have_is_the_same_in_both() {
    let definitions = |file: &str| {
        let definitions = schema_json(file)["$defs"].as_object().cloned();
        definitions.unwrap_or_default()
    };
    let [program, resolved, builder] = [PROGRAM.file, RESOLVED.file, BUILDER].map(definitions);
    for (one, other) in [
        (&program, &resolved),
        (&program, &builder),
        (&resolved, &builder),
    ] {
        let shared: Vec<_> = one
            .keys()
            .filter(|name| other.contains_key(*name))
            .collect();
        assert!(shared.len() > 5, "the schemas share {shared:?}");
        let differ: Vec<_> = shared
            .into_iter()
            .filter(|name| one[*name] != other[*name])
            .collect();
        assert!(differ.is_empty(), "these definitions differ: {differ:?}");
    }
}

fn conformance_items(list: &str, key: &str) -> Vec<(PathBuf, Value)> {
    let mut paths = Vec::new();
    files_ending(&repository().join("conformance"), ".json", &mut paths);
    let mut found = Vec::new();
    for path in paths {
        let case: Value = serde_json::from_str(&read(&path)).expect("the case is JSON");
        let items = case[list].as_array().cloned().unwrap_or_default();
        found.extend(items.iter().map(|item| (path.clone(), item[key].clone())));
    }
    found
}

#[test]
fn the_builder_schema_has_the_shape_of_every_conformance_piece_and_edit() {
    let schema = schema_json(BUILDER);
    let (not_printed, mut shapes): (Vec<_>, Vec<_>) = conformance_items("print", "piece")
        .into_iter()
        .partition(|(path, _)| path.ends_with("print/shapes-that-are-not-printed.json"));
    shapes.extend(conformance_items("edits", "edit"));
    let unseen = unseen_kinds(&schema, &shapes);
    assert!(unseen.is_empty(), "no case has {unseen:?}");
    let validator = jsonschema::draft202012::new(&schema).expect("the schema compiles");
    assert!(
        !not_printed.is_empty(),
        "no case has a shape that isn't printed"
    );
    for (_, piece) in not_printed {
        assert!(!validator.is_valid(&piece), "the schema accepts {piece}");
    }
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
    let identity = json!({ "label": null, "names": ["keg lift"], "equipment": [null] });
    let exercise = json!({ "week": 1, "day": 1, "exercise": identity });
    assert!(any_address.is_valid(&exercise), "rejected {exercise}");
    let rejected = [
        json!({}),
        json!({ "week": 0 }),
        json!({ "week": 1, "set": 1 }),
        json!({ "week": 1, "day": 1, "exercise": { "label": null, "names": [], "equipment": [] } }),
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

fn object_pointers(value: &Value, pointer: &str, found: &mut Vec<String>) {
    let children: Vec<(String, &Value)> = match value {
        Value::Object(fields) => {
            found.push(pointer.to_owned());
            fields.iter().map(|(key, v)| (key.clone(), v)).collect()
        }
        Value::Array(items) => (items.iter().enumerate())
            .map(|(index, v)| (index.to_string(), v))
            .collect(),
        _ => Vec::new(),
    };
    for (key, child) in children {
        object_pointers(child, &format!("{pointer}/{key}"), found);
    }
}

#[test]
fn the_builder_schema_and_its_readers_reject_the_same_changed_shapes() {
    let validator = jsonschema::draft202012::new(&schema_json(BUILDER)).expect("it compiles");
    let is_read = |piece: &Value| {
        let piece = workload::json::parse(&piece.to_string()).expect("the piece is JSON");
        workload::print(&piece).is_ok() || StructureEdit::from_json(&piece).is_ok()
    };
    let mut accepted = Vec::new();
    let pieces = conformance_items("print", "piece").into_iter();
    for (_, piece) in pieces.chain(conformance_items("edits", "edit")) {
        if !is_read(&piece) {
            continue;
        }
        let mut pointers = Vec::new();
        object_pointers(&piece, "", &mut pointers);
        for parent in pointers {
            let keys: Vec<_> = object(&mut piece.clone(), &parent)
                .keys()
                .cloned()
                .collect();
            let changes = keys
                .iter()
                .flat_map(|key| [(&**key, Remove), (&**key, Set(json!({})))]);
            for (key, how) in changes.chain([("extra", Add(json!(null)))]) {
                let mut changed = piece.clone();
                change(&mut changed, &format!("{parent}/{key}"), how);
                if validator.is_valid(&changed) || is_read(&changed) {
                    accepted.push(changed.to_string());
                }
            }
        }
    }
    assert!(accepted.is_empty(), "accepted:\n{}", accepted.join("\n"));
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
        (
            "a removed null",
            entry,
            "header/variants/0/equipment",
            Remove,
        ),
        ("an added key", entry, "extra", Add(json!(null))),
        ("an added key in a variant", load, "extra", Add(json!(1))),
        ("a number for a string", entry, "headerText", Set(json!(7))),
        ("a number for a decimal", load, "amount", Set(json!(120.5))),
        ("a null for an array", entry, "notes", Set(json!(null))),
        ("a comma decimal", load, "amount", Set(json!("2,5"))),
        ("an exponent", load, "amount", Set(json!("1e3"))),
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
        ("a tag past i32", tags, "0", Set(json!(1_u64 << 31))),
        ("an unknown kind", load, "kind", Set(json!("tempo"))),
        ("an unknown section", section, "kind", Set(json!("notes"))),
    ];
    let source = "# Base\n## Monday\nFront Squat / 5x3 120.5kg / progress: lp(2.5kg) / id: tags(3)";
    assert_rejects(&PROGRAM, source, cases);
}

#[test]
fn the_program_schema_accepts_and_validates_front_matter() {
    let source = "---\ntitle: Four-Day Split\nauthor: Coach\n---\n# Base\n## Monday\nFront Squat / 5x3 120.5kg\n";
    let parsed = workload::parse_with_mode(source, ParseMode::Extended);
    assert_eq!(parsed.errors, []);
    let program = Program::from_tree(&parsed.tree);
    let printed = program.to_json().to_string();
    let valid: Value = serde_json::from_str(&printed).expect("the printed output is JSON");
    let validator = PROGRAM.validator();
    let failed = failures(&validator, "front matter output", &valid);
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
    let cases = [
        ("a removed text", "/frontMatter", "text", Remove),
        ("a removed span", "/frontMatter", "span", Remove),
        ("an added key", "/frontMatter", "extra", Add(json!(true))),
        ("a number for text", "/frontMatter", "text", Set(json!(7))),
        (
            "a string for frontMatter",
            "",
            "frontMatter",
            Set(json!("raw")),
        ),
    ];
    for (case, parent, key, how) in cases {
        let pointer = format!("{parent}/{key}");
        let mut instance = valid.clone();
        change(&mut instance, &pointer, how);
        assert!(
            !validator.is_valid(&instance),
            "{case}: at {pointer:?}: the schema accepted it"
        );
    }
}

#[test]
fn the_resolved_schema_rejects_a_changed_shape() {
    let week = "/weeks/0";
    let exercise = "/weeks/0/days/0/exercises/0";
    let variation = &format!("{exercise}/setVariations/0");
    let set = &format!("{variation}/sets/0");
    let warmup = &format!("{exercise}/warmup");
    let sources = &format!("{exercise}/sources");
    let entry = "/progressions/0";
    let cases = vec![
        ("a removed key", exercise, "variants/0/equipment", Remove),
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
                json!([{ "name": "Keg Lift", "equipment": null, "current": true }, { "name": "Log Lift", "equipment": null, "current": true }]),
            ),
        ),
        (
            "no current variant",
            exercise,
            "variants",
            Set(json!([{ "name": "Keg Lift", "equipment": null, "current": false }])),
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
        (
            "no set variations",
            exercise,
            "setVariations",
            Set(json!([])),
        ),
        ("no names", exercise, "exercise/names", Set(json!([]))),
        ("an unknown unit", set, "load/unit", Set(json!("st"))),
        ("removed sources", exercise, "sources", Remove),
        ("a removed null source", sources, "description", Remove),
        ("an added source", sources, "superset", Add(json!(null))),
        ("a source with no span", sources, "sets/span", Remove),
        ("a null span", sources, "warmup/span", Set(json!(null))),
        (
            "an added key in a source",
            sources,
            "sets/line",
            Add(json!(3)),
        ),
        (
            "an unknown source kind",
            sources,
            "progression/kind",
            Set(json!("template")),
        ),
    ];
    let source = "# Base\n## Monday\nKeg Lift / 2x5 100kg @8 / warmup: 1x5 / progress: lp(2.5kg)";
    assert_rejects(&RESOLVED, source, cases);
}

fn workout_fixture(name: &str) -> String {
    read(&repository().join("crates/workload/tests/schema").join(name))
}

fn completed_workout() -> Value {
    serde_json::from_str(&workout_fixture("completed-workout.json")).expect("the fixture is JSON")
}

fn completed_workout_validator() -> Validator {
    jsonschema::draft202012::new(&schema_json(COMPLETED_WORKOUT)).expect("the schema compiles")
}

fn read_workout(instance: &Value) -> Result<CompletedWorkout, workload::model::JsonError> {
    let value = workload::json::parse(&instance.to_string()).expect("the instance is JSON");
    CompletedWorkout::from_json(&value)
}

#[test]
fn a_definition_the_completed_workout_schema_shares_is_the_same_in_the_resolved_schema() {
    let completed = schema_json(COMPLETED_WORKOUT);
    let resolved = RESOLVED.json();
    let definitions = |schema: &Value| schema["$defs"].as_object().cloned().unwrap_or_default();
    let (completed, resolved) = (definitions(&completed), definitions(&resolved));
    let shared: Vec<_> = completed
        .keys()
        .filter(|name| resolved.contains_key(*name))
        .collect();
    assert_eq!(shared, ["Identity", "Ordinal", "WholeNumber"]);
    let differ: Vec<_> = shared
        .into_iter()
        .filter(|name| completed[*name] != resolved[*name])
        .collect();
    assert!(differ.is_empty(), "these definitions differ: {differ:?}");
}

#[test]
fn the_fixture_workout_matches_its_schema_and_reads_back_unchanged() {
    let fixture = completed_workout();
    let failed = failures(
        &completed_workout_validator(),
        "completed-workout.json",
        &fixture,
    );
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
    let workout = read_workout(&fixture).expect("the reader accepts the fixture");
    let printed: Value =
        serde_json::from_str(&workout.to_json().to_string()).expect("the printed workout is JSON");
    assert_eq!(printed, fixture);
}

#[test]
fn every_conformance_workout_matches_its_schema_and_reads_back_unchanged() {
    let validator = completed_workout_validator();
    let mut paths = Vec::new();
    files_ending(
        &repository().join("conformance"),
        ".workout.json",
        &mut paths,
    );
    assert!(!paths.is_empty(), "no conformance workouts were found");
    for path in paths {
        let instance: Value = serde_json::from_str(&read(&path)).expect("the workout is JSON");
        let failed = failures(&validator, &shown(&path), &instance);
        assert!(failed.is_empty(), "\n{}", failed.join("\n"));
        let workout =
            read_workout(&instance).unwrap_or_else(|error| panic!("{}: {error}", shown(&path)));
        let printed: Value = serde_json::from_str(&workout.to_json().to_string())
            .expect("the printed workout is JSON");
        assert_eq!(printed, instance, "{}", shown(&path));
    }
}

#[test]
fn every_set_of_the_fixture_workout_has_an_address_in_its_resolved_program() {
    let source = workout_fixture("completed-workout.wkl");
    let in_program: BTreeSet<String> = addresses(&RESOLVED.output(&source))
        .into_iter()
        .map(|(_, address)| address.to_string())
        .collect();
    let set_address = RESOLVED.validator_of("SetAddress");
    let fixture = completed_workout();
    let items = |value: &Value, key: &str| value[key].as_array().cloned().unwrap_or_default();
    let (mut working_sets, mut warmup_sets) = (0, 0);
    for exercise in items(&fixture, "exercises") {
        for set in items(&exercise, "sets") {
            let address = json!({
                "week": fixture["week"],
                "day": fixture["day"],
                "exercise": exercise["exercise"],
                "variation": set["variation"],
                "set": set["set"],
            });
            assert!(set_address.is_valid(&address), "{address}");
            assert!(
                in_program.contains(&address.to_string()),
                "{address} is not in the resolved program"
            );
            if set["variation"].is_null() {
                warmup_sets += 1;
            } else {
                working_sets += 1;
            }
        }
    }
    assert!(working_sets > 0 && warmup_sets > 0);
    let tree = workload::parse(&source).tree;
    let program = Program::from_tree(&tree);
    let names = [
        "Keg Lift",
        "Log Lift",
        "Sled Drag",
        "Yoke Walk",
        "Dead Hang",
    ];
    let exercises = names.map(|name| Exercise::new(name, ExerciseOrigin::Custom));
    let resolved = resolve(&program, &ExerciseList::new(exercises));
    let workout = read_workout(&fixture).expect("the reader accepts the fixture");
    let written = write_back(&tree, &resolved, &workout, None);
    let errors: Vec<_> = written.errors.iter().map(ToString::to_string).collect();
    assert_eq!(errors, [] as [String; 0]);
    let failed_once = source.replace("10%, 2, 0)", "10%, 2, 1)");
    let summed = failed_once.replace("Yoke Walk / 2x10 /", "Yoke Walk / 2x10 10lb /");
    assert_eq!(written.text(), summed);
    assert_eq!(written.edits().len(), 2, "{:?}", written.edits());
}

#[test]
fn the_completed_workout_schema_and_the_reader_reject_the_same_changed_shapes() {
    let exercise = "/exercises/0";
    let set = "/exercises/0/sets/2";
    let weight = "/exercises/0/sets/2/weight";
    let cases = vec![
        ("a removed key", "", "day", Remove),
        ("a removed null", set, "rpe", Remove),
        ("an added key", "", "date", Add(json!("2027-01-04"))),
        ("an added key in a set", set, "seconds", Add(json!(30))),
        (
            "an added key in an identity",
            exercise,
            "exercise/order",
            Add(json!(null)),
        ),
        ("an added key in a weight", weight, "asks", Add(json!(true))),
        ("week 0", "", "week", Set(json!(0))),
        ("a string for a number", "", "day", Set(json!("1"))),
        ("set 0", set, "set", Set(json!(0))),
        ("a null set", set, "set", Set(json!(null))),
        ("variation 0", set, "variation", Set(json!(0))),
        ("negative reps", set, "reps", Set(json!(-1))),
        ("fractional reps", set, "reps", Set(json!(4.5))),
        ("reps past u32", set, "reps", Set(json!(1_u64 << 32))),
        ("null reps", set, "reps", Set(json!(null))),
        ("no names", exercise, "exercise/names", Set(json!([]))),
        (
            "a number for a name",
            exercise,
            "exercise/names/0",
            Set(json!(7)),
        ),
        (
            "a number for a label",
            exercise,
            "exercise/label",
            Set(json!(7)),
        ),
        ("a null for an array", exercise, "sets", Set(json!(null))),
        ("a number for a weight", set, "weight", Set(json!(100))),
        ("a number for an amount", weight, "amount", Set(json!(100))),
        ("a negative amount", weight, "amount", Set(json!("-100"))),
        ("an exponent", weight, "amount", Set(json!("1e2"))),
        ("no whole part", weight, "amount", Set(json!(".5"))),
        ("no fraction digits", weight, "amount", Set(json!("5."))),
        ("an empty amount", weight, "amount", Set(json!(""))),
        ("a trailing newline", weight, "amount", Set(json!("5\n"))),
        ("a percentage", weight, "unit", Set(json!("%"))),
        ("a unit not known", weight, "unit", Set(json!("st"))),
        ("a number for a unit", weight, "unit", Set(json!(7))),
        ("a number for an rpe", set, "rpe", Set(json!(8))),
        ("an rpe above 10", set, "rpe", Set(json!("10.5"))),
        ("an rpe just above 10", set, "rpe", Set(json!("10.000001"))),
        ("an rpe of 11", set, "rpe", Set(json!("11"))),
        ("an rpe of 100", set, "rpe", Set(json!("100"))),
        ("a signed rpe", set, "rpe", Set(json!("-1"))),
        ("an empty rpe", set, "rpe", Set(json!(""))),
    ];
    let validator = completed_workout_validator();
    let valid = completed_workout();
    let mut accepted = Vec::new();
    for (case, parent, key, how) in cases {
        let pointer = format!("{parent}/{key}");
        let mut instance = valid.clone();
        change(&mut instance, &pointer, how);
        if validator.is_valid(&instance) {
            accepted.push(format!("{case}: at {pointer:?}: the schema accepted it"));
        }
        if read_workout(&instance).is_ok() {
            accepted.push(format!("{case}: at {pointer:?}: the reader accepted it"));
        }
    }
    assert!(accepted.is_empty(), "\n{}", accepted.join("\n"));
}

#[test]
fn the_completed_workout_schema_and_the_reader_accept_the_same_decimals() {
    let set = "/exercises/0/sets/2";
    let cases = [
        ("weight/amount", "0"),
        ("weight/amount", "0072.50"),
        ("weight/amount", "340282366920938463463374607431768211456.5"),
        ("rpe", "0"),
        ("rpe", "9.99"),
        ("rpe", "10.000"),
        ("rpe", "0010"),
        ("rpe", "007.25"),
    ];
    let validator = completed_workout_validator();
    for (key, decimal) in cases {
        let pointer = format!("{set}/{key}");
        let mut instance = completed_workout();
        change(&mut instance, &pointer, Set(json!(decimal)));
        assert!(validator.is_valid(&instance), "the schema: {decimal:?}");
        assert!(read_workout(&instance).is_ok(), "the reader: {decimal:?}");
    }
}

#[test]
fn only_the_reader_rejects_an_address_that_is_listed_twice() {
    let validator = completed_workout_validator();
    for list in ["/exercises", "/exercises/0/sets"] {
        let mut instance = completed_workout();
        let items = (instance.pointer_mut(list))
            .and_then(Value::as_array_mut)
            .expect("the fixture has the list");
        items.push(items[0].clone());
        assert!(validator.is_valid(&instance), "the schema: {list}");
        assert!(read_workout(&instance).is_err(), "the reader: {list}");
    }
}

fn settings_validator() -> Validator {
    jsonschema::draft202012::new(&schema_json(ATHLETE_SETTINGS)).expect("the schema compiles")
}

fn read_settings(instance: &Value) -> Result<AthleteSettings, workload::model::JsonError> {
    let value = workload::json::parse(&instance.to_string()).expect("the instance is JSON");
    AthleteSettings::from_json(&value)
}

fn athlete_settings() -> Value {
    json!({
        "unit": "kg",
        "exercises": [
            {
                "name": "keg lift",
                "equipment": "sandbag",
                "oneRepMax": {"amount": "140.50", "unit": "lb"},
                "rounding": "2.5"
            },
            {"name": "keg lift", "equipment": null, "oneRepMax": null, "rounding": null}
        ]
    })
}

#[test]
fn athlete_settings_match_their_schema_and_read_back_unchanged() {
    let validator = settings_validator();
    let mut paths = Vec::new();
    let conformance = repository().join("conformance");
    files_ending(&conformance, ".settings.json", &mut paths);
    assert!(!paths.is_empty(), "no conformance settings were found");
    let read_file = |path: &PathBuf| {
        let instance = serde_json::from_str(&read(path)).expect("the settings are JSON");
        (shown(path), instance)
    };
    let instances = paths.iter().map(read_file);
    let example = ("the example".to_owned(), athlete_settings());
    for (name, instance) in instances.chain([example]) {
        let failed = failures(&validator, &name, &instance);
        assert!(failed.is_empty(), "\n{}", failed.join("\n"));
        let settings = read_settings(&instance).unwrap_or_else(|e| panic!("{name}: {e}"));
        let printed: Value = serde_json::from_str(&settings.to_json().to_string())
            .expect("the printed settings are JSON");
        assert_eq!(printed, instance, "{name}");
    }
}

#[test]
fn the_athlete_settings_schema_and_the_reader_reject_the_same_changed_shapes() {
    let exercise = "/exercises/0";
    let max = "/exercises/0/oneRepMax";
    let cases = vec![
        ("a removed key", "", "unit", Remove),
        ("a removed null", "/exercises/1", "rounding", Remove),
        ("an added key", "", "sex", Add(json!(null))),
        (
            "an added key in an exercise",
            exercise,
            "label",
            Add(json!(null)),
        ),
        ("a unit not known", "", "unit", Set(json!("st"))),
        ("a percentage for a unit", "", "unit", Set(json!("%"))),
        ("a null for an array", "", "exercises", Set(json!(null))),
        ("a null name", exercise, "name", Set(json!(null))),
        (
            "a number for equipment",
            exercise,
            "equipment",
            Set(json!(7)),
        ),
        ("a number for a max", exercise, "oneRepMax", Set(json!(100))),
        ("a negative max", max, "amount", Set(json!("-100"))),
        ("a max as a percentage", max, "unit", Set(json!("%"))),
        (
            "a number for an increment",
            exercise,
            "rounding",
            Set(json!(5)),
        ),
        ("an increment of 0", exercise, "rounding", Set(json!("0"))),
        (
            "an increment of 0.00",
            exercise,
            "rounding",
            Set(json!("0.00")),
        ),
        (
            "a negative increment",
            exercise,
            "rounding",
            Set(json!("-5")),
        ),
    ];
    let validator = settings_validator();
    for (case, parent, key, how) in cases {
        let mut instance = athlete_settings();
        change(&mut instance, &format!("{parent}/{key}"), how);
        assert!(!validator.is_valid(&instance), "the schema accepted {case}");
        assert!(
            read_settings(&instance).is_err(),
            "the reader accepted {case}"
        );
    }
    let mut twice = athlete_settings();
    let exercises = twice["exercises"].as_array_mut().expect("a list");
    exercises.push(exercises[0].clone());
    assert!(validator.is_valid(&twice), "a schema can't express this");
    assert!(read_settings(&twice).is_err());
}
