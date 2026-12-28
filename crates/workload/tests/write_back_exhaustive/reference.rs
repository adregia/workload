//! An independent model of what a completed workout changes, written from
//! section 10 of `docs/spec.md` and sharing no code with `workload`'s own
//! evaluation or write-back. It works on resolved values only: amounts are
//! whole numbers of hundredths, and nothing here knows about program text.

use std::collections::{BTreeMap, HashMap};

use workload::model::{Entry, Program};
use workload::{
    Decimal, Header, Increment, LoadUnit, Modifier, Progress, PropertyValue, Resolved,
    ResolvedExercise, ResolvedSet, Rpe, SectionKind, SetVariation, Warmup,
};

/// An amount in hundredths, with its unit.
pub(crate) type Load = (i64, LoadUnit);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Set {
    pub(crate) min: u32,
    pub(crate) max: Option<u32>,
    pub(crate) load: Option<Load>,
    /// Whether the workout entered the weight, because the set had none.
    pub(crate) entered: bool,
    /// The written RPE in hundredths, when it has a number.
    pub(crate) rpe: Option<i64>,
    /// Everything that no built-in progression changes.
    pub(crate) kept: String,
}

/// A progression with its omitted arguments filled in by their defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Progression {
    Linear {
        increase: Load,
        needed: i64,
        current: i64,
        decrease: Option<Load>,
        failures_needed: i64,
        failed: i64,
    },
    Double {
        increase: Load,
        min: i64,
        max: i64,
    },
    Sum {
        threshold: i64,
        increase: Load,
    },
}

/// Whether performing an instance runs its exercise's progression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Runs {
    Yes,
    /// The progression is copied, and this line's reuse supplies none.
    No,
    /// The progression is copied, and this line's reuse supplies another kind.
    AnotherKind,
}

/// One exercise line as placed on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Instance {
    pub(crate) week: usize,
    pub(crate) day: usize,
    pub(crate) exercise: String,
    /// The header, warmup, description, and superset, which never change.
    pub(crate) kept: String,
    pub(crate) variations: Vec<(bool, Vec<Set>)>,
    pub(crate) progression: Option<Progression>,
    pub(crate) runs: Runs,
    /// Whether the line that writes the progression this line runs writes a
    /// rep range.
    pub(crate) over_range: bool,
    /// Whether the line reuses one that writes a section-wide weight.
    pub(crate) reuses_wide_weight: bool,
}

pub(crate) type State = Vec<Instance>;

/// One recorded set: its number, reps, weight in hundredths of the written
/// unit, and RPE in hundredths.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Done {
    pub(crate) set: usize,
    pub(crate) reps: u32,
    pub(crate) weight: Option<Load>,
    pub(crate) rpe: Option<i64>,
}

#[derive(Debug, Clone)]
pub(crate) struct Performance {
    pub(crate) exercise: String,
    pub(crate) variation: usize,
    pub(crate) sets: Vec<Done>,
}

/// An athlete's settings, which are the same for every exercise.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Athlete {
    pub(crate) unit: LoadUnit,
    /// The one-rep max, in `unit`.
    pub(crate) max: f64,
    /// The rounding increment, in `unit`.
    pub(crate) step: f64,
}

/// An amount that isn't rounded to hundredths yet, with its unit.
type Exact = (f64, LoadUnit);

fn exact((amount, unit): Load) -> Exact {
    (amount as f64 / 100.0, unit)
}

/// An amount in another unit, to the nearest half.
fn converted((amount, from): Exact, to: LoadUnit) -> f64 {
    let doubled = match (from, to) {
        (LoadUnit::Kilograms, LoadUnit::Pounds) => amount * 2.205 * 2.0,
        (LoadUnit::Pounds, LoadUnit::Kilograms) => amount / 2.205 * 2.0,
        _ => return amount,
    };
    (doubled + 0.5).floor() / 2.0
}

/// The nearest hundredth, read off the digits of the exact value.
fn to_hundredths((amount, unit): Exact) -> Load {
    let digits = format!("{:.60}", amount.abs());
    let (whole, fraction) = digits.split_once('.').expect("60 decimals are shown");
    let kept: i64 = format!("{whole}{}", &fraction[..2])
        .parse()
        .expect("the bound's amounts are small");
    let kept = kept + i64::from(fraction.as_bytes()[2] >= b'5');
    (if amount < 0.0 { -kept } else { kept }, unit)
}

