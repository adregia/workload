//! Resolves a program into concrete workouts: validates exercise names against
//! the caller's exercise list and checks written values, expands weekly
//! repeats, resolves cross-line reuse, computes inherited progressions, update
//! scripts, warmups, descriptions, and supersets, and expands concrete sets.
//! Submodules own individual passes: value validation (`validate`), repeat
//! placement (`repeats`), reuse and section-wide overrides (`reuse`), per-line
//! and copied properties (`properties`), inheritance (`progressions`,
//! `warmups`, and `descriptions`), set expansion (`sets`), and JSON
//! serialization (`json`).
//!
//! # Rules
//!
//! - **(observed)** Naming an exercise absent from the user's exercise list is
//!   an error. Because a user's exercises comprise both built-in and custom
//!   exercises, the caller supplies the complete list; Workload ships none.
//! - **(observed)** Exercise names match case-insensitively. Both sides are
//!   folded via Rust's Unicode lowercase mapping, [`str::to_lowercase`]. (Our
//!   own choice for the mapping.)
//!   **(pending)** How upstream folds the case of non-ASCII letters.
//! - Names in the list are taken verbatim: internal and surrounding whitespace
//!   is neither trimmed nor collapsed, so `Yoke  Walk` (two spaces) doesn't
//!   match `Yoke Walk`. (Our own choice.)
//!   **(pending)** Whether upstream ignores internal whitespace differences in
//!   exercise names.
//! - When two entries in the exercise list differ only in case, lookup returns
//!   the first one provided; the same applies when a built-in and a custom
//!   exercise share a name. (Our own choice.)
//!   **(pending)** Which entry upstream selects in a case collision.
//! - Every variant in a header is validated regardless of whether it's marked
//!   current, while labels and equipment aren't validated. (Our own choice.)
//!   **(pending)** Whether upstream validates every variant and whether it
//!   validates equipment against the exercise.
//! - **(doc)** A line with `used: none` is a template and needn't name a real
//!   exercise, so its names aren't validated. Only that individual line is
//!   treated as a template. (Our own choice.)
//!   **(pending)** Whether `used: none` carries over to the same exercise in
//!   later weeks.
//! - Lines with header syntax errors are skipped during name validation, since
//!   the parser has already reported the error. (Our own choice.)
//! - Each unknown exercise name is reported at its first character with the
//!   name as written as `found`. Diagnostics are emitted in source order, once
//!   per written name. (Our own choice.)
//!   **(pending)** Where upstream anchors unknown-name diagnostics.
//! - **(doc)** A template never appears in a workout, so it's omitted from
//!   resolved days, though reuse directives can still target it. Until omitted
//!   at the end of resolution, a template participates in every pass like a
//!   normal line: it's placed, inherits properties, and passes its progression,
//!   warmup, and description on to the same exercise. (Our own choice for what
//!   it passes on.)
//!   **(pending)** Whether upstream lets a template propagate these properties
//!   other than through explicit reuse.
//! - **(doc)** `superset:` assigns an exercise to a named group within its day.
//!   A day's groups appear in order of their first member, and each group lists
//!   its exercises in day order. Group names are compared case-sensitively,
//!   single-exercise groups are permitted, and templates never join a group.
//!   Superset membership belongs strictly to the line where it's written: set
//!   reuse doesn't copy it, and later weeks don't inherit it. (Our own choice
//!   for these details.)
//!   **(pending)** Whether upstream compares superset group names
//!   case-insensitively and how it handles a single-exercise group.
//! - Diagnostics from all passes are merged in source order (by line, then
//!   column). Week-specific errors record the 1-based week number counted among
//!   weeks with an explicit week line. Each diagnostic's `found` text is the
//!   source slice at its location, truncated at the end of its physical line.
//!   (Our own choice.)

mod descriptions;
mod json;
mod progressions;
mod properties;
mod repeats;
mod reuse;
mod sets;
mod validate;
mod warmups;

pub use sets::{ResolvedSet, SetTimer, SetVariation};

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::diagnostic::Diagnostic;
use crate::model::{Day, Entry, Heading, Location, Program, Section, Week};
use crate::scan::{is_whitespace_or_continuation, utf16_len};
use crate::{CustomCall, Header, Progress, PropertyValue, SectionKind, SetList};

/// Semantic constraints expected by the resolver when a diagnostic is reported.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveExpected {
    /// An exercise present in the caller's exercise list.
    KnownExercise,
    /// An exercise not already present on the same day (by label and name).
    ExerciseOncePerDay,
    /// An existing exercise line matching the reuse reference.
    ReuseTarget,
    /// A week number within the bounds of the program.
    WeekInProgram,
    /// A day number within the bounds of the target week.
    DayInWeek,
    /// A reuse target appearing on a single day of the week, or an explicit
    /// `[day]` or `[week:day]` selector.
    TargetOnOneDay,
    /// A reuse target that doesn't itself reuse another line.
    TargetWithoutReuse,
    /// A reuse target with a single exercise name and no `|` variants.
    TargetWithoutVariants,
    /// At most one reuse directive per exercise line.
    OneReusePerLine,
    /// At most one section each of `progress:`, `update:`, `warmup:`, and
    /// `superset:` per exercise line.
    OnePropertyPerLine,
    /// A progression matching the exercise's existing one, or `progress: none`.
    OneProgressionPerExercise,
    /// A reuse target whose script is an inline `{~`…`~}` block rather than
    /// another reuse.
    TargetWithScript,
    /// A reuse target whose description doesn't itself reuse another line.
    DescriptionWithoutReuse,
    /// An RPE value between 0 and 10 (inclusive).
    RpeInRange,
    /// A set label of at most 8 characters.
    ShorterSetLabel,
    /// An attempts-needed count of 1 or more.
    AttemptsNeeded,
    /// At most 1000 sets in a single set list or warmup.
    FewerSets,
}

