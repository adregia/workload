//! Places each exercise line onto the days of the resolved program: in the
//! week where it's written and in every week of its repeat range, ordered by
//! its place in its own day and its optional order number.
//!
//! # Rules
//!
//! - **(observed)** An exercise line is identified by its label and by the
//!   name and equipment of each of its variants, in order. Names, labels, and
//!   equipment are compared case-insensitively. A variant written without
//!   equipment has its exercise's default equipment (from the exercise list),
//!   so `Squat` and `Squat, barbell` are one exercise where barbell is the
//!   default, and `Squat, dumbbell` is another. Lines with distinct labels
//!   count as distinct exercises, and a line with several variants is never
//!   the same exercise as a line with one of them.
//! - An exercise that isn't in the exercise list has no default equipment.
//!   (Our own choice.)
//! - **(observed)** Placing the same exercise twice on one day is an error,
//!   reported at the first non-whitespace character of the second line's
//!   header. It quotes the trimmed header and names the week where it's
//!   written. That duplicate line isn't placed anywhere, so its reuse produces
//!   no errors, though its exercise names are still validated against the
//!   exercise list. (Our own choice for what is quoted and for leaving the
//!   line out.)
//! - Only weeks with a week heading and days with a day heading appear in the
//!   resolved program. Weeks are numbered sequentially from 1, as are the days
//!   within each week, counting only headed weeks and days. Lines in unheaded
//!   weeks or days already carry structural errors and aren't placed; lines
//!   whose headers have syntax errors are likewise skipped. (Our own choice.)
//! - **(observed)** A line is placed in the week where it's written as well as
//!   in every week of its repeat range (both earlier and later). Weeks in the
//!   range that don't exist in the program are omitted, so a range may start
//!   at week 0.
//! - **(observed)** In each target week, the repeated line lands on the day
//!   with the same ordinal number as its source day; weeks with fewer days
//!   receive no copy.
//! - **(observed)** A repeat range whose start week exceeds its end week adds
//!   no weeks.
//! - **(observed)** A line written directly on a day completely overrides any
//!   copy of the same exercise repeated onto that day from another week.
//!   Nothing from the repeated line is retained, even if the written line has
//!   no sections.
//! - **(observed)** When two lines from other weeks repeat the same exercise
//!   onto the same day, the earlier-written line is used there. It's not an
//!   error.
//! - **(observed)** A line keeps the place it has in the day where it's
//!   written: within a day, lines are in the order of their position among the
//!   exercise lines of their own day, where a line with `used: none` doesn't
//!   count (another line of its exercise, though left out as well, does). When
//!   two lines have the same position, one repeated from another week comes
//!   before the one written on this day, and two repeated ones are in source
//!   order. A header with a syntax error and a second line of one exercise
//!   still count as a position. (Our own choice for those two.)
//! - **(doc)** An order number positions a line within its day.
//!   **(observed)** Upstream's evaluator keeps the order number and doesn't
//!   place by it; its app does. So this rule is our own choice, and the
//!   oracle comparison applies it to upstream's days too.
//!   **(pending)** Open question 13: how the app orders lines with and
//!   without order numbers.
//!
//!   Day ordering is constructed as follows: start with the unnumbered lines
//!   in the order above, then process numbered lines sorted by `(order, that
//!   order)`, inserting each at 1-based position `n`, immediately after the
//!   previously inserted numbered line if that position is later, or at the
//!   end if the day is shorter. Order 0 is no order number, which is how
//!   upstream stores a line without one.
//! - A template line participates in the duplicate-exercise and
//!   repeat-override rules like any other line. Within its day, it follows
//!   all non-template lines and occupies no numbered slot, so order numbers
//!   count only non-template lines. (Our own choice.) A line that has
//!   `used: none` itself isn't a position either, as described above.
//! - **(observed)** A copy repeated into a week before its own line's week
//!   takes nothing from the other lines of its exercise. So it belongs to a
//!   template exercise only when its own line has `used: none`, and is shown
//!   otherwise.
//! - **(observed)** A copy repeated into a week that has no day of its number
//!   isn't placed. It's kept apart, because a description reuse still finds it.
//!   A description reuse likewise finds the copies that a week range would
//!   produce in weeks past the program's last.