impl Athlete {
    fn weight(&self, (amount, unit): Exact) -> Exact {
        match unit {
            LoadUnit::Percent => (self.max * (amount / 100.0), self.unit),
            _ => (amount, unit),
        }
    }

    fn loadable(&self, load: Load) -> Exact {
        let steps = converted(self.weight(exact(load)), self.unit) / self.step;
        ((steps + 0.5).floor() * self.step, self.unit)
    }

    /// The gain of each set in a raise: the difference between the weight used
    /// and the loadable weight, plus the increase, in the unit of the weight
    /// used.
    fn gains(&self, sets: &[(&Set, Option<&Done>)], increase: Load) -> Vec<Exact> {
        let increase = self.weight(exact(increase));
        let gains = sets.iter().map(|(set, done)| {
            let loadable = set
                .load
                .map_or((0.0, self.unit), |load| self.loadable(load));
            let used = done.and_then(|done| done.weight).map_or(loadable, exact);
            // A weight entered on a set with none is its written weight.
            let is_entered = set.entered && used.0 != 0.0;
            let from = if is_entered { used } else { loadable };
            let gain = used.0 - converted(from, used.1) + converted(increase, used.1);
            (gain, used.1)
        });
        gains.collect()
    }

    fn sums(&self, sets: &[(&Set, Option<&Done>)], increase: Load) -> Vec<Exact> {
        let sums = sets.iter().map(|(set, done)| {
            let Some(done) = done else {
                return exact(increase);
            };
            let loadable = set
                .load
                .map_or((0.0, self.unit), |load| self.loadable(load));
            let used = done.weight.map_or(loadable, exact);
            let increase = self.weight(exact(increase));
            (used.0 + converted(increase, used.1), used.1)
        });
        sums.collect()
    }

    fn gained(&self, load: Option<Load>, by: Exact) -> Load {
        let Some(load) = load else {
            return to_hundredths(by);
        };
        let old = self.weight(exact(load));
        to_hundredths((old.0 + converted(by, old.1), old.1))
    }

    fn dropped(&self, load: Option<Load>, by: Load) -> Load {
        match load {
            None => (-by.0, by.1),
            Some((old, LoadUnit::Percent)) if by.1 == LoadUnit::Percent => (old - by.0, by.1),
            Some(load) => {
                let old = self.weight(exact(load));
                let by = converted(self.weight(exact(by)), old.1);
                to_hundredths((old.0 - by, old.1))
            }
        }
    }
}

/// What section 10 says a performed exercise does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Effect {
    Nothing,
    Counts,
    Raises,
    Lowers,
    AddsReps,
    SetsWeights,
    OutOfScope,
}

pub(crate) fn hundredths(decimal: &Decimal) -> i64 {
    let text = decimal.as_str();
    let (sign, digits) = text.strip_prefix('-').map_or((1, text), |rest| (-1, rest));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    assert!(fraction.len() <= 2, "the bound has at most two decimals");
    let number = |part: &str| part.parse::<i64>().unwrap_or(0);
    sign * (number(whole) * 100 + number(&format!("{fraction:0<2}")))
}

fn load_of(increment: &Increment) -> Load {
    (hundredths(increment.value()), increment.unit())
}

fn normalized(progress: &Progress) -> Option<Progression> {
    let or = |argument: Option<i32>, default: i64| argument.map_or(default, i64::from);
    match progress {
        Progress::Linear(linear) => Some(Progression::Linear {
            increase: load_of(linear.increase()),
            needed: or(linear.attempts_needed(), 1),
            current: or(linear.current_attempt(), 0),
            decrease: linear.decrease().map(load_of).filter(|(by, _)| *by > 0),
            failures_needed: or(linear.failed_attempts_needed(), 1),
            failed: or(linear.current_failed_attempt(), 0),
        }),
        Progress::Double(double) => Some(Progression::Double {
            increase: load_of(double.increase()),
            min: double.min_reps().into(),
            max: double.max_reps().into(),
        }),
        Progress::Sum(sum) => Some(Progression::Sum {
            threshold: sum.reps_threshold().into(),
            increase: load_of(sum.increase()),
        }),
        _ => None,
    }
}

