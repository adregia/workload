//! Evaluates the built-in progressions (`lp`, `dp`, and `sum`) against a
//! completed workout. The result is a list of edits for write-back to apply
//! to the program text: this module decides what changes, and computes no new
//! weight and no new text.
//!
//! # Rules
//!
//! The documentation lists each progression's arguments, and states that
//! weights and attempt counters change after a workout. No oracle session has
//! observed a built-in progression yet, so every rule below about when they
//! change is our own choice, and is **(pending)** a test.
//!
//! ## The session
//!
//! The completed workout is Workload's own format, so these are our own
//! choice.
//!
//! - The workout's `week` and `day` name a day of the resolved program. When
//!   either doesn't exist, that's the only error and nothing is evaluated.
//! - Each exercise of the workout is on that day, with its identity compared
//!   byte for byte. A template is never on a day.
//! - A working set names a set variation of its exercise and a set of that
//!   variation. A warmup set names a set of the exercise's warmup: any number
//!   while the default warmup applies, because the resolver doesn't list its
//!   sets, and none after `warmup: none`.
//! - The working sets of one exercise all name one set variation, the one the
//!   athlete performed.
//! - An exercise reports its first error and isn't evaluated. The other
//!   exercises still are. Errors are in the order of the workout.
//!
//! ## What is evaluated
//!
//! - An exercise is evaluated only when the workout lists a working set for it.
//!   An exercise left out, listed with no sets, or listed with warmup sets
//!   only, has no effect. (Our own choice.) **(pending)** Whether upstream
//!   counts an exercise that was skipped as a failed attempt.
//! - A set reaches its target when it's listed with at least the reps of the
//!   set as written, or the lower bound of its rep range. The weight used and
//!   the RPE aren't compared. A workout succeeds for an exercise when every
//!   set of the performed variation reaches its target, so a set left out
//!   fails it. (Our own choice.)
//!   **(pending)** How upstream decides that a workout succeeded: what a rep
//!   range and a `+` set need, whether the weight used counts, and what a set
//!   left out does.
//! - `progress: none`, a `custom` progression, and an `update:` script produce
//!   no edits. Scripts are evaluated once the script language is built.
//!
//! ## `lp`
//!
//! - **(doc)** `lp` takes an increase, the attempts needed, the current
//!   attempt, a decrease, the failed attempts needed, and the current failed
//!   attempt. The later ones may be left out.
//! - An argument left out counts as 1 for the attempts needed and the failed
//!   attempts needed, and as 0 for the two counters. With no decrease, a failed
//!   workout has no effect. (Our own choice.) **(pending)** The value upstream
//!   assigns to each argument that's left out.
//! - A negative count, which the parser accepts, counts as 0. (Our own
//!   choice.) **(pending)** What upstream's evaluator does with one (open
//!   question 78).
//! - A successful workout adds 1 to the current attempt. When it reaches the
//!   attempts needed, the weight rises by the increase and the current attempt
//!   returns to 0. A failed workout does the same with the current failed
//!   attempt, the failed attempts needed, and the decrease, which lowers the
//!   weight. (Our own choice.)
//!   **(pending)** That upstream counts and resets each counter this way.
//! - A success leaves the current failed attempt as it is, and a failure
//!   leaves the current attempt as it is. (Our own choice.)
//!   **(pending)** Whether a success returns upstream's failed counter to 0,
//!   whether a failure returns its attempt counter to 0, and whether a change
//!   of weight returns both.
//! - Attempts needed of 0, or failed attempts needed of 0, act as 1. (Our own
//!   choice.)
//!   **(pending)** What upstream does with 0 failed attempts needed.
//!
//! ## `dp`
//!
//! - **(doc)** `dp` takes an increase, the minimum reps, and the maximum reps.
//! - After a successful workout in which every set of the performed variation
//!   is written with at least the maximum reps, the weight rises by the
//!   increase and the reps return to the minimum. After any other successful
//!   workout every set gains a rep. A failed workout has no effect. (Our own
//!   choice.) **(pending)** How upstream determines the reps to compare with
//!   the range, what it does when the athlete does more reps than written, and
//!   what it does with sets of different reps or a minimum above the maximum.
//!
//! ## `sum`
//!
//! - **(doc)** `sum` takes a rep threshold and an increase.
//! - When the reps of all the listed sets of the performed variation add up to
//!   the threshold or more, the weight rises by the increase. Warmup sets
//!   don't count. Otherwise nothing changes. (Our own choice.)
//!   **(pending)** Which sets upstream adds up.
//!
//! ## Edits
//!
//! - **(doc)** A progression belongs to its exercise across the whole program,
//!   so an edit names the exercise, by its line on the day of the workout.
//! - An edit specifies what changes and by how much, as the progression writes
//!   it. Which sets of which weeks then change, how a percentage or a second
//!   unit is applied to a weight, how the result is rounded, and what text is
//!   written, are left to write-back. (Our own choice.) **(pending)** Each of
//!   those, against the text upstream writes.
//! - Edits are in the order of the workout's exercises. One exercise's edits
//!   put the change of weight first.