use std::collections::{HashMap, HashSet};
use std::iter;
use std::marker::PhantomData;
use std::ops::{Index, IndexMut, Range};

use super::{ExerciseKey, ExerciseList, ResolveExpected, is_unused, line_error, widen};
use crate::diagnostic::Diagnostic;
use crate::model::{Day, Entry, Heading, Program, Week};
use crate::scan::Trimmed;
use crate::{Header, Position};

/// Which exercise a line is: the number of its exercise among the program's
/// distinct exercises, in the order they're first written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Identity(usize);

/// The place of a line in [`Grid::lines`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct LineIndex(usize);

/// The place of an instance in [`Grid::instances`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct InstanceIndex(usize);

/// An index that reads a [`Table`].
pub(super) trait TableIndex: Copy {
    /// The index of the value at a position in the table.
    fn at(position: usize) -> Self;

    /// The position in the table of the value that the index reads.
    fn position(self) -> usize;
}

impl TableIndex for LineIndex {
    fn at(position: usize) -> Self {
        Self(position)
    }

    fn position(self) -> usize {
        self.0
    }
}

impl TableIndex for InstanceIndex {
    fn at(position: usize) -> Self {
        Self(position)
    }

    fn position(self) -> usize {
        self.0
    }
}

/// A list that only one kind of index reads, so that a value for a line can't
/// be read with the index of an instance, or the other way around.
pub(super) struct Table<I, T> {
    values: Vec<T>,
    index: PhantomData<I>,
}

/// One value for each line of a grid, in the order of [`Grid::lines`].
pub(super) type PerLine<T> = Table<LineIndex, T>;

/// One value for each instance of a grid, in the order of [`Grid::instances`].
pub(super) type PerInstance<T> = Table<InstanceIndex, T>;

impl<I: TableIndex, T> Table<I, T> {
    pub(super) fn len(&self) -> usize {
        self.values.len()
    }

    pub(super) fn iter(&self) -> std::slice::Iter<'_, T> {
        self.values.iter()
    }

    pub(super) fn indexes(&self) -> impl Iterator<Item = I> + use<I, T> {
        (0..self.values.len()).map(I::at)
    }

    /// Each value with the index that reads it.
    pub(super) fn indexed(&self) -> impl Iterator<Item = (I, &T)> {
        self.indexes().zip(&self.values)
    }
}

impl<I, T> FromIterator<T> for Table<I, T> {
    fn from_iter<V: IntoIterator<Item = T>>(values: V) -> Self {
        Self {
            values: values.into_iter().collect(),
            index: PhantomData,
        }
    }
}

impl<I, T> IntoIterator for Table<I, T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.values.into_iter()
    }
}

impl<I: TableIndex, T> Index<I> for Table<I, T> {
    type Output = T;

    fn index(&self, index: I) -> &T {
        &self.values[index.position()]
    }
}

impl<I: TableIndex, T> IndexMut<I> for Table<I, T> {
    fn index_mut(&mut self, index: I) -> &mut T {
        &mut self.values[index.position()]
    }
}

pub(super) struct Grid<'p> {
    pub(super) lines: PerLine<PlacedLine<'p>>,
    pub(super) instances: PerInstance<Instance>,
    /// The copies of lines repeated into a week that lacks their day. A
    /// description reuse still finds them.
    pub(super) unplaced: Vec<Instance>,
    pub(super) weeks: Vec<GridWeek<'p>>,
    identities: HashMap<ExerciseKey, Identity>,
    templates: HashSet<Identity>,
}

impl Grid<'_> {
    pub(super) fn identity(&self, instance_index: InstanceIndex) -> Identity {
        self.lines[self.instances[instance_index].line_index].identity
    }

    pub(super) fn identity_of(&self, key: &ExerciseKey) -> Option<Identity> {
        self.identities.get(key).copied()
    }

    /// Whether any line of the exercise has `used: none`.
    pub(super) fn has_template(&self, identity: Identity) -> bool {
        self.templates.contains(&identity)
    }

    /// Whether any line of the exercise with this key has `used: none`.
    pub(super) fn has_template_of(&self, key: &ExerciseKey) -> bool {
        self.identity_of(key)
            .is_some_and(|identity| self.has_template(identity))
    }
}

