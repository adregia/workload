//! Resolves set reuse for each placed instance, producing its set lists with
//! all section-wide overrides applied. Its target lookup is also shared by
//! reused scripts and descriptions.
//!
//! # Rules
//!
//! - **(observed)** Reuse is resolved per placed instance in that copy's week,
//!   after repeats have been placed. A reuse names one exercise by its label,
//!   name, and equipment, matched like line identity: `...Bench Press` means
//!   the default equipment, so it doesn't find `Bench Press, dumbbell`. A line
//!   with several variants is never found by one of its names.
//! - **(doc)** An unbracketed reuse searches all days of the same week;
//!   `[day]` searches that day of the same week, and `[week:day]` searches
//!   that day of the specified week. **(observed)** Consequently, `[week:day]`
//!   resolves to the same line for every repeated copy.
//! - **(observed)** In the bracket, `_` means the copy's own week or any day:
//!   `[_:2]` searches day 2 of the copy's week, `[1:_]` searches all days of
//!   week 1, and `[_]` and `[_:_]` search like an unbracketed reuse.
//! - **(observed)** For an unbracketed reuse, matching lines on
//!   more than one day of the week is an error that expects a day (or week and
//!   day) selector. Bracketed reuses specify a single day, so ambiguity across
//!   days can't occur there.
//! - **(observed)** A line counts as a match for its own reuse. So a line that
//!   reuses its own exercise with no selector finds itself next to the same
//!   exercise on other days, which is the error above, and a line that finds
//!   only itself is an error too.
//! - **(observed)** A reuse that finds no target line is an error, as is one
//!   whose target line has a reuse of its own. Diagnostics are tested in this
//!   exact order: no matching line, matches on multiple days, the line itself,
//!   and a target with its own reuse. (Our own choice for the order.)
//! - **(observed)** When a line has two reuses, the last is used, and the
//!   earlier ones aren't looked up.
//! - **(observed)** Reuse errors point to the `...` of the line's first reuse
//!   (quoting that reuse with surrounding whitespace and line continuations
//!   trimmed) and name the week of the failing copy. Each written line reports
//!   at most one error, for the first week in which its reuse fails. (Our own
//!   choice for reporting once.) A line whose reuse fails remains on its day,
//!   reuses nothing, and keeps only its own set lists.
//! - Missing-target errors are suppressed when the referenced name belongs to
//!   an unplaced line (one with a header syntax error or missing week/day
//!   headings), since that line already carries its own error. For a line with
//!   a header syntax error, candidate names are extracted by splitting its
//!   header text on `,`, `\`, `:`, and characters disallowed in names. (Our
//!   own choice.)
//! - Otherwise, a missing-target error identifies the invalid component of the
//!   reuse: a `[week:day]` naming an out-of-range week expects a valid week; a
//!   `[week:day]` or `[day]` (in the copy's week) naming an out-of-range day
//!   expects a valid day in that week; anything else expects a matching target
//!   line. Weeks and days follow resolved 1-based numbering, so week 0 and day
//!   0 don't exist. **(observed)** for the line and column of each. (Our own
//!   choice for telling them apart.)
//! - **(observed)** A line that specifies both a reuse and its own set lists
//!   keeps its own set lists instead of the reused ones. The target's
//!   section-wide values still reach those set lists, as described below.
//! - **(doc)** A template line (`used: none`) is searchable like any other
//!   line, even though it's omitted from resolved days.
//! - **(observed)** The set lists of a line whose reuse resolved are either its
//!   own or the target's as written, with two layers of section-wide values
//!   applied to them. The target line's values supply a set only with what its
//!   group doesn't specify itself: a weight (also to a group with a
//!   percentage), a percentage (to a group with no load), an RPE, a set timer,
//!   a rest, and `auto`, while whether a set asks for its weight stays the
//!   group's. A group's own set timer keeps its seconds, and counts up when
//!   either it or the target's section-wide timer has a `+`. On its own line,
//!   the target's section-wide values replace what its groups specify, so a
//!   reusing line can differ from its target there. The reusing line's own
//!   section-wide values then replace all of that, wherever they're written
//!   relative to the reuse. The `sets` module documents how section-wide values
//!   combine.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::repeats::{Grid, Identity, Instance, InstanceIndex, LineIndex, PerInstance, PerLine};
use super::sources::Origin;
use super::{ExerciseKey, ExerciseList, ResolveExpected, fold, section_error, widen};
use crate::diagnostic::Diagnostic;
use crate::header::NOT_IN_LABEL;
use crate::model::{Entry, Program, Section};
use crate::sets::SectionWideValues;
use crate::{Reuse, SectionKind, SetList};