impl fmt::Display for ResolveExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::KnownExercise => "an exercise from the exercise list",
            Self::ExerciseOncePerDay => "an exercise that is not already on this day",
            Self::ReuseTarget => "an exercise line that the reuse names",
            Self::WeekInProgram => "a week that the program has",
            Self::DayInWeek => "a day that the week has",
            Self::TargetOnOneDay => {
                "the line to reuse on one day of the week, or its day as `[day]` or `[week:day]`"
            }
            Self::TargetWithoutReuse => "a line to reuse that does not reuse another line",
            Self::TargetWithoutVariants => "a line to reuse without `|` variants",
            Self::OneReusePerLine => "one reuse per exercise line",
            Self::OnePropertyPerLine => {
                "at most one section of each of `progress:`, `update:`, `warmup:`, and `superset:` per exercise line"
            }
            Self::OneProgressionPerExercise => {
                "the progression this exercise already has, or `progress: none`"
            }
            Self::TargetWithScript => "a line to reuse whose script is a `{~ ~}` block of its own",
            Self::DescriptionWithoutReuse => {
                "a line to reuse whose description does not reuse another"
            }
            Self::RpeInRange => "an RPE from 0 to 10",
            Self::ShorterSetLabel => "a set label of at most 8 characters",
            Self::AttemptsNeeded => "1 or more attempts needed",
            Self::FewerSets => "at most 1000 sets in one set list or warmup",
        })
    }
}

/// An exercise definition supplied by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exercise {
    name: String,
    origin: ExerciseOrigin,
}

impl Exercise {
    /// Creates an exercise entry with the given name and origin.
    pub fn new(name: impl Into<String>, origin: ExerciseOrigin) -> Self {
        Self {
            name: name.into(),
            origin,
        }
    }

    /// The exercise name as supplied.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the exercise is built in or user-defined.
    pub fn origin(&self) -> ExerciseOrigin {
        self.origin
    }
}

/// Whether an exercise is built in or user-defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExerciseOrigin {
    /// A standard exercise available to all users.
    BuiltIn,
    /// A custom exercise defined by the user.
    Custom,
}

/// The list of known exercises a program may reference. The caller supplies
/// the full list; Workload ships no built-in list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExerciseList {
    by_name: HashMap<String, Exercise>,
}

impl ExerciseList {
    /// Builds an exercise list from an iterator of exercises. When two entries
    /// differ only in case, the first one supplied takes precedence.
    pub fn new(exercises: impl IntoIterator<Item = Exercise>) -> Self {
        let mut by_name = HashMap::new();
        for exercise in exercises {
            by_name.entry(fold(&exercise.name)).or_insert(exercise);
        }
        Self { by_name }
    }

    /// Looks up an exercise by name, matching case-insensitively.
    pub fn lookup(&self, name: &str) -> Option<&Exercise> {
        self.by_name.get(&fold(name))
    }
}

/// The result of resolving a program: concrete weeks and days with repeats,
/// reuse, and inheritance applied, together with any diagnostics.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved<'p> {
    weeks: Vec<ResolvedWeek<'p>>,
    /// Diagnostics produced during resolution, in source order.
    pub errors: Vec<Diagnostic>,
}

impl<'p> Resolved<'p> {
    /// The resolved weeks that have an explicit week line, in source order.
    pub fn weeks(&self) -> &[ResolvedWeek<'p>] {
        &self.weeks
    }
}

/// A week in a resolved program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWeek<'p> {
    heading: &'p Heading,
    days: Vec<ResolvedDay<'p>>,
}

impl<'p> ResolvedWeek<'p> {
    /// The week's heading line.
    pub fn heading(&self) -> &'p Heading {
        self.heading
    }

    /// The resolved days that have an explicit day line, in source order.
    pub fn days(&self) -> &[ResolvedDay<'p>] {
        &self.days
    }
}

/// A day within a resolved week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDay<'p> {
    heading: &'p Heading,
    exercises: Vec<ResolvedExercise<'p>>,
}

impl<'p> ResolvedDay<'p> {
    /// The day's heading line.
    pub fn heading(&self) -> &'p Heading {
        self.heading
    }

    /// The exercises scheduled on this day, ordered by any explicit order
    /// numbers (with unnumbered lines keeping source order). Template lines
    /// (`used: none`) are omitted.
    pub fn exercises(&self) -> &[ResolvedExercise<'p>] {
        &self.exercises
    }

    /// The superset groups on this day, ordered by their first member.
    pub fn supersets(&self) -> Vec<Superset<'_, 'p>> {
        let mut groups: Vec<Superset<'_, 'p>> = Vec::new();
        let mut by_name = HashMap::new();
        for exercise in &self.exercises {
            let Some(name) = exercise.superset else {
                continue;
            };
            let at = *by_name.entry(name).or_insert_with(|| {
                groups.push(Superset {
                    name,
                    exercises: Vec::new(),
                });
                groups.len() - 1
            });
            groups[at].exercises.push(exercise);
        }
        groups
    }
}