use std::collections::HashMap;
use std::fmt;

use crate::resolve::widen;
use crate::workout::{CompletedExercise, CompletedWorkout};
use crate::{
    DoubleProgression, Increment, LinearProgression, Progress, Resolved, ResolvedExercise,
    SumProgression, Warmup,
};

/// What a completed workout's address was expected to name when
/// [`evaluate`] reports an [`EvaluateError`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvaluateExpected {
    /// A week number within the bounds of the resolved program.
    WeekInProgram,
    /// A day number within the bounds of the week.
    DayInWeek,
    /// An exercise that the day has, by label, names, and equipment.
    ExerciseOnDay,
    /// A set variation number within the bounds of the exercise.
    SetVariation,
    /// A set number within the bounds of the set variation.
    SetInVariation,
    /// A set number within the bounds of the exercise's warmup.
    WarmupSet,
    /// Working sets that all name the same set variation.
    OneSetVariation,
}

impl fmt::Display for EvaluateExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WeekInProgram => "a week that the program has",
            Self::DayInWeek => "a day that the week has",
            Self::ExerciseOnDay => "an exercise that the day has",
            Self::SetVariation => "a set variation that the exercise has",
            Self::SetInVariation => "a set that the set variation has",
            Self::WarmupSet => "a set that the exercise's warmup has",
            Self::OneSetVariation => "the set variation of the exercise's other working sets",
        })
    }
}

/// An address in a completed workout that the resolved program doesn't have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluateError {
    /// JSON path to the offending value from the root of the completed
    /// workout (for example, `exercises[0].sets[2].set`).
    pub path: String,
    /// What the value was expected to name.
    pub expected: EvaluateExpected,
}

impl fmt::Display for EvaluateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: expected {}", self.path, self.expected)
    }
}

impl std::error::Error for EvaluateError {}

/// The result of evaluating a completed workout: the edits its progressions
/// ask for, together with any errors.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evaluation<'a, 'p> {
    edits: Vec<Edit<'a, 'p>>,
    /// The workout's addresses that the resolved program doesn't have, in the
    /// order of the workout.
    pub errors: Vec<EvaluateError>,
}

impl<'a, 'p> Evaluation<'a, 'p> {
    /// The edits to the program, in the order of the workout's exercises.
    pub fn edits(&self) -> &[Edit<'a, 'p>] {
        &self.edits
    }
}

/// One change that a progression asks for after a workout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit<'a, 'p> {
    exercise: &'a ResolvedExercise<'p>,
    change: Change<'a>,
}

impl<'a, 'p> Edit<'a, 'p> {
    /// The exercise whose progression asks for the change, as resolved on the
    /// day of the workout. The change is for that exercise across the program.
    pub fn exercise(&self) -> &'a ResolvedExercise<'p> {
        self.exercise
    }

    /// What changes.
    pub fn change(&self) -> Change<'a> {
        self.change
    }
}

