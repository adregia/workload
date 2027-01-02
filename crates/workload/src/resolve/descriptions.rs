//! Assigns each placed exercise instance its description and resolves
//! description reuse directives (`// ...Name`).
//!
//! # Rules
//!
//! - **(observed)** Of a line's descriptions, those with no text at all don't
//!   count, a lone `// !` included. The exception is a line whose only
//!   description is an empty one: that's its description, of no text. A line
//!   with several descriptions that are all empty has none.
//!   **(pending)** Whether several empty descriptions stop an earlier week's
//!   description from carrying forward. Until then, they don't.
//! - **(doc)** A line's current description is the one marked with `!`.
//!   **(observed)** If none is marked, the first description is selected. If
//!   multiple descriptions are marked, the first marked one wins. (Our own
//!   choice.)
//!   **(pending)** Which of several marked descriptions upstream uses.
//! - **(observed)** An instance repeated from another week carries the
//!   description of the line it repeats. Writing a line directly in a week
//!   replaces the repeated instance there, including its description. When an
//!   instance's line has no description of its own, it inherits the description
//!   that the same exercise resolved to on the same-numbered day in the nearest
//!   earlier week (including anything that earlier week itself inherited).
//!   The search stops at a week that has no day of that number.
//! - **(observed)** A copy repeated into a week before its own line's week is
//!   excluded from that chain: later weeks inherit nothing from it, and it has
//!   the description that its line has in the line's own week, inherited or
//!   not.
//! - **(doc)** An empty description counts as the line's own: its text is
//!   empty in that week, and that propagates forward.
//! - **(doc)** A description of the form `// ...Name` reuses the description of
//!   the named exercise. **(observed)** That only happens when it's the line's
//!   only description that counts; next to another description it's text as
//!   written, marked or not. Inheritance runs first; each instance's reuse
//!   (whether written directly or inherited) is then looked up within that
//!   instance's week (or the week its bracket names), matching the label,
//!   name, and equipment like line identity.
//! - **(observed)** The day number in a description reuse's bracket counts
//!   the days that have the exercise, in day order, and not the days of the
//!   week: `[2]` is the second day that has the exercise, whichever day that
//!   is. (A set reuse counts the days of the week.)
//! - **(observed)** A description reuse also finds a copy repeated into a
//!   week that has no day of the copy's number. Such a copy counts after the
//!   days that the week has, and has the description that its own line
//!   writes. The same goes for a week past the program's last that the
//!   line's week range names (as `[1-5]` does in a program of 3 weeks, for
//!   weeks 4 and 5).
//! - **(observed)** A reuse that finds no line is no error: the description is
//!   then the reuse's text as written. A reuse that finds the exercise on
//!   several days takes the first of them.
//! - **(observed)** A reused description resolves to the description of the
//!   target instance (explicit or inherited), and to none when the target has
//!   none. If the target's description is itself a reuse (resolved or not),
//!   that's an error, and so is a reuse that finds its own line first. Both are
//!   reported at the first non-whitespace character of the reusing instance's
//!   exercise line, quoting its trimmed header. Each line is reported at most
//!   once, with the first week in which its reuse fails, and has no description
//!   there. (Our own choice for what's quoted and for reporting once.)
//! - **(observed)** Description reuse above a week or day line isn't resolved:
//!   there it's text. Even so, when a week's or day's description is one line
//!   of reuse syntax (after an optional `!`), the first exercise line below it
//!   is checked as if the reuse were its own, unless that line has a
//!   description: the two errors above apply to it, and it gets no description
//!   from the reuse. The description that counts is the day's, or else the
//!   week's for the week's first day.
//!   **(pending)** Whether that check reaches a repeated copy of the line in
//!   another week. Until then, it doesn't.

use std::collections::{HashMap, HashSet};

use super::repeats::{Grid, GridDay, Identity, LineIndex, PerInstance, PerLine, PlacedLine};
use super::reuse::{Described, Targets};
use super::sources::Origin;
use super::{ResolveExpected, current, line_error};
use crate::annotation::reuse_in_heading;
use crate::diagnostic::Diagnostic;
use crate::model::{Description, Entry};
use crate::scan::Trimmed;
use crate::{DescriptionContent, DescriptionReuse, Reuse};

#[derive(Clone, Copy)]
struct Written<'p> {
    content: Content<'p>,
    line_index: LineIndex,
}