pub(super) struct PlacedLine<'p> {
    pub(super) entry: &'p Entry,
    pub(super) header: &'p Header,
    pub(super) week_index: usize,
    pub(super) day_index: usize,
    /// The line's place among the exercise lines of its day, where a line with
    /// `used: none` isn't counted.
    position: usize,
    pub(super) is_first_in_day: bool,
    pub(super) identity: Identity,
    /// Whether any line of the line's exercise has `used: none`.
    in_template_exercise: bool,
    /// Whether the line itself has `used: none`.
    is_unused: bool,
}

impl PlacedLine<'_> {
    /// Whether the line's instance in a week is one of a template exercise. A
    /// copy repeated into a week before the line's own takes nothing from the
    /// other lines of its exercise, so it's a template only when the line
    /// itself has `used: none`.
    pub(super) fn is_template_in(&self, week_index: usize) -> bool {
        self.in_template_exercise && (self.is_unused || week_index >= self.week_index)
    }

    fn on_day(&self, week_index: usize) -> OnDay {
        OnDay {
            week_index,
            day_index: self.day_index,
            identity: self.identity,
        }
    }
}

pub(super) struct Instance {
    pub(super) line_index: LineIndex,
    pub(super) week_index: usize,
    pub(super) day_index: usize,
}

pub(super) struct GridWeek<'p> {
    pub(super) heading: &'p Heading,
    pub(super) days: Vec<GridDay<'p>>,
}

pub(super) struct GridDay<'p> {
    pub(super) heading: &'p Heading,
    instances: Range<usize>,
}

impl GridDay<'_> {
    /// The day's instances, in the order they're shown.
    pub(super) fn instances(&self) -> impl Iterator<Item = InstanceIndex> + use<> {
        self.instances.clone().map(InstanceIndex)
    }
}

/// An exercise on one day of one week.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct OnDay {
    week_index: usize,
    day_index: usize,
    identity: Identity,
}

/// The heading of a headed week, and the headings of its headed days.
type WeekHeadings<'p> = (&'p Heading, Vec<&'p Heading>);

pub(super) fn place<'p>(
    program: &'p Program,
    exercises: &ExerciseList,
    errors: &mut Vec<Diagnostic>,
) -> Grid<'p> {
    let (identities, templates) = identify(program, exercises);
    let (lines, headings) = written_lines(program, exercises, &identities, &templates, errors);
    let (schedule, unplaced) = schedule(&lines, &headings);
    let mut instances = Vec::new();
    let mut weeks = Vec::with_capacity(headings.len());
    for (week_index, ((heading, day_headings), days)) in
        headings.into_iter().zip(schedule).enumerate()
    {
        let mut grid_days = Vec::with_capacity(days.len());
        for (day_index, (day_heading, mut day)) in day_headings.into_iter().zip(days).enumerate() {
            // Lines at one position: a repeated line comes before the line
            // written on this day, and repeated lines are in source order.
            day.sort_by_key(|&index| {
                let line = &lines[index];
                let is_written_here = line.week_index == week_index;
                (line.position, is_written_here, index)
            });
            let start = instances.len();
            let ordered = order(day, &lines, week_index);
            instances.extend(ordered.into_iter().map(|line_index| Instance {
                line_index,
                week_index,
                day_index,
            }));
            grid_days.push(GridDay {
                heading: day_heading,
                instances: start..instances.len(),
            });
        }
        weeks.push(GridWeek {
            heading,
            days: grid_days,
        });
    }
    Grid {
        lines,
        instances: instances.into_iter().collect(),
        unplaced,
        weeks,
        identities,
        templates,
    }
}

/// Numbers the program's exercises, and finds the ones that have a line with
/// `used: none`. Lines in unheaded weeks and days count for both.
fn identify(
    program: &Program,
    exercises: &ExerciseList,
) -> (HashMap<ExerciseKey, Identity>, HashSet<Identity>) {
    let mut identities = HashMap::new();
    let mut templates = HashSet::new();
    let days = program.weeks().iter().flat_map(Week::days);
    for entry in days.flat_map(Day::entries) {
        let Some(header) = entry.header() else {
            continue;
        };
        let next = Identity(identities.len());
        let key = ExerciseKey::of(header, exercises);
        let identity = *identities.entry(key).or_insert(next);
        if is_unused(entry) {
            templates.insert(identity);
        }
    }
    (identities, templates)
}

