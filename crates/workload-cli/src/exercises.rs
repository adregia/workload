//! Reads the exercise list that `validate` checks names against.

use workload::json::{self, Value};
use workload::{Exercise, ExerciseList, ExerciseOrigin};

pub(crate) fn parse(text: &str) -> Result<ExerciseList, String> {
    let list = json::parse(text).map_err(|error| error.to_string())?;
    only_keys(
        &list,
        ["exercises", "equipment"],
        "expected an object with `exercises` and optional `equipment`",
    )?;
    let exercises = list.get("exercises").ok_or("missing key `exercises`")?;
    let exercises = items("exercises", exercises, exercise)?;
    let equipment = match list.get("equipment") {
        Some(equipment) => items("equipment", equipment, |name| {
            Ok(string(name, "expected an equipment name")?.to_owned())
        })?,
        None => Vec::new(),
    };
    Ok(ExerciseList::new(exercises).with_equipment(equipment))
}

fn exercise(item: &Value) -> Result<Exercise, String> {
    if let Value::String(name) = item {
        return Ok(Exercise::new(name, ExerciseOrigin::BuiltIn));
    }
    only_keys(
        item,
        ["name", "equipment"],
        "expected an exercise name, or an object with `name` and `equipment`",
    )?;
    let name = item.get("name").ok_or("missing key `name`")?;
    let name = string(name, "expected `name` to be a string")?;
    let exercise = Exercise::new(name, ExerciseOrigin::BuiltIn);
    match item.get("equipment").ok_or("missing key `equipment`")? {
        Value::Null => Ok(exercise),
        equipment => {
            let equipment = string(equipment, "expected `equipment` to be a string or `null`")?;
            Ok(exercise.with_default_equipment(equipment))
        }
    }
}

fn items<T>(
    key: &str,
    value: &Value,
    item: impl Fn(&Value) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let Value::Array(values) = value else {
        return Err(format!("{key}: expected an array"));
    };
    let values = values.iter().enumerate();
    values
        .map(|(index, value)| item(value).map_err(|error| format!("{key}[{index}]: {error}")))
        .collect()
}

fn only_keys(value: &Value, keys: [&str; 2], expected: &str) -> Result<(), String> {
    let Value::Object(object) = value else {
        return Err(expected.to_owned());
    };
    let mut fields = object.fields().iter();
    match fields.find(|(key, _)| !keys.contains(&key.as_str())) {
        Some((key, _)) => {
            let [first, second] = keys;
            Err(format!(
                "unknown key `{key}`: only `{first}` and `{second}` are allowed"
            ))
        }
        None => Ok(()),
    }
}

fn string<'a>(value: &'a Value, expected: &str) -> Result<&'a str, String> {
    match value {
        Value::String(text) => Ok(text),
        _ => Err(expected.to_owned()),
    }
}