/// What a progression changes. Amounts are borrowed from the progression as
/// written; see the module's rules for what is left to write-back.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change<'a> {
    /// The exercise's weight rises by this amount.
    RaiseWeight(&'a Increment),
    /// The exercise's weight falls by this amount.
    LowerWeight(&'a Increment),
    /// Every set of the exercise gains one rep (`dp`).
    AddRep,
    /// Every set of the exercise returns to this many reps (`dp`).
    ResetReps(u32),
    /// The counters of `lp` take these values.
    Attempts {
        /// The current attempt.
        current: u32,
        /// The current failed attempt.
        failed: u32,
    },
}

/// Evaluates the built-in progressions of a resolved program against one
/// completed workout. See the module documentation for the rules.
///
/// The function is pure: the same program and workout always produce the same
/// edits, and neither is changed.
pub fn evaluate<'a, 'p>(
    resolved: &'a Resolved<'p>,
    workout: &'a CompletedWorkout,
) -> Evaluation<'a, 'p> {
    let mut evaluation = Evaluation {
        edits: Vec::new(),
        errors: Vec::new(),
    };
    let Some(week) = nth(resolved.weeks(), workout.week()) else {
        let error = error("week".to_owned(), EvaluateExpected::WeekInProgram);
        evaluation.errors.push(error);
        return evaluation;
    };
    let Some(day) = nth(week.days(), workout.day()) else {
        let error = error("day".to_owned(), EvaluateExpected::DayInWeek);
        evaluation.errors.push(error);
        return evaluation;
    };
    let exercises = day.exercises().iter();
    let on_day: HashMap<_, _> = exercises
        .map(|exercise| (exercise.identity(), exercise))
        .collect();
    for (index, completed) in workout.exercises().iter().enumerate() {
        let Some(&exercise) = on_day.get(completed.identity()) else {
            let path = format!("exercises[{index}].exercise");
            let error = error(path, EvaluateExpected::ExerciseOnDay);
            evaluation.errors.push(error);
            continue;
        };
        match Performance::of(exercise, completed) {
            Ok(performance) => {
                let changes = performance
                    .zip(exercise.progress())
                    .map_or(Vec::new(), |(performance, progress)| {
                        changes(progress, &performance)
                    });
                let edits = changes.into_iter();
                (evaluation.edits).extend(edits.map(|change| Edit { exercise, change }));
            }
            Err((set, key, expected)) => {
                let path = format!("exercises[{index}].sets[{set}].{key}");
                evaluation.errors.push(error(path, expected));
            }
        }
    }
    evaluation
}

fn error(path: String, expected: EvaluateExpected) -> EvaluateError {
    EvaluateError { path, expected }
}

fn nth<T>(items: &[T], number: u32) -> Option<&T> {
    items.get(widen(number).wrapping_sub(1))
}

type SetError = (usize, &'static str, EvaluateExpected);

/// The working sets of one exercise as written and as done: for each set of
/// the performed variation, the reps it asks for and the reps listed for it.
struct Performance {
    targets: Vec<u32>,
    done: Vec<Option<u32>>,
}

impl Performance {
    fn of(
        exercise: &ResolvedExercise<'_>,
        completed: &CompletedExercise,
    ) -> Result<Option<Self>, SetError> {
        let sets = completed.sets().iter().enumerate();
        let mut warmup_sets = sets.clone().filter(|(_, set)| set.variation().is_none());
        if *exercise.warmup() != Warmup::Default {
            let mut count = None;
            let mut count = || *count.get_or_insert_with(|| exercise.warmup().sets().count());
            if let Some((index, _)) = warmup_sets.find(|(_, set)| widen(set.set()) > count()) {
                return Err((index, "set", EvaluateExpected::WarmupSet));
            }
        }
        let mut working_sets = sets
            .filter_map(|(index, set)| Some((index, set.variation()?, set)))
            .peekable();
        let Some(&(first, performed, _)) = working_sets.peek() else {
            return Ok(None);
        };
        let variations = exercise.set_variations();
        let Some(variation) = nth(&variations, performed) else {
            return Err((first, "variation", EvaluateExpected::SetVariation));
        };
        let targets: Vec<u32> = variation.sets().map(|set| set.min_reps()).collect();
        let mut done = vec![None; targets.len()];
        for (index, variation, set) in working_sets {
            if variation != performed {
                return Err((index, "variation", EvaluateExpected::OneSetVariation));
            }
            let Some(reps) = done.get_mut(widen(set.set()).wrapping_sub(1)) else {
                return Err((index, "set", EvaluateExpected::SetInVariation));
            };
            *reps = Some(set.reps());
        }
        Ok(Some(Self { targets, done }))
    }

    fn succeeded(&self) -> bool {
        let sets = self.targets.iter().zip(&self.done);
        sets.into_iter()
            .all(|(target, done)| done.is_some_and(|reps| reps >= *target))
    }

    fn total_reps(&self) -> u64 {
        self.done
            .iter()
            .flatten()
            .map(|&reps| u64::from(reps))
            .sum()
    }
}

fn changes<'a>(progress: &'a Progress, performance: &Performance) -> Vec<Change<'a>> {
    match progress {
        Progress::Linear(linear) => after_linear(linear, performance.succeeded()),
        Progress::Double(double) => after_double(double, performance),
        Progress::Sum(sum) => after_sum(sum, performance),
        Progress::None | Progress::Custom(_) => Vec::new(),
    }
}

fn after_linear(linear: &LinearProgression, succeeded: bool) -> Vec<Change<'_>> {
    let written = (
        count(linear.current_attempt().unwrap_or(0)),
        count(linear.current_failed_attempt().unwrap_or(0)),
    );
    let (mut current, mut failed) = written;
    let mut changes = Vec::new();
    if succeeded {
        if reaches(&mut current, linear.attempts_needed().map(count)) {
            changes.push(Change::RaiseWeight(linear.increase()));
        }
    } else if let Some(decrease) = linear.decrease() {
        if reaches(&mut failed, linear.failed_attempts_needed().map(count)) {
            changes.push(Change::LowerWeight(decrease));
        }
    }
    if (current, failed) != written {
        changes.push(Change::Attempts { current, failed });
    }
    changes
}

fn count(written: i32) -> u32 {
    u32::try_from(written).unwrap_or(0)
}

/// Counts one more attempt, and returns the counter to 0 when that reaches
/// the attempts needed.
fn reaches(counter: &mut u32, needed: Option<u32>) -> bool {
    let counted = counter.saturating_add(1);
    let reached = counted >= needed.unwrap_or(1);
    *counter = if reached { 0 } else { counted };
    reached
}

fn after_double<'a>(double: &'a DoubleProgression, performance: &Performance) -> Vec<Change<'a>> {
    if !performance.succeeded() {
        return Vec::new();
    }
    let mut targets = performance.targets.iter();
    if targets.all(|&target| target >= count(double.max_reps())) {
        vec![
            Change::RaiseWeight(double.increase()),
            Change::ResetReps(count(double.min_reps())),
        ]
    } else {
        vec![Change::AddRep]
    }
}

