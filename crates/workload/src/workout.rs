//! The completed workout: what an athlete did in one session, set by set. It's
//! the input to [`write_back`](crate::write_back()), and it's a public format so
//! that workout logs can store the same record.
//!
//! # Rules
//!
//! The format is Workload's own, so each of these is our own choice.
//!
//! - A completed workout names its session by `week` and `day`, each exercise
//!   by its identity (the lower-cased label, and the lower-cased name and
//!   equipment of each variation), and each set by `variation` and `set`. Read along the path
//!   from the root, those keys are the set's address in the resolved program,
//!   as `schemas/resolved.schema.json` defines it. A `variation` of `null`
//!   names a warmup set.
//! - A completed workout doesn't record which program text it was done against.
//!   An edit can move addresses, so whoever stores a completed workout pairs it
//!   with a hash of that text.
//! - A set records the reps done, the weight used, and the RPE reached. A set
//!   that was attempted with no rep finished has `reps` of 0, and a set that
//!   was left out isn't listed. A weight is a decimal with no sign in `lb` or
//!   `kg`, never a percentage, and `null` when the set had no load. An RPE is a
//!   decimal from 0 to 10, and `null` when none was recorded.
//! - An address appears once: an exercise can't be listed twice, and a set
//!   can't be listed twice in its exercise.
//! - JSON conventions follow
//!   [`Program::to_json`](crate::model::Program::to_json): keys are camel case,
//!   every key is always present with `null` for an absent value, a whole
//!   number fits 32 bits, and a decimal is a string containing the number as
//!   written.
//! - Reading is as strict as [`Program::from_json`](crate::model::Program::from_json):
//!   every object has exactly the keys of its shape, in any order.
//! - Whether the addresses exist in a program isn't checked here, because that
//!   needs the program. [`write_back`](crate::write_back()) checks it.

use std::collections::HashSet;
use std::fmt;

use crate::Decimal;
use crate::json::Value;
use crate::model::JsonError;
use crate::model::json::decode::{self, Path, items, optional, string, whole};
use crate::model::json::{array, decimal, object};
use crate::resolve::ExerciseKey;

/// What an athlete did in one session of a program. See the module's rules
/// for what the format holds, and `schemas/completed-workout.schema.json` for
/// its JSON Schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedWorkout {
    week: u32,
    day: u32,
    exercises: Vec<CompletedExercise>,
}

impl CompletedWorkout {
    /// The 1-based number of the session's week in the resolved program.
    pub fn week(&self) -> u32 {
        self.week
    }

    /// The 1-based number of the session's day in its week.
    pub fn day(&self) -> u32 {
        self.day
    }

    /// The exercises done, in the order they were recorded, each listed once.
    pub fn exercises(&self) -> &[CompletedExercise] {
        &self.exercises
    }

    /// Serializes the completed workout to JSON.
    ///
    /// ```text
    /// CompletedWorkout   { week, day, exercises: [CompletedExercise] }
    /// CompletedExercise  { exercise: Identity, sets: [CompletedSet] }
    /// Identity           { label, names, equipment }
    /// CompletedSet       { variation, set, reps, weight: { amount, unit: "lb" | "kg" } | null, rpe }
    /// ```
    ///
    /// `week`, `day`, `variation`, and `set` are the 1-based numbers of the
    /// resolved program's addresses, and `variation` is `null` for a warmup
    /// set. `amount` and `rpe` are decimal strings.
    pub fn to_json(&self) -> Value {
        object(vec![
            ("week", self.week.into()),
            ("day", self.day.into()),
            ("exercises", array(&self.exercises, exercise_json)),
        ])
    }

    /// Deserializes a completed workout from JSON in the format produced by
    /// [`CompletedWorkout::to_json`].
    ///
    /// Any returned workout re-encodes to `value` identically, except that
    /// object keys are emitted in `to_json`'s order.
    ///
    /// # Errors
    ///
    /// Returns a [`JsonError`] for the first value that breaks the module's
    /// rules, together with its JSON path.
    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        let root = Path::Root;
        let [week, day, exercises] = decode::object(value, &root, ["week", "day", "exercises"])?;
        let week = ordinal(week, &root.key("week"))?;
        let day = ordinal(day, &root.key("day"))?;
        let path = root.key("exercises");
        let exercises = items(exercises, &path, exercise)?;
        let mut seen = HashSet::new();
        for (index, exercise) in exercises.iter().enumerate() {
            if !seen.insert(exercise.identity()) {
                let path = path.index(index);
                return Err(path.key("exercise").error("this exercise is listed twice"));
            }
        }
        Ok(Self {
            week,
            day,
            exercises,
        })
    }
}