/// What an instance has once its set reuse is resolved.
pub(super) struct Reused {
    /// The instance whose sets it reuses, if it reuses any.
    pub(super) target: Option<InstanceIndex>,
    pub(super) set_lists: Arc<[SetList]>,
    pub(super) origin: Option<Origin>,
}

pub(super) fn resolve(
    grid: &Grid<'_>,
    targets: &Targets<'_>,
    errors: &mut Vec<Diagnostic>,
) -> PerInstance<Reused> {
    let lines: PerLine<_> = (grid.lines.iter())
        .map(|line| LineValues::new(line.entry))
        .collect();
    let mut reported = HashSet::new();
    // The set lists of each reusing line with each line it reuses, so that
    // the instances of the pair share one copy.
    let mut combined = HashMap::new();
    let resolved = grid.instances.indexed().map(|(index, instance)| {
        let line = &lines[instance.line_index];
        let found = line.reuse.map(|(section, reuse)| {
            let named = targets.on_one_day(grid, index, reuse);
            let usable = named.and_then(|target| {
                if target == index {
                    Lookup::Failed(ResolveExpected::TargetOtherThanSelf)
                } else if lines[grid.instances[target].line_index].reuse.is_some() {
                    Lookup::Failed(ResolveExpected::TargetWithoutReuse)
                } else {
                    Lookup::Found(target)
                }
            });
            (section, usable)
        });
        let target = match found {
            Some((_, Lookup::Found(target))) => Some(target),
            Some((section, Lookup::Failed(expected))) => {
                if reported.insert(instance.line_index) {
                    errors.push(section_error(section, expected, Some(instance.week_index)));
                }
                None
            }
            _ => None,
        };
        let own = line.origin(instance.line_index);
        let (set_lists, origin) = match target {
            Some(target) => {
                let target_line_index = grid.instances[target].line_index;
                let target_line = &lines[target_line_index];
                let with_target = || line.sets.reusing(&target_line.sets).into();
                let shared = combined.entry((instance.line_index, target_line_index));
                let of_target = target_line.origin(target_line_index);
                let origin = own.or(of_target.map(Origin::through_reuse));
                (Arc::clone(shared.or_insert_with(with_target)), origin)
            }
            None => (Arc::clone(&line.set_lists), own),
        };
        Reused {
            target,
            set_lists,
            origin,
        }
    });
    resolved.collect()
}

struct LineValues<'p> {
    reuse: Option<(&'p Section, &'p Reuse)>,
    sets: LineSets,
    set_lists: Arc<[SetList]>,
}

impl<'p> LineValues<'p> {
    fn new(entry: &'p Entry) -> Self {
        let sets = LineSets::of(entry.sections().iter().map(Section::kind));
        let first = reuses(entry).next().map(|(section, _)| section);
        let in_effect = reuse_in_effect(entry.sections().iter().map(Section::kind));
        Self {
            reuse: first.zip(in_effect.map(|(_, reuse)| reuse)),
            set_lists: sets.own().into(),
            sets,
        }
    }

    fn origin(&self, line_index: LineIndex) -> Option<Origin> {
        let has_own = self.sets.has_own();
        has_own.then(|| Origin::written_on(line_index))
    }
}

pub(crate) struct LineSets {
    written: Vec<SetList>,
    section_wide: SectionWideValues,
}

impl LineSets {
    pub(crate) fn of<'a>(sections: impl Iterator<Item = &'a SectionKind>) -> Self {
        let mut written = Vec::new();
        let mut overrides = Vec::new();
        for kind in sections {
            match kind {
                SectionKind::Sets(list) => {
                    written.push(list.clone());
                    overrides.extend(list.section_wide().iter().map(Vec::as_slice));
                }
                SectionKind::Overrides(values) => {
                    overrides.extend(values.groups().iter().map(Vec::as_slice));
                }
                _ => {}
            }
        }
        Self {
            written,
            section_wide: SectionWideValues::new(overrides.into_iter()),
        }
    }

    pub(crate) fn own(&self) -> Vec<SetList> {
        let mut set_lists = self.written.clone();
        self.section_wide.apply(&mut set_lists);
        set_lists
    }

    pub(crate) fn reusing(&self, target: &Self) -> Vec<SetList> {
        let written = if self.written.is_empty() {
            &target.written
        } else {
            &self.written
        };
        let mut set_lists = written.clone();
        target.section_wide.fill(&mut set_lists);
        self.section_wide.apply(&mut set_lists);
        set_lists
    }

    pub(crate) fn has_own(&self) -> bool {
        !self.written.is_empty()
    }
}

