//! Resolves a program; checks its exercise names against the exercises its
//! caller knows and the values written in it, places each exercise line in
//! every week it repeats in, resolves reuse between lines, and gives each
//! exercise its progression, update script, warmup, description, superset,
//! and concrete sets. The rules for checking written values are in
//! `validate`, for placing lines in `repeats`, for reuse and section-wide
//! values in `reuse`, for the properties a line has and copies in
//! `properties`, for inheritance in `progressions`, `warmups`, and
//! `descriptions`, for listing sets in `sets`, and for the JSON in `json`.
//!
//! # Rules
//!
//! - **(observed)** An exercise name that is not one of the user's
//!   exercises is an error. A user's exercises are the built-in ones and the
//!   custom ones they defined, so the caller supplies all of them. Workload
//!   ships no list.
//! - **(observed)** Exercise names match whatever their case. Both names are
//!   compared after Rust's Unicode lowercase mapping, [`str::to_lowercase`].
//!   (Our own choice for the mapping.)
//!   **(pending)** How upstream compares the case of letters outside ASCII.
//! - A name in the list is taken as given: whitespace in it is neither
//!   trimmed nor collapsed, so `Yoke  Walk`, with two spaces, does not match
//!   `Yoke Walk`. (Our own choice.)
//!   **(pending)** Whether upstream ignores whitespace differences inside a
//!   name.
//! - Of two exercises in the list whose names differ only in case, lookup
//!   finds the one given first. That holds for a built-in and a custom
//!   exercise of the same name too. (Our own choice.)
//!   **(pending)** Which one upstream uses.
//! - Every variant of a header is checked, current or not. The label and
//!   the equipment are not. (Our own choice.)
//!   **(pending)** Whether upstream checks every variant, and whether it
//!   checks equipment against the exercise.
//! - **(doc)** A line with `used: none` is a template and need not name a
//!   real exercise, so its names are not checked. Only that line is a
//!   template. (Our own choice.)
//!   **(pending)** Whether `used: none` carries over to the same exercise
//!   in later weeks.
//! - A line whose header has a syntax error is not checked, because the
//!   parser has reported that error. (Our own choice.)
//! - Each unknown name is an error at its first character, and the error
//!   holds the name as written. Errors come in source order, one for each
//!   name written. (Our own choice.)
//!   **(pending)** Where upstream reports an unknown name.
//! - **(doc)** A template never appears in a workout, so it is left out of
//!   the resolved days, and a reuse may still find it. Until it is left
//!   out at the end, it takes part in every step like any other line: it
//!   is placed, it inherits, and it passes on its progression, warmup, and
//!   description to the same exercise. (Our own choice for what it passes
//!   on.)
//!   **(pending)** Whether a template passes these on upstream other than
//!   through a reuse.
//! - **(doc)** `superset:` puts an exercise in a group of its day. The
//!   groups of a day come in the order of their first exercise, and each
//!   holds its exercises in the order of the day. Group names compare
//!   exactly, a group may have one exercise, and a template is never in
//!   one. An exercise's group is its own line's; a set reuse does not copy
//!   it, and it is not inherited. (Our own choice for these details.)
//!   **(pending)** Whether upstream compares group names whatever their
//!   case, and what it does with a group of one.
//! - The errors of every step come together in source order, by line and
//!   then column. An error about one week of the program names that week,
//!   counted from 1 among the weeks with a week line. An error's `found` is
//!   the text at its place, cut at the end of its physical line. (Our own
//!   choice.)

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

/// What the resolver expected where it found a problem.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveExpected {
    /// An exercise in the caller's exercise list.
    KnownExercise,
    /// An exercise that no other line of the day has, by label and name.
    ExerciseOncePerDay,
    /// An exercise line that the reuse names.
    ReuseTarget,
    /// A week number in a reuse that the program has.
    WeekInProgram,
    /// A day number in a reuse that its week has.
    DayInWeek,
    /// The line to reuse on one day of the week, or a bracket that gives
    /// the day.
    TargetOnOneDay,
    /// A line to reuse that has no reuse of its own.
    TargetWithoutReuse,
    /// A line to reuse with one exercise, and no `|` variants.
    TargetWithoutVariants,
    /// At most one reuse on an exercise line.
    OneReusePerLine,
    /// At most one section of each of `progress:`, `update:`, `warmup:`,
    /// and `superset:` on an exercise line.
    OnePropertyPerLine,
    /// The progression the exercise already has, or `progress: none`.
    OneProgressionPerExercise,
    /// A line whose script to reuse is a `{~`…`~}` block of its own.
    TargetWithScript,
    /// A line whose description to reuse does not reuse another.
    DescriptionWithoutReuse,
    /// An RPE from 0 to 10.
    RpeInRange,
    /// A set label of at most 8 characters.
    ShorterSetLabel,
    /// Attempts needed of 1 or more.
    AttemptsNeeded,
    /// At most 1000 sets in one set list or warmup.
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

/// One exercise the caller knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exercise {
    name: String,
    origin: ExerciseOrigin,
}

impl Exercise {
    /// An exercise with this name and origin.
    pub fn new(name: impl Into<String>, origin: ExerciseOrigin) -> Self {
        Self {
            name: name.into(),
            origin,
        }
    }

    /// The name, as given.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the exercise is built in or custom.
    pub fn origin(&self) -> ExerciseOrigin {
        self.origin
    }
}