fn identity(header: &Header) -> String {
    let variants = header.variants().iter();
    let names: Vec<_> = variants
        .map(|variant| (variant.name(), variant.equipment()))
        .collect();
    format!("{:?} {names:?}", header.label()).to_lowercase()
}

/// The exercise's name, which the bound never gives equipment or variants.
pub(crate) fn name_and_label(exercise: &ResolvedExercise<'_>) -> (String, Option<String>) {
    let header = header(exercise.entry());
    let label = header.label().map(str::to_lowercase);
    (header.variants()[0].name().to_lowercase(), label)
}

fn header(entry: &Entry) -> &Header {
    entry
        .header()
        .expect("a valid program's lines have headers")
}

fn written_progress(entry: &Entry) -> Option<&Progress> {
    let mut properties = entry.sections().iter().filter_map(|section| {
        let SectionKind::Property(property) = section.kind() else {
            return None;
        };
        match property.value() {
            PropertyValue::Progress(progress) => Some(progress),
            _ => None,
        }
    });
    properties.next_back()
}

fn set_of(set: &ResolvedSet<'_>) -> Set {
    let timer = set
        .timer()
        .map(|timer| (timer.seconds(), timer.counts_up()));
    Set {
        min: set.min_reps(),
        max: set.max_reps(),
        load: set
            .load()
            .map(|load| (hundredths(load.amount()), load.unit())),
        entered: false,
        rpe: set.rpe().and_then(Rpe::value).map(hundredths),
        kept: format!(
            "{:?}",
            (
                set.is_amrap(),
                set.asks_load(),
                set.rpe(),
                timer,
                set.rest(),
                set.is_auto(),
                set.label(),
            )
        ),
    }
}

/// Whether a line writes a rep range in any of its own set variations.
fn writes_range(entry: &Entry) -> bool {
    entry.sections().iter().any(|section| match section.kind() {
        SectionKind::Sets(list) => {
            let mut groups = list.groups().iter();
            groups.any(|group| group.count() > 0 && group.reps().max().is_some())
        }
        _ => false,
    })
}

/// Whether a line writes a weight, not a percentage, for all of its sets: in a
/// section of its own, or as a part with no reps in a set list.
fn writes_wide_weight(entry: &Entry) -> bool {
    let is_weight = |modifier: &Modifier| matches!(modifier, Modifier::Load(load) if load.unit() != LoadUnit::Percent);
    entry.sections().iter().any(|section| match section.kind() {
        SectionKind::Sets(list) => list.section_wide().iter().flatten().any(is_weight),
        SectionKind::Overrides(wide) => wide.groups().iter().flatten().any(is_weight),
        _ => false,
    })
}

/// A progression that an exercise writes, and the line that writes it.
type Written<'p> = HashMap<String, (&'p Progress, &'p Entry)>;

/// Reads the state of a program out of its resolved form.
pub(crate) fn state(program: &Program, resolved: &Resolved<'_>) -> State {
    let mut written = Written::new();
    let days = program.weeks().iter().flat_map(|week| week.days());
    for entry in days.flat_map(|day| day.entries()) {
        if let Some(progress) = written_progress(entry).filter(|p| **p != Progress::None) {
            written
                .entry(identity(header(entry)))
                .or_insert((progress, entry));
        }
    }
    let mut state = Vec::new();
    for (week, resolved_week) in resolved.weeks().iter().enumerate() {
        for (day, resolved_day) in resolved_week.days().iter().enumerate() {
            for exercise in resolved_day.exercises() {
                state.push(instance((week, day), exercise, &written));
            }
        }
    }
    state
}