/// An exercise in one week of the grid.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct InWeek {
    week_index: usize,
    identity: Identity,
}

pub(super) struct Targets<'a> {
    exercises: &'a ExerciseList,
    /// The instances of each exercise in each week, in day order.
    by_week: HashMap<InWeek, Vec<InstanceIndex>>,
    /// What a description reuse finds for each exercise in each week: the
    /// instances, and then the copies that the week has no day for.
    described_by_week: HashMap<InWeek, Vec<Described>>,
    /// For each exercise, its lines whose week range ends past the program's
    /// last week, in day order.
    past_last_week: HashMap<Identity, Vec<LineIndex>>,
    /// What [`Targets::in_week_past_last`] found for an exercise and week.
    found_past_last_week: RefCell<HashMap<InWeek, Vec<LineIndex>>>,
    /// The names in lines that aren't placed: lines in unheaded weeks and
    /// days, and lines whose header has a syntax error.
    names_not_placed: HashSet<String>,
}

/// What a description reuse finds: an instance, or the line of a copy that
/// its week has no day for.
#[derive(Clone, Copy)]
pub(super) enum Described {
    Instance(InstanceIndex),
    UnplacedLine(LineIndex),
}

pub(super) enum Lookup<T> {
    Found(T),
    Failed(ResolveExpected),
    /// Nothing was found, and a line that isn't placed has the name, so that
    /// line's own error explains it and no other is reported.
    ExplainedByUnplacedLine,
}

impl<T> Lookup<T> {
    pub(super) fn and_then<U>(self, next: impl FnOnce(T) -> Lookup<U>) -> Lookup<U> {
        match self {
            Self::Found(found) => next(found),
            Self::Failed(expected) => Lookup::Failed(expected),
            Self::ExplainedByUnplacedLine => Lookup::ExplainedByUnplacedLine,
        }
    }
}

impl<'a> Targets<'a> {
    pub(super) fn new(program: &Program, grid: &Grid<'_>, exercises: &'a ExerciseList) -> Self {
        let mut by_week: HashMap<_, Vec<InstanceIndex>> = HashMap::new();
        for (index, instance) in grid.instances.indexed() {
            let key = InWeek {
                week_index: instance.week_index,
                identity: grid.identity(index),
            };
            by_week.entry(key).or_default().push(index);
        }
        for found in by_week.values_mut() {
            found.sort_by_key(|&index| grid.instances[index].day_index);
        }
        let mut described_by_week: HashMap<_, Vec<Described>> = (by_week.iter())
            .map(|(&key, found)| {
                (
                    key,
                    found.iter().copied().map(Described::Instance).collect(),
                )
            })
            .collect();
        let mut unplaced: Vec<_> = grid.unplaced.iter().collect();
        unplaced.sort_by_key(|copy| copy.day_index);
        for copy in unplaced {
            let key = InWeek {
                week_index: copy.week_index,
                identity: grid.lines[copy.line_index].identity,
            };
            let found = described_by_week.entry(key).or_default();
            found.push(Described::UnplacedLine(copy.line_index));
        }
        let mut past_last_week: HashMap<_, Vec<LineIndex>> = HashMap::new();
        for (index, line) in grid.lines.indexed() {
            let range = line.header.position().and_then(|position| position.weeks());
            if range.is_some_and(|range| widen(range.last()) > grid.weeks.len()) {
                past_last_week.entry(line.identity).or_default().push(index);
            }
        }
        for lines in past_last_week.values_mut() {
            lines.sort_by_key(|&index| grid.lines[index].day_index);
        }
        Self {
            exercises,
            by_week,
            described_by_week,
            past_last_week,
            found_past_last_week: RefCell::default(),
            names_not_placed: names_not_placed(program),
        }
    }

