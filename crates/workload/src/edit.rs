//! Edits a program's weeks and days as text: inserts, removes, and moves them
//! while preserving the meaning of everything that the edit neither inserts nor
//! removes.
//!
//! An edit proceeds in three steps. `outline` divides the text into week and
//! day blocks, and inserts, removes, or moves them. `references` proposes new
//! numbers for the week ranges and reuses that refer to those weeks and days.
//! `proof` then resolves the edited text and compares it with the original, so
//! the resolver alone decides whether the edit preserves the program's meaning:
//! a flawed proposal results in an error, never in a program that means
//! something else.
//!
//! # Rules
//!
//! ## Weeks and days
//!
//! - Weeks and days are identified by their numbers in the resolved program,
//!   and an inserted or moved week or day ends up at the number given in the
//!   edit. (Our own choice.)
//! - An edit to a day in every week applies to each week that has the day or,
//!   for an insertion, can take a day at its number. At least one week must
//!   qualify. (Our own choice.)
//! - An inserted week contains the days named in the edit. An inserted day has
//!   no lines of its own, though a repeated line can land on it. (Our own
//!   choice.)
//!
//! ## Text
//!
//! - A week or day starts at the first `//` or `///` line above its heading and
//!   ends at its last non-blank line. A week includes its days. (Our own
//!   choice.)
//! - The line endings and blank lines between weeks and days stay in place when
//!   these move. A removal drops the ones after the removed text (or before it,
//!   if it was last), and an insertion copies the ones between two others. (Our
//!   own choice.)
//! - Text above the first week and comments below the last line stay in place.
//!   (Our own choice.)
//!
//! ## References
//!
//! - A repeated line moves when its source day is removed, or when its week
//!   moves after one that it's repeated into. It moves as written, together
//!   with its descriptions and notes, to the first remaining week in which it's
//!   placed. A line that inherits a progression, warmup, or description doesn't
//!   move to a week that came before its own unless no other week remains,
//!   because it wouldn't inherit the same values there. Lines that move to the
//!   same day keep their order. (Our own choice.)
//! - A week range becomes the smallest range covering the same weeks, including
//!   any weeks inserted between them. A start of 0 is the same as a start of 1.
//!   An end past the last week shifts with the number of weeks, unless a week
//!   outside the range now comes last, in which case the range closes. If this
//!   range would place the line on a day that didn't have it, the range leaves
//!   out the weeks whose day is removed or, if that isn't enough, every week in
//!   which the line isn't placed, such as one with its own line of the same
//!   exercise. The range is removed when the edit leaves only the line's own
//!   week. (Our own choice.)
//! - The largest week number that's stored, 4294967295, stays as written, as
//!   does any larger number, which is stored as 4294967295. (Our own choice.)
//! - A set reuse is renumbered to its target's new week and day. When its
//!   selector can't name the target in every week, the reuse is given a
//!   `[week:day]` selector that does, provided that every week reuses the same
//!   line. (Our own choice.)
//! - A description reuse is renumbered to its target's new week, and its second
//!   number, which counts the days of that week that have the exercise, to the
//!   target's new place among them. When the target is no longer in the week
//!   that the reuse names, or in the week of a reuse that names none, the reuse
//!   is given a `[week:number]` selector with the target's own week, provided
//!   that every week reuses the same line. A reuse that finds no target is
//!   plain text and stays unchanged. (Our own choice.)
//! - Scripts are neither read nor changed, even when they use a week or day
//!   number. (Our own choice.)
//!
//! ## Meaning
//!
//! - The program must have no errors before or after the edit. (Our own
//!   choice.)
//! - Each remaining week and day must keep its name and description, and must
//!   have the same exercises in the same order, where `meaning` defines when
//!   two exercises are the same. Inserted weeks and days aren't compared. (Our
//!   own choice.)
//! - Each of these exercises must come from the same line as before, and its
//!   set reuse and description reuse must find the same lines as before, even
//!   when the line that a description reuse finds has no description. An equal
//!   line in place of any of them is an error. (Our own choice.)
//! - The same applies to a template in each week where it's placed, except that
//!   its order within the day isn't compared, since resolved days omit
//!   templates. (Our own choice.)
//! - When the edit would change the program's meaning, the errors report the
//!   references that the rules above couldn't preserve, such as a repeated line
//!   that would need two day numbers. If there are none, they report the lines
//!   whose meaning would change. (Our own choice.)