fn instance(
    (week, day): (usize, usize),
    exercise: &ResolvedExercise<'_>,
    written: &Written<'_>,
) -> Instance {
    let id = identity(header(exercise.entry()));
    let progress = exercise.progress();
    let mut writer = written.get(&id).map(|(_, entry)| *entry);
    let runs = if writer.is_some() {
        Runs::Yes
    } else {
        let supplied = exercise.reused().and_then(|target| {
            let none = written_progress(target) == Some(&Progress::None);
            let supplied = written.get(&identity(header(target)));
            supplied.filter(|_| !none).copied()
        });
        writer = supplied.map(|(_, entry)| entry);
        match (supplied.map(|(original, _)| original), progress) {
            (Some(supplied), Some(copied)) if same_kind(supplied, copied) => Runs::Yes,
            (Some(_), Some(_)) => Runs::AnotherKind,
            _ => Runs::No,
        }
    };
    let warmup = match exercise.warmup() {
        Warmup::Sets(_) => format!(
            "{:?}",
            exercise
                .warmup()
                .sets()
                .map(|s| set_of(&s))
                .collect::<Vec<_>>()
        ),
        Warmup::Default => "default".to_owned(),
        Warmup::None => "none".to_owned(),
    };
    let variations = exercise.set_variations();
    Instance {
        week,
        day,
        kept: format!(
            "{id} {warmup} {:?} {:?}",
            exercise.description(),
            exercise.superset()
        ),
        exercise: id,
        variations: variations.iter().map(variation_of).collect(),
        progression: progress.and_then(normalized),
        runs,
        over_range: writer.is_some_and(writes_range),
        reuses_wide_weight: exercise.reused().is_some_and(writes_wide_weight),
    }
}

fn variation_of(variation: &SetVariation<'_>) -> (bool, Vec<Set>) {
    let sets = variation.sets().map(|set| set_of(&set)).collect();
    (variation.is_current(), sets)
}

fn same_kind(left: &Progress, right: &Progress) -> bool {
    std::mem::discriminant(left) == std::mem::discriminant(right)
}

/// How each set of the exercise changes, wherever it's written.
enum WeightChange {
    None,
    /// Set `i` gains a difference; sets past the end keep their weight.
    Gain(Vec<i64>, LoadUnit),
    /// Set `i` becomes a weight; sets past the end keep theirs.
    Become(Vec<i64>, LoadUnit),
    /// Every set drops.
    Drop(i64, LoadUnit),
    /// The same three, computed from an athlete's settings.
    SettledGain(Vec<Exact>, Athlete),
    SettledBecome(Vec<Exact>),
    SettledDrop(Load, Athlete),
}

enum RepChange {
    None,
    /// Set `i` takes these reps; sets past the end keep theirs.
    Take(Vec<u32>, Replaces),
    /// Every set takes these reps.
    Reset(u32, Replaces),
}

/// Which number new reps replace, on every line of the exercise.
#[derive(Clone, Copy)]
enum Replaces {
    LowerBound,
    UpperBound,
}

struct OutOfScope;

type Changes = (Effect, WeightChange, RepChange, Option<Progression>);

fn with_reps(set: &mut Set, reps: u32, replaces: Replaces) {
    (set.min, set.max) = match (replaces, set.max) {
        (Replaces::LowerBound, max) => (reps, Some(max.unwrap_or(set.min))),
        (Replaces::UpperBound, None) => (reps, None),
        (Replaces::UpperBound, Some(_)) => (set.min, Some(reps)),
    };
}

/// Puts each entered weight on its set, on every line of the exercise.
fn enter(
    state: &mut State,
    performed: &Instance,
    performance: &Performance,
    athlete: Option<Athlete>,
) {
    let performed_sets = &performed.variations[performance.variation].1;
    let entered: Vec<_> = (performance.sets.iter())
        .filter(|done| {
            let mut load = performed_sets[done.set].load;
            // A weight that rounds to 0 counts as not written.
            load = load.filter(|load| athlete.is_none_or(|a| a.loadable(*load).0 != 0.0));
            load.is_none()
        })
        .filter_map(|done| Some((done.set, done.weight.filter(|(amount, _)| *amount != 0)?)))
        .collect();
    let own = state.iter_mut();
    let own = own.filter(|instance| instance.exercise == performed.exercise);
    for (_, sets) in own.flat_map(|instance| &mut instance.variations) {
        for (index, weight) in &entered {
            if let Some(set) = sets.get_mut(*index) {
                set.load = Some(*weight);
                set.entered = true;
            }
        }
    }
}