    /// The `nth` line of an exercise whose week range reaches a week past the
    /// program's last, counting one line for each day number, in day order.
    /// A description reuse finds it there.
    fn in_week_past_last(
        &self,
        grid: &Grid<'_>,
        identity: Identity,
        week_index: usize,
        nth: usize,
    ) -> Option<LineIndex> {
        let lines = self.past_last_week.get(&identity)?;
        let mut found = self.found_past_last_week.borrow_mut();
        let key = InWeek {
            week_index,
            identity,
        };
        let found = found.entry(key).or_insert_with(|| {
            let mut one_for_each_day: Vec<LineIndex> = Vec::new();
            for &index in lines {
                let line = &grid.lines[index];
                let range = line.header.position().and_then(|position| position.weeks());
                let reaches = range.is_some_and(|range| {
                    let weeks = widen(range.first()).saturating_sub(1)..widen(range.last());
                    weeks.contains(&week_index)
                });
                let last = one_for_each_day
                    .last()
                    .map(|&last| grid.lines[last].day_index);
                if reaches && last != Some(line.day_index) {
                    one_for_each_day.push(index);
                }
            }
            one_for_each_day
        });
        found.get(nth).copied()
    }

    /// What a description reuse written on `from` names. The number in its
    /// bracket counts the days that have the exercise, in day order, with the
    /// days that the week lacks last.
    pub(super) fn described(
        &self,
        grid: &Grid<'_>,
        from: &Instance,
        reuse: &Reuse,
    ) -> Option<Described> {
        let week_index = reuse.week().map_or(Some(from.week_index), index_of)?;
        let Lookup::Found(identity) = self.exercise(grid, reuse) else {
            return None;
        };
        let nth = reuse.day().map_or(Some(0), index_of)?;
        if week_index >= grid.weeks.len() {
            let found = self.in_week_past_last(grid, identity, week_index, nth);
            return found.map(Described::UnplacedLine);
        }
        let key = InWeek {
            week_index,
            identity,
        };
        let found = self.described_by_week.get(&key)?;
        found.get(nth).copied()
    }

    /// The exercise that a reuse names, if any line in the program is one.
    pub(super) fn exercise(&self, grid: &Grid<'_>, reuse: &Reuse) -> Lookup<Identity> {
        let key = ExerciseKey::of_one(
            reuse.label(),
            reuse.name(),
            reuse.equipment(),
            self.exercises,
        );
        match grid.identity_of(&key) {
            Some(identity) => Lookup::Found(identity),
            None => self.missing(ResolveExpected::ReuseTarget, reuse),
        }
    }

    /// The instances that a reuse written on `from` names, one for each day
    /// that has one, in day order.
    fn on_each_day(&self, grid: &Grid<'_>, from: &Instance, reuse: &Reuse) -> &[InstanceIndex] {
        let week_index = reuse.week().map_or(Some(from.week_index), index_of);
        let identity = match self.exercise(grid, reuse) {
            Lookup::Found(identity) => Some(identity),
            _ => None,
        };
        let key = week_index
            .zip(identity)
            .map(|(week_index, identity)| InWeek {
                week_index,
                identity,
            });
        let found = key.and_then(|key| self.by_week.get(&key));
        let found = found.map_or(&[][..], Vec::as_slice);
        match reuse.day() {
            Some(day) => {
                let at = index_of(day).and_then(|day_index| {
                    let at = found
                        .binary_search_by_key(&day_index, |&index| grid.instances[index].day_index);
                    at.ok()
                });
                at.map_or(&[][..], |at| &found[at..=at])
            }
            None => found,
        }
    }

    pub(super) fn on_one_day(
        &self,
        grid: &Grid<'_>,
        from_index: InstanceIndex,
        reuse: &Reuse,
    ) -> Lookup<InstanceIndex> {
        let from = &grid.instances[from_index];
        match *self.on_each_day(grid, from, reuse) {
            [only] => Lookup::Found(only),
            [] => self.missing(missing_part(grid, from, reuse), reuse),
            _ => Lookup::Failed(ResolveExpected::TargetOnOneDay),
        }
    }

    fn missing<T>(&self, expected: ResolveExpected, reuse: &Reuse) -> Lookup<T> {
        if self.names_not_placed.contains(&fold(reuse.name())) {
            Lookup::ExplainedByUnplacedLine
        } else {
            Lookup::Failed(expected)
        }
    }
}