/// A group of exercises on a single day sharing the same `superset:` name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Superset<'a, 'p> {
    name: &'p str,
    exercises: Vec<&'a ResolvedExercise<'p>>,
}

impl<'a, 'p> Superset<'a, 'p> {
    /// The superset group name as written.
    pub fn name(&self) -> &'p str {
        self.name
    }

    /// The exercises belonging to this group, in day order.
    pub fn exercises(&self) -> &[&'a ResolvedExercise<'p>] {
        &self.exercises
    }
}

/// The resolved warmup configuration for an exercise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warmup<'p> {
    /// No `warmup:` was written or inherited, so the default warmup applies.
    Default,
    /// Warmup was explicitly disabled via `warmup: none`.
    None,
    /// Explicit or inherited warmup sets.
    Sets(&'p SetList),
}

impl<'p> Warmup<'p> {
    /// Expands the warmup into concrete sets in order, yielding nothing for
    /// [`Warmup::Default`] or [`Warmup::None`]. Lists exceeding 1000 sets
    /// (reported as an error) are truncated to their first 1000.
    pub fn sets(self) -> impl Iterator<Item = ResolvedSet<'p>> {
        let list = match self {
            Self::Sets(list) => Some(list),
            Self::Default | Self::None => None,
        };
        list.into_iter().flat_map(sets::sets_of)
    }
}

/// A resolved exercise scheduled on a specific day, either written directly on
/// that day or repeated from another week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedExercise<'p> {
    entry: &'p Entry,
    header: &'p Header,
    reused: Option<&'p Entry>,
    set_lists: Arc<[SetList]>,
    progress: Option<Cow<'p, Progress>>,
    update: Option<Cow<'p, CustomCall>>,
    warmup: Warmup<'p>,
    description: Option<&'p str>,
    superset: Option<&'p str>,
}

impl<'p> ResolvedExercise<'p> {
    /// The source exercise entry as written (which may reside in another week).
    pub fn entry(&self) -> &'p Entry {
        self.entry
    }

    /// The source entry targeted by this line's reuse directive, if one
    /// resolved successfully.
    pub fn reused(&self) -> Option<&'p Entry> {
        self.reused
    }

    /// The resolved set lists with section-wide overrides applied: either the
    /// line's own set lists, or the reused line's when this line defines none.
    pub fn set_lists(&self) -> &[SetList] {
        &self.set_lists
    }

    /// The set lists represented as set variations, each expanding to its
    /// concrete sets. See the `sets` module documentation for expansion rules.
    pub fn set_variations(&self) -> Vec<SetVariation<'_>> {
        sets::variations(&self.set_lists)
    }

    /// The exercise's program-wide progression, with any reused script merged
    /// in. Returns `None` if no progression applies or if `progress: none`
    /// disables it on this instance; never returns [`Progress::None`].
    pub fn progress(&self) -> Option<&Progress> {
        self.progress.as_deref()
    }

    /// The resolved update script (either the line's own or copied from a
    /// reused line), with any reused script block merged in.
    pub fn update(&self) -> Option<&CustomCall> {
        self.update.as_deref()
    }

    /// The resolved warmup: explicit, copied from a reused line, inherited, or
    /// [`Warmup::Default`].
    pub fn warmup(&self) -> Warmup<'p> {
        self.warmup
    }

    /// The resolved description text (explicit or inherited), with any
    /// description reuse expanded.
    pub fn description(&self) -> Option<&'p str> {
        self.description
    }

    /// The name of this exercise's superset group, if assigned.
    pub fn superset(&self) -> Option<&'p str> {
        self.superset
    }
}

/// Resolves a parsed program against the caller's exercise list: validates
/// names and written values, expands weekly repeats, resolves reuse, and
/// computes inherited properties. See the module documentation for full rules.
pub fn resolve<'p>(program: &'p Program, exercises: &ExerciseList) -> Resolved<'p> {
    let mut errors = unknown_names(program, exercises);
    validate::written_values(program, &mut errors);
    let grid = repeats::place(program, &mut errors);
    let targets = reuse::Targets::new(program, &grid);
    let reused = reuse::resolve(&grid, &targets, &mut errors);
    let lines = properties::of_lines(&grid, &mut errors);
    let written = properties::of_instances(&grid, &lines, &reused);
    let progress = progressions::progressions(&grid, &targets, &written, &mut errors);
    let updates = progressions::updates(&grid, &targets, &reused, &written, &mut errors);
    let warmups = warmups::warmups(&grid, &written);
    let descriptions = descriptions::descriptions(&grid, &targets, &mut errors);
    let mut resolved = Vec::with_capacity(grid.instances.len());
    let outputs = reused.into_iter().zip(progress).zip(updates);
    for (index, ((reused, progress), update)) in outputs.enumerate() {
        let line = &grid.lines[grid.instances[index].line_index];
        let target = reused
            .instance_index
            .map(|at| grid.instances[at].line_index);
        resolved.push((!line.is_template).then(|| ResolvedExercise {
            entry: line.entry,
            header: line.header,
            reused: target.map(|target| grid.lines[target].entry),
            set_lists: reused.set_lists,
            progress,
            update,
            warmup: warmups[index],
            description: descriptions[index],
            superset: written[index].superset,
        }));
    }
    let mut resolved = resolved.into_iter();
    let mut weeks = Vec::with_capacity(grid.weeks.len());
    for week in &grid.weeks {
        let mut days = Vec::with_capacity(week.days.len());
        for day in &week.days {
            let exercises = resolved.by_ref().take(day.instances.len());
            days.push(ResolvedDay {
                heading: day.heading,
                exercises: exercises.flatten().collect(),
            });
        }
        weeks.push(ResolvedWeek {
            heading: week.heading,
            days,
        });
    }
    errors.sort_by_key(|error| (error.line, error.column));
    Resolved { weeks, errors }
}