/// The state after one performed exercise, and what it did. An exercise that
/// is out of scope leaves the state as it was.
pub(crate) fn after(
    before: &State,
    (week, day): (usize, usize),
    performance: &Performance,
    athlete: Option<Athlete>,
) -> (State, Effect) {
    let at = before.iter().position(|instance| {
        (instance.week, instance.day) == (week, day) && instance.exercise == performance.exercise
    });
    let at = at.expect("only exercises of the day are performed");
    let mut state = before.clone();
    if before[at].progression.is_some() && before[at].runs == Runs::Yes {
        enter(&mut state, &before[at], performance, athlete);
    }
    let performed = &state[at].clone();
    let Ok((effect, weights, reps, progression)) = changes(performed, performance, athlete) else {
        return (before.clone(), Effect::OutOfScope);
    };
    let own = state.iter_mut();
    for instance in own.filter(|instance| instance.exercise == performed.exercise) {
        for (_, sets) in &mut instance.variations {
            for (index, set) in sets.iter_mut().enumerate() {
                let Ok(load) = new_load(set.load, index, &weights) else {
                    return (before.clone(), Effect::OutOfScope);
                };
                set.load = load;
                set.entered = false;
                match &reps {
                    RepChange::None => {}
                    RepChange::Take(reps, replaces) => {
                        if let Some(reps) = reps.get(index) {
                            with_reps(set, *reps, *replaces);
                        }
                    }
                    RepChange::Reset(reps, replaces) => with_reps(set, *reps, *replaces),
                }
            }
        }
        if instance.progression.is_some() && progression.is_some() {
            instance.progression.clone_from(&progression);
        }
    }
    (state, effect)
}

fn changes(
    performed: &Instance,
    performance: &Performance,
    athlete: Option<Athlete>,
) -> Result<Changes, OutOfScope> {
    let nothing = || Ok((Effect::Nothing, WeightChange::None, RepChange::None, None));
    let Some(progression) = &performed.progression else {
        return nothing();
    };
    if performance.sets.is_empty() {
        return nothing();
    }
    match performed.runs {
        Runs::Yes => {}
        Runs::No => return nothing(),
        Runs::AnotherKind => return Err(OutOfScope),
    }
    let sets = &performed.variations[performance.variation].1;
    let done_by_set: BTreeMap<usize, Done> = (performance.sets.iter())
        .map(|done| (done.set, *done))
        .collect();
    let sets: Vec<_> = (sets.iter().enumerate())
        .map(|(index, set)| (set, done_by_set.get(&index)))
        .collect();
    let all = |reached: &dyn Fn(&Set, &Done) -> bool| {
        let mut sets = sets.iter();
        sets.all(|(set, done)| done.is_some_and(|done| reached(set, done)))
    };
    let rpe_holds = |set: &Set, done: &Done| match (done.rpe, set.rpe) {
        (None, _) => true,
        (Some(recorded), Some(written)) => recorded <= written,
        (Some(_), None) => false,
    };
    let succeeds =
        all(&|set, done| done.reps >= set.max.unwrap_or(set.min) && rpe_holds(set, done));
    let fails = !all(&|set, done| done.reps >= set.min && rpe_holds(set, done));
    match progression.clone() {
        Progression::Linear {
            increase,
            needed,
            current,
            decrease,
            failures_needed,
            failed,
        } => {
            let counted = |successes, failures| {
                Some(Progression::Linear {
                    increase,
                    needed,
                    current: successes,
                    decrease,
                    failures_needed,
                    failed: failures,
                })
            };
            if succeeds {
                if current + 1 < needed {
                    let counters = counted(current + 1, failed);
                    return Ok((
                        Effect::Counts,
                        WeightChange::None,
                        RepChange::None,
                        counters,
                    ));
                }
                let gain = gains(&sets, increase, athlete)?;
                return Ok((Effect::Raises, gain, RepChange::None, counted(0, 0)));
            }
            let Some(decrease) = decrease.filter(|_| fails && failures_needed > 0) else {
                return nothing();
            };
            if failed + 1 < failures_needed {
                let counters = counted(current, failed + 1);
                return Ok((
                    Effect::Counts,
                    WeightChange::None,
                    RepChange::None,
                    counters,
                ));
            }
            let drop = if let Some(athlete) = athlete {
                WeightChange::SettledDrop(decrease, athlete)
            } else {
                in_scope(decrease)?;
                WeightChange::Drop(decrease.0, decrease.1)
            };
            Ok((Effect::Lowers, drop, RepChange::None, counted(0, 0)))
        }
        Progression::Double { increase, min, max } => {
            let has_range = performed.over_range;
            let replaces = if has_range {
                Replaces::LowerBound
            } else if succeeds {
                Replaces::UpperBound
            } else {
                return nothing();
            };
            let raises = if has_range {
                succeeds
            } else {
                all(&|_, done| i64::from(done.reps) >= max)
            };
            let reps = |reps: i64| u32::try_from(reps.max(0)).expect("the bound's reps are small");
            if raises {
                let gain = gains(&sets, increase, athlete)?;
                return Ok((
                    Effect::Raises,
                    gain,
                    RepChange::Reset(reps(min), replaces),
                    None,
                ));
            }
            let taken = sets.iter().map(|(set, done)| {
                let recorded = done.map_or(0, |done| i64::from(done.reps));
                let most = i64::from(set.max.unwrap_or(set.min));
                reps((recorded + 1).min(if has_range { most } else { max }))
            });
            let taken = RepChange::Take(taken.collect(), replaces);
            Ok((Effect::AddsReps, WeightChange::None, taken, None))
        }
        Progression::Sum {
            threshold,
            increase,
        } => {
            let total: i64 = performance
                .sets
                .iter()
                .map(|done| i64::from(done.reps))
                .sum();
            if total < threshold {
                return nothing();
            }
            if let Some(athlete) = athlete {
                let weights = WeightChange::SettledBecome(athlete.sums(&sets, increase));
                return Ok((Effect::SetsWeights, weights, RepChange::None, None));
            }
            in_scope(increase)?;
            let weights = sets.iter().map(|(set, done)| match done {
                Some(done) => Ok(starting(set, done, increase.1)?.0 + increase.0),
                None => Ok(increase.0),
            });
            let weights = weights.collect::<Result<_, OutOfScope>>()?;
            let weights = WeightChange::Become(weights, increase.1);
            Ok((Effect::SetsWeights, weights, RepChange::None, None))
        }
    }
}

