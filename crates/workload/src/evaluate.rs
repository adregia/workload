//! Evaluates built-in progressions (`lp`, `dp`, and `sum`) against a completed
//! workout to determine what each performed exercise changes. Outcomes hold
//! values only; selecting affected lines and sets and patching program text
//! are handled by [`write_back`](crate::write_back).
//!
//! # Rules
//!
//! ## The session
//!
//! The completed workout is Workload's own format, so these rules are our own
//! choice.
//!
//! - The workout's `week` and `day` must name a day in the resolved program.
//!   If either is missing, that's the only error and nothing is evaluated.
//! - Each listed exercise must appear on that day, matched byte-for-byte by
//!   identity. Templates never appear on a day.
//! - Each working set must name a valid set variation and set index of its
//!   exercise. Each warmup set must name a valid warmup set index: any index
//!   is accepted under the default warmup (since the resolver doesn't expand
//!   default warmups), and none are accepted under `warmup: none`.
//! - All working sets recorded for an exercise must belong to the same set
//!   variation (the one performed). **(observed)** Upstream only presents the
//!   current set variation, so its harness can't record another.
//! - Each exercise reports its first error and is skipped, while remaining
//!   exercises are still evaluated. Errors are returned in workout order.
//!
//! ## When a workout counts
//!
//! - **(observed)** Only exercises with at least one recorded working set are
//!   evaluated. Exercises omitted from the workout or listed with no sets
//!   change nothing, including `lp` counters. Warmup sets don't count. (Our
//!   own choice for warmup sets.) **(pending)** Whether warmup sets count
//!   upstream (the harness can't record them).
//! - **(observed)** For `lp`, a workout succeeds when every set of the
//!   performed variation is recorded with at least its written reps (the upper
//!   bound of a range, or the number before `+`). Exceeding the written reps
//!   also succeeds, and the weight used doesn't affect success. It fails when
//!   a set is left out or falls short of its written reps (the lower bound of
//!   a range). Between the two bounds of a range, it neither succeeds nor
//!   fails, and nothing changes. If no RPE is
//!   recorded, written RPE is ignored; if an RPE is recorded, the set passes
//!   only when a numeric RPE is written and the recorded RPE is at most that
//!   value, and a set that doesn't pass fails the workout. RPE values compare as `f64`, so a recorded RPE exceeding the
//!   written RPE within floating-point precision still passes.
//! - **(observed)** A progression copied through set reuse runs only when the
//!   exercise is performed on a line whose own reuse supplies a progression.
//!   In that case, the exercise's copied progression runs with its own
//!   arguments, even if that line's reuse supplies different arguments. On any
//!   other line of the exercise, the workout changes nothing. A progression
//!   written directly by the exercise runs on every line. When a line's reuse
//!   supplies a different kind of progression from the exercise's copied
//!   progression, Workload reports an error. (Our own choice: upstream runs
//!   the performed line's progression kind with the exercise's arguments.)
//! - `progress: none`, `custom` progressions, and `update:` scripts produce no
//!   changes here. Script evaluation waits for Stage B.
//!
//! ## `lp`
//!
//! - **(doc)** `lp` takes an increase, attempts needed, current attempt, a
//!   decrease, failed attempts needed, and current failed attempt. Trailing
//!   arguments may be omitted.
//! - **(observed)** A success increments the current attempt by 1. Once it
//!   reaches the attempts needed (defaulting to 1), the weight increases and
//!   both counters reset to 0; otherwise, the failed counter stays unchanged.
//!   Attempts needed of 1 or less, or a current attempt already at or above
//!   attempts needed, raise the weight immediately. Omitted counters default
//!   to 0.
//! - **(observed)** A failure changes nothing (counters included) when no
//!   decrease is written or the decrease is 0 or negative. Otherwise, it
//!   increments the failed attempt counter by 1. Once that reaches failed
//!   attempts needed (defaulting to 1), the weight drops by the decrease and
//!   both counters reset to 0; otherwise, the attempt counter stays unchanged.
//!   Failed attempts needed of 0 or less never lower the weight and leave the
//!   counter unchanged.
//! - **(observed)** An increase of `0` behaves like any other increase: each
//!   set takes the weight used for it, so sets done at their written weight
//!   keep it, and sets with no written weight gain a weight of `0`.
//!
//! ## `dp`
//!
//! - **(doc)** `dp` takes an increase, minimum reps, and maximum reps.
//! - **(observed)** `dp` works in one of two ways, by the line that writes it:
//!   whether any set that the line itself writes, in any set variation, is a
//!   rep range. The performed line doesn't decide this, and neither do sets
//!   that the writing line reuses. For a copied `dp`, it's the line that
//!   writes the progression that the performed line's own reuse supplies.
//! - **(observed)** Without a rep range there, `dp` acts only when `lp` would
//!   succeed. When every set reaches at least
//!   the maximum reps, the weight increases and every set resets to the
//!   minimum reps (or `0` if the minimum is negative). Otherwise, set `i`
//!   takes its recorded reps plus 1, capped at the maximum.
//! - **(observed)** With a rep range there, the maximum reps are ignored. When `lp` would succeed, the weight
//!   increases and every set resets to the minimum reps. Otherwise, `dp`
//!   always acts, whatever the RPE: set `i` takes its recorded reps plus 1 (an
//!   omitted set counts as `0` reps), capped at its written upper bound (or
//!   its written reps, if it isn't a range).
//! - **(observed)** The new reps replace the lower bound of a set with a rep
//!   range there, and the upper bound without one. See
//!   [`write_back`](crate::write_back).
//!
//! ## `sum`
//!
//! - **(doc)** `sum` takes a rep threshold and an increase.
//! - **(observed)** When total recorded reps reach or exceed the threshold,
//!   each set `i` of the performed variation becomes the weight used for it
//!   plus the increase. Omitted sets count as `0` weight, so they become the
//!   increase alone. Recorded RPE is ignored.
//!
//! ## Starting weights
//!
//! - **(observed)** A raise (`lp`, or `dp` at its maximum) sets each performed
//!   set `i` to the weight used for it plus the increase. A set with no weight
//!   entered uses its written weight, and a set with no written weight counts
//!   as `0`. Each set's delta from its written weight is retained so
//!   write-back can apply it to the exercise's other lines and variations.
//! - **(observed)** A weight other than `0` entered for a set with no written
//!   weight is written into the program first, whatever the progression then
//!   changes, even if that's nothing. This requires a progression that runs:
//!   with `progress: none`, or on a line that doesn't run a copied
//!   progression, the weight isn't kept.
//! - **(observed)** Upstream's `sum` starts a set with no weight entered from
//!   its written weight rounded to what the equipment can load, which depends
//!   on user settings. Workload starts it from the written weight. (Our own
//!   choice.)
//! - **(observed)** A decrease lowers every set of the exercise by the
//!   decrease, regardless of the weight used.
//! - Out of scope without the athlete's settings: percentage increases or
//!   decreases, percentage-based sets whose weight changes, increases in a
//!   different unit from the written weight, and weights used in a different
//!   unit from the written weight. For a set with no written weight, the weight
//!   used must match the increase's unit. (Our own choice.) **(observed)**
//!   Upstream always has settings, and applies these changes through them.
//! - **(observed)** `60kg` with an increase of `0.3kg` stays `60kg`, while
//!   `61.3kg` with `1kg` becomes `62.3kg` and `100lb` with `0.3lb` becomes
//!   `100.3lb`, because upstream converts through its default unit, `lb`.
//!   Accordingly, any `kg` increase or decrease that isn't a whole multiple of
//!   `0.5kg` is out of scope without settings. (Our own choice.)
//! - Weights too large to compute are out of scope. (Our own choice.)
//!
//! ## With the athlete's settings
//!
//! These rules replace the arithmetic above. `lift` has the rules for
//! percentages, conversion, loadable weights, and rounding.
//!
//! - **(observed)** A set whose written weight rounds to a loadable weight of
//!   `0` counts as having none, so a weight entered for it is written into it.
//! - **(observed)** A raise adds to performed set `i` the difference between
//!   the weight used and the set's loadable weight, plus the increase, in the
//!   unit of the weight used. With no weight entered, the weight used is the
//!   loadable weight, which is `0` in the athlete's unit for a set with no
//!   written weight. A set with an entered weight written into it gains only
//!   the increase.
//! - **(observed)** `sum` sets performed set `i` to the weight used plus the
//!   increase, in the unit of the weight used. A set not performed takes the
//!   increase as written, even a percentage.
//! - A percentage of a one-rep max that the settings don't give is an error.
//!   (Our own choice: upstream uses an estimate of its own.)