fn unknown_names(program: &Program, exercises: &ExerciseList) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let entries = program.weeks().iter().flat_map(Week::days);
    for entry in entries.flat_map(Day::entries) {
        let Some(header) = entry.header() else {
            continue;
        };
        if is_template(entry) {
            continue;
        }
        for (variant, column) in header.variants().iter().zip(name_columns(entry)) {
            if exercises.lookup(variant.name()).is_none() {
                let start = entry.header_span().start();
                let expected = ResolveExpected::KnownExercise;
                errors.push(error_at(start, column, variant.name(), expected, None));
            }
        }
    }
    errors
}

fn current<T>(items: &[T], is_marked: impl FnMut(&T) -> bool) -> Option<usize> {
    let marked = items.iter().position(is_marked);
    marked.or_else(|| (!items.is_empty()).then_some(0))
}

fn fold(name: &str) -> String {
    name.to_lowercase()
}

fn is_template(entry: &Entry) -> bool {
    entry.sections().iter().any(|section| {
        matches!(
            section.kind(),
            SectionKind::Property(property) if *property.value() == PropertyValue::Unused
        )
    })
}

fn name_columns(entry: &Entry) -> impl Iterator<Item = usize> + '_ {
    let text = entry.header_text();
    let names = text.find(':').map_or(0, |colon| colon + 1);
    let pieces = text[names..].split('|');
    pieces.scan(utf16_len(&text[..names]), |column, piece| {
        let name = piece.find(|c: char| !c.is_whitespace() && c != '!');
        let at = *column + utf16_len(&piece[..name.unwrap_or(0)]);
        *column += utf16_len(piece) + 1;
        Some(at)
    })
}

fn error_at(
    start: Location,
    column: usize,
    found: &str,
    expected: ResolveExpected,
    week_index: Option<usize>,
) -> Diagnostic {
    Diagnostic {
        line: widen(start.line()),
        column: widen(start.column()).saturating_add(column),
        found: found.to_owned(),
        expected: expected.into(),
        week: week_index.map(|index| index + 1),
    }
}

fn section_error(
    section: &Section,
    expected: ResolveExpected,
    week_index: Option<usize>,
) -> Diagnostic {
    let text = section.text();
    let found = text.trim_start_matches(is_whitespace_or_continuation);
    let before = &text[..text.len() - found.len()];
    let start = section.span().start();
    let found = first_line(found);
    error_at(start, utf16_len(before), found, expected, week_index)
}

fn first_line(text: &str) -> &str {
    let line = text.find('\n').map_or(text, |end| &text[..end]);
    line.trim_end_matches(is_whitespace_or_continuation)
}