/// The lines of the headed weeks and days, each where it's written, and the
/// headings of those weeks and days. A second line of one exercise on a day is
/// an error and is left out.
fn written_lines<'p>(
    program: &'p Program,
    exercises: &ExerciseList,
    identities: &HashMap<ExerciseKey, Identity>,
    templates: &HashSet<Identity>,
    errors: &mut Vec<Diagnostic>,
) -> (PerLine<PlacedLine<'p>>, Vec<WeekHeadings<'p>>) {
    let mut written = HashSet::new();
    let mut lines = Vec::new();
    let mut headings = Vec::new();
    for week in program.weeks() {
        let Some(heading) = week.heading() else {
            continue;
        };
        let mut day_headings = Vec::new();
        for day in week.days() {
            let Some(day_heading) = day.heading() else {
                continue;
            };
            let mut position = 0;
            for (entry_index, entry) in day.entries().iter().enumerate() {
                let Some(header) = entry.header() else {
                    position += 1;
                    continue;
                };
                let identity = identities[&ExerciseKey::of(header, exercises)];
                let line = PlacedLine {
                    entry,
                    header,
                    week_index: headings.len(),
                    day_index: day_headings.len(),
                    position,
                    is_first_in_day: entry_index == 0,
                    identity,
                    in_template_exercise: templates.contains(&identity),
                    is_unused: is_unused(entry),
                };
                position += usize::from(!line.is_unused);
                if written.insert(line.on_day(line.week_index)) {
                    lines.push(line);
                } else {
                    let found = entry.header_text().between_spaces();
                    let expected = ResolveExpected::ExerciseOncePerDay;
                    errors.push(line_error(entry, found, expected, Some(line.week_index)));
                }
            }
            day_headings.push(day_heading);
        }
        headings.push((heading, day_headings));
    }
    (lines.into_iter().collect(), headings)
}