use std::collections::HashMap;
use std::fmt;

use crate::amount::Amount;
use crate::lift::{Lift, Quantity, load_unit};
use crate::resolve::{Supplied, widen};
use crate::settings::AthleteSettings;
use crate::workout::{CompletedExercise, CompletedSet, CompletedWorkout};
use crate::{
    Decimal, DoubleProgression, Increment, LinearProgression, LoadUnit, Progress, Resolved,
    ResolvedExercise, ResolvedSet, Rpe, SumProgression, Warmup,
};

/// Constraint violated when write-back reports an [`EvaluateError`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvaluateExpected {
    /// A week number within the bounds of the resolved program.
    WeekInProgram,
    /// A day number within the bounds of the week.
    DayInWeek,
    /// An exercise present on that day, matched by label, names, and equipment.
    ExerciseOnDay,
    /// A set variation number within the bounds of the exercise.
    SetVariation,
    /// A set number within the bounds of the set variation.
    SetInVariation,
    /// A set number within the bounds of the exercise's warmup.
    WarmupSet,
    /// Working sets that all belong to the same set variation.
    OneSetVariation,
    /// A program with no parse, structure, or resolution errors.
    ProgramWithoutErrors,
    /// An increase or decrease in `lb` or `kg` (a percentage needs the
    /// athlete's settings, and none were given).
    IncreaseInWeight,
    /// A concrete weight rather than a percentage on a set whose weight
    /// changes (a percentage needs the athlete's settings, and none were
    /// given).
    WeightNotPercentage,
    /// An increase or decrease in the same unit as the weights it modifies
    /// (another unit needs the athlete's settings, and none were given).
    IncreaseInUnit,
    /// A recorded weight in the same unit as the written weight (another unit
    /// needs the athlete's settings, and none were given).
    WeightUsedInUnit,
    /// A `kg` increase or decrease that is a whole multiple of `0.5kg` (others
    /// need the athlete's settings, and none were given).
    IncreaseInHalves,
    /// A one-rep max in the athlete's settings for an exercise whose change
    /// takes a percentage of it.
    OneRepMax,
    /// Weights small enough to compute.
    WeightInRange,
    /// A repeated line that either says the same in every week or can be
    /// written out in each of them.
    OneTextPerLine,
    /// A change expressible in the source text without altering another line's
    /// resolved state.
    WritableChange,
    /// A reusing line whose target supplies the same kind of progression that
    /// the exercise copies.
    CopiedProgressionOfOneKind,
}

crate::diagnostic::codes! {
    /// The stable code of this constraint, in the form `evaluate.<variant>`
    /// (such as `evaluate.week-in-program`). As with [`Expected::code`],
    /// renaming or removing one, or changing what it covers, is a breaking
    /// change, while the words may change in any version.
    ///
    /// [`Expected::code`]: crate::Expected::code
    EvaluateExpected {
        WeekInProgram => "evaluate.week-in-program",
        DayInWeek => "evaluate.day-in-week",
        ExerciseOnDay => "evaluate.exercise-on-day",
        SetVariation => "evaluate.set-variation",
        SetInVariation => "evaluate.set-in-variation",
        WarmupSet => "evaluate.warmup-set",
        OneSetVariation => "evaluate.one-set-variation",
        ProgramWithoutErrors => "evaluate.program-without-errors",
        IncreaseInWeight => "evaluate.increase-in-weight",
        WeightNotPercentage => "evaluate.weight-not-percentage",
        IncreaseInUnit => "evaluate.increase-in-unit",
        WeightUsedInUnit => "evaluate.weight-used-in-unit",
        IncreaseInHalves => "evaluate.increase-in-halves",
        OneRepMax => "evaluate.one-rep-max",
        WeightInRange => "evaluate.weight-in-range",
        OneTextPerLine => "evaluate.one-text-per-line",
        WritableChange => "evaluate.writable-change",
        CopiedProgressionOfOneKind => "evaluate.copied-progression-of-one-kind",
    }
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
            Self::ProgramWithoutErrors => "a program with no errors",
            Self::IncreaseInWeight => "an increase or decrease in `lb` or `kg`",
            Self::WeightNotPercentage => {
                "a weight, not a percentage, on a set whose weight changes"
            }
            Self::IncreaseInUnit => "an increase or decrease in the unit of the weights it changes",
            Self::WeightUsedInUnit => "a weight used in the unit of the weight written",
            Self::IncreaseInHalves => {
                "an increase or decrease in `kg` that is a whole number of halves"
            }
            Self::OneRepMax => "a one-rep max for the exercise in the athlete's settings",
            Self::WeightInRange => "weights small enough to compute",
            Self::OneTextPerLine => "a repeated line that can be written out in each of its weeks",
            Self::WritableChange => {
                "a change that the text can say without changing another line's meaning"
            }
            Self::CopiedProgressionOfOneKind => {
                "a line that copies the same kind of progression as its exercise does"
            }
        })
    }
}

/// Reason write-back skipped a completed workout or one of its exercises.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluateError {
    /// JSON path to the offending value from the root of the completed workout
    /// (such as `exercises[0].sets[2].set`), or `exercises[0]` when an
    /// exercise's change is out of scope or can't be written back. Empty when
    /// the program itself is at fault.
    pub path: String,
    /// Constraint that wasn't met.
    pub expected: EvaluateExpected,
}

impl fmt::Display for EvaluateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            return write!(f, "expected {}", self.expected);
        }
        write!(f, "{}: expected {}", self.path, self.expected)
    }
}

impl std::error::Error for EvaluateError {}

pub(crate) struct Evaluation<'a, 'p> {
    pub(crate) outcomes: Vec<Outcome<'a, 'p>>,
    pub(crate) errors: Vec<(usize, EvaluateError)>,
}