/// The sets an athlete did of one exercise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedExercise {
    identity: ExerciseKey,
    sets: Vec<CompletedSet>,
}

impl CompletedExercise {
    /// The exercise's lower-cased label, if it has one.
    pub fn label(&self) -> Option<&str> {
        self.identity.label()
    }

    /// The lower-cased names of all the exercise's variations, in written
    /// order (never empty).
    pub fn names(&self) -> &[String] {
        self.identity.names()
    }

    /// The lower-cased equipment of each of the exercise's variations, in the
    /// order of [`names`](Self::names): the one the program writes, or else
    /// the exercise's default, or else `None`.
    pub fn equipment(&self) -> &[Option<String>] {
        self.identity.equipment()
    }

    pub(crate) fn identity(&self) -> &ExerciseKey {
        &self.identity
    }

    /// The sets done, in the order they were recorded, each listed once.
    pub fn sets(&self) -> &[CompletedSet] {
        &self.sets
    }
}

/// One set as an athlete did it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedSet {
    variation: Option<u32>,
    set: u32,
    reps: u32,
    weight: Option<Weight>,
    rpe: Option<Decimal>,
}

impl CompletedSet {
    /// The 1-based number of the set variation the set belongs to, or `None`
    /// for a warmup set.
    pub fn variation(&self) -> Option<u32> {
        self.variation
    }

    /// The 1-based number of the set in its set variation or warmup.
    pub fn set(&self) -> u32 {
        self.set
    }

    /// The reps done.
    pub fn reps(&self) -> u32 {
        self.reps
    }

    /// The weight used, or `None` when the set had no load.
    pub fn weight(&self) -> Option<&Weight> {
        self.weight.as_ref()
    }

    /// The RPE reached, from 0 to 10, or `None` when none was recorded.
    pub fn rpe(&self) -> Option<&Decimal> {
        self.rpe.as_ref()
    }
}

/// A weight an athlete used: an amount with no sign, in pounds or kilograms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weight {
    amount: Decimal,
    unit: WeightUnit,
}

impl Weight {
    /// The amount as recorded (never negative).
    pub fn amount(&self) -> &Decimal {
        &self.amount
    }

    /// The unit of measurement.
    pub fn unit(&self) -> WeightUnit {
        self.unit
    }
}

/// The unit of a [`Weight`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeightUnit {
    /// Pounds (`lb`).
    Pounds,
    /// Kilograms (`kg`).
    Kilograms,
}

impl WeightUnit {
    const ALL: [Self; 2] = [Self::Pounds, Self::Kilograms];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pounds => "lb",
            Self::Kilograms => "kg",
        }
    }
}

impl fmt::Display for WeightUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn exercise_json(exercise: &CompletedExercise) -> Value {
    object(vec![
        ("exercise", exercise.identity.to_json()),
        ("sets", array(&exercise.sets, set_json)),
    ])
}

fn set_json(set: &CompletedSet) -> Value {
    object(vec![
        ("variation", set.variation.into()),
        ("set", set.set.into()),
        ("reps", set.reps.into()),
        ("weight", set.weight().map(weight_json).into()),
        ("rpe", set.rpe().map(decimal).into()),
    ])
}

pub(crate) fn weight_json(weight: &Weight) -> Value {
    object(vec![
        ("amount", decimal(weight.amount())),
        ("unit", weight.unit().as_str().into()),
    ])
}

