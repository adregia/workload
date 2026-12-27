//! The athlete's settings: athlete-specific parameters that aren't encoded in
//! program text and that some progressions require. They're an optional input
//! to [`write_back`](crate::write_back()).
//!
//! # Rules
//!
//! The format is Workload's own, so each of these is our own choice.
//!
//! - Settings hold the athlete's unit and, for each exercise, a one-rep max and
//!   a rounding increment. An exercise is a lower-cased name and equipment, as
//!   in one variant of an exercise's identity. A label isn't part of
//!   it, so lines that differ only in their label share their settings.
//! - A one-rep max is a decimal with no sign in `lb` or `kg`, and `null` when it
//!   isn't known. Workload supplies none of its own.
//! - A rounding increment is a decimal greater than 0 in the athlete's unit, and
//!   `null` when every weight can be loaded.
//! - An exercise can't be listed twice. One that isn't listed has neither a
//!   one-rep max nor a rounding increment.
//! - JSON conventions and strictness follow
//!   [`CompletedWorkout`](crate::CompletedWorkout).

use std::collections::HashSet;

use crate::json::Value;
use crate::model::JsonError;
use crate::model::json::decode::{self, Path, items, optional, string};
use crate::model::json::{array, decimal, object};
use crate::workout::{unsigned, weight, weight_json, weight_unit};
use crate::{Decimal, Weight, WeightUnit};

/// Athlete settings required by write-back for percentages, unit conversion,
/// and rounding. See the module's rules for the format, and
/// `schemas/athlete-settings.schema.json` for its JSON Schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AthleteSettings {
    unit: WeightUnit,
    exercises: Vec<ExerciseSettings>,
}

impl AthleteSettings {
    /// The unit in which the athlete's weights are computed.
    pub fn unit(&self) -> WeightUnit {
        self.unit
    }

    /// The settings of each exercise, in the order given, each listed once.
    pub fn exercises(&self) -> &[ExerciseSettings] {
        &self.exercises
    }

    pub(crate) fn exercise(
        &self,
        name: &str,
        equipment: Option<&str>,
    ) -> Option<&ExerciseSettings> {
        let mut exercises = self.exercises.iter();
        exercises.find(|exercise| exercise.key() == (name, equipment))
    }

    /// Serializes the settings to JSON.
    ///
    /// ```text
    /// AthleteSettings   { unit: "lb" | "kg", exercises: [ExerciseSettings] }
    /// ExerciseSettings  { name, equipment, oneRepMax: { amount, unit: "lb" | "kg" } | null, rounding }
    /// ```
    ///
    /// `amount` and `rounding` are decimal strings, and `equipment` and
    /// `rounding` may be `null`.
    pub fn to_json(&self) -> Value {
        object(vec![
            ("unit", self.unit.as_str().into()),
            ("exercises", array(&self.exercises, exercise_json)),
        ])
    }

    /// Deserializes settings from JSON in the format produced by
    /// [`AthleteSettings::to_json`].
    ///
    /// Any returned settings re-encode to `value` identically, except that
    /// object keys are emitted in `to_json`'s order.
    ///
    /// # Errors
    ///
    /// Returns a [`JsonError`] for the first value that breaks the module's
    /// rules, together with its JSON path.
    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        let root = Path::Root;
        let [unit, exercises] = decode::object(value, &root, ["unit", "exercises"])?;
        let unit = weight_unit(unit, &root.key("unit"))?;
        let path = root.key("exercises");
        let exercises = items(exercises, &path, exercise)?;
        let mut seen = HashSet::new();
        for (index, exercise) in exercises.iter().enumerate() {
            if !seen.insert(exercise.key()) {
                return Err(path.index(index).error("this exercise is listed twice"));
            }
        }
        Ok(Self { unit, exercises })
    }
}

/// An athlete's settings for one exercise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExerciseSettings {
    name: String,
    equipment: Option<String>,
    one_rep_max: Option<Weight>,
    rounding: Option<Decimal>,
}

impl ExerciseSettings {
    /// The exercise's lower-cased name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The exercise's lower-cased equipment, or `None` when it has none.
    pub fn equipment(&self) -> Option<&str> {
        self.equipment.as_deref()
    }

    /// The athlete's one-rep max (1RM), or `None` when it isn't known.
    pub fn one_rep_max(&self) -> Option<&Weight> {
        self.one_rep_max.as_ref()
    }

    /// The rounding increment for loadable weights, in the athlete's unit
    /// (always greater than 0), or `None` when every weight can be loaded.
    pub fn rounding(&self) -> Option<&Decimal> {
        self.rounding.as_ref()
    }

