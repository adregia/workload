//! Verifies that an edited program preserves the meaning of the original. See
//! the parent module for the rules of the comparison.

use std::collections::{BTreeMap, HashMap};

use super::references::Places;
use crate::meaning::is_same;
use crate::model::{Entry, Heading};
use crate::resolve::{ExerciseKey, heading_description};
use crate::write_back::Text;
use crate::{Resolved, ResolvedDay, ResolvedExercise};

pub(super) fn changed(
    text: &Text<'_>,
    original: &Resolved<'_>,
    edited: &Resolved<'_>,
    places: &Places,
    line_was: &dyn Fn(&Entry) -> usize,
) -> BTreeMap<usize, Option<usize>> {
    let is_from_same_lines = |was: &ResolvedExercise<'_>, now: &ResolvedExercise<'_>| {
        let reused = was.reused().map(|entry| text.line_of(entry));
        let described = was.description_reused_from();
        let described = described.map(|entry| text.line_of(entry));
        line_was(now.entry()) == text.line_of(was.entry())
            && now.reused().map(line_was) == reused
            && now.description_reused_from().map(line_was) == described
    };
    let mut changed = BTreeMap::new();
    for (week, was) in original.weeks().iter().enumerate() {
        let Some(week_now) = places.week(week) else {
            continue;
        };
        let mut change = |line| {
            changed.entry(line).or_insert(Some(week));
        };
        let now = edited.weeks().get(week_now);
        if !is_same_heading(was.heading(), now.map(|now| now.heading())) {
            change(text.line_at(was.heading().span()));
        }
        for (day, day_was) in was.days().iter().enumerate() {
            let Some((_, number)) = places.day((week, day)) else {
                continue;
            };
            let day_now = now.and_then(|now| now.days().get(number));
            let heading = day_was.heading();
            if !is_same_heading(heading, day_now.map(ResolvedDay::heading)) {
                change(text.line_at(heading.span()));
            }
            let shown_now = day_now.map_or(&[][..], ResolvedDay::exercises);
            let templates_now = day_now.map_or(&[][..], ResolvedDay::templates);
            for (placed, placed_now, is_ordered) in [
                (day_was.exercises(), shown_now, true),
                (day_was.templates(), templates_now, false),
            ] {
                if placed_now.len() > placed.len() {
                    change(text.line_at(heading.span()));
                }
                let by_identity = placed_now.iter().enumerate();
                let by_identity = by_identity.map(|(at, exercise)| (exercise.identity(), at));
                let by_identity: HashMap<_, _> = by_identity.collect();
                for (index, exercise) in placed.iter().enumerate() {
                    let is_kept = by_identity.get(exercise.identity()).is_some_and(|&at| {
                        is_same(exercise, &placed_now[at])
                            && is_from_same_lines(exercise, &placed_now[at])
                            && (!is_ordered || above(placed, index) == above(placed_now, at))
                    });
                    if !is_kept {
                        change(text.line_of(exercise.entry()));
                    }
                }
            }
        }
    }
    changed
}

fn is_same_heading(was: &Heading, now: Option<&Heading>) -> bool {
    now.is_some_and(|now| {
        now.name() == was.name() && heading_description(now) == heading_description(was)
    })
}

fn above<'a>(shown: &'a [ResolvedExercise<'_>], index: usize) -> Option<&'a ExerciseKey> {
    shown[..index].last().map(ResolvedExercise::identity)
}