fn widen(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::Section;
    use crate::{Expected, parse};

    use ExerciseOrigin::{BuiltIn, Custom};

    pub(crate) type Error = (usize, usize, Option<usize>, String, Expected);

    pub(crate) fn exercises<T>(
        source: &str,
        each: impl Fn(&ResolvedExercise<'_>) -> T,
    ) -> Vec<Vec<Vec<T>>> {
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &ExerciseList::default());
        let weeks = resolved.weeks().iter();
        weeks
            .map(|week| {
                let days = week.days().iter();
                days.map(|day| day.exercises().iter().map(&each).collect())
                    .collect()
            })
            .collect()
    }

    pub(crate) fn placed(source: &str) -> Vec<Vec<Vec<String>>> {
        exercises(source, |exercise| header(exercise.entry()))
    }

    pub(crate) fn set_lists(source: &str) -> Vec<Vec<Vec<String>>> {
        exercises(source, |exercise| {
            let lists = exercise.set_lists().iter().map(ToString::to_string);
            lists.collect::<Vec<_>>().join(" / ")
        })
    }

    pub(crate) fn reused(source: &str) -> Vec<Vec<Vec<Option<String>>>> {
        exercises(source, |exercise| exercise.reused().map(header))
    }

    pub(crate) fn progress(source: &str) -> Vec<Vec<Vec<String>>> {
        exercises(source, |exercise| {
            (exercise.progress()).map_or(String::new(), ToString::to_string)
        })
    }

    pub(crate) fn updates(source: &str) -> Vec<Vec<Vec<String>>> {
        exercises(source, |exercise| {
            (exercise.update()).map_or(String::new(), ToString::to_string)
        })
    }

    pub(crate) fn warmups(source: &str) -> Vec<Vec<Vec<String>>> {
        exercises(source, |exercise| match exercise.warmup() {
            Warmup::Default => "default".to_owned(),
            Warmup::None => "none".to_owned(),
            Warmup::Sets(sets) => sets.to_string(),
        })
    }

    pub(crate) fn descriptions(source: &str) -> Vec<Vec<Vec<String>>> {
        exercises(source, |exercise| {
            exercise.description().unwrap_or_default().to_owned()
        })
    }

    fn header(entry: &Entry) -> String {
        entry.header_text().trim().to_owned()
    }

    pub(crate) fn errors_except_unknown_names(source: &str) -> Vec<Error> {
        let program = Program::from_tree(&parse(source).tree);
        let errors = resolve(&program, &ExerciseList::default()).errors;
        let unknown = Expected::Resolve(ResolveExpected::KnownExercise);
        let errors = errors.into_iter().filter(|error| error.expected != unknown);
        let errors = errors.map(|error| {
            (
                error.line,
                error.column,
                error.week,
                error.found,
                error.expected,
            )
        });
        errors.collect()
    }

    pub(crate) fn error_as_written(
        line: usize,
        column: usize,
        found: &str,
        expected: ResolveExpected,
    ) -> Error {
        (line, column, None, found.to_owned(), expected.into())
    }

    pub(crate) fn error_in_week(
        line: usize,
        column: usize,
        week: usize,
        found: &str,
        expected: ResolveExpected,
    ) -> Error {
        (line, column, Some(week), found.to_owned(), expected.into())
    }

    const KNOWN: [&str; 4] = ["Yoke Walk", "Keg Load", "Sandbag Over Bar", "Épée Lunge"];

    fn known() -> ExerciseList {
        ExerciseList::new(KNOWN.map(|name| Exercise::new(name, BuiltIn)))
    }

    fn unknown_names(source: &str, exercises: &ExerciseList) -> Vec<(usize, usize, String)> {
        let program = Program::from_tree(&parse(source).tree);
        let errors = resolve(&program, exercises).errors;
        errors
            .into_iter()
            .map(|error| {
                let expected = Expected::Resolve(ResolveExpected::KnownExercise);
                assert_eq!(error.expected, expected, "{source:?}");
                (error.line, error.column, error.found)
            })
            .collect()
    }

    fn places(places: &[(usize, usize, &str)]) -> Vec<(usize, usize, String)> {
        let owned = places.iter().map(|&(l, c, found)| (l, c, found.to_owned()));
        owned.collect()
    }

    #[test]
    fn every_error_is_at_the_first_character_of_the_name_it_reports() {
        let source = concat!(
            "# Block\n## Day\n",
            "Tyre Flip / 2x3\n",
            "  pull: !Farmer Carry |\tPull 🛷 | Log Lift, bar [2, 1-3] / 1x4\r\n",
            "Keg Toss|!Stone Load, keg [1] / 2x2\n",
        );
        let found = unknown_names(source, &ExerciseList::new([]));
        let names: Vec<&str> = found.iter().map(|(_, _, name)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Tyre Flip",
                "Farmer Carry",
                "Pull 🛷",
                "Log Lift",
                "Keg Toss",
                "Stone Load"
            ]
        );
        let lines: Vec<&str> = source.lines().collect();
        for (line, column, name) in found {
            let units: Vec<u16> = lines[line - 1].encode_utf16().collect();
            let rest =
                String::from_utf16(&units[column..]).expect("the column is between characters");
            assert!(rest.starts_with(&name), "{name:?} at {line}:{column}");
        }
    }

    #[test]
    fn the_default_list_is_empty() {
        assert_eq!(ExerciseList::default(), ExerciseList::new([]));
        assert_ne!(ExerciseList::default(), known());
    }

    #[test]
    fn lookup_finds_a_name_whatever_its_case() {
        let exercises = ExerciseList::new([
            Exercise::new("Yoke Walk", BuiltIn),
            Exercise::new("Épée Lunge", Custom),
        ]);
        for name in ["Yoke Walk", "yoke walk", "YOKE WALK", "yOKE wALK"] {
            let found = exercises.lookup(name).map(Exercise::name);
            assert_eq!(found, Some("Yoke Walk"), "{name}");
        }
        let lunge = exercises.lookup("ÉPÉE LUNGE").unwrap();
        assert_eq!((lunge.name(), lunge.origin()), ("Épée Lunge", Custom));
        assert_eq!(exercises.lookup("Yoke Walks"), None);
        assert_eq!(ExerciseList::new([]).lookup("Yoke Walk"), None);
    }

    #[test]
    fn lookup_finds_the_first_of_two_names_that_differ_only_in_case() {
        let exercises = ExerciseList::new([
            Exercise::new("keg load", Custom),
            Exercise::new("Keg Load", BuiltIn),
            Exercise::new("Yoke Walk", BuiltIn),
            Exercise::new("Yoke Walk", Custom),
        ]);
        let found = |name| exercises.lookup(name).cloned();
        assert_eq!(found("Keg Load"), Some(Exercise::new("keg load", Custom)));
        assert_eq!(
            found("yoke walk"),
            Some(Exercise::new("Yoke Walk", BuiltIn))
        );
    }

    #[test]
    fn whitespace_in_a_name_must_match_exactly() {
        let exercises = ExerciseList::new([
            Exercise::new("Yoke Walk", BuiltIn),
            Exercise::new(" Keg Load", BuiltIn),
        ]);
        for name in ["Yoke  Walk", "Yoke\tWalk", "Keg Load"] {
            assert_eq!(exercises.lookup(name), None, "{name:?}");
        }
        let source = "Yoke  Walk / 3x8\n Keg Load / 2x9";
        assert_eq!(
            unknown_names(source, &exercises),
            places(&[(1, 0, "Yoke  Walk"), (2, 1, "Keg Load")])
        );
    }

    #[test]
    fn each_unknown_name_is_reported_in_source_order_where_it_starts() {
        let source = "Stone Lap / 1x5\n\
                      # Base\n\
                      ## Heavy\n\
                      Yoke Walk / 3x8\n\
                      Keg Lift / 2x9\n\
                      ## Light\n\
                      yoke walk | Sled Shove |  ! KEG LOAD / 3x8\n\
                      # Peak\n\
                      ## Heavy\n\
                      top: Sled Shove | Keg Load |  ! Stone Lap [1, 2-3] / 1x5\n";
        assert_eq!(
            unknown_names(source, &known()),
            places(&[
                (1, 0, "Stone Lap"),
                (5, 0, "Keg Lift"),
                (7, 12, "Sled Shove"),
                (10, 5, "Sled Shove"),
                (10, 32, "Stone Lap"),
            ])
        );
    }

    #[test]
    fn every_name_is_unknown_to_an_empty_list() {
        let empty = ExerciseList::new([]);
        assert_eq!(
            unknown_names("Yoke Walk | Keg Load", &empty),
            places(&[(1, 0, "Yoke Walk"), (1, 12, "Keg Load")])
        );
        assert_eq!(unknown_names("", &empty), []);
    }

    #[test]
    fn the_place_counts_utf16_code_units_after_continuations_and_script_blocks() {
        let source = "Yoke Walk / 3x8 \\\r\n  / 90s\r\n\
                      Keg Load / update: custom() {~\n  laps += 1\n~} / 2x9\r\n\
                      \u{20}\u{20}🛷 sled: Keg Load | 🛷 Shove / 1x5\n\
                      \t!Stone 🪨 Lap | Ghost Lift\n";
        assert_eq!(
            unknown_names(source, &known()),
            places(&[
                (6, 22, "🛷 Shove"),
                (7, 2, "Stone 🪨 Lap"),
                (7, 17, "Ghost Lift"),
            ])
        );
    }

    #[test]
    fn labels_and_equipment_are_not_checked() {
        let source = "Odd Label: Yoke Walk, unheard-of harness / 3x8\nKeg Load, band";
        assert_eq!(unknown_names(source, &known()), []);
    }

    #[test]
    fn a_template_line_is_not_checked_but_the_same_name_elsewhere_is() {
        let source = "# Base\n\
                      Template Row / 3x8 / used: none\n\
                      Placeholder | Stand-in / used: none / 1x5\n\
                      Ghost Lift / superset: a\n\
                      Yoke Walk / ...Template Row\n\
                      # Peak\n\
                      Template Row / 3x8\n";
        assert_eq!(
            unknown_names(source, &known()),
            places(&[(4, 0, "Ghost Lift"), (7, 0, "Template Row")])
        );
    }

    #[test]
    fn a_line_whose_header_did_not_parse_is_not_checked() {
        let source = "Sled Shove | / 3x8\n\
                      Keg Lift [2-] / 3x8\n\
                      Stone Lap \\\n/ 3x8\n\
                      Rogue Lift {~ x ~}\n\
                      Odd Lift / 3X8\n";
        let parse = parse(source);
        let syntax: Vec<_> = parse.errors.iter().map(|error| error.line).collect();
        assert_eq!(syntax, [1, 2, 3, 5, 6]);
        assert_eq!(
            unknown_names(source, &known()),
            places(&[(6, 0, "Odd Lift")])
        );
    }

    #[test]
    fn errors_come_in_source_order_and_an_error_about_one_week_names_it() {
        let source = "# Base\n## Heavy\nKeg Load / ...Sled Drag\nkeg load\n# Build\n## Heavy\nTyre Toss / ...Keg Load\n";
        let program = Program::from_tree(&parse(source).tree);
        let errors = resolve(&program, &known()).errors;
        let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();
        assert_eq!(
            messages,
            [
                "line 3, column 11, in week 1: expected an exercise line that the reuse names, found `...Sled Drag`",
                "line 4, column 0, in week 1: expected an exercise that is not already on this day, found `keg load`",
                "line 7, column 0: expected an exercise from the exercise list, found `Tyre Toss`",
                "line 7, column 12, in week 2: expected an exercise line that the reuse names, found `...Keg Load`",
            ]
        );
    }

    #[test]
    fn every_short_program_resolves_to_lines_from_their_weeks_with_errors_in_place() {
        let pieces = [
            "# Base\n## Heavy",
            "## Light",
            "Keg Load [1-3] / 3x5 / 60s / progress: lp(5lb, 0)",
            "Keg Load / ...Log Press / progress: none / superset: b",
            "top: Log Press | Keg Load [2, 0-2] / 2x2 @8 / superset: a",
            "// ...Keg Load\nLog Press [1] / ...top: Log Press / ...Keg Load[2] / warmup: 1x5",
            "  log press, band [3-1] / 1x1 / 90s / ...Keg Load[1:1] / used: none \\\n  / progress: custom() { ...Keg Load }",
            "Keg Load | / 3x5 @12 (overlong label)",
            "# Peak",
            "// pull\nLog Press / progress: dp(5lb, 8, 12) / update: custom(a: 1) { ...log press } / superset: a",
        ];
        let mut source = String::new();
        for len in 0..=5 {
            for mut n in 0..pieces.len().pow(len) {
                source.clear();
                for _ in 0..len {
                    source.push_str(pieces[n % pieces.len()]);
                    source.push('\n');
                    n /= pieces.len();
                }
                check_resolved(&source);
            }
        }
    }

    fn check_resolved(source: &str) {
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &ExerciseList::default());
        let mut written = HashMap::new();
        let weeks = program
            .weeks()
            .iter()
            .filter(|week| week.heading().is_some());
        for (w, week) in weeks.enumerate() {
            let days = week.days().iter().filter(|day| day.heading().is_some());
            for (d, day) in days.enumerate() {
                for entry in day.entries() {
                    written.insert(std::ptr::from_ref(entry), (w, d));
                }
            }
        }
        let mut progressions = HashMap::new();
        for (w, week) in resolved.weeks().iter().enumerate() {
            for (d, day) in week.days().iter().enumerate() {
                check_supersets(source, day);
                let mut identities = Vec::new();
                for exercise in day.exercises() {
                    let entry = exercise.entry();
                    assert!(!is_template(entry), "{source:?}");
                    let header = entry.header().expect("a placed line has a header");
                    let names = header.variants().iter().map(|v| fold(v.name()));
                    let identity = (header.label(), names.collect::<Vec<_>>());
                    assert!(!identities.contains(&identity), "{source:?}");
                    let own_or_copied = first_progress(entry)
                        .or_else(|| exercise.reused().and_then(first_progress));
                    if own_or_copied == Some(&Progress::None) {
                        assert_eq!(exercise.progress(), None, "{source:?}");
                    }
                    if let Some(progress) = exercise.progress() {
                        assert_ne!(progress, &Progress::None, "{source:?}");
                        let first = progressions.entry(identity.clone()).or_insert(progress);
                        assert_eq!(*first, progress, "{source:?}");
                    }
                    identities.push(identity);
                    let (written_week, written_day) = written[&std::ptr::from_ref(entry)];
                    let range = header.position().and_then(crate::Position::weeks);
                    let week_number = u32::try_from(w + 1).unwrap();
                    let in_range = range
                        .is_some_and(|range| (range.first()..=range.last()).contains(&week_number));
                    assert!(written_week == w || in_range, "{source:?}");
                    assert_eq!(written_day, d, "{source:?}");
                    if let Some(target) = exercise.reused() {
                        assert!(!std::ptr::eq(target, entry), "{source:?}");
                        let kinds = target.sections().iter().map(Section::kind);
                        let reuses = kinds.filter(|kind| matches!(kind, SectionKind::Reuse(_)));
                        assert_eq!(reuses.count(), 0, "{source:?}");
                        assert_eq!(target.header().unwrap().variants().len(), 1);
                    }
                }
            }
        }
        let places: Vec<_> = (resolved.errors.iter())
            .map(|error| (error.line, error.column))
            .collect();
        assert!(places.is_sorted(), "{source:?}");
        for error in &resolved.errors {
            let as_written = [
                ResolveExpected::KnownExercise,
                ResolveExpected::RpeInRange,
                ResolveExpected::ShorterSetLabel,
                ResolveExpected::AttemptsNeeded,
                ResolveExpected::FewerSets,
            ];
            let as_written = as_written.map(Expected::from).contains(&error.expected);
            let weeks = 1..=resolved.weeks().len();
            let in_a_week = error.week.is_some_and(|week| weeks.contains(&week));
            assert_eq!(in_a_week, !as_written, "{source:?}");
            assert_eq!(error.week.is_none(), as_written, "{source:?}");
            let start: usize = (source.split_inclusive('\n'))
                .take(error.line - 1)
                .map(str::len)
                .sum();
            let physical = source[start..].split('\n').next().unwrap();
            let at = crate::exercise::tests::byte_at_column(physical, error.column);
            assert!(physical[at..].starts_with(&error.found), "{source:?}");
        }
    }

    fn check_supersets(source: &str, day: &ResolvedDay<'_>) {
        let exercises = day.exercises().iter();
        let mut ungrouped: Vec<_> = exercises.filter(|e| e.superset().is_some()).collect();
        for group in day.supersets() {
            let first = ungrouped.first().and_then(|e| e.superset());
            assert_eq!(first, Some(group.name()), "{source:?}");
            let (members, rest) = ungrouped
                .into_iter()
                .partition::<Vec<_>, _>(|e| e.superset() == Some(group.name()));
            assert_eq!(group.exercises(), members, "{source:?}");
            ungrouped = rest;
        }
        assert!(ungrouped.is_empty(), "{source:?}");
    }

    fn first_progress(entry: &Entry) -> Option<&Progress> {
        entry
            .sections()
            .iter()
            .find_map(|section| match section.kind() {
                SectionKind::Property(property) => match property.value() {
                    PropertyValue::Progress(progress) => Some(progress),
                    _ => None,
                },
                _ => None,
            })
    }

    #[test]
    fn superset_groups_come_in_the_order_of_their_first_exercise_and_leave_out_templates() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / superset: a\n\
                      Log Press / superset: b\n\
                      Atlas Stone / used: none / superset: a\n\
                      Yoke Walk / superset: a\n\
                      Sled Drag\n\
                      Tyre Flip / superset: A\n\
                      Farmer Hold / ...Keg Load\n\
                      # Build\n## Heavy\n\
                      Keg Load\n";
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &ExerciseList::default());
        let groups: Vec<Vec<(&str, Vec<String>)>> = (resolved.weeks().iter())
            .map(|week| {
                let groups = week.days()[0].supersets();
                let groups = groups.iter().map(|group| {
                    let members = group.exercises().iter().map(|e| header(e.entry()));
                    (group.name(), members.collect())
                });
                groups.collect()
            })
            .collect();
        assert_eq!(
            groups,
            [
                vec![
                    ("a", vec!["Keg Load".to_owned(), "Yoke Walk".to_owned()]),
                    ("b", vec!["Log Press".to_owned()]),
                    ("A", vec!["Tyre Flip".to_owned()]),
                ],
                vec![],
            ]
        );
        let supersets = exercises(source, |e| e.superset().unwrap_or_default().to_owned());
        assert_eq!(
            supersets,
            [vec![vec!["a", "b", "a", "", "A", ""]], vec![vec![""]]]
        );
    }

    #[test]
    fn repeated_and_copied_lines_share_their_set_lists_and_scripts() {
        let source = "# Base\n## Heavy\n\
                      Log Press [1-2] / 3x5 / 2x8 / progress: custom(a: 1) {~ p ~} / update: custom(b: 1) {~ u ~}\n\
                      Keg Load [1-2] / ...Log Press / 60s / progress: custom(c: 2) { ...Log Press } / update: custom(d: 2) { ...Log Press }\n\
                      Yoke Walk [1-2] / ...Log Press / progress: custom() { ...Log Press }\n\
                      Sled Drag [1-2] / progress: lp(5lb)\n\
                      # Build\n## Heavy\n";
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &ExerciseList::default());
        let in_week = |week: usize| resolved.weeks()[week].days()[0].exercises();
        let places = |call: &CustomCall| {
            let script = call.script().map(std::ptr::from_ref);
            (script, call.variables().as_ptr())
        };
        let progress = |exercise: &ResolvedExercise<'_>| match exercise.progress() {
            Some(Progress::Custom(call)) => Some(places(call)),
            _ => None,
        };
        let update = |exercise: &ResolvedExercise<'_>| exercise.update().map(places);
        for (base, build) in in_week(0).iter().zip(in_week(1)) {
            assert_eq!(base.set_lists().as_ptr(), build.set_lists().as_ptr());
            assert_eq!(progress(base), progress(build));
            assert_eq!(update(base), update(build));
        }
        let (log, keg, yoke) = (&in_week(0)[0], &in_week(0)[1], &in_week(0)[2]);
        assert_eq!(log.set_lists().as_ptr(), yoke.set_lists().as_ptr());
        assert_eq!((progress(log), update(log)), (progress(yoke), update(yoke)));
        let script = |places: Option<(Option<_>, _)>| places.and_then(|(script, _)| script);
        assert!(script(progress(log)).is_some() && script(update(log)).is_some());
        assert_eq!(script(progress(log)), script(progress(keg)));
        assert_eq!(script(update(log)), script(update(keg)));
    }

    #[test]
    fn what_a_superset_group_gives_outlives_the_resolved_program() {
        fn first_member<'p>(day: &ResolvedDay<'p>) -> (&'p str, &'p Entry) {
            let groups = day.supersets();
            (groups[0].name(), groups[0].exercises()[0].entry())
        }
        let source = "# Base\n## Heavy\nKeg Load / superset: a\n";
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &ExerciseList::default());
        let (name, entry) = first_member(&resolved.weeks()[0].days()[0]);
        drop(resolved);
        assert_eq!((name, header(entry)), ("a", "Keg Load".to_owned()));
    }

    #[test]
    fn a_value_out_of_range_and_a_missing_part_of_a_reuse_have_their_own_messages() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / 3x5 @11 / progress: lp(5lb, 0)\n\
                      Log Press / 1001x1 / 1x1 (ninechars)\n\
                      Tyre Toss / ...Keg Load[3:1]\n\
                      Sled Drag / ...Keg Load[2]\n";
        let program = Program::from_tree(&parse(source).tree);
        let names = ["Keg Load", "Log Press", "Tyre Toss", "Sled Drag"];
        let exercises = ExerciseList::new(names.map(|name| Exercise::new(name, BuiltIn)));
        let errors = resolve(&program, &exercises).errors;
        let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();
        assert_eq!(
            messages,
            [
                "line 3, column 15: expected an RPE from 0 to 10, found `@11`",
                "line 3, column 39: expected 1 or more attempts needed, found `0`",
                "line 4, column 12: expected at most 1000 sets in one set list or warmup, found `1001x1`",
                "line 4, column 25: expected a set label of at most 8 characters, found `(ninechars)`",
                "line 5, column 12, in week 1: expected a week that the program has, found `...Keg Load[3:1]`",
                "line 6, column 12, in week 1: expected a day that the week has, found `...Keg Load[2]`",
            ]
        );
    }

    #[test]
    fn an_unknown_name_has_its_own_message() {
        let program = Program::from_tree(&parse("Yoke Walk\n  Sled Shove / 3x8").tree);
        let errors = resolve(&program, &known()).errors;
        let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();
        assert_eq!(
            messages,
            ["line 2, column 2: expected an exercise from the exercise list, found `Sled Shove`"]
        );
    }
}