#[derive(Clone, Copy)]
enum Content<'p> {
    Text(&'p str),
    Reuse(&'p DescriptionReuse),
}

#[derive(Clone, Copy)]
pub(super) struct ResolvedDescription<'p> {
    pub(super) text: Option<(&'p str, Origin)>,
    pub(super) reused_from: Option<LineIndex>,
}

pub(super) fn descriptions<'p>(
    grid: &Grid<'p>,
    targets: &Targets<'_>,
    errors: &mut Vec<Diagnostic>,
) -> PerInstance<ResolvedDescription<'p>> {
    let of_lines: PerLine<_> = (grid.lines.indexed())
        .map(|(line_index, placed)| {
            let content = own(placed.entry)?;
            Some(Written {
                content,
                line_index,
            })
        })
        .collect();
    let written = own_or_inherited(grid, &of_lines);
    let above: PerLine<_> = (grid.lines.iter())
        .map(|line| reuse_above_heading(grid, line))
        .collect();
    let mut reported = HashSet::new();
    let descriptions = grid.instances.indexed().map(|(index, instance)| {
        let line = &grid.lines[instance.line_index];
        let above = above[instance.line_index].as_ref();
        let above = above.filter(|_| instance.week_index == line.week_index);
        let origin = written[index].map(|written| Origin::written_on(written.line_index));
        // The instance's description is either a reuse or text, never both.
        let (reuse, text) = match written[index].map(|written| written.content) {
            Some(Content::Reuse(reuse)) => (Some(reuse), None),
            Some(Content::Text(text)) => (None, Some(text)),
            None => (None, None),
        };
        let without_reuse = |shown: Option<&'p str>| ResolvedDescription {
            text: shown.zip(origin),
            reused_from: None,
        };
        let Some(target) = reuse.map(DescriptionReuse::target).or(above) else {
            return without_reuse(text);
        };
        let Some(found) = targets.described(grid, instance, target) else {
            // A reuse that names nothing is shown as the text it's written as.
            return without_reuse(reuse.map(DescriptionReuse::text).or(text));
        };
        let (is_self, target_line, of_target) = match found {
            Described::Instance(described) => {
                let target_line = grid.instances[described].line_index;
                (described == index, target_line, written[described])
            }
            Described::UnplacedLine(line_index) => (false, line_index, of_lines[line_index]),
        };
        let reused = |copied| ResolvedDescription {
            text: copied,
            reused_from: Some(target_line),
        };
        let expected = match of_target {
            _ if is_self => ResolveExpected::TargetOtherThanSelf,
            Some(Written {
                content: Content::Reuse(_),
                ..
            }) => ResolveExpected::DescriptionWithoutReuse,
            Some(Written {
                content: Content::Text(described),
                line_index,
            }) if reuse.is_some() => {
                let through_reuse = Origin::written_on(line_index).through_reuse();
                return reused(Some((described, through_reuse)));
            }
            None if reuse.is_some() => return reused(None),
            // A reuse above the line's heading only checks the line.
            _ => return without_reuse(text),
        };
        if reported.insert(instance.line_index) {
            let header = line.entry.header_text().between_spaces();
            let week_index = Some(instance.week_index);
            errors.push(line_error(line.entry, header, expected, week_index));
        }
        without_reuse(None)
    });
    descriptions.collect()
}

/// The description that each instance has before any reuse is followed: its
/// line's own, or else the one that its exercise has on the same day number
/// in the nearest earlier week.
fn own_or_inherited<'p>(
    grid: &Grid<'p>,
    of_lines: &PerLine<Option<Written<'p>>>,
) -> PerInstance<Option<Written<'p>>> {
    // For each day number, the description that each exercise has there in
    // the nearest earlier week.
    let mut nearest: Vec<HashMap<Identity, Option<Written<'p>>>> = Vec::new();
    let mut written: PerInstance<_> = grid.instances.iter().map(|_| None).collect();
    let mut in_own_week: PerLine<_> = grid.lines.iter().map(|_| None).collect();
    for week in &grid.weeks {
        // A week with fewer days ends what the days it lacks hand down.
        nearest.resize_with(week.days.len(), HashMap::new);
        for index in week.days.iter().flat_map(GridDay::instances) {
            let instance = &grid.instances[index];
            let line = &grid.lines[instance.line_index];
            if instance.week_index < line.week_index {
                continue;
            }
            let of_day = &mut nearest[instance.day_index];
            let inherited = || of_day.get(&line.identity).copied()?;
            let of_instance = of_lines[instance.line_index].or_else(inherited);
            of_day.insert(line.identity, of_instance);
            written[index] = of_instance;
            if instance.week_index == line.week_index {
                in_own_week[instance.line_index] = of_instance;
            }
        }
    }
    // A copy repeated into a week before its line's own has what the line has
    // in its own week.
    for (index, instance) in grid.instances.indexed() {
        if instance.week_index < grid.lines[instance.line_index].week_index {
            written[index] = in_own_week[instance.line_index];
        }
    }
    written
}

/// The reuse that the description of the heading above a line parses as, when
/// the line is the first below that heading and has no description itself.
fn reuse_above_heading(grid: &Grid<'_>, line: &PlacedLine<'_>) -> Option<Reuse> {
    if !line.is_first_in_day || !line.entry.descriptions().is_empty() {
        return None;
    }
    let week = &grid.weeks[line.week_index];
    let of_day = week.days[line.day_index].heading.descriptions().first();
    let of_week = || (week.heading.descriptions().first()).filter(|_| line.day_index == 0);
    reuse_in_heading(text_of(of_day.or_else(of_week)?))
}

fn own(entry: &Entry) -> Option<Content<'_>> {
    let all = entry.descriptions();
    let counted: Vec<_> = (all.iter())
        .filter(|description| *description.content() != DescriptionContent::Empty)
        .collect();
    if let [only] = counted[..] {
        if let DescriptionContent::Reuse(reuse) = only.content() {
            return Some(Content::Reuse(reuse));
        }
    }
    let shown = match current(&counted, |description| description.is_current()) {
        Some(shown) => counted[shown],
        None => match all {
            [only] => only,
            _ => return None,
        },
    };
    Some(Content::Text(text_of(shown)))
}

