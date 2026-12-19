//! Executes the conformance suite under `conformance/` and verifies that
//! every rule declared in `conformance/rules.json` is cited by at least one
//! case. See the repository README for the case format.

mod actual;
#[path = "../common/mod.rs"]
mod common;
mod selftest;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use common::match_expectation;
use workload::json::{self, Object, Value};
use workload::model::Program;
use workload::{Exercise, ExerciseList, ExerciseOrigin};

#[test]
fn conformance_cases_pass() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let failures = suite_failures(&root);
    assert!(
        failures.is_empty(),
        "conformance failures: {}\n\n{}\n",
        failures.len(),
        failures.join("\n\n")
    );
}

fn suite_failures(root: &Path) -> Vec<String> {
    let mut failures = Vec::new();
    let rules = rule_ids(root, &mut failures);
    let mut cited = BTreeSet::new();
    for case in cases(root, &mut failures) {
        let name = format!("{}.json", repo_relative(root, &case));
        let messages = run_case(&case, &rules, &mut cited);
        failures.extend(messages.into_iter().map(|m| format!("{name}: {m}")));
    }
    let uncovered: Vec<_> = rules.difference(&cited).map(String::as_str).collect();
    if !uncovered.is_empty() {
        let count = match uncovered.len() {
            1 => "1 rule is".to_owned(),
            count => format!("{count} rules are"),
        };
        failures.push(format!(
            "conformance/rules.json: {count} not cited by any case:\n  {}",
            uncovered.join("\n  ")
        ));
    }
    failures
}

fn rule_ids(root: &Path, failures: &mut Vec<String>) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let rules = match read_json(&root.join("rules.json")) {
        Ok(Value::Array(rules)) => rules,
        Ok(_) => {
            failures.push("conformance/rules.json: expected an array of rules".to_owned());
            return ids;
        }
        Err(error) => {
            failures.push(format!("conformance/rules.json: {error}"));
            return ids;
        }
    };
    for (index, rule) in rules.iter().enumerate() {
        match rule_id(rule) {
            Ok(id) if ids.insert(id.to_owned()) => {}
            Ok(id) => failures.push(format!(
                "conformance/rules.json: [{index}]: duplicate id `{id}`"
            )),
            Err(message) => failures.push(format!("conformance/rules.json: [{index}]: {message}")),
        }
    }
    ids
}

fn rule_id(rule: &Value) -> Result<&str, String> {
    let Value::Object(object) = rule else {
        return Err("expected an object with `id`, `rule` and `source`".to_owned());
    };
    if let Some((key, _)) = object
        .fields()
        .iter()
        .find(|(k, _)| !["id", "rule", "source"].contains(&k.as_str()))
    {
        return Err(format!(
            "unknown key `{key}`; a rule has `id`, `rule` and `source`"
        ));
    }
    let text = |key: &str| match rule.get(key) {
        Some(Value::String(text)) if !text.trim().is_empty() => Ok(text.as_str()),
        _ => Err(format!("expected a non-empty string `{key}`")),
    };
    let id = text("id")?;
    text("rule")?;
    text("source")?;
    Ok(id)
}

fn cases(root: &Path, failures: &mut Vec<String>) -> Vec<PathBuf> {
    let mut halves: BTreeMap<PathBuf, (bool, bool)> = BTreeMap::new();
    for path in files(root) {
        let top_level = path.parent() == Some(root);
        let file_name = path.file_name().and_then(|name| name.to_str());
        if top_level && file_name == Some("rules.json") {
            continue;
        }
        let file_name = file_name.unwrap_or_default();
        if let Some(stem) = file_name.strip_suffix(".wkl") {
            halves.entry(path.with_file_name(stem)).or_default().0 = true;
        } else if let Some(stem) = file_name.strip_suffix(".json") {
            halves.entry(path.with_file_name(stem)).or_default().1 = true;
        } else {
            failures.push(format!(
                "{}: not a case file; a case is a `.wkl` input and a `.json` expectation with the same name",
                repo_relative(root, &path)
            ));
        }
    }
    let mut cases = Vec::new();
    for (case, halves) in halves {
        let name = repo_relative(root, &case);
        match halves {
            (true, true) => cases.push(case),
            (true, false) => failures.push(format!("{name}.wkl: no `{name}.json` beside it")),
            (false, _) => failures.push(format!("{name}.json: no `{name}.wkl` beside it")),
        }
    }
    cases
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()));
    let mut found = Vec::new();
    for entry in entries {
        let path = entry.expect("a directory entry should be readable").path();
        let hidden = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'));
        if hidden {
            continue;
        }
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found.sort();
    found
}