fn exercise(value: &Value, path: &Path<'_>) -> Result<CompletedExercise, JsonError> {
    let [identity, sets] = decode::object(value, path, ["exercise", "sets"])?;
    let identity_path = path.key("exercise");
    let keys = ["label", "names", "equipment"];
    let [label, names, equipment] = decode::object(identity, &identity_path, keys)?;
    let label = optional(label, &identity_path.key("label"), string)?;
    let names_path = identity_path.key("names");
    let names = items(names, &names_path, |item, item_path| {
        string(item, item_path).map(str::to_owned)
    })?;
    if names.is_empty() {
        return Err(names_path.error("expected at least one name"));
    }
    let equipment_path = identity_path.key("equipment");
    let equipment = items(equipment, &equipment_path, |item, item_path| {
        Ok(optional(item, item_path, string)?.map(str::to_owned))
    })?;
    if equipment.len() != names.len() {
        return Err(equipment_path.error("expected one equipment for each name"));
    }
    let sets_path = path.key("sets");
    let sets = items(sets, &sets_path, set)?;
    let mut seen = HashSet::new();
    for (index, set) in sets.iter().enumerate() {
        if !seen.insert((set.variation, set.set)) {
            return Err(sets_path.index(index).error("this set is listed twice"));
        }
    }
    Ok(CompletedExercise {
        identity: ExerciseKey::new(label.map(str::to_owned), names, equipment),
        sets,
    })
}

fn set(value: &Value, path: &Path<'_>) -> Result<CompletedSet, JsonError> {
    let keys = ["variation", "set", "reps", "weight", "rpe"];
    let [variation, number, reps, load, effort] = decode::object(value, path, keys)?;
    Ok(CompletedSet {
        variation: optional(variation, &path.key("variation"), ordinal)?,
        set: ordinal(number, &path.key("set"))?,
        reps: whole(reps, &path.key("reps"))?,
        weight: optional(load, &path.key("weight"), weight)?,
        rpe: optional(effort, &path.key("rpe"), rpe)?,
    })
}

fn ordinal(value: &Value, path: &Path<'_>) -> Result<u32, JsonError> {
    match whole(value, path)? {
        0 => Err(path.error("expected a number from 1, found 0")),
        number => Ok(number),
    }
}

pub(crate) fn weight(value: &Value, path: &Path<'_>) -> Result<Weight, JsonError> {
    let [amount, unit] = decode::object(value, path, ["amount", "unit"])?;
    let amount = unsigned(amount, &path.key("amount"))?;
    let unit = weight_unit(unit, &path.key("unit"))?;
    Ok(Weight { amount, unit })
}

pub(crate) fn weight_unit(value: &Value, path: &Path<'_>) -> Result<WeightUnit, JsonError> {
    let written = string(value, path)?;
    let mut known = WeightUnit::ALL.into_iter();
    known
        .find(|unit| unit.as_str() == written)
        .ok_or_else(|| path.error(format!("expected `lb` or `kg`, found `{written}`")))
}

fn rpe(value: &Value, path: &Path<'_>) -> Result<Decimal, JsonError> {
    let rpe = unsigned(value, path)?;
    if is_from_0_to_10(&rpe) {
        Ok(rpe)
    } else {
        Err(path.error(format!("expected an RPE from 0 to 10, found `{rpe}`")))
    }
}

/// Compares digit by digit, so that no fraction is too long to tell apart
/// from 10.
fn is_from_0_to_10(value: &Decimal) -> bool {
    let value = value.as_str();
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let whole = whole.trim_start_matches('0');
    whole.len() < 2 || whole == "10" && fraction.bytes().all(|digit| digit == b'0')
}

