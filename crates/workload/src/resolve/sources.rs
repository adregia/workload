//! Identifies the source of each value of a resolved exercise: the line that
//! writes its sets, warmup, progression, or description, and how the value
//! reaches the exercise from that line. Each resolution pass records an
//! [`Origin`] alongside every value it settles, and [`Origin::source`] converts
//! it into the [`Source`] for a given instance.
//!
//! # Rules
//!
//! - The source of a value is the exercise line that writes it: the line with
//!   the set lists, the `warmup:` section, the `progress:` section, or the
//!   description, never an intermediate line that inherits or copies the value.
//!   (Our own choice.)
//! - A value copied by a set reuse or a description reuse, at any point between
//!   its source line and the exercise, is reached through a reuse. Otherwise,
//!   its source is either the exercise's own line (including one repeated from
//!   another week) or another line of the same exercise. (Our own choice.)
//! - A value that no line writes has no source: the sets of a line that neither
//!   writes nor reuses a set list, the default warmup, a missing progression
//!   (including one disabled by `progress: none`), a missing description, and a
//!   value lost to an error. `warmup: none` and an empty `//` count as written
//!   values, so they have a source. (Our own choice.)
//! - A line with both a reuse and its own set lists is the source of its sets,
//!   even though the target's section-wide values fill them in. A reusing line
//!   that writes only section-wide values isn't the source of the sets it
//!   reuses. (Our own choice.)
//! - A line that restates its exercise's progression is its own source. For any
//!   other line of the exercise, including one that writes a conflicting
//!   progression, the source is the first line that writes the progression.
//!   That line is also the source for an exercise that copies the progression
//!   through set reuse, regardless of which line the reuse names. (Our own
//!   choice.)
//! - When a progression reuses its script (`{ ...Name }`), its source is the
//!   line with the `progress:` section, not the line that supplies the script.
//!   (Our own choice.)
//! - A description reuse that finds no target line resolves to its literal
//!   text, so its source is the line that writes the reuse. (Our own choice.)

use super::repeats::{Grid, LineIndex};
use crate::model::Entry;

/// The line that writes a value of a resolved exercise, classified by how the
/// value reaches the exercise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source<'p> {
    /// The exercise's own line, which may be repeated from another week.
    Own(&'p Entry),
    /// Another line of the same exercise.
    Exercise(&'p Entry),
    /// A line whose value is copied through a reuse, directly or through other
    /// lines.
    Reuse(&'p Entry),
}

impl<'p> Source<'p> {
    /// The line that writes the value.
    pub fn line(&self) -> &'p Entry {
        match self {
            Self::Own(line) | Self::Exercise(line) | Self::Reuse(line) => line,
        }
    }
}

/// The source of each value of a resolved exercise, or `None` for a value that
/// no line writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sources<'p> {
    pub(super) sets: Option<Source<'p>>,
    pub(super) warmup: Option<Source<'p>>,
    pub(super) progression: Option<Source<'p>>,
    pub(super) description: Option<Source<'p>>,
}

impl<'p> Sources<'p> {
    /// The source of the set lists, or `None` for an exercise with no set
    /// lists.
    pub fn sets(&self) -> Option<Source<'p>> {
        self.sets
    }

    /// The source of the warmup, or `None` for the default warmup.
    pub fn warmup(&self) -> Option<Source<'p>> {
        self.warmup
    }

    /// The source of the progression, or `None` when no progression applies.
    pub fn progression(&self) -> Option<Source<'p>> {
        self.progression
    }

    /// The source of the description, or `None` for an exercise with no
    /// description.
    pub fn description(&self) -> Option<Source<'p>> {
        self.description
    }
}

#[derive(Clone, Copy)]
pub(super) struct Origin {
    line_index: LineIndex,
    is_reused: bool,
}

impl Origin {
    pub(super) fn written_on(line_index: LineIndex) -> Self {
        Self {
            line_index,
            is_reused: false,
        }
    }

    pub(super) fn through_reuse(self) -> Self {
        Self {
            is_reused: true,
            ..self
        }
    }