pub(super) fn text_of(description: &Description) -> &str {
    match description.content() {
        DescriptionContent::Text(text) => text,
        DescriptionContent::Reuse(reuse) => reuse.text(),
        DescriptionContent::Empty => "",
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{check, exercises, resolved};

    #[test]
    fn empty_descriptions_count_only_when_alone() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\n//\nSquat / 1x1\n// !\nLunge / 1x1\n//\n\n// Brace.\nPlank / 1x1\n//\n\n//\nDeadlift / 1x1\n",
                &[
                    "1.1 Squat | 1x1 | // \"\"",
                    "1.1 Lunge | 1x1 | // \"\"",
                    "1.1 Plank | 1x1 | // \"Brace.\"",
                    "1.1 Deadlift | 1x1",
                ],
            )],
        );
    }

    #[test]
    fn the_current_description_is_the_first_marked_one_or_else_the_first() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\n// One.\n\n// Two.\nSquat / 1x1\n// One.\n\n//! Two.\n\n//! Three.\nLunge / 1x1\n",
                &[
                    "1.1 Squat | 1x1 | // \"One.\"",
                    "1.1 Lunge | 1x1 | // \"Two.\"",
                ],
            )],
        );
    }

    #[test]
    fn a_description_carries_to_later_weeks_on_the_same_day() {
        check(
            resolved,
            &[(
                "# One\n## A\n// Brace.\nSquat[1-2] / 1x1\n// Tall.\nLunge / 1x1\nPlank / 1x1\n## B\nLunge / 1x1\n# Two\n## A\nLunge / 1x1\n// Still.\nPlank / 1x1\n# Three\n## A\nSquat / 1x1\n//\nLunge / 1x1\n# Four\n## A\nLunge / 1x1\nPlank / 1x1\n",
                &[
                    "1.1 Squat[1-2] | 1x1 | // \"Brace.\"",
                    "1.1 Lunge | 1x1 | // \"Tall.\"",
                    "1.1 Plank | 1x1",
                    "1.2 Lunge | 1x1",
                    "2.1 Squat[1-2] | 1x1 | // \"Brace.\"",
                    "2.1 Lunge | 1x1 | // \"Tall.\"",
                    "2.1 Plank | 1x1 | // \"Still.\"",
                    "3.1 Squat | 1x1 | // \"Brace.\"",
                    "3.1 Lunge | 1x1 | // \"\"",
                    "4.1 Lunge | 1x1 | // \"\"",
                    "4.1 Plank | 1x1 | // \"Still.\"",
                ],
            )],
        );
    }

    #[test]
    fn a_sole_reuse_takes_the_description_of_the_named_exercise_in_its_week() {
        check(
            resolved,
            &[
                (
                    "# One\n## A\n// Brace.\nSquat / 1x1\n// ...Squat\nLunge[1-2] / 1x1\n// ...Squat\n\n// More.\nPlank / 1x1\n// ...Keg Toss\nDeadlift / 1x1\n// ...Chin Up\nPush Up / 1x1\nChin Up / 1x1\n# Two\n## A\n// Tall.\nSquat / 1x1\n## B\n// Other.\nSquat / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"Brace.\"",
                        "1.1 Lunge[1-2] | 1x1 | // \"Brace.\"",
                        "1.1 Plank | 1x1 | // \"...Squat\"",
                        "1.1 Deadlift | 1x1 | // \"...Keg Toss\"",
                        "1.1 Push Up | 1x1",
                        "1.1 Chin Up | 1x1",
                        "2.1 Squat | 1x1 | // \"Tall.\"",
                        "2.1 Lunge[1-2] | 1x1 | // \"Tall.\"",
                        "2.2 Squat | 1x1 | // \"Other.\"",
                    ],
                ),
                (
                    "# One\n## A\n// Brace.\nSquat / 1x1\n# Two\n## A\n// ...Squat[1:1]\nLunge / 1x1\n// ...Squat, dumbbell\nPlank / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"Brace.\"",
                        "2.1 Lunge | 1x1 | // \"Brace.\"",
                        "2.1 Plank | 1x1 | // \"...Squat, dumbbell\"",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_reuse_of_a_reuse_or_of_its_own_line_is_an_error_at_the_line() {
        check(
            resolved,
            &[
                (
                    "# One\n## A\n// ...Lunge\n  Squat[1-2] / 1x1\n// ...Plank\nLunge / 1x1\n// Brace.\nPlank / 1x1\n// ...Deadlift\nDeadlift / 1x1\n# Two\n## A\n",
                    &[
                        "1.1 Squat[1-2] | 1x1",
                        "1.1 Lunge | 1x1 | // \"Brace.\"",
                        "1.1 Plank | 1x1 | // \"Brace.\"",
                        "1.1 Deadlift | 1x1",
                        "2.1 Squat[1-2] | 1x1 | // \"...Lunge\"",
                        "4:2 in week 1 \"Squat[1-2]\" => Resolve(DescriptionWithoutReuse)",
                        "10:0 in week 1 \"Deadlift\" => Resolve(TargetOtherThanSelf)",
                    ],
                ),
                (
                    "# One\n## A\n// ...Deadlift\nDeadlift[1-2] / 1x1\n# Two\n## A\n",
                    &[
                        "1.1 Deadlift[1-2] | 1x1",
                        "2.1 Deadlift[1-2] | 1x1",
                        "4:0 in week 1 \"Deadlift[1-2]\" => Resolve(TargetOtherThanSelf)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_reuse_above_a_heading_is_checked_for_the_first_line_below_it() {
        check(
            resolved,
            &[
                (
                    "// ...Squat\n# One\n## A\nSquat / 1x1\nLunge / 1x1\n",
                    &[
                        "1 // Text(\"...Squat\")",
                        "1.1 Squat | 1x1",
                        "1.1 Lunge | 1x1",
                        "4:0 in week 1 \"Squat\" => Resolve(TargetOtherThanSelf)",
                    ],
                ),
                (
                    "# One\n// ...Lunge\n## A\n\nSquat / 1x1\n// ...Squat\nLunge / 1x1\n",
                    &[
                        "1.1 // Text(\"...Lunge\")",
                        "1.1 Squat | 1x1",
                        "1.1 Lunge | 1x1",
                        "5:0 in week 1 \"Squat\" => Resolve(DescriptionWithoutReuse)",
                    ],
                ),
                (
                    "# One\n//! ...Squat\n## A\n// Mine.\nSquat / 1x1\n## B\n// ...Squat\n// two lines\n## C\nSquat / 1x1\n",
                    &[
                        "1.1 // Text(\"! ...Squat\")",
                        "1.1 Squat | 1x1 | // \"Mine.\"",
                        "1.3 // Text(\"...Squat\\ntwo lines\")",
                        "1.3 Squat | 1x1",
                    ],
                ),
                (
                    "// ...Squat\n# One\n// Day text.\n## A\nSquat / 1x1\n// ...Plank\n# Two\n## A\nLunge / 1x1\n## B\nPlank / 1x1\n",
                    &[
                        "1 // Text(\"...Squat\")",
                        "1.1 // Text(\"Day text.\")",
                        "1.1 Squat | 1x1",
                        "2 // Text(\"...Plank\")",
                        "2.1 Lunge | 1x1",
                        "2.2 Plank | 1x1",
                    ],
                ),
                (
                    "// ...Keg Toss\n# One\n## A\nSquat[1-2] / 1x1\n// ...Squat\n# Two\n## A\n",
                    &[
                        "1 // Text(\"...Keg Toss\")",
                        "1.1 Squat[1-2] | 1x1",
                        "2 // Text(\"...Squat\")",
                        "2.1 Squat[1-2] | 1x1",
                    ],
                ),
            ],
        );
    }

    fn found(source: &str) -> Vec<String> {
        let weeks = exercises(source, |exercise| {
            let found = exercise.description_reused_from();
            let found = found.map_or("none".to_owned(), |entry| {
                format!("line {}", entry.span().start().line())
            });
            format!("{}: {found}", exercise.entry().header_text().trim())
        });
        weeks.into_iter().flatten().flatten().collect()
    }

    #[test]
    fn a_reuse_records_the_line_that_it_finds() {
        check(
            found,
            &[
                (
                    "# One\n## A\n// Brace.\nSquat / 1x1\nLunge / 1x1\n# Two\n## A\nSquat / 1x1\n// ...Squat\nPlank / 1x1\n// ...Squat[1:1]\nDeadlift / 1x1\n// ...Lunge[1:1]\nPush Up / 1x1\n",
                    &[
                        "Squat: none",
                        "Lunge: none",
                        "Squat: none",
                        "Plank: line 8",
                        "Deadlift: line 4",
                        "Push Up: line 5",
                    ],
                ),
                (
                    "# One\n## A\n## B\n// Brace.\nSquat[1-9] / 1x1\n# Two\n## A\n// ...Squat[2:1]\nLunge / 1x1\n// ...Squat[9:1]\nPlank / 1x1\n",
                    &["Squat[1-9]: none", "Lunge: line 5", "Plank: line 5"],
                ),
                (
                    "# One\n## A\n// ...Keg Toss\nSquat / 1x1\n// ...Squat\n\n// Brace.\nLunge / 1x1\n// ...Squat\nPlank / 1x1\n",
                    &["Squat: none", "Lunge: none", "Plank: none"],
                ),
            ],
        );
    }

    #[test]
    fn inheritance_stops_at_a_week_that_lacks_the_day() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\n## Day 2\n// note 8\nSquat / 1x8\n# Week 2\n## Day 1\n# Week 3\n## Day 1\n## Day 2\nSquat / 1x7\n",
                    &["1.2 Squat | 1x8 | // \"note 8\"", "3.2 Squat | 1x7"],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// note 8\nSquat / 1x8\n# Week 2\n## Day 1\n## Day 2\n# Week 3\n## Day 1\n## Day 2\nSquat / 1x7\n",
                    &[
                        "1.2 Squat | 1x8 | // \"note 8\"",
                        "3.2 Squat | 1x7 | // \"note 8\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// note 8\nSquat / 1x8\n# Week 2\n## Day 1\nBench Press / 1x1\n# Week 3\n## Day 1\nSquat / 1x7\n",
                    &[
                        "1.1 Squat | 1x8 | // \"note 8\"",
                        "2.1 Bench Press | 1x1",
                        "3.1 Squat | 1x7 | // \"note 8\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// note 8\nSquat / 1x8\n# Week 2\n## Day 1\n# Week 3\n## Day 1\n## Day 2\n# Week 4\n## Day 1\n## Day 2\nSquat / 1x7\n",
                    &["1.2 Squat | 1x8 | // \"note 8\"", "4.2 Squat | 1x7"],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// note 8\nSquat / 1x8\n# Week 2\n## Day 1\n// note 5\nSquat / 2x2\n# Week 3\n## Day 1\nSquat / 2x2\n## Day 2\nSquat / 1x7\n",
                    &[
                        "1.2 Squat | 1x8 | // \"note 8\"",
                        "2.1 Squat | 2x2 | // \"note 5\"",
                        "3.1 Squat | 2x2 | // \"note 5\"",
                        "3.2 Squat | 1x7",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_reuse_counts_the_days_that_have_the_exercise() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\n// one\nSquat / 1x1\n## Day 2\nDeadlift / 1x1\n## Day 3\n// three\nSquat / 1x1\n## Day 4\n// ...Squat[2]\nBench Press / 1x1\n// ...Squat[3]\nDeadlift / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"one\"",
                        "1.2 Deadlift | 1x1",
                        "1.3 Squat | 1x1 | // \"three\"",
                        "1.4 Bench Press | 1x1 | // \"three\"",
                        "1.4 Deadlift | 1x1 | // \"...Squat[3]\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// one\nSquat / 1x1\n## Day 2\nDeadlift / 1x1\n## Day 3\n// ...Squat[2]\nSquat / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"one\"",
                        "1.2 Deadlift | 1x1",
                        "1.3 Squat | 1x1",
                        "9:0 in week 1 \"Squat\" => Resolve(TargetOtherThanSelf)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// one\nSquat / 1x1\n## Day 2\nDeadlift / 1x1\n## Day 3\n// ...Squat[1]\nSquat / 1x1\n## Day 4\n// ...Squat[2]\nBench Press / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"one\"",
                        "1.2 Deadlift | 1x1",
                        "1.3 Squat | 1x1 | // \"one\"",
                        "1.4 Bench Press | 1x1",
                        "12:0 in week 1 \"Bench Press\" => Resolve(DescriptionWithoutReuse)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\nSquat / 3x12\n## Day 3\n// ...Squat\nBench Press / 3x11\n",
                    &[
                        "1.2 Squat | 3x12 | // \"about\"",
                        "1.3 Bench Press | 3x11 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\nSquat / 3x12\n## Day 3\n// ...Squat[1]\nBench Press / 3x11\n",
                    &[
                        "1.2 Squat | 3x12 | // \"about\"",
                        "1.3 Bench Press | 3x11 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\nSquat / 3x12\n## Day 3\n// ...Squat[2]\nBench Press / 3x11\n",
                    &[
                        "1.2 Squat | 3x12 | // \"about\"",
                        "1.3 Bench Press | 3x11 | // \"...Squat[2]\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\nSquat / 3x12\n## Day 3\n// ...Squat[1:1]\nBench Press / 3x11\n",
                    &[
                        "1.2 Squat | 3x12 | // \"about\"",
                        "1.3 Bench Press | 3x11 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\nSquat / 3x12\n## Day 3\n// ...Squat[1:2]\nBench Press / 3x11\n",
                    &[
                        "1.2 Squat | 3x12 | // \"about\"",
                        "1.3 Bench Press | 3x11 | // \"...Squat[1:2]\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n## Day 3\n// about\nSquat / 3x12\n## Day 4\n// ...Squat[3]\nBench Press / 3x11\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.3 Squat | 3x12 | // \"about\"",
                        "1.4 Bench Press | 3x11 | // \"...Squat[3]\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// w1d1\nSquat / 1x1\n## Day 2\n// w1d2\nSquat / 1x1\n# Week 2\n## Day 1\n// w2d1\nSquat / 1x1\n## Day 2\n// w2d2\nSquat / 1x1\n// ...Squat[1]\nBench Press / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"w1d1\"",
                        "1.2 Squat | 1x1 | // \"w1d2\"",
                        "2.1 Squat | 1x1 | // \"w2d1\"",
                        "2.2 Squat | 1x1 | // \"w2d2\"",
                        "2.2 Bench Press | 1x1 | // \"w2d1\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// w1d1\nSquat / 1x1\n## Day 2\n// w1d2\nSquat / 1x1\n# Week 2\n## Day 1\n// w2d1\nSquat / 1x1\n## Day 2\n// w2d2\nSquat / 1x1\n// ...Squat[2]\nBench Press / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"w1d1\"",
                        "1.2 Squat | 1x1 | // \"w1d2\"",
                        "2.1 Squat | 1x1 | // \"w2d1\"",
                        "2.2 Squat | 1x1 | // \"w2d2\"",
                        "2.2 Bench Press | 1x1 | // \"w2d2\"",
                    ],
                ),
                (
                    "# One\n## A\n// first\nSquat / 1x1\n## B\n// ...Squat[0]\nLunge / 1x1\n// ...Squat[0:1]\nRow / 1x1\n// ...Squat[2:1]\nCurl / 1x1\n// ...Plank\nDip / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"first\"",
                        "1.2 Lunge | 1x1 | // \"...Squat[0]\"",
                        "1.2 Row | 1x1 | // \"...Squat[0:1]\"",
                        "1.2 Curl | 1x1 | // \"...Squat[2:1]\"",
                        "1.2 Dip | 1x1 | // \"...Plank\"",
                        "9:0 \"Row\" => Resolve(KnownExercise)",
                        "11:0 \"Curl\" => Resolve(KnownExercise)",
                        "13:0 \"Dip\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_reuse_finds_a_copy_in_a_week_that_lacks_its_day() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\n## Day 2\nSquat[1-3] / 3x12\n# Week 2\n## Day 1\n# Week 3\n## Day 1\n// ...Squat\nBench Press / 3x11\n",
                    &["1.2 Squat[1-3] | 3x12", "3.1 Bench Press | 3x11"],
                ),
                (
                    "# Week 1\n## Day 1\n// ...Squat\nBench Press / 3x11\n# Week 2\n## Day 1\n# Week 3\n## Day 1\n## Day 2\n// about\nSquat[1-3] / 3x12\n",
                    &[
                        "1.1 Bench Press | 3x11 | // \"about\"",
                        "3.2 Squat[1-3] | 3x12 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// one\nSquat / 1x1\n## Day 2\n// two\nSquat[1-2] / 3x12\n## Day 3\n// three\nSquat[1-2] / 3x12\n# Week 2\n## Day 1\n// ...Squat\nBench Press / 3x11\n",
                    &[
                        "1.1 Squat | 1x1 | // \"one\"",
                        "1.2 Squat[1-2] | 3x12 | // \"two\"",
                        "1.3 Squat[1-2] | 3x12 | // \"three\"",
                        "2.1 Bench Press | 3x11 | // \"two\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// one\nSquat / 1x1\n## Day 2\n// two\nSquat[1-2] / 3x12\n# Week 2\n## Day 1\n// ...Squat\nBench Press / 3x11\n// zero\nSquat / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"one\"",
                        "1.2 Squat[1-2] | 3x12 | // \"two\"",
                        "2.1 Bench Press | 3x11 | // \"zero\"",
                        "2.1 Squat | 1x1 | // \"zero\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// ...Deadlift\nSquat[1-2] / 3x12\n# Week 2\n## Day 1\n// ...Squat\nBench Press / 3x11\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat[1-2] | 3x12",
                        "2.1 Bench Press | 3x11",
                        "10:0 in week 2 \"Bench Press\" => Resolve(DescriptionWithoutReuse)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\nSquat[1-2] / 3x12\n# Week 2\n## Day 1\n// ...Squat\nSquat / 3x11\n",
                    &[
                        "1.2 Squat[1-2] | 3x12 | // \"about\"",
                        "2.1 Squat | 3x11",
                        "9:0 in week 2 \"Squat\" => Resolve(TargetOtherThanSelf)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\nSquat[1-2] / 3x12\n# Week 2\n// ...Squat\n## Day 1\nBench Press / 3x11\n",
                    &[
                        "1.2 Squat[1-2] | 3x12 | // \"about\"",
                        "2.1 // Text(\"...Squat\")",
                        "2.1 Bench Press | 3x11",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat / 1x1\n# Week 2\n## Day 1\n// ...Squat\nBench Press / 1x1\n# Week 3\n## Day 1\nDeadlift / 1x1\n## Day 2\nSquat[2-3] / 2x2\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat | 1x1 | // \"about\"",
                        "2.1 Bench Press | 1x1",
                        "3.1 Deadlift | 1x1",
                        "3.2 Squat[2-3] | 2x2",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// one\nSquat[1-2] / 1x1\n## Day 2\n// two\nSquat[1-2] / 1x1\n# Week 2\n## Day 1\n// ...Squat[2]\nBench Press / 1x1\n// ...Squat[3]\nDeadlift / 1x1\n",
                    &[
                        "1.1 Squat[1-2] | 1x1 | // \"one\"",
                        "1.2 Squat[1-2] | 1x1 | // \"two\"",
                        "2.1 Squat[1-2] | 1x1 | // \"one\"",
                        "2.1 Bench Press | 1x1 | // \"two\"",
                        "2.1 Deadlift | 1x1 | // \"...Squat[3]\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat[1-2] / 1x1 / used: none\n# Week 2\n## Day 1\n// ...Squat\nBench Press / 1x1\n",
                    &["1.1 Deadlift | 1x1", "2.1 Bench Press | 1x1 | // \"about\""],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat[1-2] / 1x1\n# Week 2\n## Day 1\n// other\nSquat / 1x1\n// ...Squat[2]\nBench Press / 1x1\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat[1-2] | 1x1 | // \"about\"",
                        "2.1 Squat | 1x1 | // \"other\"",
                        "2.1 Bench Press | 1x1 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat[1-2] / 1x1\n## Day 3\n// later\nSquat[1-2] / 1x1\n# Week 2\n## Day 1\n// ...Squat[2]\nBench Press / 1x1\n## Day 2\nSquat / 2x2\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat[1-2] | 1x1 | // \"about\"",
                        "1.3 Squat[1-2] | 1x1 | // \"later\"",
                        "2.1 Bench Press | 1x1 | // \"later\"",
                        "2.2 Squat | 2x2 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat[1-2] / 1x1\n# Week 2\n// ...Squat\n## Day 1\n// ...Squat\nBench Press / 1x1\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat[1-2] | 1x1 | // \"about\"",
                        "2.1 // Text(\"...Squat\")",
                        "2.1 Bench Press | 1x1 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat[1-3] / 3x12\n# Week 2\n## Day 1\nDeadlift / 1x1\n# Week 3\n## Day 1\n// ...Squat\nBench Press / 3x11\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat[1-3] | 3x12 | // \"about\"",
                        "2.1 Deadlift | 1x1",
                        "3.1 Bench Press | 3x11 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat[1-3] / 3x12\n# Week 2\n## Day 1\nDeadlift / 1x1\n# Week 3\n## Day 1\n// ...Squat[2]\nBench Press / 3x11\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat[1-3] | 3x12 | // \"about\"",
                        "2.1 Deadlift | 1x1",
                        "3.1 Bench Press | 3x11 | // \"...Squat[2]\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat[1-3] / 3x12\n# Week 2\n## Day 1\nDeadlift / 1x1\n# Week 3\n## Day 1\n// ...Squat[1:2]\nBench Press / 3x11\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat[1-3] | 3x12 | // \"about\"",
                        "2.1 Deadlift | 1x1",
                        "3.1 Bench Press | 3x11 | // \"...Squat[1:2]\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat[1-3] / 3x12\n# Week 2\n## Day 1\nDeadlift / 1x1\n# Week 3\n## Day 1\n// ...Squat[2:1]\nBench Press / 3x11\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat[1-3] | 3x12 | // \"about\"",
                        "2.1 Deadlift | 1x1",
                        "3.1 Bench Press | 3x11 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\ntop: Squat[1-3] / 3x12\n# Week 2\n## Day 1\n# Week 3\n## Day 1\n// ...top: Squat\nBench Press / 3x11\n",
                    &[
                        "1.2 top: Squat[1-3] | 3x12 | // \"about\"",
                        "3.1 Bench Press | 3x11 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\ntop: Squat[1-3] / 3x12\n# Week 2\n## Day 1\n# Week 3\n## Day 1\n// ...Squat\nBench Press / 3x11\n",
                    &[
                        "1.2 top: Squat[1-3] | 3x12 | // \"about\"",
                        "3.1 Bench Press | 3x11 | // \"...Squat\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\n// about\nSquat, dumbbell[1-3] / 3x12\n# Week 2\n## Day 1\n# Week 3\n## Day 1\n// ...Squat\nBench Press / 3x11\n",
                    &[
                        "1.2 Squat, dumbbell[1-3] | 3x12 | // \"about\"",
                        "3.1 Bench Press | 3x11 | // \"...Squat\"",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn inheritance_goes_by_the_number_of_the_day() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\n// one\nSquat / 1x1\n## Day 2\n// two\nSquat / 1x1\n# Week 2\n## Day 1\nDeadlift / 1x1\n## Day 2\nSquat / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"one\"",
                        "1.2 Squat | 1x1 | // \"two\"",
                        "2.1 Deadlift | 1x1",
                        "2.2 Squat | 1x1 | // \"two\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\n// about\nSquat[1-2] / 1x1\n# Week 2\n## Day 1\nDeadlift / 1x1\n# Week 3\n## Day 1\nDeadlift / 1x1\n## Day 2\nSquat / 2x2\n",
                    &[
                        "1.1 Deadlift | 1x1",
                        "1.2 Squat[1-2] | 1x1 | // \"about\"",
                        "2.1 Deadlift | 1x1",
                        "3.1 Deadlift | 1x1",
                        "3.2 Squat | 2x2",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// one\nSquat / 1x1\n## Day 2\n// two\nSquat / 1x1\n# Week 2\n## Day 1\nSquat / 1x1\n## Day 2\n// ...Squat[1]\nBench Press / 1x1\n// ...Squat[1:2]\nDeadlift / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | // \"one\"",
                        "1.2 Squat | 1x1 | // \"two\"",
                        "2.1 Squat | 1x1 | // \"one\"",
                        "2.2 Bench Press | 1x1 | // \"one\"",
                        "2.2 Deadlift | 1x1 | // \"two\"",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_reuse_finds_a_copy_in_a_week_past_the_last() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\n// about\nSquat[1-3] / 1x1\nBench Press / 1x1\n## Day 2\n// ...Squat[3:1]\nDeadlift / 1x1\n// ...Squat[4:1]\nPull Up / 1x1\n// ...Squat[2:1]\nOverhead Press / 1x1\n",
                    &[
                        "1.1 Squat[1-3] | 1x1 | // \"about\"",
                        "1.1 Bench Press | 1x1",
                        "1.2 Deadlift | 1x1 | // \"about\"",
                        "1.2 Pull Up | 1x1 | // \"...Squat[4:1]\"",
                        "1.2 Overhead Press | 1x1 | // \"about\"",
                        "10:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "12:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// ...Squat[2:1]\nSquat[1-2] / 1x1\n",
                    &[
                        "1.1 Squat[1-2] | 1x1",
                        "4:0 in week 1 \"Squat[1-2]\" => Resolve(DescriptionWithoutReuse)",
                    ],
                ),
                (
                    "# One\n## A\n// about\nSquat[1-3] / 1x1\n// later\nLunge[2-3] / 1x1\n## B\n// second\nSquat[2-4] / 1x1\n// ...Squat[3:2]\nRow / 1x1\n// ...Squat[3:3]\nCurl / 1x1\n// ...Lunge[1:1]\nDip / 1x1\n// ...Squat[4:1]\nPlank / 1x1\n",
                    &[
                        "1.1 Squat[1-3] | 1x1 | // \"about\"",
                        "1.1 Lunge[2-3] | 1x1 | // \"later\"",
                        "1.2 Squat[2-4] | 1x1 | // \"second\"",
                        "1.2 Row | 1x1 | // \"second\"",
                        "1.2 Curl | 1x1 | // \"...Squat[3:3]\"",
                        "1.2 Dip | 1x1 | // \"later\"",
                        "1.2 Plank | 1x1 | // \"second\"",
                        "11:0 \"Row\" => Resolve(KnownExercise)",
                        "13:0 \"Curl\" => Resolve(KnownExercise)",
                        "15:0 \"Dip\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_copy_in_an_earlier_week_is_excluded_from_inheritance() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\n# Week 2\n## Day 1\nBench Press / 1x1\n# Week 3\n## Day 1\n// about\nBench Press[1-3] / 1x4\n",
                    &[
                        "1.1 Bench Press[1-3] | 1x4 | // \"about\"",
                        "2.1 Bench Press | 1x1",
                        "3.1 Bench Press[1-3] | 1x4 | // \"about\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n# Week 2\n## Day 1\nBench Press / 1x1\n# Week 3\n## Day 1\n// ...Deadlift\nBench Press[1-3] / 1x4\n",
                    &[
                        "1.1 Bench Press[1-3] | 1x4 | // \"...Deadlift\"",
                        "2.1 Bench Press | 1x1",
                        "3.1 Bench Press[1-3] | 1x4 | // \"...Deadlift\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// ...Deadlift\nBench Press / 1x1\n# Week 2\n## Day 1\nBench Press / 1x1\n",
                    &[
                        "1.1 Bench Press | 1x1 | // \"...Deadlift\"",
                        "2.1 Bench Press | 1x1 | // \"...Deadlift\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// one\nBench Press / 1x1\n# Week 2\n## Day 1\n# Week 3\n## Day 1\nBench Press / 1x1\n# Week 4\n## Day 1\n// four\nBench Press[2-4] / 1x4\n",
                    &[
                        "1.1 Bench Press | 1x1 | // \"one\"",
                        "2.1 Bench Press[2-4] | 1x4 | // \"four\"",
                        "3.1 Bench Press | 1x1 | // \"one\"",
                        "4.1 Bench Press[2-4] | 1x4 | // \"four\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n// one\nBench Press / 1x1\n# Week 2\n## Day 1\n# Week 3\n## Day 1\nBench Press[2-3] / 1x4\n",
                    &[
                        "1.1 Bench Press | 1x1 | // \"one\"",
                        "2.1 Bench Press[2-3] | 1x4 | // \"one\"",
                        "3.1 Bench Press[2-3] | 1x4 | // \"one\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n# Week 2\n## Day 1\n// two\nBench Press / 1x1\n# Week 3\n## Day 1\nBench Press[1-3] / 1x4\n# Week 4\n## Day 1\nBench Press / 2x2\n",
                    &[
                        "1.1 Bench Press[1-3] | 1x4 | // \"two\"",
                        "2.1 Bench Press | 1x1 | // \"two\"",
                        "3.1 Bench Press[1-3] | 1x4 | // \"two\"",
                        "4.1 Bench Press | 2x2 | // \"two\"",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n# Week 2\n## Day 1\n# Week 3\n## Day 1\n// three\nBench Press[1-4] / 1x4\n# Week 4\n## Day 1\n# Week 5\n## Day 1\nBench Press / 2x2\n",
                    &[
                        "1.1 Bench Press[1-4] | 1x4 | // \"three\"",
                        "2.1 Bench Press[1-4] | 1x4 | // \"three\"",
                        "3.1 Bench Press[1-4] | 1x4 | // \"three\"",
                        "4.1 Bench Press[1-4] | 1x4 | // \"three\"",
                        "5.1 Bench Press | 2x2 | // \"three\"",
                    ],
                ),
            ],
        );
    }
}