fn in_scope((amount, unit): Load) -> Result<(), OutOfScope> {
    match unit {
        LoadUnit::Percent => Err(OutOfScope),
        LoadUnit::Kilograms if amount % 50 != 0 => Err(OutOfScope),
        _ => Ok(()),
    }
}

/// The weight used for a performed set and its written weight.
fn starting(set: &Set, done: &Done, unit: LoadUnit) -> Result<(i64, i64), OutOfScope> {
    let written = set.load.unwrap_or((0, unit));
    let used = done.weight.unwrap_or(written);
    if written.1 == unit && used.1 == unit {
        Ok((used.0, written.0))
    } else {
        Err(OutOfScope)
    }
}

fn gains(
    sets: &[(&Set, Option<&Done>)],
    increase: Load,
    athlete: Option<Athlete>,
) -> Result<WeightChange, OutOfScope> {
    if let Some(athlete) = athlete {
        let gains = athlete.gains(sets, increase);
        return Ok(WeightChange::SettledGain(gains, athlete));
    }
    in_scope(increase)?;
    let gains = sets.iter().map(|(set, done)| {
        let done = done.expect("every set of a raise is done");
        let (used, written) = starting(set, done, increase.1)?;
        Ok(used + increase.0 - written)
    });
    let gains = gains.collect::<Result<_, OutOfScope>>()?;
    Ok(WeightChange::Gain(gains, increase.1))
}

fn new_load(
    load: Option<Load>,
    index: usize,
    change: &WeightChange,
) -> Result<Option<Load>, OutOfScope> {
    let (by, unit, absolute) = match change {
        WeightChange::None => return Ok(load),
        WeightChange::Gain(by, unit) => match by.get(index) {
            Some(by) if *by != 0 || load.is_none() => (*by, *unit, false),
            _ => return Ok(load),
        },
        WeightChange::Become(to, unit) => match to.get(index) {
            Some(to) => (*to, *unit, true),
            None => return Ok(load),
        },
        WeightChange::Drop(by, unit) => (-by, *unit, false),
        WeightChange::SettledGain(by, athlete) => {
            let gained = by.get(index).map(|by| athlete.gained(load, *by));
            return Ok(gained.or(load));
        }
        WeightChange::SettledBecome(to) => {
            return Ok(to.get(index).map(|to| to_hundredths(*to)).or(load));
        }
        WeightChange::SettledDrop(by, athlete) => return Ok(Some(athlete.dropped(load, *by))),
    };
    let (old, written) = load.unwrap_or((0, unit));
    if written != unit {
        return Err(OutOfScope);
    }
    Ok(Some((if absolute { by } else { old + by }, unit)))
}