    fn key(&self) -> (&str, Option<&str>) {
        (self.name(), self.equipment())
    }
}

fn exercise_json(exercise: &ExerciseSettings) -> Value {
    object(vec![
        ("name", exercise.name().into()),
        ("equipment", exercise.equipment().into()),
        ("oneRepMax", exercise.one_rep_max().map(weight_json).into()),
        ("rounding", exercise.rounding().map(decimal).into()),
    ])
}

fn exercise(value: &Value, path: &Path<'_>) -> Result<ExerciseSettings, JsonError> {
    let keys = ["name", "equipment", "oneRepMax", "rounding"];
    let [name, equipment, one_rep_max, step] = decode::object(value, path, keys)?;
    Ok(ExerciseSettings {
        name: string(name, &path.key("name"))?.to_owned(),
        equipment: optional(equipment, &path.key("equipment"), string)?.map(str::to_owned),
        one_rep_max: optional(one_rep_max, &path.key("oneRepMax"), weight)?,
        rounding: optional(step, &path.key("rounding"), rounding)?,
    })
}

fn rounding(value: &Value, path: &Path<'_>) -> Result<Decimal, JsonError> {
    let step = unsigned(value, path)?;
    if step
        .as_str()
        .bytes()
        .any(|byte| matches!(byte, b'1'..=b'9'))
    {
        Ok(step)
    } else {
        Err(path.error(format!(
            "expected an increment greater than 0, found `{step}`"
        )))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::json;

    pub(crate) fn settings(text: &str) -> AthleteSettings {
        let value = json::parse(text).expect("the test's settings are JSON");
        AthleteSettings::from_json(&value).expect("the test's settings are valid")
    }

    fn rejected(text: &str) -> (String, String) {
        let value = json::parse(text).expect("the test's settings are JSON");
        let error = AthleteSettings::from_json(&value).expect_err("the settings are rejected");
        (error.path, error.message)
    }

    const EVERY_FIELD: &str = r#"{"unit":"kg","exercises":[{"name":"keg lift","equipment":"sandbag","oneRepMax":{"amount":"140.50","unit":"lb"},"rounding":"2.5"},{"name":"keg lift","equipment":null,"oneRepMax":null,"rounding":null}]}"#;

    #[test]
    fn settings_read_back_exactly_as_they_were_written() {
        let settings = settings(EVERY_FIELD);
        assert_eq!(settings.to_json().to_string(), EVERY_FIELD);
        assert_eq!(settings.unit(), WeightUnit::Kilograms);
        let listed = settings.exercises();
        assert_eq!(listed.len(), 2);
        assert_eq!(
            settings.exercise("keg lift", Some("sandbag")),
            Some(&listed[0])
        );
        assert_eq!(settings.exercise("keg lift", None), Some(&listed[1]));
        assert_eq!(settings.exercise("log lift", None), None);
    }

    #[test]
    fn an_exercise_is_listed_once_for_each_equipment() {
        let entry = r#"{"name":"keg lift","equipment":null,"oneRepMax":null,"rounding":null}"#;
        let twice = format!(r#"{{"unit":"lb","exercises":[{entry},{entry}]}}"#);
        let (path, message) = rejected(&twice);
        assert_eq!(path, "exercises[1]");
        assert_eq!(message, "this exercise is listed twice");
    }

    #[test]
    fn a_value_of_another_shape_is_rejected_at_its_path() {
        let changes = [
            (r#""unit":"kg""#, r#""unit":"stone""#, "unit"),
            (
                r#""keg lift","equipment":"sandbag""#,
                r#"1,"equipment":null"#,
                "exercises[0].name",
            ),
            (r#""sandbag""#, "1", "exercises[0].equipment"),
            (r#""140.50""#, r#""-140""#, "exercises[0].oneRepMax.amount"),
            (r#""2.5""#, r#""0.0""#, "exercises[0].rounding"),
            (r#""2.5""#, r#""-1""#, "exercises[0].rounding"),
            (r#","rounding":"2.5""#, "", "exercises[0]"),
        ];
        for (from, to, path) in changes {
            assert!(EVERY_FIELD.contains(from), "{from}");
            assert_eq!(rejected(&EVERY_FIELD.replacen(from, to, 1)).0, path, "{to}");
        }
        assert_eq!(rejected("[]").0, "");
        assert_eq!(rejected(r#"{"unit":"lb","exercises":{}}"#).0, "exercises");
    }
}