mod outline;
mod proof;
mod references;
#[cfg(test)]
mod tests;

use std::fmt;
use std::ops::Range;

use crate::diagnostic::{Diagnostic, Locator};
use crate::json::Value;
use crate::model::json::decode::{
    JsonError, Path, expected, field, items, object, ordinal, string,
};
use crate::model::json::tagged;
use crate::model::{Entry, Program};
use crate::resolve::{resolve, widen};
use crate::scan::{Trimmed, is_space_or_continuation};
use crate::write_back::{Text, is_without_errors};
use crate::{Resolved, Tree};
use outline::{Outline, Week};

/// An edit to a program's weeks or days, which are numbered from 1 as in the
/// resolved program.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StructureEdit {
    /// Inserts a week at the number `at`.
    InsertWeek {
        /// The number of the new week.
        at: u32,
        /// The name of the week.
        name: String,
        /// The names of the week's days, which have no lines of their own.
        days: Vec<String>,
    },
    /// Removes a week and everything in it.
    RemoveWeek {
        /// The number of the week.
        week: u32,
    },
    /// Moves a week.
    MoveWeek {
        /// The number of the week.
        week: u32,
        /// The number of the week after the move.
        to: u32,
    },
    /// Inserts a day with no lines of its own at the number `at`. A line
    /// repeated into its week can still land on it.
    InsertDay {
        /// The weeks to insert the day into.
        weeks: Weeks,
        /// The number of the new day.
        at: u32,
        /// The name of the day.
        name: String,
    },
    /// Removes a day and everything in it.
    RemoveDay {
        /// The weeks to remove the day from.
        weeks: Weeks,
        /// The number of the day.
        day: u32,
    },
    /// Moves a day within its week.
    MoveDay {
        /// The weeks to move the day in.
        weeks: Weeks,
        /// The number of the day.
        day: u32,
        /// The number of the day after the move.
        to: u32,
    },
}

/// The weeks in which an edit changes a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weeks {
    /// The week with this number.
    One(u32),
    /// Every week that has the day or, for an insertion, can take a day at its
    /// number. A repeated line lands on the same ordinal day number in every
    /// week, so this often succeeds where an edit to a single week can't.
    Every,
}

impl StructureEdit {
    /// Deserializes an edit from JSON in the format defined in
    /// `schemas/builder.schema.json`.
    ///
    /// ```text
    /// { "kind": "insert-week", "at": 3, "name": "Deload", "days": ["Upper", "Lower"] }
    /// { "kind": "remove-week", "week": 2 }
    /// { "kind": "move-week",   "week": 2, "to": 4 }
    /// { "kind": "insert-day",  "week": 1, "at": 2, "name": "Conditioning" }
    /// { "kind": "remove-day",  "week": "every", "day": 2 }
    /// { "kind": "move-day",    "week": 1, "day": 3, "to": 1 }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns a [`JsonError`] for the first value that doesn't fit this
    /// format, together with its JSON path.
    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        let root = &Path::Root;
        let number = |found, key| ordinal(found, &root.key(key));
        let text = |found, path: &Path<'_>| string(found, path).map(str::to_owned);
        let weeks = |found| weeks(found, &root.key("week"));
        let kind = string(field(value, root, "kind")?, &root.key("kind"))?;
        Ok(match kind {
            "insert-week" => {
                let [_, at, name, days] = object(value, root, ["kind", "at", "name", "days"])?;
                Self::InsertWeek {
                    at: number(at, "at")?,
                    name: text(name, &root.key("name"))?,
                    days: items(days, &root.key("days"), text)?,
                }
            }
            "remove-week" => {
                let [_, week] = object(value, root, ["kind", "week"])?;
                Self::RemoveWeek {
                    week: number(week, "week")?,
                }
            }
            "move-week" => {
                let [_, week, to] = object(value, root, ["kind", "week", "to"])?;
                Self::MoveWeek {
                    week: number(week, "week")?,
                    to: number(to, "to")?,
                }
            }
            "insert-day" => {
                let [_, week, at, name] = object(value, root, ["kind", "week", "at", "name"])?;
                Self::InsertDay {
                    weeks: weeks(week)?,
                    at: number(at, "at")?,
                    name: text(name, &root.key("name"))?,
                }
            }
            "remove-day" => {
                let [_, week, day] = object(value, root, ["kind", "week", "day"])?;
                Self::RemoveDay {
                    weeks: weeks(week)?,
                    day: number(day, "day")?,
                }
            }
            "move-day" => {
                let [_, week, day, to] = object(value, root, ["kind", "week", "day", "to"])?;
                Self::MoveDay {
                    weeks: weeks(week)?,
                    day: number(day, "day")?,
                    to: number(to, "to")?,
                }
            }
            other => {
                let kinds = "`insert-week`, `remove-week`, `move-week`, `insert-day`, `remove-day`, or `move-day`";
                let message = format!("unknown kind {other:?}; expected {kinds}");
                return Err(root.key("kind").error(message));
            }
        })
    }
}