fn run_case(case: &Path, rules: &BTreeSet<String>, cited: &mut BTreeSet<String>) -> Vec<String> {
    let expectation = match read_json(&with_suffix(case, ".json")) {
        Ok(expectation) => expectation,
        Err(error) => return vec![error],
    };
    let input = match fs::read_to_string(with_suffix(case, ".wkl")) {
        Ok(input) => input,
        Err(error) => return vec![format!("cannot read the `.wkl` input: {error}")],
    };
    let Value::Object(object) = &expectation else {
        return vec!["expected a JSON object".to_owned()];
    };
    let mut messages = Vec::new();
    let mut expected = Vec::new();
    let mut expected_model = None;
    let mut expected_structure = None;
    let mut exercises = None;
    let mut equipment = None;
    let mut resolution = Vec::new();
    for (key, value) in object.fields() {
        match key.as_str() {
            "rules" => check_rules(value, rules, cited, &mut messages),
            "diagnostics" | "tree" => expected.push((key.clone(), value.clone())),
            "structure" => expected_structure = Some(value),
            "model" => expected_model = Some(value),
            "exercises" => exercises = Some(exercise_list(value, &mut messages)),
            "equipment" => equipment = Some(equipment_names(value, &mut messages)),
            "resolution" | "resolved" => resolution.push((key.clone(), value.clone())),
            "note" if matches!(value, Value::String(_)) => {}
            "note" => messages.push(format!("note: expected a string, found {value}")),
            _ => messages.push(format!(
                "unknown key `{key}`; a case has `rules` and `diagnostics`, and may have `tree`, `structure`, `model`, `exercises`, `equipment`, `resolution`, `resolved`, and `note`"
            )),
        }
    }
    for required in ["rules", "diagnostics"] {
        if expectation.get(required).is_none() {
            messages.push(format!("missing the required key `{required}`"));
        }
    }
    if exercises.is_some() && expectation.get("resolution").is_none() {
        messages
            .push("missing the key `resolution`, which a case with `exercises` needs".to_owned());
    }
    if exercises.is_none() {
        let needing = resolution.iter().map(|(key, _)| key.as_str());
        for key in needing.chain(equipment.as_ref().map(|_| "equipment")) {
            messages.push(format!(
                "`{key}` needs `exercises`, the exercise list that the resolver gets"
            ));
        }
    }
    let parse = workload::parse(&input);
    let printed = parse.tree.to_string();
    if printed != input {
        messages.push(format!(
            "the tree does not print back to the input\n  expected: {input:?}\n  actual:   {printed:?}"
        ));
    }
    match_expectation(
        &Value::Object(Object::new(expected).expect("a parsed object has no key twice")),
        &actual::actual(&parse),
        "",
        &mut messages,
    );
    let program = Program::from_tree(&parse.tree);
    if let Some(expected_structure) = expected_structure {
        let structure = actual::diagnostics(&program.structure_errors());
        match_expectation(expected_structure, &structure, "structure", &mut messages);
    }
    if let Some(expected_model) = expected_model {
        match_expectation(expected_model, &program.to_json(), "model", &mut messages);
    }
    if let Some(exercises) = exercises {
        let defaults = exercises.iter().filter_map(Exercise::default_equipment);
        let equipment: Vec<_> = (defaults.map(str::to_owned))
            .chain(equipment.unwrap_or_default())
            .collect();
        let exercises = ExerciseList::new(exercises).with_equipment(equipment);
        let resolved = workload::resolve(&program, &exercises);
        let actual = Object::new(vec![
            (
                "resolution".to_owned(),
                actual::diagnostics(&resolved.errors),
            ),
            ("resolved".to_owned(), resolved.to_json()),
        ]);
        match_expectation(
            &Value::Object(Object::new(resolution).expect("a parsed object has no key twice")),
            &Value::Object(actual.expect("the keys differ")),
            "",
            &mut messages,
        );
    }
    messages
}