fn missing_part(grid: &Grid<'_>, from: &Instance, reuse: &Reuse) -> ResolveExpected {
    let week_index = reuse.week().map_or(Some(from.week_index), index_of);
    let Some(week) = week_index.and_then(|at| grid.weeks.get(at)) else {
        return ResolveExpected::WeekInProgram;
    };
    let day_index = reuse.day().map(index_of);
    match day_index {
        Some(day_index) if day_index.is_none_or(|at| at >= week.days.len()) => {
            ResolveExpected::DayInWeek
        }
        _ => ResolveExpected::ReuseTarget,
    }
}

fn index_of(number: u32) -> Option<usize> {
    widen(number).checked_sub(1)
}

fn names_not_placed(program: &Program) -> HashSet<String> {
    let mut names = HashSet::new();
    for week in program.weeks() {
        for day in week.days() {
            let placed = week.heading().is_some() && day.heading().is_some();
            for entry in day.entries() {
                if placed && entry.header().is_some() {
                    continue;
                }
                if let Some(header) = entry.header() {
                    names.extend(header.variants().iter().map(|v| fold(v.name())));
                    continue;
                }
                let text = entry.header_text();
                let pieces = text.split(|c| NOT_IN_LABEL.contains(&c) || c == ',' || c == '\\');
                names.extend(pieces.map(str::trim).filter(|p| !p.is_empty()).map(fold));
            }
        }
    }
    names
}

pub(super) fn reuses(entry: &Entry) -> impl Iterator<Item = (&Section, &Reuse)> {
    entry
        .sections()
        .iter()
        .filter_map(|section| match section.kind() {
            SectionKind::Reuse(reuse) => Some((section, reuse)),
            _ => None,
        })
}

pub(crate) fn reuse_in_effect<'a>(
    sections: impl Iterator<Item = &'a SectionKind>,
) -> Option<(usize, &'a Reuse)> {
    let reuses = sections.enumerate().filter_map(|(index, kind)| match kind {
        SectionKind::Reuse(reuse) => Some((index, reuse)),
        _ => None,
    });
    reuses.last()
}

#[cfg(test)]
mod tests {
    use crate::testing::{check, resolved};

