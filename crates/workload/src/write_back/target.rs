//! Computes the target state for write-back: the resolved sets each line
//! currently represents and the target sets it must represent after a
//! progression's changes apply. Operates purely on values, with no knowledge
//! of source text.

use crate::amount::Amount;
use crate::evaluate::{
    Bound, Change, EvaluateExpected, Reps, RepsChange, WeightRule, Weights, settled,
};
use crate::lift::{Lift, Quantity};
use crate::resolve::variations;
use crate::{Decimal, LoadUnit, ResolvedSet, Rpe, SetList};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Set {
    pub(super) min: u32,
    pub(super) max: Option<u32>,
    pub(super) amrap: bool,
    pub(super) load: Option<(Decimal, LoadUnit)>,
    pub(super) asks: bool,
    pub(super) rpe: Option<Rpe>,
    pub(super) timer: Option<Timer>,
    pub(super) rest: Option<u32>,
    pub(super) auto: bool,
    pub(super) label: Option<String>,
}

impl Set {
    fn of(set: &ResolvedSet<'_>) -> Self {
        Self {
            min: set.min_reps(),
            max: set.max_reps(),
            amrap: set.is_amrap(),
            load: set.load().map(|load| (load.amount().clone(), load.unit())),
            asks: set.asks_load(),
            rpe: set.rpe().cloned(),
            timer: set.timer().map(|timer| Timer {
                seconds: timer.seconds(),
                counts_up: timer.counts_up(),
            }),
            rest: set.rest(),
            auto: set.is_auto(),
            label: set.label().map(str::to_owned),
        }
    }

    fn take_reps(&mut self, reps: u32, bound: Bound) {
        match (bound, &mut self.max) {
            (Bound::Lower, max) => {
                max.get_or_insert(self.min);
                self.min = reps;
            }
            (Bound::Upper, Some(max)) => *max = reps,
            (Bound::Upper, None) => self.min = reps,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Timer {
    pub(super) seconds: u32,
    pub(super) counts_up: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Variation {
    pub(super) current: bool,
    pub(super) sets: Vec<Set>,
}

pub(super) fn meaning(lists: &[SetList]) -> Vec<Variation> {
    let variations = variations(lists).into_iter();
    variations
        .map(|variation| Variation {
            current: variation.is_current(),
            sets: variation.sets().map(|set| Set::of(&set)).collect(),
        })
        .collect()
}

pub(super) fn changed(
    old: &[Variation],
    change: &Change,
) -> Result<Vec<Variation>, EvaluateExpected> {
    let mut new = old.to_vec();
    for variation in &mut new {
        for (index, set) in variation.sets.iter_mut().enumerate() {
            if let Some(Some((amount, unit))) = change.entered.get(index) {
                let is_same = |(written, in_unit): &(Decimal, LoadUnit)| {
                    in_unit == unit && Amount::of(written) == Amount::of(amount)
                };
                set.load = set.load.take().filter(is_same);
                set.load.get_or_insert_with(|| (amount.clone(), *unit));
            }
            if let Some(weights) = &change.weights {
                let load = set.load.take();
                set.load = match weights {
                    Weights::Exact { unit, rule } => weight(load, index, *unit, rule)?,
                    Weights::Settled { lift, rule } => settled_weight(load, index, lift, rule)?,
                };
            }
            if let Some(Reps { bound, change }) = &change.reps {
                let reps = match change {
                    RepsChange::PerSet(reps) => reps.get(index),
                    RepsChange::Reset(reps) => Some(reps),
                };
                if let Some(&reps) = reps {
                    set.take_reps(reps, *bound);
                }
            }
        }
    }
    Ok(new)
}

type Load = Option<(Decimal, LoadUnit)>;

fn settled_weight(
    load: Load,
    index: usize,
    lift: &Lift,
    rule: &WeightRule<Quantity>,
) -> Result<Load, EvaluateExpected> {
    let old = load.as_ref();
    let old = old.map(|(amount, unit)| Quantity::of(amount, *unit));
    let new = match (rule, old) {
        (WeightRule::Difference(by), old) => match (by.get(index), old) {
            (None, _) => return Ok(load),
            (Some(by), None) => *by,
            (Some(by), Some(old)) => settled(lift, old)?.plus(*by),
        },
        (WeightRule::Value(to), _) => match to.get(index) {
            None => return Ok(load),
            Some(to) => *to,
        },
        (WeightRule::Lower(by), None) => by.negated(),
        (WeightRule::Lower(by), Some(old)) if old.is_percentage() && by.is_percentage() => {
            old.minus(*by)
        }
        (WeightRule::Lower(by), Some(old)) => settled(lift, old)?.minus(settled(lift, *by)?),
    };
    let new = new.written().ok_or(EvaluateExpected::WeightInRange)?;
    let is_new = |(amount, unit): &(Decimal, LoadUnit)| {
        *unit == new.1 && Amount::of(amount) == Amount::of(&new.0)
    };
    Ok(load.filter(is_new).or(Some(new.clone())))
}

fn weight(
    load: Load,
    index: usize,
    unit: LoadUnit,
    rule: &WeightRule<Amount>,
) -> Result<Load, EvaluateExpected> {
    match rule {
        WeightRule::Difference(by) => match by.get(index) {
            Some(by) if !by.is_zero() || load.is_none() => shifted(load, unit, |old| old.plus(*by)),
            _ => Ok(load),
        },
        WeightRule::Value(to) => match to.get(index) {
            Some(to) => {
                let old = amount_in(&load, unit)?;
                Ok(match old {
                    Some(old) if old == *to => load,
                    _ => Some((to.to_decimal(), unit)),
                })
            }
            None => Ok(load),
        },
        WeightRule::Lower(by) => shifted(load, unit, |old| old.minus(*by)),
    }
}

fn shifted(
    load: Load,
    unit: LoadUnit,
    shift: impl Fn(Amount) -> Option<Amount>,
) -> Result<Load, EvaluateExpected> {
    let old = amount_in(&load, unit)?.unwrap_or(Amount::ZERO);
    let new = shift(old).ok_or(EvaluateExpected::WeightInRange)?;
    Ok(Some((new.to_decimal(), unit)))
}

fn amount_in(load: &Load, unit: LoadUnit) -> Result<Option<Amount>, EvaluateExpected> {
    match load {
        None => Ok(None),
        Some((_, LoadUnit::Percent)) => Err(EvaluateExpected::WeightNotPercentage),
        Some((_, written)) if *written != unit => Err(EvaluateExpected::IncreaseInUnit),
        Some((amount, _)) => Amount::of(amount)
            .map(Some)
            .ok_or(EvaluateExpected::WeightInRange),
    }
}
