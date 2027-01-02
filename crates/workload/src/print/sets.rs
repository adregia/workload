//! Prints concrete sets as set lists. [`print`](super::print) and write-back
//! share this single printer.
//!
//! # Rules
//!
//! - Each set variation prints as one set list, with `!` marking a current
//!   variation after the first. (Our own choice.)
//! - Each contiguous run of equal sets prints as one group. (Our own choice.)
//! - A group consists of its count and reps, load, RPE, timer and rest, `auto`,
//!   and label, in that order. (Our own choice.)
//! - A variation with no sets prints as `0x1`, since a blank section isn't
//!   parsed as a set list. (Our own choice.)

use crate::{Decimal, Load, LoadUnit, Rpe};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Set {
    pub(crate) min: u32,
    pub(crate) max: Option<u32>,
    pub(crate) amrap: bool,
    pub(crate) load: Option<(Decimal, LoadUnit)>,
    pub(crate) asks: bool,
    pub(crate) rpe: Option<Rpe>,
    pub(crate) timer: Option<Timer>,
    pub(crate) rest: Option<u32>,
    pub(crate) auto: bool,
    pub(crate) label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Timer {
    pub(crate) seconds: u32,
    pub(crate) counts_up: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Variation {
    pub(crate) current: bool,
    pub(crate) sets: Vec<Set>,
}

const NO_SETS: &str = "0x1";

pub(crate) fn set_lists(variations: &[Variation]) -> String {
    let lists = variations.iter().enumerate().map(|(index, variation)| {
        let mark = if variation.current && index > 0 {
            "!"
        } else {
            ""
        };
        format!("{mark}{}", runs(&variation.sets).join(", "))
    });
    lists.collect::<Vec<_>>().join(" / ")
}

pub(crate) fn runs<'a>(sets: impl IntoIterator<Item = &'a Set>) -> Vec<String> {
    let mut runs: Vec<(usize, &Set)> = Vec::new();
    for set in sets {
        match runs.last_mut() {
            Some((count, last)) if *last == set => *count += 1,
            _ => runs.push((1, set)),
        }
    }
    if runs.is_empty() {
        return vec![NO_SETS.to_owned()];
    }
    let runs = runs.into_iter();
    runs.map(|(count, set)| group(count, set)).collect()
}

pub(crate) fn reps(set: &Set) -> String {
    let max = set.max.map_or(String::new(), |max| format!("-{max}"));
    let amrap = if set.amrap { "+" } else { "" };
    format!("{}{max}{amrap}", set.min)
}

fn group(count: usize, set: &Set) -> String {
    let mut parts = vec![format!("{count}x{}", reps(set))];
    match &set.load {
        Some((amount, unit)) => parts.push(Load::new(amount.clone(), *unit, set.asks).to_string()),
        None if set.asks => parts.push("?+".to_owned()),
        None => {}
    }
    if let Some(rpe) = &set.rpe {
        parts.push(rpe.to_string());
    }
    match (set.timer, set.rest) {
        (Some(timer), rest) => {
            let up = if timer.counts_up { "+" } else { "" };
            let rest = rest.map_or("?".to_owned(), |rest| format!("{rest}s"));
            parts.push(format!("{}s{up}|{rest}", timer.seconds));
        }
        (None, Some(rest)) => parts.push(format!("{rest}s")),
        (None, None) => {}
    }
    if set.auto {
        parts.push("auto".to_owned());
    }
    if let Some(label) = &set.label {
        parts.push(format!("({label})"));
    }
    parts.join(" ")
}
