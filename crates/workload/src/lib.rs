//! Workload: a language for encoding training programs, compatible with
//! Liftoscript.
//!
//! This crate is a clean, independent implementation written only from the
//! public Liftoscript documentation and behavior observed in an unmodified
//! Liftosaur build. See the clean-implementation rule in the README.

// Tables of cases are long by nature; the limit is for the crate's own code.
#![cfg_attr(test, allow(clippy::too_many_lines))]

mod amount;
mod annotation;
mod diagnostic;
mod edit;
mod evaluate;
mod exercise;
mod format;
mod header;
pub mod json;
mod lift;
mod line;
mod meaning;
pub mod model;
mod print;
mod property;
mod resolve;
mod reuse;
mod scan;
mod sets;
mod settings;
#[cfg(test)]
mod testing;
mod workout;
mod write_back;

pub use annotation::{Annotations, Description, DescriptionContent, DescriptionReuse, Note};
pub use diagnostic::{Diagnostic, Expected};
pub use edit::{EditExpected, StructureEdit, Weeks, edit_structure};
pub use evaluate::{EvaluateError, EvaluateExpected};
pub use exercise::{ExerciseExpected, ExerciseLine, Section, SectionKind};
pub use format::format;
pub use header::{Header, HeaderExpected, Position, Variant, WeekRange};
pub use line::{
    Line, LineEnding, LineExpected, LineKind, Parse, ParseMode, Tree, parse, parse_with_mode,
};
pub use model::ProgramExpected;
pub use print::print;
pub use property::{
    CustomCall, CustomScript, DoubleProgression, Increment, LinearProgression, Progress, Property,
    PropertyExpected, PropertyValue, StateValue, StateVariable, SumProgression, SupersetGroup,
    Tags,
};
pub use resolve::{
    Exercise, ExerciseList, ExerciseOrigin, ResolveExpected, Resolved, ResolvedDay,
    ResolvedExercise, ResolvedSet, ResolvedWeek, SetTimer, SetVariation, Source, Sources, Superset,
    Warmup, WarmupLists, resolve,
};
pub use reuse::{Reuse, ReuseExpected};
pub use scan::NumberExpected;
pub use sets::{
    Decimal, Load, LoadUnit, Modifier, Overrides, Reps, Rpe, SetGroup, SetList, SetsExpected, Timer,
};
pub use settings::{AthleteSettings, ExerciseSettings};
pub use workout::{CompletedExercise, CompletedSet, CompletedWorkout, Weight, WeightUnit};
pub use write_back::{Edit, WriteBack, write_back};

/// The current version of the `workload` crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_set() {
        assert!(!VERSION.is_empty());
    }
}
