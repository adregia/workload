//! Compares the meaning of resolved exercises on behalf of the rewrites that
//! must preserve it: unfolding repeated lines during write-back, and editing a
//! program's weeks and days.
//!
//! # Rules
//!
//! - Two exercises have the same meaning when all of their values in
//!   [`Resolved::to_json`](crate::Resolved::to_json) are equal, along with the
//!   additional values that write-back reads: whether a `dp` runs over a rep
//!   range, and which exercise a progression is copied from. (Our own choice.)
//! - The place where a value is written isn't compared, so neither an
//!   exercise's `span` nor its `sources` count. (Our own choice.)
//! - Sets and progressions are compared by value, so `2x5` equals `1x5, 1x5`.
//!   (Our own choice.)

use crate::print::sets::Variation;
use crate::resolve::{ExerciseKey, Supplied};
use crate::write_back::target::meaning;
use crate::{CustomCall, Header, Progress, ResolvedExercise, Variant, Warmup};

pub(crate) fn is_same(one: &ResolvedExercise<'_>, other: &ResolvedExercise<'_>) -> bool {
    Own::of(one) == Own::of(other) && Shared::of(one) == Shared::of(other)
}

#[derive(PartialEq)]
pub(crate) struct Own<'a> {
    identity: &'a ExerciseKey,
    variants: &'a [Variant],
    sets: Vec<Variation>,
    superset: Option<&'a str>,
}

impl<'a> Own<'a> {
    pub(crate) fn of(exercise: &'a ResolvedExercise<'_>) -> Self {
        Self {
            identity: exercise.identity(),
            variants: exercise.entry().header().map_or(&[], Header::variants),
            sets: meaning(exercise.set_lists()),
            superset: exercise.superset(),
        }
    }
}

#[derive(PartialEq)]
pub(crate) struct Shared<'a> {
    progress: Option<&'a Progress>,
    is_over_range: bool,
    copied: Option<(&'a ExerciseKey, Supplied)>,
    update: Option<&'a CustomCall>,
    warmup: &'a Warmup<'a>,
    description: Option<&'a str>,
}

impl<'a> Shared<'a> {
    pub(crate) fn of(exercise: &'a ResolvedExercise<'_>) -> Self {
        let copied = exercise.copied_progress();
        Self {
            progress: exercise.progress(),
            is_over_range: exercise.progresses_over_range(),
            copied: copied.map(|copied| (&copied.from, copied.here)),
            update: exercise.update(),
            warmup: exercise.warmup(),
            description: exercise.description(),
        }
    }
}