/// The exercises of a case: each is a name, or an object with exactly a
/// `name` and the `equipment` that the exercise has by default, which may be
/// `null`. The two keys may come in either order.
fn exercise_list(value: &Value, messages: &mut Vec<String>) -> Vec<Exercise> {
    let exercise = |item: &Value| match item {
        Value::String(name) => Some(Exercise::new(name.as_str(), ExerciseOrigin::BuiltIn)),
        Value::Object(object) => {
            let field = |key: &str| {
                let fields = object.fields().iter();
                let mut values = fields
                    .filter(|(name, _)| name == key)
                    .map(|(_, value)| value);
                values.next().filter(|_| object.fields().len() == 2)
            };
            let Some(Value::String(name)) = field("name") else {
                return None;
            };
            let exercise = Exercise::new(name.as_str(), ExerciseOrigin::BuiltIn);
            match field("equipment")? {
                Value::String(equipment) => {
                    Some(exercise.with_default_equipment(equipment.as_str()))
                }
                Value::Null => Some(exercise),
                _ => None,
            }
        }
        _ => None,
    };
    let exercises: Option<Vec<_>> = match value {
        Value::Array(items) => items.iter().map(exercise).collect(),
        _ => None,
    };
    exercises.unwrap_or_else(|| {
        messages.push(format!(
            "exercises: expected an array whose items are each an exercise name or an object with `name` and `equipment`, found {value}"
        ));
        Vec::new()
    })
}

/// The equipment names of a case, besides the default equipment of its
/// exercises.
fn equipment_names(value: &Value, messages: &mut Vec<String>) -> Vec<String> {
    let name = |item: &Value| match item {
        Value::String(name) => Some(name.clone()),
        _ => None,
    };
    let names: Option<Vec<_>> = match value {
        Value::Array(items) => items.iter().map(name).collect(),
        _ => None,
    };
    names.unwrap_or_else(|| {
        messages.push(format!(
            "equipment: expected an array of equipment names, found {value}"
        ));
        Vec::new()
    })
}

fn check_rules(
    value: &Value,
    rules: &BTreeSet<String>,
    cited: &mut BTreeSet<String>,
    messages: &mut Vec<String>,
) {
    let ids = match value {
        Value::Array(ids) if !ids.is_empty() => ids,
        _ => {
            messages.push(format!(
                "rules: expected a non-empty array of rule ids, found {value}"
            ));
            return;
        }
    };
    for id in ids {
        match id {
            Value::String(id) if rules.contains(id) => {
                cited.insert(id.clone());
            }
            Value::String(id) => messages.push(format!(
                "rules: `{id}` is not an id in conformance/rules.json"
            )),
            other => messages.push(format!("rules: expected a rule id, found {other}")),
        }
    }
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read: {e}"))?;
    json::parse(&text).map_err(|e| format!("invalid JSON at {e}"))
}

fn with_suffix(case: &Path, suffix: &str) -> PathBuf {
    let mut path = case.as_os_str().to_owned();
    path.push(suffix);
    path.into()
}

fn repo_relative(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
    format!("conformance/{}", parts.join("/"))
}