fn weeks(value: &Value, path: &Path<'_>) -> Result<Weeks, JsonError> {
    match value {
        Value::Number(_) => ordinal(value, path).map(Weeks::One),
        Value::String(every) if every == "every" => Ok(Weeks::Every),
        _ => Err(expected(path, "a week number or `\"every\"`", value)),
    }
}

/// Requirements of an edit to a program's weeks or days, reported when one
/// isn't met.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditExpected {
    /// A program with no parse, structure, or resolution errors.
    ProgramWithoutErrors,
    /// A week that exists in the program.
    WeekInProgram,
    /// A day that exists in the week (or, for an edit to every week, in at
    /// least one of them).
    DayInWeek,
    /// A position among the weeks, or among the days of the week.
    PositionInRange,
    /// A name that a week or day heading can contain.
    HeadingName,
    /// A reuse whose target remains after the edit.
    ReuseTargetKept,
    /// A repeated line that stays on the same ordinal day number in all of its
    /// weeks.
    RepeatKept,
    /// A repeated line whose weeks a single week range can cover.
    WeeksInOneRange,
    /// A line that resolves as it did before the edit.
    SameMeaning,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `edit.program-without-errors`.
    EditExpected {
        ProgramWithoutErrors => "edit.program-without-errors",
        WeekInProgram => "edit.week-in-program",
        DayInWeek => "edit.day-in-week",
        PositionInRange => "edit.position-in-range",
        HeadingName => "edit.heading-name",
        ReuseTargetKept => "edit.reuse-target-kept",
        RepeatKept => "edit.repeat-kept",
        WeeksInOneRange => "edit.weeks-in-one-range",
        SameMeaning => "edit.same-meaning",
    }
}

impl fmt::Display for EditExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ProgramWithoutErrors => "a program with no errors",
            Self::WeekInProgram => "a week that exists in the program",
            Self::DayInWeek => "a day that exists in the week",
            Self::PositionInRange => "a position that the week or day can have",
            Self::HeadingName => "a name that a week or day heading can contain",
            Self::ReuseTargetKept => "a reuse whose target remains after the edit",
            Self::RepeatKept => {
                "a repeated line that stays on the same day number in all of its weeks"
            }
            Self::WeeksInOneRange => "a repeated line whose weeks a single week range can cover",
            Self::SameMeaning => "a line whose meaning the edit preserves",
        })
    }
}