/// Where an exercise comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExerciseOrigin {
    /// One that every user has.
    BuiltIn,
    /// One that the user defined.
    Custom,
}

/// The exercises a program may name. The caller supplies all of them;
/// Workload ships no list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExerciseList {
    by_name: HashMap<String, Exercise>,
}

impl ExerciseList {
    /// Builds the list. Of two exercises whose names differ only in case,
    /// the first one given is kept.
    pub fn new(exercises: impl IntoIterator<Item = Exercise>) -> Self {
        let mut by_name = HashMap::new();
        for exercise in exercises {
            by_name.entry(fold(&exercise.name)).or_insert(exercise);
        }
        Self { by_name }
    }

    /// The exercise with this name, whatever its case.
    pub fn lookup(&self, name: &str) -> Option<&Exercise> {
        self.by_name.get(&fold(name))
    }
}

/// What resolving a program found: the program with its repeats and reuse
/// resolved, and the problems found.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved<'p> {
    weeks: Vec<ResolvedWeek<'p>>,
    /// The problems found, in source order.
    pub errors: Vec<Diagnostic>,
}

impl<'p> Resolved<'p> {
    /// The weeks that have a week line, in order.
    pub fn weeks(&self) -> &[ResolvedWeek<'p>] {
        &self.weeks
    }
}

/// A week of the resolved program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWeek<'p> {
    heading: &'p Heading,
    days: Vec<ResolvedDay<'p>>,
}

impl<'p> ResolvedWeek<'p> {
    /// Its week line.
    pub fn heading(&self) -> &'p Heading {
        self.heading
    }

    /// The days that have a day line, in order.
    pub fn days(&self) -> &[ResolvedDay<'p>] {
        &self.days
    }
}

/// A day of a resolved week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDay<'p> {
    heading: &'p Heading,
    exercises: Vec<ResolvedExercise<'p>>,
}

impl<'p> ResolvedDay<'p> {
    /// Its day line.
    pub fn heading(&self) -> &'p Heading {
        self.heading
    }

    /// The exercises, in the order that their order numbers give.
    /// Templates are left out.
    pub fn exercises(&self) -> &[ResolvedExercise<'p>] {
        &self.exercises
    }

    /// The superset groups, in the order of their first exercise.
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

/// The exercises of a day that `superset:` puts in one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Superset<'a, 'p> {
    name: &'p str,
    exercises: Vec<&'a ResolvedExercise<'p>>,
}

impl<'a, 'p> Superset<'a, 'p> {
    /// The group name, as written.
    pub fn name(&self) -> &'p str {
        self.name
    }

    /// The exercises in the group, in the order of the day.
    pub fn exercises(&self) -> &[&'a ResolvedExercise<'p>] {
        &self.exercises
    }
}

/// The warmup of a resolved exercise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warmup<'p> {
    /// No `warmup:` given or inherited, so the default warmup applies.
    Default,
    /// `warmup: none`.
    None,
    /// The warmup sets.
    Sets(&'p SetList),
}

impl<'p> Warmup<'p> {
    /// The warmup sets, in order: none for the default warmup and for
    /// `warmup: none`. A list of more than 1000 sets, which is an error,
    /// gives its first 1000.
    pub fn sets(self) -> impl Iterator<Item = ResolvedSet<'p>> {
        let list = match self {
            Self::Sets(list) => Some(list),
            Self::Default | Self::None => None,
        };
        list.into_iter().flat_map(sets::sets_of)
    }
}

/// An exercise of a resolved day: a line written on that day, or repeated
/// there from another week.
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
    /// The exercise line as written, in the week it is written in.
    pub fn entry(&self) -> &'p Entry {
        self.entry
    }

    /// The line that this one reuses, if its reuse found one.
    pub fn reused(&self) -> Option<&'p Entry> {
        self.reused
    }

    /// The set lists, with every section-wide value applied: the line's
    /// own, or the reused line's when it has none of its own.
    pub fn set_lists(&self) -> &[SetList] {
        &self.set_lists
    }

    /// The set lists as set variations, which list their concrete sets.
    /// The module documentation of the sets gives the rules.
    pub fn set_variations(&self) -> Vec<SetVariation<'_>> {
        sets::variations(&self.set_lists)
    }

    /// The progression of the exercise across the program, with a reused
    /// script merged in. `None` when it has none, or `progress: none` turns
    /// it off here. Never [`Progress::None`].
    pub fn progress(&self) -> Option<&Progress> {
        self.progress.as_deref()
    }

    /// The update script, its own or the reused line's, with a reused
    /// script merged in.
    pub fn update(&self) -> Option<&CustomCall> {
        self.update.as_deref()
    }

    /// The warmup: its own, the reused line's, or inherited, or else the
    /// default.
    pub fn warmup(&self) -> Warmup<'p> {
        self.warmup
    }

    /// The description text, its own or inherited, with a reuse resolved.
    pub fn description(&self) -> Option<&'p str> {
        self.description
    }

    /// The name of its superset group.
    pub fn superset(&self) -> Option<&'p str> {
        self.superset
    }
}

/// Resolves the program; checks every exercise name against the list,
/// places each exercise line in the weeks it repeats in, resolves reuse,
/// and gives each exercise what it inherits. The module documentation
/// explains the rules.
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