fn after_sum<'a>(sum: &'a SumProgression, performance: &Performance) -> Vec<Change<'a>> {
    if performance.total_reps() >= u64::from(count(sum.reps_threshold())) {
        vec![Change::RaiseWeight(sum.increase())]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::model::Program;
    use crate::model::json::tests::inputs;
    use crate::workout::tests::workout;
    use crate::{ExerciseList, parse, resolve};

    fn shown(edit: &Edit<'_, '_>) -> String {
        let identity = edit.exercise().identity();
        let names = identity.names();
        let label = (identity.label()).map_or(String::new(), |label| format!("{label}: "));
        let change = match edit.change() {
            Change::RaiseWeight(by) => format!("raise {by}"),
            Change::LowerWeight(by) => format!("lower {by}"),
            Change::AddRep => "add a rep".to_owned(),
            Change::ResetReps(reps) => format!("reps {reps}"),
            Change::Attempts { current, failed } => format!("attempts {current} {failed}"),
        };
        format!("{label}{}: {change}", names.join(" | "))
    }

    fn evaluated(source: &str, completed: &str) -> (Vec<String>, Vec<String>) {
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &ExerciseList::default());
        let completed = workout(completed);
        let evaluation = evaluate(&resolved, &completed);
        let edits = evaluation.edits().iter().map(shown).collect();
        let errors = evaluation.errors.iter().map(ToString::to_string);
        (edits, errors.collect())
    }

    fn edits(source: &str, completed: &str) -> Vec<String> {
        let (edits, errors) = evaluated(source, completed);
        assert_eq!(errors, [] as [&str; 0], "{completed}");
        edits
    }

    fn errors(source: &str, completed: &str) -> Vec<String> {
        evaluated(source, completed).1
    }

    fn sets(variation: &str, reps: &[u32]) -> String {
        let sets = reps.iter().zip(1..).map(|(reps, set)| {
            format!(
                r#"{{"variation":{variation},"set":{set},"reps":{reps},"weight":null,"rpe":null}}"#
            )
        });
        sets.collect::<Vec<_>>().join(",")
    }

    fn did(name: &str, sets: &str) -> String {
        format!(
            r#"{{"exercise":{{"label":null,"names":["{name}"],"equipment":[null]}},"sets":[{sets}]}}"#
        )
    }

    fn session(week: u32, day: u32, exercises: &[String]) -> String {
        let exercises = exercises.join(",");
        format!(r#"{{"week":{week},"day":{day},"exercises":[{exercises}]}}"#)
    }

    fn keg_lift(reps: &[u32]) -> String {
        session(1, 1, &[did("keg lift", &sets("1", reps))])
    }

    fn program(progress: &str) -> String {
        format!("# Base\n## Heavy\nKeg Lift / 3x5 100lb / progress: {progress}\n")
    }

    const NOTHING: [&str; 0] = [];

    #[test]
    fn lp_with_only_an_increase_raises_the_weight_after_each_successful_workout() {
        let source = program("lp(5lb)");
        assert_eq!(
            edits(&source, &keg_lift(&[5, 5, 5])),
            ["keg lift: raise 5lb"]
        );
        assert_eq!(edits(&source, &keg_lift(&[5, 5, 4])), NOTHING);
    }

    #[test]
    fn a_workout_succeeds_when_every_set_reaches_the_reps_or_the_lower_bound_it_is_written_with() {
        let source = "# Base\n## Heavy\nKeg Lift / 1x5, 1x3-6, 1x2+ 100lb / progress: lp(-2.5%)\n";
        let raised = ["keg lift: raise -2.5%"];
        assert_eq!(edits(source, &keg_lift(&[5, 3, 2])), raised);
        assert_eq!(edits(source, &keg_lift(&[9, 6, 20])), raised);
        assert_eq!(edits(source, &keg_lift(&[4, 3, 2])), NOTHING);
        assert_eq!(edits(source, &keg_lift(&[5, 2, 2])), NOTHING);
        assert_eq!(edits(source, &keg_lift(&[5, 3, 1])), NOTHING);
        assert_eq!(edits(source, &keg_lift(&[5, 3, 0])), NOTHING);
    }

    #[test]
    fn a_set_left_out_fails_the_workout() {
        let source = program("lp(5lb)");
        assert_eq!(edits(&source, &keg_lift(&[5, 5])), NOTHING);
        let last_two = r#"{"variation":1,"set":2,"reps":5,"weight":null,"rpe":null},{"variation":1,"set":3,"reps":5,"weight":null,"rpe":null}"#;
        let completed = session(1, 1, &[did("keg lift", last_two)]);
        assert_eq!(edits(&source, &completed), NOTHING);
    }

    #[test]
    fn the_weight_used_and_the_rpe_do_not_decide_success() {
        let light =
            r#"{"variation":1,"set":1,"reps":5,"weight":{"amount":"20","unit":"kg"},"rpe":"10"}"#;
        let source = "# Base\n## Heavy\nKeg Lift / 1x5 100lb @6 / progress: lp(5lb)\n";
        let completed = session(1, 1, &[did("keg lift", light)]);
        assert_eq!(edits(source, &completed), ["keg lift: raise 5lb"]);
    }

    #[test]
    fn lp_counts_successes_until_the_attempts_needed_then_raises_the_weight_and_starts_again() {
        let done = keg_lift(&[5, 5, 5]);
        assert_eq!(
            edits(&program("lp(5lb, 3)"), &done),
            ["keg lift: attempts 1 0"]
        );
        assert_eq!(
            edits(&program("lp(5lb, 3, 1)"), &done),
            ["keg lift: attempts 2 0"]
        );
        assert_eq!(
            edits(&program("lp(5lb, 3, 2)"), &done),
            ["keg lift: raise 5lb", "keg lift: attempts 0 0"]
        );
        assert_eq!(
            edits(&program("lp(5lb, 3, 7)"), &done),
            ["keg lift: raise 5lb", "keg lift: attempts 0 0"]
        );
        assert_eq!(
            edits(&program("lp(5lb, 1, 0)"), &done),
            ["keg lift: raise 5lb"]
        );
    }

    #[test]
    fn lp_with_no_decrease_has_no_effect_after_a_failed_workout() {
        let failed = keg_lift(&[5, 5, 4]);
        assert_eq!(edits(&program("lp(5lb)"), &failed), NOTHING);
        assert_eq!(edits(&program("lp(5lb, 3, 2)"), &failed), NOTHING);
    }

    #[test]
    fn lp_counts_failures_until_the_failed_attempts_needed_then_lowers_the_weight_and_starts_again()
    {
        let failed = keg_lift(&[5, 5, 4]);
        assert_eq!(
            edits(&program("lp(5lb, 1, 0, 10%)"), &failed),
            ["keg lift: lower 10%"]
        );
        assert_eq!(
            edits(&program("lp(5lb, 1, 0, 10lb, 3)"), &failed),
            ["keg lift: attempts 0 1"]
        );
        assert_eq!(
            edits(&program("lp(5lb, 1, 0, 10lb, 3, 1)"), &failed),
            ["keg lift: attempts 0 2"]
        );
        assert_eq!(
            edits(&program("lp(5lb, 1, 0, 10lb, 3, 2)"), &failed),
            ["keg lift: lower 10lb", "keg lift: attempts 0 0"]
        );
    }

    #[test]
    fn a_success_leaves_the_failed_counter_and_a_failure_leaves_the_attempt_counter() {
        let source = program("lp(5lb, 4, 2, 10lb, 4, 3)");
        assert_eq!(
            edits(&source, &keg_lift(&[5, 5, 5])),
            ["keg lift: attempts 3 3"]
        );
        assert_eq!(
            edits(&source, &keg_lift(&[0, 0, 0])),
            ["keg lift: lower 10lb", "keg lift: attempts 2 0"]
        );
        let source = program("lp(5lb, 3, 2, 10lb, 4, 3)");
        assert_eq!(
            edits(&source, &keg_lift(&[5, 5, 5])),
            ["keg lift: raise 5lb", "keg lift: attempts 0 3"]
        );
    }

    #[test]
    fn a_negative_count_counts_as_0() {
        assert_eq!(
            edits(&program("lp(5lb, -2)"), &keg_lift(&[5, 5, 5])),
            ["keg lift: raise 5lb"]
        );
        assert_eq!(
            edits(&program("lp(5lb, 3, -1)"), &keg_lift(&[5, 5, 5])),
            ["keg lift: attempts 1 0"]
        );
    }

    #[test]
    fn attempts_needed_of_0_act_as_1_and_the_largest_counter_does_not_overflow() {
        assert_eq!(
            edits(&program("lp(5lb, 1, 0, 10lb, 0)"), &keg_lift(&[5, 5, 4])),
            ["keg lift: lower 10lb"]
        );
        assert_eq!(
            edits(&program("lp(5lb, 0)"), &keg_lift(&[5, 5, 5])),
            ["keg lift: raise 5lb"]
        );
        assert_eq!(
            edits(
                &program("lp(5lb, 4294967295, 4294967295)"),
                &keg_lift(&[5, 5, 5])
            ),
            ["keg lift: raise 5lb", "keg lift: attempts 0 0"]
        );
    }

    #[test]
    fn dp_adds_a_rep_after_a_successful_workout_below_the_maximum_reps() {
        let source = "# Base\n## Heavy\nKeg Lift / 3x8 60kg / progress: dp(2.5kg, 8, 10)\n";
        assert_eq!(
            edits(source, &keg_lift(&[8, 8, 8])),
            ["keg lift: add a rep"]
        );
        assert_eq!(
            edits(source, &keg_lift(&[10, 10, 10])),
            ["keg lift: add a rep"]
        );
        assert_eq!(edits(source, &keg_lift(&[8, 8, 7])), NOTHING);
    }

    #[test]
    fn dp_raises_the_weight_and_returns_to_the_minimum_reps_once_every_set_is_at_the_maximum() {
        let raised = ["keg lift: raise 2.5kg", "keg lift: reps 8"];
        let source = "# Base\n## Heavy\nKeg Lift / 3x10 60kg / progress: dp(2.5kg, 8, 10)\n";
        assert_eq!(edits(source, &keg_lift(&[10, 10, 10])), raised);
        assert_eq!(edits(source, &keg_lift(&[10, 10, 9])), NOTHING);
        let above = "# Base\n## Heavy\nKeg Lift / 3x12 60kg / progress: dp(2.5kg, 8, 10)\n";
        assert_eq!(edits(above, &keg_lift(&[12, 12, 12])), raised);
        let uneven = "# Base\n## Heavy\nKeg Lift / 2x10, 1x9 60kg / progress: dp(2.5kg, 8, 10)\n";
        assert_eq!(
            edits(uneven, &keg_lift(&[10, 10, 9])),
            ["keg lift: add a rep"]
        );
    }

    #[test]
    fn sum_raises_the_weight_when_the_reps_of_the_listed_sets_reach_the_threshold() {
        let source = "# Base\n## Heavy\nKeg Lift / 3x5 100lb / progress: sum(15, 5lb)\n";
        assert_eq!(
            edits(source, &keg_lift(&[5, 5, 5])),
            ["keg lift: raise 5lb"]
        );
        assert_eq!(edits(source, &keg_lift(&[9, 6])), ["keg lift: raise 5lb"]);
        assert_eq!(edits(source, &keg_lift(&[5, 5, 4])), NOTHING);
        let large = "# Base\n## Heavy\nKeg Lift / 2x5 100lb / progress: sum(4294967295, 5lb)\n";
        let completed = keg_lift(&[4294967295, 4294967295]);
        assert_eq!(edits(large, &completed), ["keg lift: raise 5lb"]);
    }

    #[test]
    fn warmup_sets_are_not_evaluated() {
        let source =
            "# Base\n## Heavy\nKeg Lift / 1x5 100lb / warmup: 2x5 50% / progress: sum(10, 5lb)\n";
        let warmups = sets("null", &[5, 5]);
        let completed = session(1, 1, &[did("keg lift", &warmups)]);
        assert_eq!(edits(source, &completed), NOTHING);
        let with_working = format!("{warmups},{}", sets("1", &[5]));
        let completed = session(1, 1, &[did("keg lift", &with_working)]);
        assert_eq!(edits(source, &completed), NOTHING);
        let lp = "# Base\n## Heavy\nKeg Lift / 1x5 100lb / warmup: 2x5 50% / progress: lp(5lb)\n";
        let only_warmups = sets("null", &[0, 0]);
        let completed = session(1, 1, &[did("keg lift", &only_warmups)]);
        assert_eq!(edits(lp, &completed), NOTHING);
    }

    #[test]
    fn an_exercise_with_no_working_set_listed_is_not_evaluated() {
        let source = "# Base\n## Heavy\nKeg Lift / 3x5 100lb / progress: lp(5lb, 1, 0, 10lb)\n\
                      Log Lift / 3x5 80lb / progress: lp(5lb, 1, 0, 10lb)\n";
        let completed = session(1, 1, &[did("log lift", "")]);
        assert_eq!(edits(source, &completed), NOTHING);
        assert_eq!(edits(source, &session(1, 1, &[])), NOTHING);
    }

    #[test]
    fn an_exercise_with_no_built_in_progression_produces_no_edits() {
        let done = keg_lift(&[5, 5, 5]);
        for progress in ["", "/ progress: none", "/ progress: custom() {~ ~}"] {
            let source = format!("# Base\n## Heavy\nKeg Lift / 3x5 100lb {progress}\n");
            assert_eq!(edits(&source, &done), NOTHING, "{progress}");
        }
        let off = "# Base\n## Heavy\nKeg Lift / 3x5 / progress: none\n## Light\nKeg Lift / 3x5 / progress: lp(5lb)\n";
        assert_eq!(edits(off, &done), NOTHING);
        let light = session(1, 2, &[did("keg lift", &sets("1", &[5, 5, 5]))]);
        assert_eq!(edits(off, &light), ["keg lift: raise 5lb"]);
    }

    #[test]
    fn the_sets_of_the_set_variation_the_workout_names_decide() {
        let source = "# Base\n## Heavy\nKeg Lift / 3x5 100lb / 1x12 60lb / progress: lp(5lb)\n";
        let second = session(1, 1, &[did("keg lift", &sets("2", &[12]))]);
        assert_eq!(edits(source, &second), ["keg lift: raise 5lb"]);
        let short = session(1, 1, &[did("keg lift", &sets("2", &[11]))]);
        assert_eq!(edits(source, &short), NOTHING);
    }

    #[test]
    fn each_exercise_of_the_workout_is_evaluated_in_the_order_of_the_workout() {
        let source = "# Base\n## Heavy\n\
                      top: Keg Lift | Log Lift / 1x5 100lb / progress: lp(5lb)\n\
                      Sled Drag / 2x8 40kg / progress: dp(5kg, 8, 8)\n\
                      # Build\n## Heavy\n## Light\nYoke Walk / 1x3 / progress: sum(3, 10kg)\n";
        let top = r#"{"exercise":{"label":"top","names":["keg lift","log lift"],"equipment":[null,null]},"sets":[{"variation":1,"set":1,"reps":5,"weight":null,"rpe":null}]}"#;
        let completed = session(
            1,
            1,
            &[did("sled drag", &sets("1", &[8, 8])), top.to_owned()],
        );
        assert_eq!(
            edits(source, &completed),
            [
                "sled drag: raise 5kg",
                "sled drag: reps 8",
                "top: keg lift | log lift: raise 5lb"
            ]
        );
        let later = session(2, 2, &[did("yoke walk", &sets("1", &[3]))]);
        assert_eq!(edits(source, &later), ["yoke walk: raise 10kg"]);
    }

    #[test]
    fn a_week_or_a_day_that_the_program_lacks_is_the_only_error() {
        let source = program("lp(5lb)");
        let anything = [did("no lift", &sets("9", &[1]))];
        assert_eq!(
            evaluated(&source, &session(2, 1, &anything)),
            (
                vec![],
                vec!["week: expected a week that the program has".to_owned()]
            )
        );
        assert_eq!(
            evaluated(&source, &session(1, 2, &anything)),
            (
                vec![],
                vec!["day: expected a day that the week has".to_owned()]
            )
        );
    }

    #[test]
    fn an_exercise_that_is_not_on_the_day_is_an_error_and_the_others_are_evaluated() {
        let source = "# Base\n## Heavy\ntop: Keg Lift / 1x5 100lb / progress: lp(5lb)\n\
                      Log Lift / 1x5 / progress: lp(5lb)\n\
                      Ghost Lift / 1x5 / used: none\n## Light\nSled Drag / 1x5\n";
        let one = sets("1", &[5]);
        let completed = session(
            1,
            1,
            &[
                did("keg lift", &one),
                did("Log Lift", &one),
                did("ghost lift", &one),
                did("sled drag", &one),
                did("log lift", &one),
            ],
        );
        let not_on_day = |index: usize| {
            format!("exercises[{index}].exercise: expected an exercise that the day has")
        };
        assert_eq!(
            evaluated(source, &completed),
            (
                vec!["log lift: raise 5lb".to_owned()],
                vec![not_on_day(0), not_on_day(1), not_on_day(2), not_on_day(3)]
            )
        );
    }

    #[test]
    fn a_set_variation_or_a_set_that_the_exercise_lacks_is_an_error_and_the_exercise_is_not_evaluated()
     {
        let source = "# Base\n## Heavy\nKeg Lift / 2x5 100lb / 1x8 / progress: lp(5lb)\n\
                      Log Lift / 1x5 / progress: lp(5lb)\n";
        let log_lift = did("log lift", &sets("1", &[5]));
        let run = |keg_sets: &str| {
            let completed = session(1, 1, &[did("keg lift", keg_sets), log_lift.clone()]);
            evaluated(source, &completed)
        };
        let after = |error: &str| {
            (
                vec!["log lift: raise 5lb".to_owned()],
                vec![error.to_owned()],
            )
        };
        assert_eq!(
            run(&sets("3", &[5])),
            after("exercises[0].sets[0].variation: expected a set variation that the exercise has")
        );
        assert_eq!(
            run(&sets("1", &[5, 5, 5])),
            after("exercises[0].sets[2].set: expected a set that the set variation has")
        );
        assert_eq!(
            run(&sets("2", &[8, 8])),
            after("exercises[0].sets[1].set: expected a set that the set variation has")
        );
        let mixed = format!("{},{}", sets("1", &[5, 5]), sets("2", &[8]));
        assert_eq!(
            run(&mixed),
            after(
                "exercises[0].sets[2].variation: expected the set variation of the exercise's other working sets"
            )
        );
    }

    #[test]
    fn a_warmup_set_is_checked_against_a_written_warmup_and_any_is_accepted_for_the_default() {
        let one = sets("1", &[5]);
        let completed = |warmups: &[u32]| {
            let listed = format!("{},{one}", sets("null", warmups));
            session(1, 1, &[did("keg lift", &listed)])
        };
        let raised = ["keg lift: raise 5lb"];
        let default = "# Base\n## Heavy\nKeg Lift / 1x5 100lb / progress: lp(5lb)\n";
        assert_eq!(edits(default, &completed(&[5, 5, 5, 5])), raised);
        let written = "# Base\n## Heavy\nKeg Lift / 1x5 100lb / warmup: 1x5 40%, 1x3 60% / progress: lp(5lb)\n";
        assert_eq!(edits(written, &completed(&[5, 3])), raised);
        let error = ["exercises[0].sets[2].set: expected a set that the exercise's warmup has"];
        assert_eq!(
            evaluated(written, &completed(&[5, 3, 1])),
            (vec![], error.map(str::to_owned).into())
        );
        let none = "# Base\n## Heavy\nKeg Lift / 1x5 100lb / warmup: none / progress: lp(5lb)\n";
        let error = ["exercises[0].sets[0].set: expected a set that the exercise's warmup has"];
        assert_eq!(errors(none, &completed(&[5])), error);
        assert_eq!(
            edits(none, &session(1, 1, &[did("keg lift", &one)])),
            raised
        );
    }

    #[test]
    fn a_set_list_with_no_sets_has_no_set_to_name() {
        let source = "# Base\n## Heavy\nKeg Lift / 0x5 100lb / progress: lp(5lb)\n";
        assert_eq!(
            errors(source, &keg_lift(&[5])),
            ["exercises[0].sets[0].set: expected a set that the set variation has"]
        );
    }

    /// One workout for each day of the program, listing every warmup set the
    /// resolver lists and every set of the first set variation, each done for
    /// the reps it's written with.
    fn whole_days(resolved: &Resolved<'_>) -> Vec<String> {
        let mut workouts = Vec::new();
        for (resolved_week, week) in resolved.weeks().iter().zip(1..) {
            for (resolved_day, day) in resolved_week.days().iter().zip(1..) {
                let exercises = resolved_day.exercises().iter().map(|exercise| {
                    let identity = exercise.identity().to_json();
                    let warmups: Vec<_> =
                        exercise.warmup().sets().map(|set| set.min_reps()).collect();
                    let variations = exercise.set_variations();
                    let working: Vec<_> = (variations.first().into_iter())
                        .flat_map(|variation| variation.sets().map(|set| set.min_reps()))
                        .collect();
                    let listed = [sets("null", &warmups), sets("1", &working)];
                    let listed: Vec<_> =
                        listed.into_iter().filter(|sets| !sets.is_empty()).collect();
                    format!(r#"{{"exercise":{identity},"sets":[{}]}}"#, listed.join(","))
                });
                workouts.push(session(week, day, &exercises.collect::<Vec<_>>()));
            }
        }
        workouts
    }

    #[test]
    fn a_workout_that_names_every_set_of_a_day_has_no_error_and_succeeds_in_every_conformance_input()
     {
        let mut paths = Vec::new();
        for folder in ["../../conformance", "tests/schema"] {
            inputs(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join(folder),
                &mut paths,
            );
        }
        let (mut days, mut edits) = (0, 0);
        for path in paths {
            let source = fs::read_to_string(&path).expect("the input can be read");
            let program = Program::from_tree(&parse(&source).tree);
            let resolved = resolve(&program, &ExerciseList::default());
            for completed in whole_days(&resolved) {
                let completed = workout(&completed);
                let evaluation = evaluate(&resolved, &completed);
                assert_eq!(evaluation.errors, [], "{}", path.display());
                for edit in evaluation.edits() {
                    let lowered = matches!(edit.change(), Change::LowerWeight(_));
                    assert!(!lowered, "{}", path.display());
                }
                days += 1;
                edits += evaluation.edits().len();
            }
        }
        assert!(days > 20, "{days} days were evaluated");
        assert!(edits > 0, "no conformance input gives an edit");
    }

    #[test]
    fn an_edit_names_the_exercise_as_resolved_on_the_day_of_the_workout() {
        let source = "# Base\n## Heavy\nKeg Lift / 1x5 100lb / progress: lp(5lb, 2)\n\
                      # Build\n## Heavy\nKeg Lift / 1x4 110lb\n";
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &ExerciseList::default());
        let completed = workout(&session(2, 1, &[did("keg lift", &sets("1", &[4]))]));
        let evaluation = evaluate(&resolved, &completed);
        assert_eq!(evaluation.edits().len(), 1);
        let edit = &evaluation.edits()[0];
        assert_eq!(
            edit.exercise(),
            &resolved.weeks()[1].days()[0].exercises()[0]
        );
        assert_eq!(
            edit.change(),
            Change::Attempts {
                current: 1,
                failed: 0
            }
        );
        assert_eq!(evaluate(&resolved, &completed), evaluation);
    }

    #[test]
    fn every_expected_address_has_its_description() {
        use EvaluateExpected::*;
        let shown = [
            WeekInProgram,
            DayInWeek,
            ExerciseOnDay,
            SetVariation,
            SetInVariation,
            WarmupSet,
            OneSetVariation,
        ]
        .map(|expected| expected.to_string());
        assert_eq!(
            shown,
            [
                "a week that the program has",
                "a day that the week has",
                "an exercise that the day has",
                "a set variation that the exercise has",
                "a set that the set variation has",
                "a set that the exercise's warmup has",
                "the set variation of the exercise's other working sets",
            ]
        );
    }
}