#[derive(Debug)]
pub(crate) struct Outcome<'a, 'p> {
    pub(crate) index: usize,
    pub(crate) exercise: &'a ResolvedExercise<'p>,
    pub(crate) change: Change,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Change {
    /// The weight entered for each performed set that has no written weight.
    pub(crate) entered: Vec<Option<(Decimal, LoadUnit)>>,
    pub(crate) weights: Option<Weights>,
    pub(crate) reps: Option<Reps>,
    pub(crate) counters: Option<Counters>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Counters {
    pub(crate) current: i32,
    pub(crate) failed: i32,
}

impl Counters {
    const RESET: Self = Self {
        current: 0,
        failed: 0,
    };
}

#[derive(Debug, PartialEq)]
pub(crate) enum Weights {
    /// Exact amounts in one unit, which need no settings.
    Exact {
        unit: LoadUnit,
        rule: WeightRule<Amount>,
    },
    /// Amounts computed from the athlete's settings.
    Settled {
        lift: Lift,
        rule: WeightRule<Quantity>,
    },
}

#[derive(Debug, PartialEq)]
pub(crate) enum WeightRule<T> {
    Difference(Vec<T>),
    Value(Vec<T>),
    Lower(T),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reps {
    pub(crate) bound: Bound,
    pub(crate) change: RepsChange,
}

/// Which bound of a set's reps a change replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bound {
    /// The lower bound. A set that isn't a range becomes one that ends at its
    /// written reps.
    Lower,
    /// The upper bound, or the reps of a set that isn't a range.
    Upper,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RepsChange {
    PerSet(Vec<u32>),
    Reset(u32),
}

/// Evaluates the built-in progressions of a resolved program against one
/// completed workout. See the module documentation for the rules.
pub(crate) fn evaluate<'a, 'p>(
    resolved: &'a Resolved<'p>,
    workout: &CompletedWorkout,
    settings: Option<&AthleteSettings>,
) -> Result<Evaluation<'a, 'p>, EvaluateError> {
    let week = nth(resolved.weeks(), workout.week())
        .ok_or_else(|| error("week".to_owned(), EvaluateExpected::WeekInProgram))?;
    let day = nth(week.days(), workout.day())
        .ok_or_else(|| error("day".to_owned(), EvaluateExpected::DayInWeek))?;
    let mut evaluation = Evaluation {
        outcomes: Vec::new(),
        errors: Vec::new(),
    };
    let exercises = day.exercises().iter();
    let on_day: HashMap<_, _> = exercises
        .map(|exercise| (exercise.identity(), exercise))
        .collect();
    for (index, completed) in workout.exercises().iter().enumerate() {
        let Some(&exercise) = on_day.get(completed.identity()) else {
            let path = format!("exercises[{index}].exercise");
            let error = error(path, EvaluateExpected::ExerciseOnDay);
            evaluation.errors.push((index, error));
            continue;
        };
        let lift = settings.map(|settings| Lift::of(exercise, settings));
        let performance = match Performance::of(exercise, completed, lift) {
            Ok(performance) => performance,
            Err((set, key, expected)) => {
                let path = format!("exercises[{index}].sets[{set}].{key}");
                evaluation.errors.push((index, error(path, expected)));
                continue;
            }
        };
        let Some((performance, progress)) = performance.zip(exercise.progress()) else {
            continue;
        };
        let copied = exercise.copied_progress();
        let change = match copied.map_or(Supplied::SameKind, |copied| copied.here) {
            Supplied::SameKind => change(progress, &performance),
            Supplied::Nothing => continue,
            Supplied::AnotherKind => Err(EvaluateExpected::CopiedProgressionOfOneKind),
        };
        match change {
            Ok(change) => evaluation.outcomes.push(Outcome {
                index,
                exercise,
                change,
            }),
            Err(expected) => {
                let path = format!("exercises[{index}]");
                evaluation.errors.push((index, error(path, expected)));
            }
        }
    }
    Ok(evaluation)
}

pub(crate) fn error(path: String, expected: EvaluateExpected) -> EvaluateError {
    EvaluateError { path, expected }
}

fn nth<T>(items: &[T], number: u32) -> Option<&T> {
    items.get(widen(number).wrapping_sub(1))
}

type SetError = (usize, &'static str, EvaluateExpected);

struct Performance<'a> {
    sets: Vec<(ResolvedSet<'a>, Option<&'a CompletedSet>)>,
    /// Whether the `dp` that runs is written on a line with a rep range.
    is_over_range: bool,
    lift: Option<Lift>,
}

impl<'a> Performance<'a> {
    fn of(
        exercise: &'a ResolvedExercise<'_>,
        completed: &'a CompletedExercise,
        lift: Option<Lift>,
    ) -> Result<Option<Self>, SetError> {
        let completed_sets = completed.sets().iter().enumerate();
        let mut warmup_sets = completed_sets
            .clone()
            .filter(|(_, set)| set.variation().is_none());
        if *exercise.warmup() != Warmup::Default {
            let mut count = None;
            let mut count = || *count.get_or_insert_with(|| exercise.warmup().sets().count());
            if let Some((index, _)) = warmup_sets.find(|(_, set)| widen(set.set()) > count()) {
                return Err((index, "set", EvaluateExpected::WarmupSet));
            }
        }
        let mut working_sets = completed_sets
            .filter_map(|(index, set)| Some((index, set.variation()?, set)))
            .peekable();
        let Some(&(first, performed, _)) = working_sets.peek() else {
            return Ok(None);
        };
        let variations = exercise.set_variations();
        let Some(prescribed) = nth(&variations, performed) else {
            return Err((first, "variation", EvaluateExpected::SetVariation));
        };
        let mut sets: Vec<_> = prescribed.sets().map(|set| (set, None)).collect();
        for (index, variation, set) in working_sets {
            if variation != performed {
                return Err((index, "variation", EvaluateExpected::OneSetVariation));
            }
            let Some((_, done)) = sets.get_mut(widen(set.set()).wrapping_sub(1)) else {
                return Err((index, "set", EvaluateExpected::SetInVariation));
            };
            *done = Some(set);
        }
        Ok(Some(Self {
            sets,
            is_over_range: exercise.progresses_over_range(),
            lift,
        }))
    }

    fn all_done(&self, enough: impl Fn(&ResolvedSet<'_>, &CompletedSet) -> bool) -> bool {
        let mut sets = self.sets.iter();
        sets.all(|(set, done)| done.is_some_and(|done| enough(set, done)))
    }

    fn lp_succeeded(&self) -> bool {
        self.all_done(|set, done| {
            let needed = set.max_reps().unwrap_or(set.min_reps());
            done.reps() >= needed && rpe_reached(set, done)
        })
    }

    fn lp_failed(&self) -> bool {
        !self.all_done(|set, done| done.reps() >= set.min_reps() && rpe_reached(set, done))
    }

    fn entered_weights(&self) -> Vec<Option<(Decimal, LoadUnit)>> {
        let entered = self.sets.iter().map(|(set, done)| {
            let weight = done.filter(|_| !self.has_written_weight(set))?.weight()?;
            let is_zero = Amount::of(weight.amount()).is_some_and(Amount::is_zero);
            (!is_zero).then(|| (weight.amount().clone(), load_unit(weight.unit())))
        });
        entered.collect()
    }

    /// Whether a set counts as having a written weight. With settings, a weight
    /// that rounds to a loadable weight of 0 doesn't.
    fn has_written_weight(&self, set: &ResolvedSet<'_>) -> bool {
        let Some(written) = set.load() else {
            return false;
        };
        let written = Quantity::of(written.amount(), written.unit());
        let loaded = self
            .lift
            .and_then(|lift| Some(lift.loadable(lift.weight(written)?)));
        loaded.is_none_or(|loaded| !loaded.is_zero())
    }

    fn total_reps(&self) -> u64 {
        let done = self.sets.iter().filter_map(|(_, done)| *done);
        done.map(|done| u64::from(done.reps())).sum()
    }
}

fn rpe_reached(set: &ResolvedSet<'_>, done: &CompletedSet) -> bool {
    done.rpe().is_none_or(|rpe| {
        let written = set.rpe().and_then(Rpe::value);
        written.is_some_and(|written| rpe.to_f64() <= written.to_f64())
    })
}

fn change(progress: &Progress, performance: &Performance<'_>) -> Result<Change, EvaluateExpected> {
    let change = match progress {
        Progress::Linear(linear) => after_linear(linear, performance),
        Progress::Double(double) => after_double(double, performance),
        Progress::Sum(sum) => after_sum(sum, performance),
        Progress::None | Progress::Custom(_) => return Ok(Change::default()),
    };
    Ok(Change {
        entered: performance.entered_weights(),
        ..change?
    })
}

fn after_linear(
    linear: &LinearProgression,
    performance: &Performance<'_>,
) -> Result<Change, EvaluateExpected> {
    let current = linear.current_attempt().unwrap_or(0);
    let failed = linear.current_failed_attempt().unwrap_or(0);
    let mut change = Change::default();
    if performance.lp_succeeded() {
        let needed = linear.attempts_needed().unwrap_or(1);
        match current.checked_add(1).filter(|counted| *counted < needed) {
            Some(current) => change.counters = Some(Counters { current, failed }),
            None => {
                change.weights = Some(raise(linear.increase(), performance)?);
                change.counters = Some(Counters::RESET);
            }
        }
        return Ok(change);
    }
    let Some(decrease) = linear.decrease().filter(|_| performance.lp_failed()) else {
        return Ok(change);
    };
    let amount = Amount::of(decrease.value()).ok_or(EvaluateExpected::WeightInRange)?;
    let needed = linear.failed_attempts_needed();
    if !amount.is_positive() || needed.is_some_and(|needed| needed <= 0) {
        return Ok(change);
    }
    let needed = needed.unwrap_or(1);
    match failed.checked_add(1).filter(|counted| *counted < needed) {
        Some(failed) => change.counters = Some(Counters { current, failed }),
        None => {
            change.weights = Some(match performance.lift {
                Some(lift) => Weights::Settled {
                    lift,
                    rule: WeightRule::Lower(quantity(decrease)),
                },
                None => {
                    let (amount, unit) = weight_increment(decrease, amount)?;
                    let rule = WeightRule::Lower(amount);
                    Weights::Exact { unit, rule }
                }
            });
            change.counters = Some(Counters::RESET);
        }
    }
    Ok(change)
}

fn after_double(
    double: &DoubleProgression,
    performance: &Performance<'_>,
) -> Result<Change, EvaluateExpected> {
    let mut change = Change::default();
    let succeeded = performance.lp_succeeded();
    let max = double.max_reps().max(0).unsigned_abs();
    let (bound, raises) = if performance.is_over_range {
        (Bound::Lower, succeeded)
    } else if succeeded {
        let raises = performance.all_done(|_, done| done.reps() >= max);
        (Bound::Upper, raises)
    } else {
        return Ok(change);
    };
    let reps = if raises {
        change.weights = Some(raise(double.increase(), performance)?);
        RepsChange::Reset(double.min_reps().max(0).unsigned_abs())
    } else {
        let reps = performance.sets.iter().map(|(set, done)| {
            let most = match bound {
                Bound::Lower => set.max_reps().unwrap_or(set.min_reps()),
                Bound::Upper => max,
            };
            let reps = done.map_or(0, CompletedSet::reps);
            reps.saturating_add(1).min(most)
        });
        RepsChange::PerSet(reps.collect())
    };
    change.reps = Some(Reps {
        bound,
        change: reps,
    });
    Ok(change)
}

fn after_sum(
    sum: &SumProgression,
    performance: &Performance<'_>,
) -> Result<Change, EvaluateExpected> {
    let mut change = Change::default();
    if i128::from(performance.total_reps()) < i128::from(sum.reps_threshold()) {
        return Ok(change);
    }
    if let Some(lift) = performance.lift {
        change.weights = Some(settled_sum(lift, sum.increase(), performance)?);
        return Ok(change);
    }
    let (increase, unit) = increment(sum.increase())?;
    let mut values = Vec::with_capacity(performance.sets.len());
    for (set, done) in &performance.sets {
        let used = match done {
            Some(done) => used_weight(written_weight(set, unit)?, done, unit)?,
            None => Amount::ZERO,
        };
        values.push(sum_of(used, increase)?);
    }
    change.weights = Some(Weights::Exact {
        unit,
        rule: WeightRule::Value(values),
    });
    Ok(change)
}

fn settled_sum(
    lift: Lift,
    increase: &Increment,
    performance: &Performance<'_>,
) -> Result<Weights, EvaluateExpected> {
    let increase = quantity(increase);
    let mut values = Vec::with_capacity(performance.sets.len());
    for (set, done) in &performance.sets {
        values.push(match done {
            Some(done) => {
                let used = match done.weight() {
                    Some(used) => Quantity::of(used.amount(), load_unit(used.unit())),
                    None => loaded(&lift, set)?,
                };
                used.plus(settled(&lift, increase)?)
            }
            None => increase,
        });
    }
    let rule = WeightRule::Value(values);
    Ok(Weights::Settled { lift, rule })
}

fn raise(increase: &Increment, performance: &Performance<'_>) -> Result<Weights, EvaluateExpected> {
    if let Some(lift) = performance.lift {
        return settled_raise(lift, increase, performance);
    }
    let (increase, unit) = increment(increase)?;
    let mut differences = Vec::with_capacity(performance.sets.len());
    for (set, done) in &performance.sets {
        let done = done.expect("a raise needs every set done");
        let written = written_weight(set, unit)?;
        let used = used_weight(written, done, unit)?;
        let new = sum_of(used, increase)?;
        // An entered weight is written into a set with none before the raise.
        let written = set.load().map_or(used, |_| written);
        let difference = new.minus(written);
        differences.push(difference.ok_or(EvaluateExpected::WeightInRange)?);
    }
    Ok(Weights::Exact {
        unit,
        rule: WeightRule::Difference(differences),
    })
}

fn settled_raise(
    lift: Lift,
    increase: &Increment,
    performance: &Performance<'_>,
) -> Result<Weights, EvaluateExpected> {
    let increase = settled(&lift, quantity(increase))?;
    let mut differences = Vec::with_capacity(performance.sets.len());
    for ((set, done), entered) in performance.sets.iter().zip(performance.entered_weights()) {
        // An entered weight is written into its set before the raise.
        let (used, from) = if let Some((amount, unit)) = entered {
            let weight = Quantity::of(&amount, unit);
            (weight, weight)
        } else {
            let loaded = loaded(&lift, set)?;
            let used = done.and_then(CompletedSet::weight);
            let used = used.map(|used| Quantity::of(used.amount(), load_unit(used.unit())));
            (used.unwrap_or(loaded), loaded)
        };
        differences.push(used.minus(from).plus(increase));
    }
    let rule = WeightRule::Difference(differences);
    Ok(Weights::Settled { lift, rule })
}

fn quantity(increment: &Increment) -> Quantity {
    Quantity::of(increment.value(), increment.unit())
}

/// `amount` as a weight, which takes a one-rep max when it's a percentage.
pub(crate) fn settled(lift: &Lift, amount: Quantity) -> Result<Quantity, EvaluateExpected> {
    lift.weight(amount).ok_or(EvaluateExpected::OneRepMax)
}

/// The loadable weight of a set, derived from its written load.
fn loaded(lift: &Lift, set: &ResolvedSet<'_>) -> Result<Quantity, EvaluateExpected> {
    let Some(written) = set.load() else {
        return Ok(lift.nothing());
    };
    let written = settled(lift, Quantity::of(written.amount(), written.unit()))?;
    Ok(lift.loadable(written))
}

fn sum_of(left: Amount, right: Amount) -> Result<Amount, EvaluateExpected> {
    left.plus(right).ok_or(EvaluateExpected::WeightInRange)
}

fn increment(increase: &Increment) -> Result<(Amount, LoadUnit), EvaluateExpected> {
    let amount = Amount::of(increase.value()).ok_or(EvaluateExpected::WeightInRange)?;
    weight_increment(increase, amount)
}

fn weight_increment(
    increment: &Increment,
    amount: Amount,
) -> Result<(Amount, LoadUnit), EvaluateExpected> {
    match increment.unit() {
        LoadUnit::Percent => Err(EvaluateExpected::IncreaseInWeight),
        LoadUnit::Kilograms if !amount.is_whole_halves() => Err(EvaluateExpected::IncreaseInHalves),
        unit => Ok((amount, unit)),
    }
}

fn written_weight(set: &ResolvedSet<'_>, unit: LoadUnit) -> Result<Amount, EvaluateExpected> {
    match set.load() {
        None => Ok(Amount::ZERO),
        Some(load) if load.unit() == LoadUnit::Percent => {
            Err(EvaluateExpected::WeightNotPercentage)
        }
        Some(load) if load.unit() != unit => Err(EvaluateExpected::IncreaseInUnit),
        Some(load) => Amount::of(load.amount()).ok_or(EvaluateExpected::WeightInRange),
    }
}

fn used_weight(
    written: Amount,
    done: &CompletedSet,
    unit: LoadUnit,
) -> Result<Amount, EvaluateExpected> {
    let Some(weight) = done.weight() else {
        return Ok(written);
    };
    if load_unit(weight.unit()) != unit {
        return Err(EvaluateExpected::WeightUsedInUnit);
    }
    Amount::of(weight.amount()).ok_or(EvaluateExpected::WeightInRange)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::Program;
    use crate::workout::tests::workout;
    use crate::{ExerciseList, parse, resolve};

    fn shown(outcome: &Outcome<'_, '_>) -> String {
        let identity = outcome.exercise.identity();
        let mut parts = vec![identity.names().join(" | ")];
        for (entered, set) in outcome.change.entered.iter().zip(1..) {
            if let Some((amount, unit)) = entered {
                parts.push(format!("enter {} {unit} for {set}", amount.as_str()));
            }
        }
        let amounts = |amounts: &[Amount]| {
            let amounts: Vec<_> = amounts.iter().map(Amount::to_string).collect();
            amounts.join(" ")
        };
        // These tests give no settings, so no weight is `Settled`.
        if let Some(Weights::Exact { unit, rule }) = &outcome.change.weights {
            parts.push(match rule {
                WeightRule::Difference(by) => format!("add {} {unit}", amounts(by)),
                WeightRule::Value(to) => format!("set {} {unit}", amounts(to)),
                WeightRule::Lower(by) => format!("lower {by} {unit}"),
            });
        }
        if let Some(Reps { bound, change }) = &outcome.change.reps {
            let bound = match bound {
                Bound::Lower => "lower ",
                Bound::Upper => "",
            };
            parts.push(match change {
                RepsChange::PerSet(reps) => format!("{bound}reps {reps:?}"),
                RepsChange::Reset(reps) => format!("{bound}reset {reps}"),
            });
        }
        if let Some(counters) = outcome.change.counters {
            parts.push(format!("counters {} {}", counters.current, counters.failed));
        }
        parts.join("; ")
    }

    fn evaluated(source: &str, completed: &str) -> (Vec<String>, Vec<String>) {
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &ExerciseList::default());
        let completed = workout(completed);
        let evaluation = match evaluate(&resolved, &completed, None) {
            Ok(evaluation) => evaluation,
            Err(error) => return (Vec::new(), vec![error.to_string()]),
        };
        let outcomes = evaluation.outcomes.iter().map(shown).collect();
        let errors = evaluation.errors.iter().map(|(_, error)| error.to_string());
        (outcomes, errors.collect())
    }

    fn outcomes(source: &str, completed: &str) -> Vec<String> {
        let (outcomes, errors) = evaluated(source, completed);
        assert_eq!(errors, [] as [&str; 0], "{completed}");
        outcomes
    }

    fn errors(source: &str, completed: &str) -> Vec<String> {
        evaluated(source, completed).1
    }

    pub(crate) fn set(variation: &str, set: u32, reps: u32, weight: &str, rpe: &str) -> String {
        let weight = match weight.find(|c: char| c.is_ascii_alphabetic()) {
            Some(at) => format!(
                r#"{{"amount":"{}","unit":"{}"}}"#,
                &weight[..at],
                &weight[at..]
            ),
            None => "null".to_owned(),
        };
        let rpe = if rpe.is_empty() {
            "null".to_owned()
        } else {
            format!(r#""{rpe}""#)
        };
        format!(
            r#"{{"variation":{variation},"set":{set},"reps":{reps},"weight":{weight},"rpe":{rpe}}}"#
        )
    }

    pub(crate) fn sets(variation: &str, reps: &[u32]) -> String {
        let sets = reps.iter().zip(1..);
        let sets = sets.map(|(count, number)| set(variation, number, *count, "", ""));
        sets.collect::<Vec<_>>().join(",")
    }

    pub(crate) fn did(name: &str, sets: &str) -> String {
        format!(
            r#"{{"exercise":{{"label":null,"names":["{name}"],"equipment":[null]}},"sets":[{sets}]}}"#
        )
    }

    pub(crate) fn session(week: u32, day: u32, exercises: &[String]) -> String {
        let exercises = exercises.join(",");
        format!(r#"{{"week":{week},"day":{day},"exercises":[{exercises}]}}"#)
    }

    pub(crate) fn keg_lift(reps: &[u32]) -> String {
        session(1, 1, &[did("keg lift", &sets("1", reps))])
    }

    fn program(sets: &str, progress: &str) -> String {
        format!("# Base\n## Heavy\nKeg Lift / {sets} / progress: {progress}\n")
    }

    const NOTHING: [&str; 0] = [];

    #[test]
    fn lp_raises_each_set_to_the_weight_used_plus_the_increase() {
        let source = program("3x5 100lb", "lp(5lb)");
        assert_eq!(
            outcomes(&source, &keg_lift(&[5, 5, 5])),
            ["keg lift; add 5 5 5 lb; counters 0 0"]
        );
        let heavier = [
            set("1", 1, 5, "110lb", ""),
            set("1", 2, 5, "", ""),
            set("1", 3, 5, "92.5lb", ""),
        ];
        let completed = session(1, 1, &[did("keg lift", &heavier.join(","))]);
        assert_eq!(
            outcomes(&source, &completed),
            ["keg lift; add 15 5 -2.5 lb; counters 0 0"]
        );
        let unweighted = program("3x5", "lp(5lb)");
        assert_eq!(
            outcomes(&unweighted, &completed),
            ["keg lift; enter 110 lb for 1; enter 92.5 lb for 3; add 5 5 5 lb; counters 0 0"]
        );
    }

    #[test]
    fn lp_succeeds_when_every_set_reaches_the_upper_bound_or_the_reps_before_a_plus() {
        let source = program("1x5, 1x3-6, 1x2+ 100lb", "lp(5lb)");
        let raised = ["keg lift; add 5 5 5 lb; counters 0 0"];
        assert_eq!(outcomes(&source, &keg_lift(&[5, 6, 2])), raised);
        assert_eq!(outcomes(&source, &keg_lift(&[9, 9, 20])), raised);
        for failed in [[4, 6, 2], [5, 5, 2], [5, 6, 1]] {
            assert_eq!(outcomes(&source, &keg_lift(&failed)), ["keg lift"]);
        }
        assert_eq!(
            outcomes(&source, &keg_lift(&[5, 6])),
            ["keg lift"],
            "a set left out fails"
        );
    }

    #[test]
    fn a_recorded_rpe_succeeds_only_at_or_below_a_written_rpe_with_a_number() {
        let completed = |rpe: &str| {
            let done = [set("1", 1, 5, "", rpe), set("1", 2, 5, "", "")];
            session(1, 1, &[did("keg lift", &done.join(","))])
        };
        let raised = ["keg lift; add 5 5 lb; counters 0 0"];
        let failed = ["keg lift"];
        let rated = program("2x5 100lb @8", "lp(5lb)");
        assert_eq!(outcomes(&rated, &completed("")), raised);
        assert_eq!(outcomes(&rated, &completed("8")), raised);
        assert_eq!(outcomes(&rated, &completed("7.5")), raised);
        assert_eq!(outcomes(&rated, &completed("8.5")), failed);
        let above_by_less_than_a_float_holds = format!("8.{}1", "0".repeat(21));
        let completed_just_above = completed(&above_by_less_than_a_float_holds);
        assert_eq!(outcomes(&rated, &completed_just_above), raised);
        for unrated in ["2x5 100lb", "2x5 100lb @+"] {
            let unrated = program(unrated, "lp(5lb)");
            assert_eq!(outcomes(&unrated, &completed("")), raised);
            assert_eq!(outcomes(&unrated, &completed("6")), failed);
        }
    }

    #[test]
    fn lp_counts_successes_until_the_attempts_needed() {
        let done = keg_lift(&[5, 5, 5]);
        let counted = |progress: &str| outcomes(&program("3x5 100lb", progress), &done);
        assert_eq!(counted("lp(5lb, 3)"), ["keg lift; counters 1 0"]);
        assert_eq!(counted("lp(5lb, 3, 1)"), ["keg lift; counters 2 0"]);
        let raised = ["keg lift; add 5 5 5 lb; counters 0 0"];
        for progress in [
            "lp(5lb, 3, 2)",
            "lp(5lb, 3, 7)",
            "lp(5lb, 1)",
            "lp(5lb, 0)",
            "lp(5lb, -2)",
            "lp(5lb, 2147483647, 2147483647)",
        ] {
            assert_eq!(counted(progress), raised, "{progress}");
        }
        assert_eq!(
            counted("lp(5lb, 3, 1, 10lb, 2, 1)"),
            ["keg lift; counters 2 1"],
            "a success leaves the failed counter"
        );
        assert_eq!(
            counted("lp(5lb, 3, 2, 10lb, 2, 1)"),
            raised,
            "a raise returns both counters to 0"
        );
    }

    #[test]
    fn lp_counts_failures_until_the_failed_attempts_needed_when_a_decrease_is_written() {
        let failed = keg_lift(&[5, 5, 4]);
        let counted = |progress: &str| outcomes(&program("3x5 100lb", progress), &failed);
        for nothing in [
            "lp(5lb)",
            "lp(5lb, 3, 2)",
            "lp(5lb, 1, 0, 0lb)",
            "lp(5lb, 1, 0, -10lb)",
            "lp(5lb, 1, 0, 10lb, 0)",
            "lp(5lb, 1, 0, 10lb, 0, 1)",
            "lp(5lb, 1, 0, 10lb, -1)",
            "lp(5lb, 1, 0, 10lb, -1, 3)",
        ] {
            assert_eq!(counted(nothing), ["keg lift"], "{nothing}");
        }
        let lowered = ["keg lift; lower 10 lb; counters 0 0"];
        assert_eq!(counted("lp(5lb, 1, 0, 10lb)"), lowered);
        assert_eq!(counted("lp(5lb, 3, 2, 10lb, 2, 1)"), lowered);
        assert_eq!(
            counted("lp(5lb, 3, 2, 10lb, 3, 1)"),
            ["keg lift; counters 2 2"]
        );
    }

    #[test]
    fn an_increase_of_0_gives_each_set_the_weight_used() {
        let heavier = [
            set("1", 1, 5, "110lb", ""),
            set("1", 2, 5, "", ""),
            set("1", 3, 5, "92.5lb", ""),
        ];
        let heavier = session(1, 1, &[did("keg lift", &heavier.join(","))]);
        let as_written = keg_lift(&[5, 5, 5]);
        for progress in ["lp(0lb)", "lp(0lb, 3, 2)"] {
            let source = program("3x5 100lb", progress);
            assert_eq!(
                outcomes(&source, &as_written),
                ["keg lift; add 0 0 0 lb; counters 0 0"],
                "{progress}"
            );
            assert_eq!(
                outcomes(&source, &heavier),
                ["keg lift; add 10 0 -7.5 lb; counters 0 0"],
                "{progress}"
            );
        }
        let counted = program("3x5 100lb", "lp(0lb, 3)");
        assert_eq!(outcomes(&counted, &heavier), ["keg lift; counters 1 0"]);
        let double = program("3x5 100lb", "dp(0lb, 3, 5)");
        assert_eq!(
            outcomes(&double, &heavier),
            ["keg lift; add 10 0 -7.5 lb; reset 3"]
        );
        let sum = program("3x5 100lb", "sum(15, 0lb)");
        assert_eq!(
            outcomes(&sum, &as_written),
            ["keg lift; set 100 100 100 lb"]
        );
        assert_eq!(outcomes(&sum, &heavier), ["keg lift; set 110 100 92.5 lb"]);
    }

    #[test]
    fn dp_adds_a_rep_to_each_set_up_to_the_maximum() {
        let source = program("3x8 60kg", "dp(2.5kg, 8, 10)");
        assert_eq!(
            outcomes(&source, &keg_lift(&[8, 8, 8])),
            ["keg lift; reps [9, 9, 9]"]
        );
        assert_eq!(
            outcomes(&source, &keg_lift(&[9, 9, 8])),
            ["keg lift; reps [10, 10, 9]"]
        );
        assert_eq!(
            outcomes(&source, &keg_lift(&[12, 9, 8])),
            ["keg lift; reps [10, 10, 9]"]
        );
        assert_eq!(outcomes(&source, &keg_lift(&[8, 8, 7])), ["keg lift"]);
        assert_eq!(outcomes(&source, &keg_lift(&[8, 8])), ["keg lift"]);
        let range = program("3x8-10 60kg", "dp(2.5kg, 8, 10)");
        assert_eq!(
            outcomes(&range, &keg_lift(&[8, 8, 8])),
            ["keg lift; lower reps [9, 9, 9]"]
        );
    }

    #[test]
    fn lp_neither_succeeds_nor_fails_between_the_bounds_of_a_range() {
        let source = program("2x5, 1x3-6 100lb", "lp(5lb, 1, 0, 10lb)");
        for nothing in [[5, 5, 3], [5, 5, 5]] {
            assert_eq!(outcomes(&source, &keg_lift(&nothing)), ["keg lift"]);
        }
        let lowered = ["keg lift; lower 10 lb; counters 0 0"];
        assert_eq!(outcomes(&source, &keg_lift(&[5, 5, 2])), lowered);
        assert_eq!(outcomes(&source, &keg_lift(&[4, 5, 6])), lowered);
        assert_eq!(outcomes(&source, &keg_lift(&[5, 5])), lowered);
        let rated = [
            set("1", 1, 5, "", ""),
            set("1", 2, 5, "", ""),
            set("1", 3, 4, "", "9"),
        ];
        let rated = session(1, 1, &[did("keg lift", &rated.join(","))]);
        assert_eq!(outcomes(&source, &rated), lowered);
    }

    #[test]
    fn dp_with_a_range_always_acts_within_each_sets_own_bounds() {
        let source = program("1x5, 1x3-6, 1x4-9 100lb", "dp(5lb, 2, 4)");
        for (done, expected) in [
            (&[5, 6, 9][..], "keg lift; add 5 5 5 lb; lower reset 2"),
            (&[7, 8, 11], "keg lift; add 5 5 5 lb; lower reset 2"),
            (&[5, 6, 8], "keg lift; lower reps [5, 6, 9]"),
            (&[1, 0, 3], "keg lift; lower reps [2, 1, 4]"),
            (&[4], "keg lift; lower reps [5, 1, 1]"),
        ] {
            assert_eq!(outcomes(&source, &keg_lift(done)), [expected], "{done:?}");
        }
        let hard = set("1", 1, 6, "", "9");
        let hard = session(1, 1, &[did("keg lift", &hard)]);
        let rated = program("1x3-6 100lb @8", "dp(5lb, 2, 4)");
        assert_eq!(outcomes(&rated, &hard), ["keg lift; lower reps [6]"]);
    }

    #[test]
    fn the_line_that_writes_dp_decides_whether_it_works_over_ranges() {
        let dp = "progress: dp(5lb, 2, 8)";
        let done = session(1, 2, &[did("keg lift", &sets("1", &[4, 3]))]);
        let nothing = "keg lift";
        let lower = "keg lift; lower reps [4, 4]";
        for (first, second, expected) in [
            (
                format!("Keg Lift / 2x3-6 / {dp}"),
                "Keg Lift / 2x4".to_owned(),
                lower,
            ),
            (
                format!("Keg Lift / 2x5 / {dp}"),
                "Keg Lift / 2x3-6".to_owned(),
                nothing,
            ),
            (
                format!("Keg Lift / 2x5 / 2x3-6 / {dp}"),
                "Keg Lift / 2x4".to_owned(),
                lower,
            ),
            (
                "Log Lift / 2x3-6 / progress: dp(5lb, 2, 8)".to_owned(),
                "Keg Lift / ...Log Lift[1:1] / 2x4".to_owned(),
                lower,
            ),
        ] {
            let source = format!("# Base\n## Heavy\n{first}\n## Light\n{second}\n");
            let outcomes = outcomes(&source, &done);
            assert_eq!(outcomes, [expected], "{source}");
        }
    }

    #[test]
    fn a_weight_entered_for_a_set_without_one_is_kept_while_a_progression_runs() {
        let done = [
            set("1", 1, 5, "110lb", ""),
            set("1", 2, 0, "50kg", ""),
            set("1", 3, 5, "0lb", ""),
            set("1", 4, 5, "", ""),
            set("1", 5, 5, "90lb", ""),
        ];
        let done = session(1, 1, &[did("keg lift", &done.join(","))]);
        let sets = "4x5, 1x5 70%";
        for (progress, expected) in [
            ("lp(5lb)", "keg lift; enter 110 lb for 1; enter 50 kg for 2"),
            (
                "dp(5lb, 3, 6)",
                "keg lift; enter 110 lb for 1; enter 50 kg for 2",
            ),
            (
                "sum(90, 5lb)",
                "keg lift; enter 110 lb for 1; enter 50 kg for 2",
            ),
        ] {
            let source = program(sets, progress);
            assert_eq!(outcomes(&source, &done), [expected], "{progress}");
        }
        assert_eq!(outcomes(&program(sets, "none"), &done), NOTHING);
    }

    #[test]
    fn dp_raises_the_weight_and_returns_to_the_minimum_once_every_set_reaches_the_maximum() {
        let source = program("3x10 60kg", "dp(2.5kg, 8, 10)");
        assert_eq!(
            outcomes(&source, &keg_lift(&[10, 11, 10])),
            ["keg lift; add 2.5 2.5 2.5 kg; reset 8"]
        );
        let inverted = program("3x8 60kg", "dp(2.5kg, 10, 8)");
        assert_eq!(
            outcomes(&inverted, &keg_lift(&[8, 8, 8])),
            ["keg lift; add 2.5 2.5 2.5 kg; reset 10"]
        );
        for below_one in ["dp(2.5kg, -1, 8)", "dp(2.5kg, 0, 8)"] {
            assert_eq!(
                outcomes(&program("3x8 60kg", below_one), &keg_lift(&[8, 8, 8])),
                ["keg lift; add 2.5 2.5 2.5 kg; reset 0"],
                "{below_one}"
            );
        }
    }

    #[test]
    fn dp_compares_a_recorded_rpe_as_lp_does_and_sum_doesnt() {
        let completed = |reps: u32, rpe: &str| {
            let done = [set("1", 1, reps, "", rpe), set("1", 2, reps, "", "")];
            session(1, 1, &[did("keg lift", &done.join(","))])
        };
        let nothing = ["keg lift"];
        let rated = program("2x8 60kg @8", "dp(2.5kg, 8, 10)");
        let added = ["keg lift; reps [9, 9]"];
        assert_eq!(outcomes(&rated, &completed(8, "")), added);
        assert_eq!(outcomes(&rated, &completed(8, "8")), added);
        assert_eq!(outcomes(&rated, &completed(8, "9")), nothing);
        assert_eq!(outcomes(&rated, &completed(10, "9")), nothing);
        assert_eq!(
            outcomes(&rated, &completed(10, "7")),
            ["keg lift; add 2.5 2.5 kg; reset 8"]
        );
        let unrated = program("2x8 60kg", "dp(2.5kg, 8, 10)");
        assert_eq!(outcomes(&unrated, &completed(8, "9")), nothing);
        for sets in ["2x8 60kg @8", "2x8 60kg"] {
            let sum = program(sets, "sum(16, 2.5kg)");
            assert_eq!(
                outcomes(&sum, &completed(8, "9")),
                ["keg lift; set 62.5 62.5 kg"],
                "{sets}"
            );
        }
    }

    #[test]
    fn sum_sets_each_set_to_the_weight_used_plus_the_increase_once_the_reps_reach_the_threshold() {
        let source = program("3x5 100lb", "sum(15, 5lb)");
        assert_eq!(
            outcomes(&source, &keg_lift(&[5, 5, 5])),
            ["keg lift; set 105 105 105 lb"]
        );
        let left_out = [set("1", 1, 9, "110lb", ""), set("1", 2, 6, "", "")];
        let completed = session(1, 1, &[did("keg lift", &left_out.join(","))]);
        assert_eq!(
            outcomes(&source, &completed),
            ["keg lift; set 115 105 5 lb"]
        );
        assert_eq!(outcomes(&source, &keg_lift(&[5, 5, 4])), ["keg lift"]);
        let negative = program("3x5 100lb", "sum(-1, 5lb)");
        assert_eq!(
            outcomes(&negative, &keg_lift(&[0])),
            ["keg lift; set 105 5 5 lb"]
        );
    }

    #[test]
    fn a_copied_progression_runs_only_on_a_line_whose_reuse_supplies_one() {
        let two_days = |first: &str, second: &str| {
            format!(
                "# Base\n## Heavy\nKeg Lift / 3x5 100lb{first}\nLog Lift / ...Keg Lift\n\
                 ## Light\nSled Drag / 3x5 100lb{second}\nLog Lift / ...Sled Drag\n\
                 ## Easy\nLog Lift / 3x5 80lb\n"
            )
        };
        let on_day = |day: u32| session(1, day, &[did("log lift", &sets("1", &[5, 5, 5]))]);
        let counted = ["log lift; counters 1 0"];
        let one_supplies = two_days("", " / progress: lp(5lb, 2)");
        assert_eq!(outcomes(&one_supplies, &on_day(1)), NOTHING);
        assert_eq!(outcomes(&one_supplies, &on_day(2)), counted);
        assert_eq!(outcomes(&one_supplies, &on_day(3)), NOTHING);
        let both_supply = two_days(" / progress: lp(10lb, 2)", " / progress: lp(5lb)");
        assert_eq!(outcomes(&both_supply, &on_day(1)), counted);
        assert_eq!(outcomes(&both_supply, &on_day(2)), counted);
        assert_eq!(outcomes(&both_supply, &on_day(3)), NOTHING);
        let two_kinds = two_days(" / progress: dp(5lb, 5, 8)", " / progress: lp(5lb)");
        assert_eq!(
            outcomes(&two_kinds, &on_day(1)),
            ["log lift; reps [6, 6, 6]"],
            "{two_kinds}"
        );
        assert_eq!(
            errors(&two_kinds, &on_day(2)),
            [
                "exercises[0]: expected a line that copies the same kind of progression as its exercise does"
            ]
        );
        let written = "# Base\n## Heavy\nKeg Lift / 3x5 100lb\nLog Lift / ...Keg Lift\n\
                       ## Light\nLog Lift / 3x5 80lb / progress: lp(5lb, 2)\n";
        assert_eq!(outcomes(written, &on_day(1)), counted);
    }

    #[test]
    fn a_change_that_depends_on_upstreams_settings_is_out_of_scope() {
        let error = |sets: &str, progress: &str, completed: &str| {
            errors(&program(sets, progress), completed)
        };
        let done = keg_lift(&[5, 5, 5]);
        let failed = keg_lift(&[0, 0, 0]);
        let scope = |expected: &str| [format!("exercises[0]: expected {expected}")];
        let percentage = scope("an increase or decrease in `lb` or `kg`");
        assert_eq!(error("3x5 100lb", "lp(5%)", &done), percentage);
        assert_eq!(
            error("3x5 100lb", "lp(5lb, 1, 0, 10%)", &failed),
            percentage
        );
        assert_eq!(
            error("3x10 100lb", "dp(5%, 8, 10)", &keg_lift(&[10; 3])),
            percentage
        );
        assert_eq!(error("3x5 100lb", "sum(15, 5%)", &done), percentage);
        let percentage_set = scope("a weight, not a percentage, on a set whose weight changes");
        assert_eq!(error("3x5 80%", "lp(5lb)", &done), percentage_set);
        assert_eq!(error("3x5 80%", "sum(15, 5lb)", &done), percentage_set);
        let unit = scope("an increase or decrease in the unit of the weights it changes");
        assert_eq!(error("3x5 60kg", "lp(5lb)", &done), unit);
        let used = [set("1", 1, 5, "50kg", "")];
        let used = session(1, 1, &[did("keg lift", &used.join(","))]);
        assert_eq!(
            error("1x5 100lb", "lp(5lb)", &used),
            scope("a weight used in the unit of the weight written")
        );
        assert_eq!(
            error("1x5", "sum(5, 5lb)", &used),
            scope("a weight used in the unit of the weight written")
        );
        let halves = scope("an increase or decrease in `kg` that is a whole number of halves");
        assert_eq!(error("3x5 60kg", "lp(0.3kg)", &done), halves);
        assert_eq!(error("3x5 60kg", "lp(1kg, 1, 0, 0.3kg)", &failed), halves);
        assert_eq!(
            outcomes(&program("3x5 61.3kg", "lp(1kg)"), &done),
            ["keg lift; add 1 1 1 kg; counters 0 0"]
        );
        assert_eq!(
            outcomes(&program("3x5 100lb", "lp(0.3lb)"), &done),
            ["keg lift; add 0.3 0.3 0.3 lb; counters 0 0"]
        );
        let not_applied = program("3x5 100lb", "lp(5%, 3)");
        assert_eq!(outcomes(&not_applied, &done), ["keg lift; counters 1 0"]);
    }

    #[test]
    fn a_weight_too_large_to_compute_is_out_of_scope() {
        let large = "9".repeat(40);
        let done = keg_lift(&[5]);
        let range = ["exercises[0]: expected weights small enough to compute"];
        let in_range = |sets: &str, progress: &str, completed: &str| {
            errors(&program(sets, progress), completed)
        };
        assert_eq!(in_range("1x5", &format!("lp({large}lb)"), &done), range);
        assert_eq!(in_range(&format!("1x5 {large}lb"), "lp(5lb)", &done), range);
        let (huge, top) = ("9".repeat(38), i128::MAX.to_string());
        assert_eq!(in_range(&format!("1x5 {top}lb"), "lp(5lb)", &done), range);
        assert_eq!(
            in_range(&format!("1x5 -{huge}lb"), "lp(5lb)", &keg_lift(&[5])),
            NOTHING
        );
        let used = [set("1", 1, 5, &format!("{large}lb"), "")];
        let used = session(1, 1, &[did("keg lift", &used.join(","))]);
        assert_eq!(in_range("1x5", "lp(5lb)", &used), range);
        let near = [set("1", 1, 5, &format!("{huge}lb"), "")];
        let near = session(1, 1, &[did("keg lift", &near.join(","))]);
        assert_eq!(in_range(&format!("1x5 -{huge}lb"), "lp(5lb)", &near), range);
        let at_top = [set("1", 1, 5, &format!("{top}lb"), "")];
        let at_top = session(1, 1, &[did("keg lift", &at_top.join(","))]);
        assert_eq!(in_range("1x5", "sum(5, 5lb)", &at_top), range);
        let failed = keg_lift(&[0]);
        let decrease = format!("lp(5lb, 1, 0, {large}lb)");
        assert_eq!(in_range("1x5", &decrease, &failed), range);
    }

    #[test]
    fn an_exercise_with_no_working_set_or_no_built_in_progression_changes_nothing() {
        let source = "# Base\n## Heavy\nKeg Lift / 3x5 100lb / warmup: 1x5 50% / progress: lp(5lb, 1, 0, 10lb)\n\
                      Log Lift / 3x5 80lb\nSled Drag / 1x5 / progress: custom() {~ ~}\n";
        let warmups = sets("null", &[5]);
        let completed = session(
            1,
            1,
            &[
                did("keg lift", &warmups),
                did("log lift", &sets("1", &[5, 5, 5])),
                did("sled drag", &sets("1", &[5])),
            ],
        );
        assert_eq!(outcomes(source, &completed), ["sled drag"]);
        assert_eq!(outcomes(source, &session(1, 1, &[])), NOTHING);
    }

    #[test]
    fn a_week_or_a_day_that_the_program_lacks_is_the_only_error() {
        let source = program("3x5 100lb", "lp(5lb)");
        let anything = [did("no lift", &sets("9", &[1]))];
        assert_eq!(
            errors(&source, &session(2, 1, &anything)),
            ["week: expected a week that the program has"]
        );
        assert_eq!(
            errors(&source, &session(1, 2, &anything)),
            ["day: expected a day that the week has"]
        );
    }

    #[test]
    fn an_address_the_program_lacks_is_an_error_and_the_other_exercises_are_evaluated() {
        let source = "# Base\n## Heavy\nKeg Lift / 2x5 100lb / 1x8 / warmup: 1x5 50% / progress: lp(5lb)\n\
                      Log Lift / 1x5 / progress: lp(5lb)\nYoke Walk / 1x5 / warmup: none\n";
        let log_lift = did("log lift", &sets("1", &[5]));
        let run = |keg_sets: &str| {
            let completed = session(1, 1, &[did("keg lift", keg_sets), log_lift.clone()]);
            let (outcomes, errors) = evaluated(source, &completed);
            assert_eq!(outcomes, ["log lift; add 5 lb; counters 0 0"]);
            errors
        };
        assert_eq!(
            run(&sets("3", &[5])),
            ["exercises[0].sets[0].variation: expected a set variation that the exercise has"]
        );
        assert_eq!(
            run(&sets("1", &[5, 5, 5])),
            ["exercises[0].sets[2].set: expected a set that the set variation has"]
        );
        let mixed = format!("{},{}", sets("1", &[5, 5]), sets("2", &[8]));
        assert_eq!(
            run(&mixed),
            [
                "exercises[0].sets[2].variation: expected the set variation of the exercise's other working sets"
            ]
        );
        assert_eq!(
            run(&sets("null", &[5, 5])),
            ["exercises[0].sets[1].set: expected a set that the exercise's warmup has"]
        );
        let elsewhere = session(1, 1, &[did("sled drag", &sets("1", &[5]))]);
        assert_eq!(
            errors(source, &elsewhere),
            ["exercises[0].exercise: expected an exercise that the day has"]
        );
        let none = session(1, 1, &[did("yoke walk", &sets("null", &[5]))]);
        assert_eq!(
            errors(source, &none),
            ["exercises[0].sets[0].set: expected a set that the exercise's warmup has"]
        );
    }

    #[test]
    fn every_expected_value_has_its_description() {
        use EvaluateExpected::*;
        let shown = [
            WeekInProgram,
            DayInWeek,
            ExerciseOnDay,
            SetVariation,
            SetInVariation,
            WarmupSet,
            OneSetVariation,
            ProgramWithoutErrors,
            IncreaseInWeight,
            WeightNotPercentage,
            IncreaseInUnit,
            WeightUsedInUnit,
            IncreaseInHalves,
            OneRepMax,
            WeightInRange,
            OneTextPerLine,
            WritableChange,
            CopiedProgressionOfOneKind,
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
                "a program with no errors",
                "an increase or decrease in `lb` or `kg`",
                "a weight, not a percentage, on a set whose weight changes",
                "an increase or decrease in the unit of the weights it changes",
                "a weight used in the unit of the weight written",
                "an increase or decrease in `kg` that is a whole number of halves",
                "a one-rep max for the exercise in the athlete's settings",
                "weights small enough to compute",
                "a repeated line that can be written out in each of its weeks",
                "a change that the text can say without changing another line's meaning",
                "a line that copies the same kind of progression as its exercise does",
            ]
        );
        let program = EvaluateError {
            path: String::new(),
            expected: ProgramWithoutErrors,
        };
        assert_eq!(program.to_string(), "expected a program with no errors");
    }
}