/// Applies an edit to the program text in `tree`, given its resolved form
/// `resolved`. Everything that the edit neither inserts nor removes resolves as
/// it did before. See the module documentation for the rules.
///
/// ```
/// use workload::{Exercise, ExerciseList, ExerciseOrigin, StructureEdit};
/// use workload::model::Program;
///
/// let text = "# Volume\n## Pull\nPendlay Row [1-2] / 4x8\n# Deload\n## Pull\n";
/// let tree = workload::parse(text).tree;
/// let program = Program::from_tree(&tree);
/// let exercises = ExerciseList::new([Exercise::new("Pendlay Row", ExerciseOrigin::BuiltIn)]);
/// let resolved = workload::resolve(&program, &exercises);
///
/// let edit = StructureEdit::RemoveWeek { week: 1 };
/// let edited = workload::edit_structure(&tree, &resolved, &edit);
/// assert_eq!(edited.as_deref(), Ok("# Deload\n## Pull\nPendlay Row / 4x8\n"));
/// ```
///
/// # Errors
///
/// Returns the reasons that the edit can't be made, as diagnostics positioned
/// in the original text: the program has errors, the edit names something that
/// doesn't exist in the program, or the meaning of a remaining line would
/// change.
pub fn edit_structure(
    tree: &Tree,
    resolved: &Resolved<'_>,
    edit: &StructureEdit,
) -> Result<String, Vec<Diagnostic>> {
    let program = Program::from_tree(tree);
    let source = tree.to_string();
    let text = Text::new(tree);
    let original = Original::new(&source, &text);
    if !is_without_errors(&source, tree.mode(), &program, resolved) {
        return Err(vec![Diagnostic {
            line: 1,
            column: 0,
            found: String::new(),
            expected: EditExpected::ProgramWithoutErrors.into(),
            week: None,
        }]);
    }
    let mut outline = Outline::new(tree);
    apply(edit, &mut outline, &original)?;
    let mut proposal = references::propose(&original, &program, resolved, &mut outline);
    let written = outline.written(original.text, &proposal.edits);
    let parse = crate::parse_with_mode(&written.text, tree.mode());
    let read = Program::from_tree(&parse.tree);
    let structure_errors = read.structure_errors();
    let edited = resolve(&read, resolved.exercise_list());
    let line_was = |entry: &Entry| written.line_at(widen(entry.span().start().line()));
    let mut changed = proof::changed(
        original.text,
        resolved,
        &edited,
        &proposal.places,
        &line_was,
    );
    let errors = parse.errors.iter().chain(&structure_errors);
    for line in written.misread(&parse.tree, errors.chain(&edited.errors)) {
        changed.entry(line).or_default();
    }
    if changed.is_empty() {
        return Ok(written.text);
    }
    if !proposal.problems.is_empty() {
        (proposal.problems).sort_by_key(|problem| (problem.line, problem.column));
        return Err(proposal.problems);
    }
    let changed = changed.into_iter();
    let changed = changed.map(|(line, week)| original.line(line, EditExpected::SameMeaning, week));
    Err(changed.collect())
}

struct Original<'a, 't> {
    source: &'a str,
    text: &'a Text<'t>,
    numbers: Vec<u32>,
}

impl<'a, 't> Original<'a, 't> {
    fn new(source: &'a str, text: &'a Text<'t>) -> Self {
        let mut numbers: Vec<_> = text.index_by_physical_line.keys().copied().collect();
        numbers.sort_unstable();
        Self {
            source,
            text,
            numbers,
        }
    }

    fn within(
        &self,
        line: usize,
        range: Range<usize>,
        expected: EditExpected,
        week: Option<usize>,
    ) -> Diagnostic {
        let text = self.text.text(line);
        let found = text[range.clone()].trim_start_matches(is_space_or_continuation);
        let start = range.end - found.len();
        let found = found.lines().next().unwrap_or_default().before_spaces();
        let within = Locator::new(text).diagnostic(start, start + found.len(), expected.into());
        Diagnostic {
            line: widen(self.numbers[line]) + within.line - 1,
            week: week.map(|index| index + 1),
            ..within
        }
    }

    fn line(&self, line: usize, expected: EditExpected, week: Option<usize>) -> Diagnostic {
        let text = self.text.text(line);
        let exercise = self.text.tree.lines()[line].exercise();
        let end = exercise.map_or(text.len(), |exercise| exercise.header_span().end);
        self.within(line, 0..end, expected, week)
    }

    fn number(&self, number: u32, expected: EditExpected, week: Option<&Week>) -> Diagnostic {
        let end = self.source.len();
        let at = match week {
            Some(week) => self.line(week.heading_line(), expected, week.was),
            None => Locator::new(self.source).diagnostic(end, end, expected.into()),
        };
        Diagnostic {
            found: number.to_string(),
            ..at
        }
    }
}