pub(crate) fn unsigned(value: &Value, path: &Path<'_>) -> Result<Decimal, JsonError> {
    let text = string(value, path)?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let is_decimal = match text.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(text),
    };
    if is_decimal {
        Ok(Decimal::new(text))
    } else {
        let message = format!("expected a decimal with no sign, such as `72.5`, found `{text}`");
        Err(path.error(message))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::json;

    pub(crate) fn workout(text: &str) -> CompletedWorkout {
        let value = json::parse(text).expect("the test's workout is JSON");
        CompletedWorkout::from_json(&value).expect("the test's workout is a completed workout")
    }

    fn error(text: &str) -> (String, String) {
        let value = json::parse(text).expect("the test's workout is JSON");
        let error = CompletedWorkout::from_json(&value).expect_err("the workout is rejected");
        (error.path, error.message)
    }

    fn rejected(path: &str, message: &str) -> (String, String) {
        (path.to_owned(), message.to_owned())
    }

    fn with_set(set: &str) -> String {
        format!(
            r#"{{"week":1,"day":1,"exercises":[{{"exercise":{{"label":null,"names":["keg lift"],"equipment":[null]}},"sets":[{set}]}}]}}"#
        )
    }

    const EVERY_FIELD: &str = r#"{"week":2,"day":3,"exercises":[{"exercise":{"label":"top","names":["keg lift","log lift"],"equipment":[null,null]},"sets":[{"variation":null,"set":1,"reps":5,"weight":{"amount":"40","unit":"kg"},"rpe":null},{"variation":2,"set":1,"reps":0,"weight":{"amount":"102.50","unit":"lb"},"rpe":"9.5"},{"variation":2,"set":2,"reps":12,"weight":null,"rpe":"10"}]},{"exercise":{"label":null,"names":["sled drag"],"equipment":[null]},"sets":[]}]}"#;

    #[test]
    fn a_completed_workout_has_its_session_exercises_and_sets() {
        let workout = workout(EVERY_FIELD);
        assert_eq!((workout.week(), workout.day()), (2, 3));
        assert_eq!(workout.exercises().len(), 2);
        let (lift, drag) = (&workout.exercises()[0], &workout.exercises()[1]);
        assert_eq!(lift.label(), Some("top"));
        assert_eq!(lift.names(), ["keg lift", "log lift"]);
        assert_eq!(
            (drag.label(), drag.names()),
            (None, &["sled drag".to_owned()][..])
        );
        assert!(drag.sets().is_empty());
        let sets: Vec<_> = (lift.sets().iter())
            .map(|set| {
                let weight = set.weight().map(|w| format!("{}{}", w.amount(), w.unit()));
                let rpe = set.rpe().map(ToString::to_string);
                (set.variation(), set.set(), set.reps(), weight, rpe)
            })
            .collect();
        assert_eq!(
            sets,
            [
                (None, 1, 5, Some("40kg".to_owned()), None),
                (
                    Some(2),
                    1,
                    0,
                    Some("102.50lb".to_owned()),
                    Some("9.5".to_owned())
                ),
                (Some(2), 2, 12, None, Some("10".to_owned())),
            ]
        );
    }

    #[test]
    fn a_completed_workout_prints_as_the_json_it_was_read_from() {
        assert_eq!(workout(EVERY_FIELD).to_json().to_string(), EVERY_FIELD);
    }

    #[test]
    fn the_order_of_keys_does_not_matter() {
        let reordered = r#"{"exercises":[{"sets":[{"rpe":null,"weight":{"unit":"kg","amount":"20"},"reps":3,"set":1,"variation":1}],"exercise":{"names":["keg lift"],"equipment":[null],"label":null}}],"day":1,"week":1}"#;
        let canonical = with_set(
            r#"{"variation":1,"set":1,"reps":3,"weight":{"amount":"20","unit":"kg"},"rpe":null}"#,
        );
        assert_eq!(workout(reordered), workout(&canonical));
    }

    #[test]
    fn every_object_has_exactly_the_keys_of_its_shape() {
        assert_eq!(
            error(r#"{"week":1,"day":1}"#),
            rejected("", "missing key `exercises`")
        );
        assert_eq!(
            error(r#"{"week":1,"day":1,"exercises":[],"date":"today"}"#),
            rejected(
                "date",
                "unknown key; expected only `week`, `day`, `exercises`"
            )
        );
        assert_eq!(
            error(
                r#"{"week":1,"day":1,"exercises":[{"exercise":{"label":null,"names":["a"],"equipment":[null]}}]}"#
            ),
            rejected("exercises[0]", "missing key `sets`")
        );
        assert_eq!(
            error(
                r#"{"week":1,"day":1,"exercises":[{"exercise":{"names":["a"],"equipment":[null]},"sets":[]}]}"#
            ),
            rejected("exercises[0].exercise", "missing key `label`")
        );
        assert_eq!(
            error(&with_set(
                r#"{"variation":1,"set":1,"reps":3,"weight":null}"#
            )),
            rejected("exercises[0].sets[0]", "missing key `rpe`")
        );
        assert_eq!(
            error(&with_set(
                r#"{"variation":1,"set":1,"reps":3,"weight":{"amount":"5"},"rpe":null}"#
            )),
            rejected("exercises[0].sets[0].weight", "missing key `unit`")
        );
    }

    #[test]
    fn every_value_has_the_type_of_its_shape() {
        assert_eq!(
            error("[]"),
            rejected("", "expected an object, found an array")
        );
        assert_eq!(
            error(r#"{"week":"1","day":1,"exercises":[]}"#),
            rejected("week", "expected a whole number, found a string")
        );
        assert_eq!(
            error(r#"{"week":1,"day":1.5,"exercises":[]}"#),
            rejected(
                "day",
                "expected a whole number from 0 to 4294967295, found 1.5"
            )
        );
        assert_eq!(
            error(r#"{"week":1,"day":1,"exercises":{}}"#),
            rejected("exercises", "expected an array, found an object")
        );
        assert_eq!(
            error(
                r#"{"week":1,"day":1,"exercises":[{"exercise":{"label":7,"names":["a"],"equipment":[null]},"sets":[]}]}"#
            ),
            rejected(
                "exercises[0].exercise.label",
                "expected a string, found a number"
            )
        );
        assert_eq!(
            error(
                r#"{"week":1,"day":1,"exercises":[{"exercise":{"label":null,"names":[null],"equipment":[null]},"sets":[]}]}"#
            ),
            rejected(
                "exercises[0].exercise.names[0]",
                "expected a string, found null"
            )
        );
        assert_eq!(
            error(
                r#"{"week":1,"day":1,"exercises":[{"exercise":{"label":null,"names":["a"],"equipment":[null]},"sets":7}]}"#
            ),
            rejected("exercises[0].sets", "expected an array, found a number")
        );
        assert_eq!(
            error(&with_set(
                r#"{"variation":1,"set":1,"reps":-3,"weight":null,"rpe":null}"#
            )),
            rejected(
                "exercises[0].sets[0].reps",
                "expected a whole number from 0 to 4294967295, found -3"
            )
        );
        assert_eq!(
            error(&with_set(
                r#"{"variation":1,"set":1,"reps":3,"weight":"5kg","rpe":null}"#
            )),
            rejected(
                "exercises[0].sets[0].weight",
                "expected an object, found a string"
            )
        );
        assert_eq!(
            error(&with_set(
                r#"{"variation":1,"set":1,"reps":3,"weight":null,"rpe":8}"#
            )),
            rejected(
                "exercises[0].sets[0].rpe",
                "expected a string, found a number"
            )
        );
        assert_eq!(
            error(&with_set(
                r#"{"variation":1,"set":1,"reps":3,"weight":{"amount":"5","unit":7},"rpe":null}"#
            )),
            rejected(
                "exercises[0].sets[0].weight.unit",
                "expected a string, found a number"
            )
        );
    }

    #[test]
    fn a_week_a_day_a_variation_and_a_set_count_from_1() {
        let zero = "expected a number from 1, found 0";
        assert_eq!(
            error(r#"{"week":0,"day":1,"exercises":[]}"#),
            rejected("week", zero)
        );
        assert_eq!(
            error(r#"{"week":1,"day":0,"exercises":[]}"#),
            rejected("day", zero)
        );
        assert_eq!(
            error(&with_set(
                r#"{"variation":0,"set":1,"reps":3,"weight":null,"rpe":null}"#
            )),
            rejected("exercises[0].sets[0].variation", zero)
        );
        assert_eq!(
            error(&with_set(
                r#"{"variation":1,"set":0,"reps":3,"weight":null,"rpe":null}"#
            )),
            rejected("exercises[0].sets[0].set", zero)
        );
    }

    #[test]
    fn an_exercise_has_one_equipment_for_each_name() {
        let exercise = |equipment: &str| {
            format!(
                r#"{{"week":1,"day":1,"exercises":[{{"exercise":{{"label":null,"names":["keg lift","log lift"],"equipment":{equipment}}},"sets":[]}}]}}"#
            )
        };
        let read = workout(&exercise(r#"[null,"sandbag"]"#));
        assert_eq!(
            read.exercises()[0].equipment(),
            [None, Some("sandbag".to_owned())]
        );
        for equipment in ["[]", "[null]", r#"[null,"sandbag",null]"#] {
            assert_eq!(
                error(&exercise(equipment)),
                rejected(
                    "exercises[0].exercise.equipment",
                    "expected one equipment for each name"
                ),
                "{equipment}"
            );
        }
        assert_eq!(
            error(&exercise("[null,7]")),
            rejected(
                "exercises[0].exercise.equipment[1]",
                "expected a string, found a number"
            )
        );
    }

    #[test]
    fn an_exercise_has_at_least_one_name() {
        assert_eq!(
            error(
                r#"{"week":1,"day":1,"exercises":[{"exercise":{"label":null,"names":[],"equipment":[]},"sets":[]}]}"#
            ),
            rejected("exercises[0].exercise.names", "expected at least one name")
        );
    }

    #[test]
    fn a_weight_is_a_decimal_with_no_sign_in_lb_or_kg() {
        let set = |amount: &str, unit: &str| {
            with_set(&format!(
                r#"{{"variation":1,"set":1,"reps":3,"weight":{{"amount":"{amount}","unit":"{unit}"}},"rpe":null}}"#
            ))
        };
        for amount in ["0", "72", "72.5", "0072.50"] {
            let read = workout(&set(amount, "lb"));
            let weight = read.exercises()[0].sets()[0].weight().expect("a weight");
            assert_eq!(weight.amount().as_str(), amount);
            assert_eq!(weight.unit(), WeightUnit::Pounds);
        }
        for amount in ["", "-5", "+5", ".5", "5.", "1.2.3", "1e3", "2,5", "5 "] {
            let message =
                format!("expected a decimal with no sign, such as `72.5`, found `{amount}`");
            assert_eq!(
                error(&set(amount, "kg")),
                rejected("exercises[0].sets[0].weight.amount", &message)
            );
        }
        for unit in ["%", "KG", ""] {
            assert_eq!(
                error(&set("5", unit)),
                rejected(
                    "exercises[0].sets[0].weight.unit",
                    &format!("expected `lb` or `kg`, found `{unit}`")
                )
            );
        }
    }

    #[test]
    fn an_rpe_is_a_decimal_from_0_to_10() {
        let set = |rpe: &str| {
            with_set(&format!(
                r#"{{"variation":1,"set":1,"reps":3,"weight":null,"rpe":"{rpe}"}}"#
            ))
        };
        for rpe in ["0", "7", "9.75", "10", "010.00"] {
            let read = workout(&set(rpe));
            let read = read.exercises()[0].sets()[0].rpe().map(Decimal::as_str);
            assert_eq!(read, Some(rpe));
        }
        for rpe in ["10.5", "11", "100"] {
            assert_eq!(
                error(&set(rpe)),
                rejected(
                    "exercises[0].sets[0].rpe",
                    &format!("expected an RPE from 0 to 10, found `{rpe}`")
                )
            );
        }
        assert_eq!(
            error(&set("-1")),
            rejected(
                "exercises[0].sets[0].rpe",
                "expected a decimal with no sign, such as `72.5`, found `-1`"
            )
        );
    }

    #[test]
    fn an_exercise_listed_twice_is_an_error_at_the_second() {
        let listed = |second: &str| {
            format!(
                r#"{{"week":1,"day":1,"exercises":[{{"exercise":{{"label":null,"names":["keg lift"],"equipment":[null]}},"sets":[]}},{{"exercise":{second},"sets":[]}}]}}"#
            )
        };
        assert_eq!(
            error(&listed(
                r#"{"label":null,"names":["keg lift"],"equipment":[null]}"#
            )),
            rejected("exercises[1].exercise", "this exercise is listed twice")
        );
        for other in [
            r#"{"label":"top","names":["keg lift"],"equipment":[null]}"#,
            r#"{"label":null,"names":["keg lift","log lift"],"equipment":[null,null]}"#,
            r#"{"label":null,"names":["Keg Lift"],"equipment":[null]}"#,
        ] {
            assert_eq!(workout(&listed(other)).exercises().len(), 2);
        }
    }

    #[test]
    fn a_set_listed_twice_is_an_error_at_the_second() {
        let sets = |second: &str| {
            with_set(&format!(
                r#"{{"variation":1,"set":2,"reps":3,"weight":null,"rpe":null}},{second}"#
            ))
        };
        assert_eq!(
            error(&sets(
                r#"{"variation":1,"set":2,"reps":9,"weight":null,"rpe":"8"}"#
            )),
            rejected("exercises[0].sets[1]", "this set is listed twice")
        );
        for other in [
            r#"{"variation":1,"set":1,"reps":3,"weight":null,"rpe":null}"#,
            r#"{"variation":2,"set":2,"reps":3,"weight":null,"rpe":null}"#,
            r#"{"variation":null,"set":2,"reps":3,"weight":null,"rpe":null}"#,
        ] {
            assert_eq!(workout(&sets(other)).exercises()[0].sets().len(), 2);
        }
    }

    #[test]
    fn a_weight_unit_prints_as_it_is_written() {
        let shown = WeightUnit::ALL.map(|unit| unit.to_string());
        assert_eq!(shown, ["lb", "kg"]);
    }
}