/// For each day of each week, the lines placed there: the ones written there,
/// and the ones repeated there from another week. Also returns the copies
/// repeated into a week that has no day of their number.
fn schedule(
    lines: &PerLine<PlacedLine<'_>>,
    headings: &[WeekHeadings<'_>],
) -> (Vec<Vec<Vec<LineIndex>>>, Vec<Instance>) {
    let written: HashSet<_> = (lines.iter())
        .map(|line| line.on_day(line.week_index))
        .collect();
    let mut schedule: Vec<Vec<Vec<LineIndex>>> = (headings.iter())
        .map(|(_, day_headings)| vec![Vec::new(); day_headings.len()])
        .collect();
    let mut repeated = HashSet::new();
    let mut unplaced = Vec::new();
    for (line_index, line) in lines.indexed() {
        for week_index in weeks_of(line, schedule.len()) {
            let on_day = line.on_day(week_index);
            let is_repeat = week_index != line.week_index;
            // A line written on the day overrides a repeated one, and the
            // earliest of two repeated ones is used.
            if is_repeat && (written.contains(&on_day) || !repeated.insert(on_day)) {
                continue;
            }
            match schedule[week_index].get_mut(line.day_index) {
                Some(day) => day.push(line_index),
                None => unplaced.push(Instance {
                    line_index,
                    week_index,
                    day_index: line.day_index,
                }),
            }
        }
    }
    (schedule, unplaced)
}

/// The weeks that a line is placed in: the week where it's written, and the
/// weeks of its repeat range among the program's first `count` weeks.
fn weeks_of(line: &PlacedLine<'_>, count: usize) -> impl Iterator<Item = usize> {
    let range = line.header.position().and_then(Position::weeks);
    let (first, end) = range.map_or((0, 0), |range| {
        (
            widen(range.first()).saturating_sub(1),
            widen(range.last()).min(count),
        )
    });
    let before = first..end.min(line.week_index);
    let after = first.max(line.week_index + 1)..end;
    before.chain(iter::once(line.week_index)).chain(after)
}

/// Puts the lines of a day in the order they're shown, by their order numbers.
/// See the day ordering rule in the module documentation.
fn order(
    day: Vec<LineIndex>,
    lines: &PerLine<PlacedLine<'_>>,
    week_index: usize,
) -> Vec<LineIndex> {
    let mut numbered = Vec::new();
    let mut unnumbered = Vec::new();
    let mut templates = Vec::new();
    for (at, index) in day.into_iter().enumerate() {
        let line = &lines[index];
        if line.is_template_in(week_index) {
            templates.push(index);
            continue;
        }
        match line.header.position().and_then(Position::order) {
            Some(order) if order > 0 => numbered.push((order, at, index)),
            _ => unnumbered.push(index),
        }
    }
    numbered.sort_unstable();
    let mut unnumbered = unnumbered.into_iter();
    let mut placed = Vec::with_capacity(numbered.len() + unnumbered.len() + templates.len());
    for (order, _, index) in numbered {
        let next = placed.len();
        // The line goes at its number, but not before the numbered line
        // placed last, and not past the end of the day.
        let at = widen(order - 1).clamp(next, next + unnumbered.len());
        placed.extend(unnumbered.by_ref().take(at - next));
        placed.push(index);
    }
    placed.extend(unnumbered);
    placed.extend(templates);
    placed
}

#[cfg(test)]
mod tests {
    use crate::testing::{check, resolved};

    #[test]
    fn a_line_is_identified_by_its_label_and_the_name_and_equipment_of_each_variant() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1x1\nSQUAT, Barbell / 2x2\n",
                    &[
                        "1.1 Squat | 1x1",
                        "4:0 in week 1 \"SQUAT, Barbell\" => Resolve(ExerciseOncePerDay)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1\nSquat, dumbbell / 2x2\nheavy: Squat / 3x3\nHEAVY: squat / 4x4\nSquat | Lunge / 5x5\nLunge | Squat / 6x6\n",
                    &[
                        "1.1 Squat | 1x1",
                        "1.1 Squat, dumbbell | 2x2",
                        "1.1 heavy: Squat | 3x3",
                        "1.1 Squat | Lunge | 5x5",
                        "1.1 Lunge | Squat | 6x6",
                        "6:0 in week 1 \"HEAVY: squat\" => Resolve(ExerciseOncePerDay)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nStar Jump / 1x1\nStar Jump, bodyweight / 2x2\nKeg Toss / 3x3\nKeg Toss, barbell / 4x4\n",
                    &[
                        "1.1 Star Jump | 1x1",
                        "1.1 Star Jump, bodyweight | 2x2",
                        "1.1 Keg Toss | 3x3",
                        "1.1 Keg Toss, barbell | 4x4",
                        "5:0 \"Keg Toss\" => Resolve(KnownExercise)",
                        "6:0 \"Keg Toss, barbell\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_second_line_of_one_exercise_on_a_day_is_an_error_and_is_left_out() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1x1\n  Squat / ...Lunge\nSquat / 3x3\n## Light\nSquat / 4x4\n",
                    &[
                        "1.1 Squat | 1x1",
                        "1.2 Squat | 4x4",
                        "4:2 in week 1 \"Squat\" => Resolve(ExerciseOncePerDay)",
                        "5:0 in week 1 \"Squat\" => Resolve(ExerciseOncePerDay)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat[1-2] / 1x1\n# Peak\n## Heavy\nLunge / 1x1\n# Top\n## Heavy\nSquat[2-2] / 2x2\nSquat / 3x3\n",
                    &[
                        "1.1 Squat[1-2] | 1x1",
                        "2.1 Squat[1-2] | 1x1",
                        "2.1 Lunge | 1x1",
                        "3.1 Squat[2-2] | 2x2",
                        "10:0 in week 3 \"Squat\" => Resolve(ExerciseOncePerDay)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn only_headed_weeks_and_days_are_resolved() {
        check(
            resolved,
            &[
                (
                    "Squat / 1x1\n# Base\nLunge / 2x2\n## Heavy\nPlank / 3x3\nKeg | / 4x4\n",
                    &[
                        "1.1 Plank | 3x3",
                        "1:0 \"Squat / 1x1\" => Program(DayLine)",
                        "3:0 \"Lunge / 2x2\" => Program(DayLine)",
                        "6:5 \" \" => Header(ExerciseName)",
                    ],
                ),
                (
                    "# Base\n# Peak\n## Heavy\n## Light\nSquat / 1x1\n",
                    &["2.2 Squat | 1x1"],
                ),
            ],
        );
    }

    #[test]
    fn a_line_is_placed_in_its_own_week_and_in_every_week_of_its_range() {
        check(
            resolved,
            &[
                (
                    "# One\n## A\n# Two\n## A\nSquat[1-3] / 1x1\n# Three\n## A\n# Four\n## A\n",
                    &[
                        "1.1 Squat[1-3] | 1x1",
                        "2.1 Squat[1-3] | 1x1",
                        "3.1 Squat[1-3] | 1x1",
                    ],
                ),
                (
                    "# One\n## A\nSquat[0-9] / 1x1\n# Two\n## A\n",
                    &["1.1 Squat[0-9] | 1x1", "2.1 Squat[0-9] | 1x1"],
                ),
                (
                    "# One\n## A\nSquat[2-1] / 1x1\n# Two\n## A\n",
                    &["1.1 Squat[2-1] | 1x1"],
                ),
                (
                    "# One\n## A\n# Two\n## A\n## B\nSquat[1-3] / 1x1\n# Three\n## A\n## B\n",
                    &["2.2 Squat[1-3] | 1x1", "3.2 Squat[1-3] | 1x1"],
                ),
            ],
        );
    }

    #[test]
    fn a_line_written_on_a_day_replaces_a_repeated_copy_and_the_earlier_of_two_copies_is_used() {
        check(
            resolved,
            &[
                (
                    "# One\n## A\nSquat[1-3] / 1x1 / warmup: 1x5\n# Two\n## A\nSquat\n# Three\n## A\n",
                    &[
                        "1.1 Squat[1-3] | 1x1 | warmup 1x5",
                        "2.1 Squat | no sets | warmup 1x5",
                        "3.1 Squat[1-3] | 1x1 | warmup 1x5",
                    ],
                ),
                (
                    "# One\n## A\nSquat[1-3] / 1x1\n# Two\n## A\nSquat[2-3] / 2x2\n# Three\n## A\n",
                    &[
                        "1.1 Squat[1-3] | 1x1",
                        "2.1 Squat[2-3] | 2x2",
                        "3.1 Squat[1-3] | 1x1",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_line_keeps_the_position_it_has_in_its_own_day() {
        check(
            resolved,
            &[
                (
                    "# One\n## A\nSquat / 1x1\nLunge[1-2] / 2x2\nPlank[1-2] / 3x3\n# Two\n## A\nDeadlift / 4x4\nChin Up / 5x5\nPush Up / 6x6\n",
                    &[
                        "1.1 Squat | 1x1",
                        "1.1 Lunge[1-2] | 2x2",
                        "1.1 Plank[1-2] | 3x3",
                        "2.1 Deadlift | 4x4",
                        "2.1 Lunge[1-2] | 2x2",
                        "2.1 Chin Up | 5x5",
                        "2.1 Plank[1-2] | 3x3",
                        "2.1 Push Up | 6x6",
                    ],
                ),
                (
                    "# One\n## A\nKeg Toss / used: none / 1x1\nLunge[1-2] / 2x2\n# Two\n## A\nDeadlift / 4x4\nChin Up / 5x5\n",
                    &[
                        "1.1 Lunge[1-2] | 2x2",
                        "2.1 Lunge[1-2] | 2x2",
                        "2.1 Deadlift | 4x4",
                        "2.1 Chin Up | 5x5",
                    ],
                ),
                (
                    "# One\n## A\nKeg | / 1x1\nSquat / 1x1\nSquat / 1x1\nLunge[1-2] / 2x2\n# Two\n## A\nDeadlift / 4x4\nChin Up / 5x5\nPush Up / 6x6\nPlank / 7x7\n",
                    &[
                        "1.1 Squat | 1x1",
                        "1.1 Lunge[1-2] | 2x2",
                        "2.1 Deadlift | 4x4",
                        "2.1 Chin Up | 5x5",
                        "2.1 Push Up | 6x6",
                        "2.1 Lunge[1-2] | 2x2",
                        "2.1 Plank | 7x7",
                        "3:5 \" \" => Header(ExerciseName)",
                        "5:0 in week 1 \"Squat\" => Resolve(ExerciseOncePerDay)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn an_order_number_places_a_line_within_its_day() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1x1\nLunge / 2x2\nPlank[1] / 3x3\n",
                    &["1.1 Plank[1] | 3x3", "1.1 Squat | 1x1", "1.1 Lunge | 2x2"],
                ),
                (
                    "# Base\n## Heavy\nSquat[3] / 1x1\nLunge[2] / 2x2\nPlank[2] / 3x3\nDeadlift / 4x4\nChin Up[9] / 5x5\n",
                    &[
                        "1.1 Deadlift | 4x4",
                        "1.1 Lunge[2] | 2x2",
                        "1.1 Plank[2] | 3x3",
                        "1.1 Squat[3] | 1x1",
                        "1.1 Chin Up[9] | 5x5",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1\nLunge[0] / 2x2\nPlank[2, 1-1] / 3x3\nKeg Toss[1] / used: none / 1x1\nDeadlift[1] / 4x4\n",
                    &[
                        "1.1 Deadlift[1] | 4x4",
                        "1.1 Plank[2, 1-1] | 3x3",
                        "1.1 Squat | 1x1",
                        "1.1 Lunge[0] | 2x2",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn only_a_line_with_used_none_is_left_out_of_the_positions() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nPull Up / 1x1 / used: none\nSquat[1-2] / 3x7\n# Week 2\n## Day 1\nBench Press / 2x6\nDeadlift / 2x3\n",
                    &[
                        "1.1 Squat[1-2] | 3x7",
                        "2.1 Squat[1-2] | 3x7",
                        "2.1 Bench Press | 2x6",
                        "2.1 Deadlift | 2x3",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up[1-2] / 1x1 / used: none\nBent Over Row / 1x1\nSquat[1-2] / 3x7\n# Week 2\n## Day 1\nPull Up / 2x2\nBench Press / 2x6\nDeadlift / 2x3\n",
                    &[
                        "1.1 Bent Over Row | 1x1",
                        "1.1 Squat[1-2] | 3x7",
                        "2.1 Squat[1-2] | 3x7",
                        "2.1 Bench Press | 2x6",
                        "2.1 Deadlift | 2x3",
                        "4:0 \"Bent Over Row\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBent Over Row / 1x1\nSquat[1-2] / 3x7\n# Week 2\n## Day 1\nPull Up / 2x2 / used: none\nBench Press / 2x6\nDeadlift / 2x3\n",
                    &[
                        "1.1 Bent Over Row | 1x1",
                        "1.1 Squat[1-2] | 3x7",
                        "2.1 Bench Press | 2x6",
                        "2.1 Squat[1-2] | 3x7",
                        "2.1 Deadlift | 2x3",
                        "3:0 \"Bent Over Row\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 1x1 / used: none\nBent Over Row / 1x1\nSquat[1-2] / 3x7\n# Week 2\n## Day 1\nPull Up / 2x2\nBench Press / 2x6\nDeadlift / 2x3\n",
                    &[
                        "1.1 Bent Over Row | 1x1",
                        "1.1 Squat[1-2] | 3x7",
                        "2.1 Squat[1-2] | 3x7",
                        "2.1 Bench Press | 2x6",
                        "2.1 Deadlift | 2x3",
                        "4:0 \"Bent Over Row\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_copy_repeated_into_an_earlier_week_is_a_template_only_by_its_own_line() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n## Day 2\n# Week 2\n## Day 1\nPull Up / 2x7 / used: none\n## Day 2\nPull Up[1-3] / 4x8\n# Week 3\n## Day 1\n## Day 2\n",
                    &["1.1 Bench Press | 1x1", "1.2 Pull Up[1-3] | 4x8"],
                ),
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n## Day 2\n# Week 2\n## Day 1\nPull Up / 2x7\n## Day 2\nPull Up[1-3] / 4x8 / used: none\n# Week 3\n## Day 1\n## Day 2\n",
                    &["1.1 Bench Press | 1x1"],
                ),
                (
                    "# Week 1\n## Day 1\nSquat / 4x11 / used: none\n## Day 2\nBench Press / 1x1\n# Week 2\n## Day 1\n## Day 2\nSquat[1-2] / 4x8\n",
                    &["1.2 Squat[1-2] | 4x8", "1.2 Bench Press | 1x1"],
                ),
            ],
        );
    }
}