fn apply(
    edit: &StructureEdit,
    outline: &mut Outline<'_>,
    original: &Original<'_, '_>,
) -> Result<(), Vec<Diagnostic>> {
    let count = outline.weeks.len();
    let week_in_program = |week| {
        let missing = || vec![original.number(week, EditExpected::WeekInProgram, None)];
        index_in(week, count).ok_or_else(missing)
    };
    let position = |to, positions| {
        let missing = || vec![original.number(to, EditExpected::PositionInRange, None)];
        index_in(to, positions).ok_or_else(missing)
    };
    match edit {
        StructureEdit::InsertWeek { at, name, days } => {
            let index = position(*at, count + 1)?;
            let names = [("week", name)].into_iter();
            let mut days = headings(names.chain(days.iter().map(|day| ("day", day))))?;
            let week = days.remove(0);
            outline.insert_week(index, week, days);
        }
        StructureEdit::RemoveWeek { week } => {
            let index = week_in_program(*week)?;
            outline.remove_week(index);
        }
        StructureEdit::MoveWeek { week, to } => {
            let index = week_in_program(*week)?;
            let to = position(*to, count)?;
            outline.move_week(index, to);
        }
        StructureEdit::InsertDay { weeks, at, name } => {
            let takes = |week: &Week| index_in(*at, week.days.len() + 1);
            let found = (*at, EditExpected::PositionInRange);
            let days = days(outline, original, *weeks, takes, found)?;
            let headings = headings([("day", name)])?;
            for (week, index) in days {
                outline.insert_day(week, index, headings[0].clone());
            }
        }
        StructureEdit::RemoveDay { weeks, day } => {
            let has = |week: &Week| index_in(*day, week.days.len());
            let found = (*day, EditExpected::DayInWeek);
            for (week, index) in days(outline, original, *weeks, has, found)? {
                outline.weeks[week].remove_day(index);
            }
        }
        StructureEdit::MoveDay { weeks, day, to } => {
            let has = |week: &Week| index_in(*day, week.days.len());
            let found = (*day, EditExpected::DayInWeek);
            let days = days(outline, original, *weeks, has, found)?;
            let short = days.iter().map(|(week, _)| &outline.weeks[*week]);
            let short = short.filter(|week| index_in(*to, week.days.len()).is_none());
            let expected = EditExpected::PositionInRange;
            let errors = short.map(|week| original.number(*to, expected, Some(week)));
            let errors: Vec<_> = errors.collect();
            if !errors.is_empty() {
                return Err(errors);
            }
            for (week, index) in days {
                outline.weeks[week].move_day(index, widen(*to) - 1);
            }
        }
    }
    Ok(())
}

fn index_in(number: u32, count: usize) -> Option<usize> {
    widen(number).checked_sub(1).filter(|index| *index < count)
}

fn days(
    outline: &Outline<'_>,
    original: &Original<'_, '_>,
    weeks: Weeks,
    find: impl Fn(&Week) -> Option<usize>,
    (number, expected): (u32, EditExpected),
) -> Result<Vec<(usize, usize)>, Vec<Diagnostic>> {
    let all = &outline.weeks;
    let (days, missing_at): (Vec<_>, _) = match weeks {
        Weeks::One(week) => {
            let missing = || vec![original.number(week, EditExpected::WeekInProgram, None)];
            let index = index_in(week, all.len()).ok_or_else(missing)?;
            let day = find(&all[index]).map(|day| (index, day));
            (day.into_iter().collect(), Some(&all[index]))
        }
        Weeks::Every => {
            let days = all.iter().enumerate();
            let days = days.filter_map(|(index, week)| Some((index, find(week)?)));
            (days.collect(), None)
        }
    };
    if days.is_empty() {
        return Err(vec![original.number(number, expected, missing_at)]);
    }
    Ok(days)
}

fn headings<'a>(
    names: impl IntoIterator<Item = (&'static str, &'a String)>,
) -> Result<Vec<String>, Vec<Diagnostic>> {
    let mut errors = Vec::new();
    let mut headings = Vec::new();
    for (kind, name) in names {
        match crate::print(&tagged(kind, vec![("name", name.as_str().into())])) {
            Ok(heading) => headings.push(heading),
            Err(_) => errors.push(Diagnostic {
                line: 1,
                column: 0,
                found: name.clone(),
                expected: EditExpected::HeadingName.into(),
                week: None,
            }),
        }
    }
    if errors.is_empty() {
        Ok(headings)
    } else {
        Err(errors)
    }
}
