//! Reads an [`ExerciseList`] from JSON.
//!
//! # Rules
//!
//! The format is Workload's own, so each of these is our own choice.
//!
//! - The list is an object with `exercises` and, optionally, `equipment`. Any
//!   other key is an error.
//! - Each exercise is a name, or an object with exactly the keys `name` and
//!   `equipment`. That equipment is the exercise's default, and it's `null` when
//!   the exercise has none.
//! - `equipment` names the other equipment that a program may write.
//! - The format doesn't say whether an exercise is built in or custom, so each
//!   one is read as built in.

use super::{Exercise, ExerciseList, ExerciseOrigin};
use crate::json::Value;
use crate::model::JsonError;
use crate::model::json::decode::{
    Path, expected, field, items, known_keys, object, optional, string,
};

impl ExerciseList {
    /// Reads an exercise list from JSON.
    ///
    /// ```text
    /// ExerciseList  { exercises: [name | Exercise], equipment?: [name] }
    /// Exercise      { name, equipment: name | null }
    /// ```
    ///
    /// An exercise's `equipment` is its default, and the list's `equipment`
    /// holds the other equipment that a program may write. Every exercise is
    /// read as [`ExerciseOrigin::BuiltIn`].
    ///
    /// # Errors
    ///
    /// Returns a [`JsonError`] for the first value that doesn't fit this
    /// format, together with its JSON path.
    ///
    /// # Examples
    ///
    /// ```
    /// use workload::{ExerciseList, json};
    ///
    /// let list = json::parse(r#"{ "exercises": ["Plank"], "equipment": ["sled"] }"#)?;
    /// let list = ExerciseList::from_json(&list)?;
    /// assert!(list.lookup("plank").is_some());
    /// assert!(list.has_equipment("sled"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        let root = Path::Root;
        if let Value::Object(object) = value {
            known_keys(object, &root, &["exercises", "equipment"])?;
        }
        let exercises = field(value, &root, "exercises")?;
        let exercises = items(exercises, &root.key("exercises"), exercise)?;
        let equipment = match value.get("equipment") {
            Some(equipment) => items(equipment, &root.key("equipment"), string)?,
            None => Vec::new(),
        };
        Ok(Self::new(exercises).with_equipment(equipment))
    }
}

fn exercise(value: &Value, path: &Path<'_>) -> Result<Exercise, JsonError> {
    let (name, equipment) = match value {
        Value::String(name) => (name.as_str(), None),
        Value::Object(_) => {
            let [name, equipment] = object(value, path, ["name", "equipment"])?;
            let name = string(name, &path.key("name"))?;
            (name, optional(equipment, &path.key("equipment"), string)?)
        }
        _ => return Err(expected(path, "an exercise name or an object", value)),
    };
    let exercise = Exercise::new(name, ExerciseOrigin::BuiltIn);
    Ok(match equipment {
        Some(equipment) => exercise.with_default_equipment(equipment),
        None => exercise,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn read(text: &str) -> Result<ExerciseList, JsonError> {
        ExerciseList::from_json(&json::parse(text).expect("the text is JSON"))
    }

    #[test]
    fn an_exercise_is_a_name_or_an_object_with_its_default_equipment() {
        let list = r#"{
            "exercises": ["Ring Dip", { "equipment": "mat", "name": "Plank" }, { "name": "Hang", "equipment": null }],
            "equipment": ["sled"]
        }"#;
        let expected = ExerciseList::new([
            Exercise::new("Ring Dip", ExerciseOrigin::BuiltIn),
            Exercise::new("Plank", ExerciseOrigin::BuiltIn).with_default_equipment("mat"),
            Exercise::new("Hang", ExerciseOrigin::BuiltIn),
        ]);
        assert_eq!(read(list), Ok(expected.with_equipment(["sled"])));
    }

    #[test]
    fn the_equipment_of_the_list_is_optional() {
        assert_eq!(read(r#"{"exercises": []}"#), Ok(ExerciseList::default()));
    }

    #[test]
    fn a_value_that_does_not_fit_is_an_error_at_its_path() {
        for (list, path, message) in [
            ("[]", "", "expected an object, found an array"),
            ("{}", "", "missing key `exercises`"),
            (
                r#"{"exercises": [], "tools": []}"#,
                "tools",
                "unknown key; expected only `exercises`, `equipment`",
            ),
            (
                r#"{"exercises": "Row"}"#,
                "exercises",
                "expected an array, found a string",
            ),
            (
                r#"{"exercises": ["Row", 5]}"#,
                "exercises[1]",
                "expected an exercise name or an object, found a number",
            ),
            (
                r#"{"exercises": [{"name": "Row", "equipment": null, "kind": 1}]}"#,
                "exercises[0].kind",
                "unknown key; expected only `name`, `equipment`",
            ),
            (
                r#"{"exercises": [{"equipment": null}]}"#,
                "exercises[0]",
                "missing key `name`",
            ),
            (
                r#"{"exercises": [{"name": "Row"}]}"#,
                "exercises[0]",
                "missing key `equipment`",
            ),
            (
                r#"{"exercises": [{"name": 5, "equipment": null}]}"#,
                "exercises[0].name",
                "expected a string, found a number",
            ),
            (
                r#"{"exercises": [{"name": "Row", "equipment": 5}]}"#,
                "exercises[0].equipment",
                "expected a string, found a number",
            ),
            (
                r#"{"exercises": [], "equipment": {}}"#,
                "equipment",
                "expected an array, found an object",
            ),
            (
                r#"{"exercises": [], "equipment": ["sled", null]}"#,
                "equipment[1]",
                "expected a string, found null",
            ),
        ] {
            let error = JsonError {
                path: path.to_owned(),
                message: message.to_owned(),
            };
            assert_eq!(read(list), Err(error), "{list}");
        }
    }
}
