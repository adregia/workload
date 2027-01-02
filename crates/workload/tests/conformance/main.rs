//! Executes the conformance suite under `conformance/` and verifies that
//! every rule declared in `conformance/rules.json` is cited by at least one
//! case. See the repository README for the case format.

// Tables and end-to-end checks are long by nature; the limit is for the crates themselves.
#![allow(clippy::too_many_lines)]

mod actual;
#[path = "../common/mod.rs"]
mod common;
mod edits;
mod selftest;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use common::match_expectation;
use workload::json::{self, Object, Value};
use workload::model::Program;
use workload::{
    AthleteSettings, CompletedWorkout, Exercise, ExerciseList, ExerciseOrigin, ParseMode, Resolved,
    StructureEdit, Tree, WriteBack,
};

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

#[test]
fn spec_cites_every_rule_and_valid_conformance_cases() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let spec_path = repo.join("docs/spec.md");
    let ebnf_path = repo.join("docs/grammar.ebnf");
    let spec = fs::read_to_string(&spec_path).expect("docs/spec.md can be read");
    let ebnf = fs::read_to_string(&ebnf_path).expect("docs/grammar.ebnf can be read");
    assert!(!ebnf.trim().is_empty(), "docs/grammar.ebnf is empty");

    let mut rule_failures = Vec::new();
    let rules = rule_ids(&repo.join("conformance"), &mut rule_failures);
    assert!(rule_failures.is_empty(), "{rule_failures:?}");

    let missing_rules: Vec<_> = rules
        .iter()
        .filter(|id| !spec.contains(&format!("`{id}`")))
        .collect();
    assert!(
        missing_rules.is_empty(),
        "docs/spec.md does not cite these rule ids from conformance/rules.json:\n  {}",
        missing_rules
            .iter()
            .map(|id| id.as_str())
            .collect::<Vec<_>>()
            .join("\n  ")
    );

    let mut missing_cases = Vec::new();
    let mut mismatched_citations = Vec::new();
    let mut case_rules_cache: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut active_rule: Option<String> = None;
    for (line_idx, line) in spec.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("- ") {
            active_rule = None;
        }
        let mut rest = line;
        while let Some(open) = rest.find('(') {
            let after_open = &rest[open + 1..];
            let Some(close) = after_open.find(')') else {
                break;
            };
            let group = &after_open[..close];
            rest = &after_open[close + 1..];
            if !group.contains("conformance/") && !group.contains('`') {
                continue;
            }
            for clause in group.split(';') {
                let mut clause_rules = Vec::new();
                let mut clause_cases = Vec::new();
                let mut scan = clause;
                while let Some(start) = scan.find('`') {
                    let after_tick = &scan[start + 1..];
                    let Some(end) = after_tick.find('`') else {
                        break;
                    };
                    let token = &after_tick[..end];
                    scan = &after_tick[end + 1..];
                    if rules.contains(token) {
                        clause_rules.push(token.to_owned());
                    } else if token.starts_with("conformance/") && token.ends_with(".wkl") {
                        clause_cases.push(token.to_owned());
                    }
                }
                if !clause_rules.is_empty() {
                    active_rule = Some(clause_rules.last().unwrap().clone());
                }
                for case_path in clause_cases {
                    if !repo.join(&case_path).exists() {
                        missing_cases.push(case_path);
                        continue;
                    }
                    let expected_rules: Vec<String> = if !clause_rules.is_empty() {
                        clause_rules.clone()
                    } else if let Some(rule) = &active_rule {
                        vec![rule.clone()]
                    } else {
                        Vec::new()
                    };
                    if expected_rules.is_empty() {
                        mismatched_citations.push(format!(
                            "docs/spec.md:{}: `{case_path}` has no associated rule id",
                            line_idx + 1
                        ));
                        continue;
                    }
                    let declared = case_rules_cache
                        .entry(case_path.clone())
                        .or_insert_with(|| {
                            let json_path =
                                repo.join(case_path.trim_end_matches(".wkl").to_owned() + ".json");
                            let value = read_json(&json_path)
                                .unwrap_or_else(|e| panic!("{}: {e}", json_path.display()));
                            match value.get("rules") {
                                Some(Value::Array(items)) => items
                                    .iter()
                                    .filter_map(|item| match item {
                                        Value::String(id) => Some(id.clone()),
                                        _ => None,
                                    })
                                    .collect(),
                                _ => BTreeSet::new(),
                            }
                        });
                    if !expected_rules.iter().any(|rule| declared.contains(rule)) {
                        mismatched_citations.push(format!(
                            "docs/spec.md:{}: `{case_path}` is cited under {:?}, but its JSON declares {:?}",
                            line_idx + 1,
                            expected_rules,
                            declared
                        ));
                    }
                }
            }
        }
    }
    assert!(
        missing_cases.is_empty(),
        "docs/spec.md cites conformance cases that do not exist:\n  {}",
        missing_cases.join("\n  ")
    );
    assert!(
        mismatched_citations.is_empty(),
        "docs/spec.md cites conformance cases under rules they do not declare:\n  {}",
        mismatched_citations.join("\n  ")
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

#[derive(Default)]
struct Parts {
    input: bool,
    expectation: bool,
    workout: bool,
    settings: bool,
}

fn cases(root: &Path, failures: &mut Vec<String>) -> Vec<PathBuf> {
    let mut parts: BTreeMap<PathBuf, Parts> = BTreeMap::new();
    for path in files(root) {
        let top_level = path.parent() == Some(root);
        let file_name = path.file_name().and_then(|name| name.to_str());
        if top_level && file_name == Some("rules.json") {
            continue;
        }
        let file_name = file_name.unwrap_or_default();
        if let Some(stem) = file_name.strip_suffix(".wkl") {
            parts.entry(path.with_file_name(stem)).or_default().input = true;
        } else if let Some(stem) = file_name.strip_suffix(".workout.json") {
            parts.entry(path.with_file_name(stem)).or_default().workout = true;
        } else if let Some(stem) = file_name.strip_suffix(".settings.json") {
            parts.entry(path.with_file_name(stem)).or_default().settings = true;
        } else if let Some(stem) = file_name.strip_suffix(".json") {
            parts
                .entry(path.with_file_name(stem))
                .or_default()
                .expectation = true;
        } else {
            failures.push(format!(
                "{}: not a case file; a case is a `.wkl` input and a `.json` expectation with the same name, and may have a `.workout.json` completed workout and a `.settings.json` athlete-settings file",
                repo_relative(root, &path)
            ));
        }
    }
    let mut cases = Vec::new();
    for (case, present) in parts {
        let name = repo_relative(root, &case);
        match present {
            Parts {
                input: true,
                expectation: true,
                ..
            } => cases.push(case),
            Parts { input: true, .. } => {
                failures.push(format!("{name}.wkl: no `{name}.json` beside it"));
            }
            Parts {
                expectation: true, ..
            } => failures.push(format!("{name}.json: no `{name}.wkl` beside it")),
            Parts { workout: true, .. } => {
                failures.push(format!("{name}.workout.json: no `{name}.wkl` beside it"));
            }
            _ => failures.push(format!("{name}.settings.json: no `{name}.wkl` beside it")),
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
    let mut mode = ParseMode::Strict;
    let mut expected = Vec::new();
    let mut expected_model = None;
    let mut expected_structure = None;
    let mut exercises = None;
    let mut equipment = None;
    let mut resolution = Vec::new();
    let mut expected_written = None;
    let mut expected_print = None;
    let mut expected_edits = None;
    for (key, value) in object.fields() {
        match key.as_str() {
            "rules" => check_rules(value, rules, cited, &mut messages),
            "mode" => match value {
                Value::String(name) if name == "strict" => mode = ParseMode::Strict,
                Value::String(name) if name == "extended" => mode = ParseMode::Extended,
                _ => messages.push(format!(
                    "mode: expected \"strict\" or \"extended\", found {value}"
                )),
            },
            "diagnostics" | "tree" => expected.push((key.clone(), value.clone())),
            "structure" => expected_structure = Some(value),
            "model" => expected_model = Some(value),
            "exercises" => exercises = Some(exercise_list(value, &mut messages)),
            "equipment" => equipment = Some(equipment_names(value, &mut messages)),
            "resolution" | "resolved" => resolution.push((key.clone(), value.clone())),
            "written" => match value {
                Value::String(text) => expected_written = Some(text.clone()),
                _ => messages.push(format!("written: expected a string, found {value}")),
            },
            "print" => expected_print = Some(value),
            "edits" => expected_edits = Some(value),
            "note" if matches!(value, Value::String(_)) => {}
            "note" => messages.push(format!("note: expected a string, found {value}")),
            _ => messages.push(format!(
                "unknown key `{key}`; a case has `rules` and `diagnostics`, and may have `mode`, `tree`, `structure`, `model`, `exercises`, `equipment`, `resolution`, `resolved`, `written`, `print`, `edits`, and `note`"
            )),
        }
    }
    let workout_file = with_suffix(case, ".workout.json");
    let workout = match (workout_file.exists(), expectation.get("written")) {
        (true, Some(_)) => match read_workout(&workout_file) {
            Ok(workout) => Some(workout),
            Err(error) => {
                messages.push(format!("the `.workout.json` workout: {error}"));
                None
            }
        },
        (true, None) => {
            messages.push(
                "missing the key `written`, which a case with a `.workout.json` workout needs"
                    .to_owned(),
            );
            None
        }
        (false, Some(_)) => {
            messages.push("`written` needs a `.workout.json` workout beside the case".to_owned());
            None
        }
        (false, None) => None,
    };
    let settings_file = with_suffix(case, ".settings.json");
    let mut settings = None;
    if settings_file.exists() {
        match read_settings(&settings_file) {
            Ok(read) => settings = Some(read),
            Err(error) => messages.push(format!("the `.settings.json` settings: {error}")),
        }
        if !workout_file.exists() {
            messages.push(
                "the `.settings.json` settings need a `.workout.json` workout beside the case"
                    .to_owned(),
            );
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
        let needing = needing.chain(equipment.as_ref().map(|_| "equipment"));
        let needing = needing.chain(expected_written.as_ref().map(|_| "written"));
        for key in needing.chain(expected_edits.map(|_| "edits")) {
            messages.push(format!(
                "`{key}` needs `exercises`, the exercise list that the resolver gets"
            ));
        }
    }
    let parse = workload::parse_with_mode(&input, mode);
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
    if let Some(expected_print) = expected_print {
        check_printed(&input, expected_print, &mut messages);
    }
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
        if let (Some(workout), Some(expected_written)) = (workout, expected_written) {
            let written = workload::write_back(&parse.tree, &resolved, &workout, settings.as_ref());
            check_written(&input, &written, &expected_written, &mut messages);
        }
        if let Some(expected_edits) = expected_edits {
            check_edits(&parse.tree, &resolved, expected_edits, &mut messages);
        }
    }
    messages
}

fn read_workout(path: &Path) -> Result<CompletedWorkout, String> {
    let value = read_json(path)?;
    CompletedWorkout::from_json(&value).map_err(|error| error.to_string())
}

fn read_settings(path: &Path) -> Result<AthleteSettings, String> {
    let value = read_json(path)?;
    AthleteSettings::from_json(&value).map_err(|error| error.to_string())
}

fn check_written(input: &str, written: &WriteBack, expected: &str, messages: &mut Vec<String>) {
    for error in &written.errors {
        messages.push(format!("write-back: {error}"));
    }
    let text = written.text();
    if text != expected {
        messages.push(format!(
            "written: the text differs\n  expected: {expected:?}\n  actual:   {text:?}"
        ));
    }
    let edits = written.edits().iter();
    let edits: Vec<_> = edits.map(|edit| (edit.before(), edit.after())).collect();
    if let Err(message) = check_untouched(input, text, &edits) {
        messages.push(message);
    }
}

fn check_printed(input: &str, expected: &Value, messages: &mut Vec<String>) {
    let Value::Array(items) = expected else {
        messages.push(format!("print: expected an array, found {expected}"));
        return;
    };
    for (index, item) in items.iter().enumerate() {
        let at = format!("print[{index}]");
        let keys = match item {
            Value::Object(item) => item.fields().len(),
            _ => 0,
        };
        let wanted = match (keys, item.get("text"), item.get("error")) {
            (2, Some(Value::String(text)), None) => {
                if !input.contains(text.as_str()) {
                    messages.push(format!("{at}.text: the input doesn't contain {text:?}"));
                }
                Some([("text", text.as_str().into()), ("error", Value::Null)])
            }
            (2, None, Some(error)) => Some([("text", Value::Null), ("error", error.clone())]),
            _ => None,
        };
        let Some((piece, wanted)) = item.get("piece").zip(wanted) else {
            messages.push(format!(
                "{at}: expected an object with a `piece` and either a string `text` or an `error`, found {item}"
            ));
            continue;
        };
        let actual = match workload::print(piece) {
            Ok(text) => [("text", text.into()), ("error", Value::Null)],
            Err(error) => {
                let error = [
                    ("path", error.path.into()),
                    ("message", error.message.into()),
                ];
                [("text", Value::Null), ("error", object(error))]
            }
        };
        match_expectation(&object(wanted), &object(actual), &at, messages);
    }
}

fn check_edits(tree: &Tree, resolved: &Resolved<'_>, expected: &Value, messages: &mut Vec<String>) {
    let Value::Array(items) = expected else {
        messages.push(format!("edits: expected an array, found {expected}"));
        return;
    };
    for (index, item) in items.iter().enumerate() {
        let at = format!("edits[{index}]");
        let is_whole = matches!(item, Value::Object(item) if item.fields().len() == 3);
        let outcome = item.get("text").zip(item.get("errors"));
        let parts = item.get("edit").zip(outcome).filter(|_| is_whole);
        let Some((edit, (text, errors))) = parts else {
            messages.push(format!(
                "{at}: expected an object with an `edit`, a `text`, and `errors`, found {item}"
            ));
            continue;
        };
        let edited = match StructureEdit::from_json(edit) {
            Ok(edit) => workload::edit_structure(tree, resolved, &edit),
            Err(error) => {
                messages.push(format!("{at}.edit: {error}"));
                continue;
            }
        };
        let wanted = [("text", text.clone()), ("errors", errors.clone())];
        let actual = [
            ("text", edited.as_deref().map_or(Value::Null, Value::from)),
            (
                "errors",
                actual::diagnostics(edited.as_ref().err().map_or(&[], Vec::as_slice)),
            ),
        ];
        match_expectation(&object(wanted), &object(actual), &at, messages);
    }
}

fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    let fields = fields.map(|(key, value)| (key.to_owned(), value));
    Value::Object(Object::new(fields.into()).expect("the keys differ"))
}

/// Verifies that edits (each pairing a replaced range in `input` with its
/// replacement range in `text`) are in source order, don't overlap, stay
/// within bounds, and leave every untouched slice between them byte-for-byte
/// identical to `input`.
fn check_untouched(
    input: &str,
    text: &str,
    edits: &[(Range<usize>, Range<usize>)],
) -> Result<(), String> {
    let (mut before_at, mut after_at) = (0, 0);
    let ends = (input.len()..input.len(), text.len()..text.len());
    for (before, after) in edits.iter().chain([&ends]) {
        let kept = input.get(before_at..before.start);
        let kept = kept.zip(text.get(after_at..after.start));
        let in_order = before.start <= before.end && after.start <= after.end;
        let Some((before_kept, after_kept)) = kept.filter(|_| in_order) else {
            return Err(format!(
                "written: the edit of {before:?} into {after:?} is out of order, overlaps the one before it, or is out of bounds"
            ));
        };
        if before_kept != after_kept {
            return Err(format!(
                "written: before the edit of {before:?} into {after:?}, the text differs from the input\n  input:   {before_kept:?}\n  written: {after_kept:?}"
            ));
        }
        (before_at, after_at) = (before.end, after.end);
    }
    Ok(())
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
                    .map(|(_, found)| found);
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