    #[test]
    fn a_reuse_targets_section_wide_count_up_timer_makes_a_groups_own_timer_count_up() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nSquat / 1x5 / 30s+|60s\nBench Press / ...Squat / 1x3 20s|40s\n",
                    &[
                        "1.1 Squat | 1x5 30s+|60s",
                        "1.1 Bench Press | 1x3 20s+|40s | from Squat",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat / 1x5 / 30s|60s\nBench Press / ...Squat / 1x3 20s+|40s\n",
                    &[
                        "1.1 Squat | 1x5 30s|60s",
                        "1.1 Bench Press | 1x3 20s+|40s | from Squat",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat / 1x5 / 30s+|60s\nBench Press / ...Squat / 1x3 40s\n",
                    &[
                        "1.1 Squat | 1x5 30s+|60s",
                        "1.1 Bench Press | 1x3 30s+|40s | from Squat",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn an_underscore_in_a_reuse_bracket_is_the_copy_week_or_any_day() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 3x5\n## Light\nLunge / 2x8\nPlank / ...Squat[1:_]\nDeadlift / ...Lunge[_:2]\nChin Up / ...Squat[_]\nPush Up / ...Squat[_:_]\nStar Jump / ...Squat[_:2]\n",
                &[
                    "1.1 Squat | 3x5",
                    "1.2 Lunge | 2x8",
                    "1.2 Plank | 3x5 | from Squat",
                    "1.2 Deadlift | 2x8 | from Lunge",
                    "1.2 Chin Up | 3x5 | from Squat",
                    "1.2 Push Up | 3x5 | from Squat",
                    "1.2 Star Jump | no sets",
                    "10:12 in week 1 \"...Squat[_:2]\" => Resolve(ReuseTarget)",
                ],
            )],
        );
    }

    #[test]
    fn a_reuse_names_one_exercise_by_label_name_and_equipment() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 3x5 100lb\nLunge / ...squat\nPlank / ...Squat, BARBELL\nDeadlift / ...Squat, dumbbell\n",
                    &[
                        "1.1 Squat | 3x5 100lb",
                        "1.1 Lunge | 3x5 100lb | from Squat",
                        "1.1 Plank | 3x5 100lb | from Squat",
                        "1.1 Deadlift | no sets",
                        "6:11 in week 1 \"...Squat, dumbbell\" => Resolve(ReuseTarget)",
                    ],
                ),
                (
                    "# Base\n## Heavy\ntop: Squat / 3x5\nSquat | Lunge / 2x2\nPlank / ...TOP: Squat\nDeadlift / ...Lunge\nChin Up / ...Squat\n",
                    &[
                        "1.1 top: Squat | 3x5",
                        "1.1 Squat | Lunge | 2x2",
                        "1.1 Plank | 3x5 | from top: Squat",
                        "1.1 Deadlift | no sets",
                        "1.1 Chin Up | no sets",
                        "6:11 in week 1 \"...Lunge\" => Resolve(ReuseTarget)",
                        "7:10 in week 1 \"...Squat\" => Resolve(ReuseTarget)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_reuse_searches_its_week_one_of_its_days_or_a_day_of_a_named_week() {
        check(
            resolved,
            &[(
                "# One\n## A\nSquat / 1x1\n## B\nLunge[1-2] / ...Squat\nPlank[1-2] / ...Squat[1]\nDeadlift[1-2] / ...Squat[1:1]\n# Two\n## A\nSquat / 2x2\n## B\n",
                &[
                    "1.1 Squat | 1x1",
                    "1.2 Lunge[1-2] | 1x1 | from Squat",
                    "1.2 Plank[1-2] | 1x1 | from Squat",
                    "1.2 Deadlift[1-2] | 1x1 | from Squat",
                    "2.1 Squat | 2x2",
                    "2.2 Lunge[1-2] | 2x2 | from Squat",
                    "2.2 Plank[1-2] | 2x2 | from Squat",
                    "2.2 Deadlift[1-2] | 1x1 | from Squat",
                ],
            )],
        );
    }

    #[test]
    fn a_target_on_several_days_needs_a_day() {
        check(
            resolved,
            &[(
                "# One\n## A\nSquat / 1x1\nLunge[1-2] / ...Squat\n## B\nSquat / 2x2\nPlank / ...Squat[2]\n# Two\n## A\n",
                &[
                    "1.1 Squat | 1x1",
                    "1.1 Lunge[1-2] | no sets",
                    "1.2 Squat | 2x2",
                    "1.2 Plank | 2x2 | from Squat",
                    "2.1 Lunge[1-2] | no sets",
                    "4:13 in week 1 \"...Squat\" => Resolve(TargetOnOneDay)",
                ],
            )],
        );
    }

    #[test]
    fn a_line_finds_itself() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / ...Squat\n",
                    &[
                        "1.1 Squat | no sets",
                        "3:8 in week 1 \"...Squat\" => Resolve(TargetOtherThanSelf)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / ...Squat\n## Light\nSquat / 2x2\n",
                    &[
                        "1.1 Squat | no sets",
                        "1.2 Squat | 2x2",
                        "3:8 in week 1 \"...Squat\" => Resolve(TargetOnOneDay)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / ...Squat[2]\n## Light\nSquat / 2x2\n",
                    &["1.1 Squat | 2x2 | from Squat", "1.2 Squat | 2x2"],
                ),
            ],
        );
    }

    #[test]
    fn a_target_that_is_missing_or_reuses_a_line_itself_is_an_error() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / ...Lunge\nPlank / ...Squat \\\n  / 60s\n",
                    &[
                        "1.1 Squat | no sets",
                        "1.1 Plank | no sets",
                        "3:8 in week 1 \"...Lunge\" => Resolve(ReuseTarget)",
                        "4:8 in week 1 \"...Squat\" => Resolve(TargetWithoutReuse)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / ...Lunge[2]\nPlank / ...Lunge[3:1]\nDeadlift / ...Lunge[0:1]\nChin Up / ...Lunge[1:0]\nPush Up / ...Lunge[1:1]\n",
                    &[
                        "1.1 Squat | no sets",
                        "1.1 Plank | no sets",
                        "1.1 Deadlift | no sets",
                        "1.1 Chin Up | no sets",
                        "1.1 Push Up | no sets",
                        "3:8 in week 1 \"...Lunge[2]\" => Resolve(DayInWeek)",
                        "4:8 in week 1 \"...Lunge[3:1]\" => Resolve(WeekInProgram)",
                        "5:11 in week 1 \"...Lunge[0:1]\" => Resolve(WeekInProgram)",
                        "6:10 in week 1 \"...Lunge[1:0]\" => Resolve(DayInWeek)",
                        "7:10 in week 1 \"...Lunge[1:1]\" => Resolve(ReuseTarget)",
                    ],
                ),
                (
                    "# One\n## A\nSquat[1-2] / ...Lunge\nLunge / 1x1\n# Two\n## A\n",
                    &[
                        "1.1 Squat[1-2] | 1x1 | from Lunge",
                        "1.1 Lunge | 1x1",
                        "2.1 Squat[1-2] | no sets",
                        "3:13 in week 2 \"...Lunge\" => Resolve(ReuseTarget)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn of_two_reuses_the_last_is_used_and_an_error_points_at_the_first() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 1x1\nLunge / ...Keg Toss / ...Squat\nPlank /  ...Squat / ...Keg Toss\n",
                &[
                    "1.1 Squat | 1x1",
                    "1.1 Lunge | 1x1 | from Squat",
                    "1.1 Plank | no sets",
                    "5:9 in week 1 \"...Squat\" => Resolve(ReuseTarget)",
                ],
            )],
        );
    }

    #[test]
    fn a_missing_target_is_not_reported_when_an_unplaced_line_has_its_name() {
        check(
            resolved,
            &[(
                "Lunge / 1x1\n# Base\n## Heavy\nSquat / ...Lunge\nPlank / ...Keg\nKeg | / 1x1\n",
                &[
                    "1.1 Squat | no sets",
                    "1.1 Plank | no sets",
                    "1:0 \"Lunge / 1x1\" => Program(DayLine)",
                    "6:5 \" \" => Header(ExerciseName)",
                ],
            )],
        );
    }

    #[test]
    fn a_line_with_its_own_set_lists_keeps_them() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 3x5 / 2x2\nLunge / 1x1 / ...Squat\n",
                &["1.1 Squat | *3x5 / 2x2", "1.1 Lunge | 1x1 | from Squat"],
            )],
        );
    }

    #[test]
    fn a_template_is_found_by_a_reuse() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nKeg Toss / used: none / 3x5 60s\nSquat / ...Keg Toss\n",
                &["1.1 Squat | 3x5 60s | from Keg Toss"],
            )],
        );
    }

    #[test]
    fn the_section_wide_values_of_the_target_fill_in_and_those_of_the_reusing_line_replace() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 2x5 80lb, 1x5 70% / 100lb @8 45s 90s auto\nLunge / ...Squat\n",
                    &[
                        "1.1 Squat | 2x5 100lb @8 45s auto, 1x5 100lb @8 45s auto",
                        "1.1 Lunge | 2x5 80lb @8 45s auto, 1x5 100lb @8 45s auto | from Squat",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 2x5 @7 20s 30s, 1x5 / 60% @8 45s 90s\nLunge / ...Squat\nPlank / ...Squat / 1x3, 1x3 50lb\n",
                    &[
                        "1.1 Squat | 2x5 60% @8 45s, 1x5 60% @8 45s",
                        "1.1 Lunge | 2x5 60% @7 20s, 1x5 60% @8 45s | from Squat",
                        "1.1 Plank | 1x3 60% @8 45s, 1x3 50lb @8 45s | from Squat",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 2x5 80lb, 1x5 / 100lb+\nLunge / ...Squat\nPlank / ...Squat / 120s @9\nDeadlift / 30lb / ...Squat\n",
                    &[
                        "1.1 Squat | 2x5 100lb+, 1x5 100lb+",
                        "1.1 Lunge | 2x5 80lb, 1x5 100lb | from Squat",
                        "1.1 Plank | 2x5 80lb @9 120s, 1x5 100lb @9 120s | from Squat",
                        "1.1 Deadlift | 2x5 30lb, 1x5 30lb | from Squat",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 2x5 20s|30s, 1x5 40s, 1x5 / 10s+|60s\nLunge / ...Squat\n",
                    &[
                        "1.1 Squat | 2x5 10s+|60s, 1x5 10s+|60s, 1x5 10s+|60s",
                        "1.1 Lunge | 2x5 20s+|30s, 1x5 10s+|40s, 1x5 10s+|60s | from Squat",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 2x5 (top), 1x5 / 60s\nLunge / ...Squat\n",
                    &[
                        "1.1 Squat | 2x5 60s (top), 1x5 60s",
                        "1.1 Lunge | 2x5 60s (top), 1x5 60s | from Squat",
                    ],
                ),
            ],
        );
    }
}