    pub(super) fn source<'p>(self, grid: &Grid<'p>, own: LineIndex) -> Source<'p> {
        let line = grid.lines[self.line_index].entry;
        if self.is_reused {
            Source::Reuse(line)
        } else if self.line_index == own {
            Source::Own(line)
        } else {
            Source::Exercise(line)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Source, Sources};
    use crate::testing::{check, exercises};

    fn shown(source: Option<Source<'_>>) -> String {
        let kind = match source {
            Some(Source::Own(_)) => "own",
            Some(Source::Exercise(_)) => "exercise",
            Some(Source::Reuse(_)) => "reuse",
            None => return "none".to_owned(),
        };
        let line = source.map(|source| source.line().span().start().line());
        format!("{kind} {}", line.expect("a source has a line"))
    }

    fn sources(source: &str) -> Vec<String> {
        let weeks = exercises(source, |exercise| {
            let Sources {
                sets,
                warmup,
                progression,
                description,
            } = *exercise.sources();
            format!(
                "{}: sets {}, warmup {}, progression {}, description {}",
                exercise.entry().header_text().trim(),
                shown(sets),
                shown(warmup),
                shown(progression),
                shown(description)
            )
        });
        let mut lines = Vec::new();
        for (days, week) in weeks.into_iter().zip(1..) {
            for (exercises, day) in days.into_iter().zip(1..) {
                lines.extend(exercises.iter().map(|text| format!("{week}.{day} {text}")));
            }
        }
        lines
    }

    #[test]
    fn a_value_on_the_exercises_own_line_comes_from_it_in_every_week() {
        check(
            sources,
            &[
                (
                    "# One\n## A\n// Brace.\nSquat[1-2] / 1x1 / warmup: 1x5 / progress: lp(5lb)\n# Two\n## A\n",
                    &[
                        "1.1 Squat[1-2]: sets own 4, warmup own 4, progression own 4, description own 4",
                        "2.1 Squat[1-2]: sets own 4, warmup own 4, progression own 4, description own 4",
                    ],
                ),
                (
                    "# One\n## A\n//\nSquat / 1x1 / warmup: none\n",
                    &["1.1 Squat: sets own 4, warmup own 4, progression none, description own 4"],
                ),
            ],
        );
    }

    #[test]
    fn a_value_that_another_line_of_the_exercise_writes_comes_from_that_line() {
        check(
            sources,
            &[
                (
                    "# One\n## A\n// Brace.\nSquat / 1x1 / warmup: 1x5\n# Two\n## A\nSquat / 2x2\n# Three\n## A\nSquat / 3x3 / progress: lp(5lb)\n",
                    &[
                        "1.1 Squat: sets own 4, warmup own 4, progression exercise 10, description own 4",
                        "2.1 Squat: sets own 7, warmup exercise 4, progression exercise 10, description exercise 4",
                        "3.1 Squat: sets own 10, warmup exercise 4, progression own 10, description exercise 4",
                    ],
                ),
                (
                    "# One\n## A\nSquat / 1x1\n## B\nSquat / 1x1 / warmup: none\n",
                    &[
                        "1.1 Squat: sets own 3, warmup exercise 5, progression none, description none",
                        "1.2 Squat: sets own 5, warmup own 5, progression none, description none",
                    ],
                ),
                (
                    "# One\n## A\n# Two\n## A\n// Brace.\nSquat / 1x1\n# Three\n## A\nSquat[1-3] / 2x2\n",
                    &[
                        "1.1 Squat[1-3]: sets own 9, warmup none, progression none, description exercise 6",
                        "2.1 Squat: sets own 6, warmup none, progression none, description own 6",
                        "3.1 Squat[1-3]: sets own 9, warmup none, progression none, description exercise 6",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_value_that_a_reuse_copies_comes_from_the_line_that_writes_it() {
        check(
            sources,
            &[
                (
                    "# One\n## A\n// Brace.\nSquat / 1x1 / warmup: 1x5 / progress: lp(5lb)\n// ...Squat\nLunge / ...Squat\n",
                    &[
                        "1.1 Squat: sets own 4, warmup own 4, progression own 4, description own 4",
                        "1.1 Lunge: sets reuse 4, warmup reuse 4, progression reuse 4, description reuse 4",
                    ],
                ),
                (
                    "# One\n## A\n// Brace.\nSquat / 1x1 / warmup: 1x5\n# Two\n## A\nSquat / 2x2\n// ...Squat\nLunge / ...Squat\n# Three\n## A\nSquat / 3x3 / progress: lp(5lb)\nLunge / 4x4\n",
                    &[
                        "1.1 Squat: sets own 4, warmup own 4, progression exercise 12, description own 4",
                        "2.1 Squat: sets own 7, warmup exercise 4, progression exercise 12, description exercise 4",
                        "2.1 Lunge: sets reuse 7, warmup reuse 4, progression reuse 12, description reuse 4",
                        "3.1 Squat: sets own 12, warmup exercise 4, progression own 12, description exercise 4",
                        "3.1 Lunge: sets own 13, warmup reuse 4, progression reuse 12, description reuse 4",
                    ],
                ),
                (
                    "# One\n## A\nSquat / 1x1\n## B\nSquat / ...Squat[1]\n",
                    &[
                        "1.1 Squat: sets own 3, warmup none, progression none, description none",
                        "1.2 Squat: sets reuse 3, warmup none, progression none, description none",
                    ],
                ),
                (
                    "# One\n## A\n## B\n// Brace.\nSquat[1-2] / 1x1\n# Two\n## A\n// ...Squat\nLunge / 1x1\n",
                    &[
                        "1.2 Squat[1-2]: sets own 5, warmup none, progression none, description own 5",
                        "2.1 Lunge: sets own 9, warmup none, progression none, description reuse 5",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_value_that_no_line_writes_or_that_an_error_loses_has_no_source() {
        check(
            sources,
            &[
                (
                    "# One\n## A\nSquat / 100lb\nLunge / ...Squat\nPlank / ...Deadlift\n",
                    &[
                        "1.1 Squat: sets none, warmup none, progression none, description none",
                        "1.1 Lunge: sets none, warmup none, progression none, description none",
                        "1.1 Plank: sets none, warmup none, progression none, description none",
                    ],
                ),
                (
                    "# One\n## A\n// ...Squat\nSquat / 1x1 / progress: lp(5lb)\n## B\n// ...Lunge\nSquat / 1x1 / progress: none\nLunge / 1x1\n",
                    &[
                        "1.1 Squat: sets own 4, warmup none, progression own 4, description none",
                        "1.2 Squat: sets own 7, warmup none, progression none, description none",
                        "1.2 Lunge: sets own 8, warmup none, progression none, description none",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_line_with_set_lists_of_its_own_and_a_reuse_is_the_source_of_its_sets() {
        check(
            sources,
            &[(
                "# One\n## A\nSquat / 1x1 / 100lb / warmup: 1x5\nLunge / 2x2 / ...Squat\nPlank / ...Squat / 50lb\n",
                &[
                    "1.1 Squat: sets own 3, warmup own 3, progression none, description none",
                    "1.1 Lunge: sets own 4, warmup reuse 3, progression none, description none",
                    "1.1 Plank: sets reuse 3, warmup reuse 3, progression none, description none",
                ],
            )],
        );
    }

    #[test]
    fn a_line_that_writes_the_progression_again_is_its_own_source_and_a_conflicting_one_isnt() {
        check(
            sources,
            &[
                (
                    "# One\n## A\nSquat / 1x1 / progress: lp(5lb)\n## B\nSquat / 1x1 / progress: lp( 5lb )\n## C\nSquat / 1x1 / progress: lp(10lb)\n",
                    &[
                        "1.1 Squat: sets own 3, warmup none, progression own 3, description none",
                        "1.2 Squat: sets own 5, warmup none, progression own 5, description none",
                        "1.3 Squat: sets own 7, warmup none, progression exercise 3, description none",
                    ],
                ),
                (
                    "# One\n## A\nSquat / 1x1 / progress: lp(5lb)\n## B\nSquat / 1x1 / progress: lp(5lb)\nLunge / ...Squat[2]\n",
                    &[
                        "1.1 Squat: sets own 3, warmup none, progression own 3, description none",
                        "1.2 Squat: sets own 5, warmup none, progression own 5, description none",
                        "1.2 Lunge: sets reuse 5, warmup none, progression reuse 3, description none",
                    ],
                ),
                (
                    "# One\n## A\n# Two\n## A\nSquat / 1x1 / progress: lp(5lb)\n# Three\n## A\nSquat[1-3] / 1x1 / progress: lp(10lb)\n",
                    &[
                        "1.1 Squat[1-3]: sets own 8, warmup none, progression exercise 5, description none",
                        "2.1 Squat: sets own 5, warmup none, progression own 5, description none",
                        "3.1 Squat[1-3]: sets own 8, warmup none, progression exercise 5, description none",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_progression_with_a_reused_script_comes_from_the_line_with_the_section() {
        check(
            sources,
            &[(
                "# One\n## A\nSquat / 1x1 / progress: custom() {~ go ~}\nLunge / 1x1 / progress: custom() { ...Squat }\n",
                &[
                    "1.1 Squat: sets own 3, warmup none, progression own 3, description none",
                    "1.1 Lunge: sets own 4, warmup none, progression own 4, description none",
                ],
            )],
        );
    }

    #[test]
    fn a_description_reuse_that_finds_no_line_comes_from_the_line_that_writes_it() {
        check(
            sources,
            &[(
                "# One\n## A\n// ...Plank\nSquat / 1x1\n# Two\n## A\nSquat / 1x1\n",
                &[
                    "1.1 Squat: sets own 4, warmup none, progression none, description own 4",
                    "2.1 Squat: sets own 7, warmup none, progression none, description exercise 4",
                ],
            )],
        );
    }
}
