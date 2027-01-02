//! Resolves a program into concrete workouts: validates exercise names against
//! the caller's exercise list and checks written values, expands weekly
//! repeats, resolves cross-line reuse, computes inherited progressions, update
//! scripts, warmups, descriptions, and supersets, and expands concrete sets.
//! Submodules own individual passes: value validation (`validate`), repeat
//! placement (`repeats`), reuse and section-wide overrides (`reuse`), per-line
//! properties (`properties`), inheritance (`progressions`, `warmups`, and
//! `descriptions`), value sources (`sources`), set expansion (`sets`), and JSON
//! serialization (`json`). `exercises` reads the exercise list from JSON.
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
//! - **(observed)** Names in the list are taken verbatim: internal and
//!   surrounding whitespace is neither trimmed nor collapsed, so `Yoke  Walk`
//!   (two spaces) doesn't match `Yoke Walk`.
//! - When two entries in the exercise list differ only in case, lookup returns
//!   the first one provided; the same applies when a built-in and a custom
//!   exercise share a name. (Our own choice.)
//!   **(pending)** Which entry upstream selects in a case collision.
//! - **(observed)** Writing equipment that isn't one of the list's equipment
//!   names is an error, also after a known exercise. Equipment is compared
//!   case-insensitively and otherwise verbatim (so `trap bar` is known where
//!   `trapbars` and `trap  bar` aren't). Any known equipment is accepted with
//!   any known exercise. The caller supplies the equipment names; every
//!   exercise's default equipment is one of them.
//! - **(observed)** Every variant in a header is validated regardless of
//!   whether it's marked current, while labels aren't validated.
//! - **(observed)** A line with a `used:` section is a template, and its
//!   exercise is a template in the whole program: every line of the same
//!   exercise, in any week, earlier or later, is one too. The one exception
//!   is a copy repeated into a week before its own line's week, which is a
//!   template only when its own line has the `used:` section. A template
//!   needn't name a real exercise, so none of the exercise's lines has its
//!   names validated. "The same exercise" is the line identity that
//!   `repeats` documents.
//! - Lines with header syntax errors are skipped during name validation, since
//!   the parser has already reported the error. (Our own choice.)
//! - **(observed)** An unknown exercise name or unknown equipment is reported
//!   at the first non-whitespace character of its line, whichever variant it's
//!   in.
//! - Each unknown name is an error of its own, with that name as written as
//!   `found`. The name and the equipment of a variant are checked
//!   independently, so a variant can have both errors. The errors of one line
//!   are in the order of its variants, with a variant's name before its
//!   equipment, and a name that several variants write is reported for each.
//!   (Our own choice.)
//! - **(doc)** A template never appears in a workout, so it's omitted from
//!   resolved days, though reuse directives can still target it. Until it's
//!   omitted at the end of resolution, a template inherits properties and
//!   passes its progression, warmup, and description on to the same exercise.
//!   (Our own choice for what it passes on.) Two passes treat it differently
//!   from a normal line: `repeats` documents its place in a day, and
//!   `progressions` documents a script reuse that names one.
//! - **(doc)** `superset:` assigns an exercise to a named group within its day.
//!   A day's groups appear in order of their first member, and each group lists
//!   its exercises in day order. **(observed)** Group names are kept as
//!   written, and a group of one exercise is permitted. Group names are
//!   compared case-sensitively, and templates never join a group. Superset
//!   membership belongs strictly to the line where it's written: set reuse
//!   doesn't copy it, and later weeks don't inherit it. (Our own choice for
//!   the comparison.)
//!   **(pending)** Whether upstream groups names that differ only in case.
//! - Diagnostics from all passes are merged in source order (by line, then
//!   column). Week-specific errors record the 1-based week number counted among
//!   weeks with an explicit week line. Diagnostics at the same position stay
//!   in the order in which they were found. Each diagnostic's `found` text is
//!   the source slice at its location, truncated at the end of its physical
//!   line, except that an unknown exercise name or unknown equipment is `found`
//!   on its own. (Our own choice.)

mod descriptions;
mod exercises;
mod json;
mod progressions;
mod properties;
mod repeats;
mod reuse;
mod sets;
mod sources;
mod validate;
mod warmups;

pub(crate) use json::{heading_description, set_variations};
pub(crate) use progressions::Supplied;
pub(crate) use reuse::{LineSets, reuse_in_effect};
pub(crate) use sets::variations;
pub use sets::{ResolvedSet, SetTimer, SetVariation};
pub use sources::{Source, Sources};

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::diagnostic::Diagnostic;
use crate::json::Value;
use crate::model::json::{array, object};
use crate::model::{Day, Entry, Heading, Location, Program, Section, Week};
use crate::scan::{Trimmed, Uncompared, is_space_or_continuation, utf16_len};
use crate::{CustomCall, Header, Progress, SectionKind, SetList, Variant};
use descriptions::ResolvedDescription;
use repeats::PerInstance;
use reuse::Reused;
use sources::Origin;

/// Semantic constraints expected by the resolver when a diagnostic is reported.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveExpected {
    /// An exercise name present in the caller's exercise list.
    KnownExercise,
    /// An equipment name that the caller's exercise list knows.
    KnownEquipment,
    /// An exercise not already present on the same day.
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
    /// A reuse target other than the line that reuses it.
    TargetOtherThanSelf,
    /// A reuse target that doesn't itself reuse another line.
    TargetWithoutReuse,
    /// A reuse target whose exercise has a `progress:` section (not one that
    /// copies its progression through a reuse), or a `progress:` on the
    /// reusing line.
    TargetWithOwnProgression,
    /// A progression matching the exercise's existing one, or `progress: none`.
    OneProgressionPerExercise,
    /// An update script matching the exercise's existing one.
    OneUpdatePerExercise,
    /// A reuse target whose script is an inline `{~`…`~}` block rather than
    /// another reuse.
    TargetWithScript,
    /// A `progress:` or `update:` on the reusing line, or a reuse target
    /// whose progression or update script doesn't itself reuse a script
    /// (other than a template's reuse of a template's script).
    TargetWithOwnScript,
    /// A reuse target whose description doesn't itself reuse another line.
    DescriptionWithoutReuse,
    /// A set label of at most 8 characters.
    ShorterSetLabel,
    /// At most 1000 sets in a single set list or warmup.
    FewerSets,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `resolve.known-exercise`.
    ResolveExpected {
        KnownExercise => "resolve.known-exercise",
        KnownEquipment => "resolve.known-equipment",
        ExerciseOncePerDay => "resolve.exercise-once-per-day",
        ReuseTarget => "resolve.reuse-target",
        WeekInProgram => "resolve.week-in-program",
        DayInWeek => "resolve.day-in-week",
        TargetOnOneDay => "resolve.target-on-one-day",
        TargetOtherThanSelf => "resolve.target-other-than-self",
        TargetWithoutReuse => "resolve.target-without-reuse",
        TargetWithOwnProgression => "resolve.target-with-own-progression",
        OneProgressionPerExercise => "resolve.one-progression-per-exercise",
        OneUpdatePerExercise => "resolve.one-update-per-exercise",
        TargetWithScript => "resolve.target-with-script",
        TargetWithOwnScript => "resolve.target-with-own-script",
        DescriptionWithoutReuse => "resolve.description-without-reuse",
        ShorterSetLabel => "resolve.shorter-set-label",
        FewerSets => "resolve.fewer-sets",
    }
}

impl fmt::Display for ResolveExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::KnownExercise => "an exercise from the exercise list",
            Self::KnownEquipment => "equipment from the exercise list",
            Self::ExerciseOncePerDay => "an exercise that is not already on this day",
            Self::ReuseTarget => "an exercise line that the reuse names",
            Self::WeekInProgram => "a week that the program has",
            Self::DayInWeek => "a day that the week has",
            Self::TargetOnOneDay => {
                "the line to reuse on one day of the week, or its day as `[day]` or `[week:day]`"
            }
            Self::TargetOtherThanSelf => "a line to reuse other than this line itself",
            Self::TargetWithoutReuse => "a line to reuse that does not reuse another line",
            Self::TargetWithOwnProgression => {
                "a `progress:` on this line, or a line to reuse whose exercise has a `progress:` \
                 section instead of copying one"
            }
            Self::OneProgressionPerExercise => {
                "the progression this exercise already has, or `progress: none`"
            }
            Self::OneUpdatePerExercise => "the update script this exercise already has",
            Self::TargetWithScript => {
                "an exercise to reuse whose script is a `{~ ~}` block of its own"
            }
            Self::TargetWithOwnScript => {
                "a `progress:` or `update:` on this line, or a line to reuse whose script is not itself reused"
            }
            Self::DescriptionWithoutReuse => {
                "a line to reuse whose description does not reuse another"
            }
            Self::ShorterSetLabel => "a set label of at most 8 characters",
            Self::FewerSets => "at most 1000 sets in one set list or warmup",
        })
    }
}

/// An exercise definition supplied by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exercise {
    name: String,
    origin: ExerciseOrigin,
    default_equipment: Option<String>,
}

impl Exercise {
    /// Creates an exercise entry with the given name and origin, and no
    /// default equipment.
    pub fn new(name: impl Into<String>, origin: ExerciseOrigin) -> Self {
        Self {
            name: name.into(),
            origin,
            default_equipment: None,
        }
    }

    /// Sets the equipment that a line means when it names this exercise
    /// without equipment (such as `barbell`), as a program writes it.
    #[must_use]
    pub fn with_default_equipment(mut self, equipment: impl Into<String>) -> Self {
        self.default_equipment = Some(equipment.into());
        self
    }

    /// The exercise name as supplied.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the exercise is built in or user-defined.
    pub fn origin(&self) -> ExerciseOrigin {
        self.origin
    }

    /// The equipment that a line without equipment means, if any.
    pub fn default_equipment(&self) -> Option<&str> {
        self.default_equipment.as_deref()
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

/// The known exercises and equipment names a program may reference. The
/// caller supplies both in full; Workload ships no built-in list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExerciseList {
    by_name: Arc<HashMap<String, Exercise>>,
    equipment: Arc<HashSet<String>>,
}

impl ExerciseList {
    /// Builds an exercise list from an iterator of exercises. When two entries
    /// differ only in case, the first one supplied takes precedence. Every
    /// exercise's default equipment becomes a known equipment name.
    pub fn new(exercises: impl IntoIterator<Item = Exercise>) -> Self {
        let (mut by_name, mut equipment) = (HashMap::new(), HashSet::new());
        for exercise in exercises {
            equipment.extend(exercise.default_equipment().map(fold));
            by_name.entry(fold(&exercise.name)).or_insert(exercise);
        }
        Self {
            by_name: Arc::new(by_name),
            equipment: Arc::new(equipment),
        }
    }

    /// Adds equipment names that a program may write after an exercise name
    /// (such as `trap bar`), compared case-insensitively.
    #[must_use]
    pub fn with_equipment<T: AsRef<str>>(mut self, names: impl IntoIterator<Item = T>) -> Self {
        Arc::make_mut(&mut self.equipment)
            .extend(names.into_iter().map(|name| fold(name.as_ref())));
        self
    }

    /// Looks up an exercise by name, matching case-insensitively.
    pub fn lookup(&self, name: &str) -> Option<&Exercise> {
        self.by_name.get(&fold(name))
    }

    /// Whether a program may write this equipment name, matching
    /// case-insensitively.
    pub fn has_equipment(&self, name: &str) -> bool {
        self.equipment.contains(&fold(name))
    }
}

/// The result of resolving a program: concrete weeks and days with repeats,
/// reuse, and inheritance applied, together with any diagnostics.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved<'p> {
    weeks: Vec<ResolvedWeek<'p>>,
    /// The list the program was resolved with, so write-back can resolve the
    /// text it writes.
    exercises: ExerciseList,
    /// Diagnostics produced during resolution, in source order.
    pub errors: Vec<Diagnostic>,
}

impl<'p> Resolved<'p> {
    /// The resolved weeks that have an explicit week line, in source order.
    pub fn weeks(&self) -> &[ResolvedWeek<'p>] {
        &self.weeks
    }

    pub(crate) fn exercise_list(&self) -> &ExerciseList {
        &self.exercises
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
    templates: Uncompared<Vec<ResolvedExercise<'p>>>,
}

impl<'p> ResolvedDay<'p> {
    /// The day's heading line.
    pub fn heading(&self) -> &'p Heading {
        self.heading
    }

    /// The exercises scheduled on this day, in the order that `repeats`
    /// documents. Template lines (`used: none`) are omitted.
    pub fn exercises(&self) -> &[ResolvedExercise<'p>] {
        &self.exercises
    }

    pub(crate) fn templates(&self) -> &[ResolvedExercise<'p>] {
        &self.templates.0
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warmup<'p> {
    /// No `warmup:` was written, copied, or inherited, so the default warmup
    /// applies.
    Default,
    /// Warmup was explicitly disabled via `warmup: none`.
    None,
    /// Explicit, copied, or inherited warmup sets.
    Sets(WarmupLists<'p>),
}

/// The set lists of a warmup: the list of each `warmup:` section on the line
/// that wrote them, in order. There's always at least one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarmupLists<'p>(Arc<[&'p SetList]>);

impl<'p> WarmupLists<'p> {
    pub(crate) fn new(lists: Vec<&'p SetList>) -> Self {
        Self(Arc::from(lists))
    }

    /// The set lists, in the order their sections were written.
    pub fn as_slice(&self) -> &[&'p SetList] {
        &self.0
    }
}

impl<'p> Warmup<'p> {
    /// Expands the warmup into concrete sets in order, yielding nothing for
    /// [`Warmup::Default`] or [`Warmup::None`]. A list exceeding 1000 sets
    /// (reported as an error) is truncated to its first 1000.
    pub fn sets(&self) -> impl Iterator<Item = ResolvedSet<'p>> + '_ {
        let lists = match self {
            Self::Sets(lists) => lists.as_slice(),
            Self::Default | Self::None => &[],
        };
        lists.iter().copied().flat_map(sets::sets_of)
    }
}

/// A resolved exercise scheduled on a specific day, either written directly on
/// that day or repeated from another week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedExercise<'p> {
    entry: &'p Entry,
    header: &'p Header,
    identity: ExerciseKey,
    reused: Option<&'p Entry>,
    set_lists: Arc<[SetList]>,
    progress: Option<Cow<'p, Progress>>,
    progresses_over_range: bool,
    copied_progress: Option<CopiedProgress<'p>>,
    update: Option<Cow<'p, CustomCall>>,
    warmup: Warmup<'p>,
    description: Option<&'p str>,
    description_reused_from: Option<&'p Entry>,
    superset: Option<&'p str>,
    sources: Sources<'p>,
}

/// Provenance for an exercise that copies its progression through set reuse:
/// the reusing entry that supplies the progression, the source exercise that
/// defines it, and what this specific instance's own reuse supplies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CopiedProgress<'p> {
    pub(crate) by: &'p Entry,
    pub(crate) from: ExerciseKey,
    pub(crate) here: Supplied,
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
    /// concrete sets. A line with no set lists has one set variation with no
    /// sets. See the `sets` module documentation for expansion rules.
    pub fn set_variations(&self) -> Vec<SetVariation<'_>> {
        sets::variations(&self.set_lists)
    }

    /// The exercise's program-wide progression, with any reused script
    /// resolved. Returns `None` if no progression applies or if
    /// `progress: none` disables it on this instance; never returns
    /// [`Progress::None`].
    pub fn progress(&self) -> Option<&Progress> {
        self.progress.as_deref()
    }

    /// The exercise's program-wide update script, with any reused script
    /// block resolved.
    pub fn update(&self) -> Option<&CustomCall> {
        self.update.as_deref()
    }

    /// The resolved warmup: explicit, copied from a reused line, inherited, or
    /// [`Warmup::Default`].
    pub fn warmup(&self) -> &Warmup<'p> {
        &self.warmup
    }

    /// The resolved description text (explicit or inherited), with any
    /// description reuse expanded.
    pub fn description(&self) -> Option<&'p str> {
        self.description
    }

    /// The entry that this exercise's description reuse finds, whether that
    /// entry writes its description, inherits it, or has none. Returns `None`
    /// if the description isn't a reuse, or if the reuse finds no entry.
    pub fn description_reused_from(&self) -> Option<&'p Entry> {
        self.description_reused_from
    }

    /// The name of this exercise's superset group, if assigned.
    pub fn superset(&self) -> Option<&'p str> {
        self.superset
    }

    /// The sources of this exercise's sets, warmup, progression, and
    /// description: the lines that write them.
    pub fn sources(&self) -> &Sources<'p> {
        &self.sources
    }

    pub(crate) fn identity(&self) -> &ExerciseKey {
        &self.identity
    }

    /// Whether the `dp` that this instance runs is written on a line with a
    /// rep range.
    pub(crate) fn progresses_over_range(&self) -> bool {
        self.progresses_over_range
    }

    pub(crate) fn copied_progress(&self) -> Option<&CopiedProgress<'p>> {
        self.copied_progress.as_ref()
    }
}

/// Resolves a parsed program against the caller's exercise list: validates
/// names and written values, expands weekly repeats, resolves reuse, and
/// computes inherited properties. See the module documentation for full rules.
pub fn resolve<'p>(program: &'p Program, exercises: &ExerciseList) -> Resolved<'p> {
    let mut errors = Vec::new();
    validate::written_values(program, &mut errors);
    let grid = repeats::place(program, exercises, &mut errors);
    unknown_names(program, exercises, &grid, &mut errors);
    let targets = reuse::Targets::new(program, &grid, exercises);
    let reused = reuse::resolve(&grid, &targets, &mut errors);
    let lines = properties::of_lines(&grid);
    let progressions = progressions::progressions(&grid, &targets, &lines, &reused, &mut errors);
    let updates = progressions::updates(&grid, &targets, &lines, &reused, &mut errors);
    let warmups = warmups::warmups(&grid, &lines, &reused);
    let descriptions = descriptions::descriptions(&grid, &targets, &mut errors);
    // Each of these has one value for each instance, in the grid's order.
    let outputs = reused
        .into_iter()
        .zip(progressions.of_instances)
        .zip(updates)
        .zip(warmups);
    let mut resolved: PerInstance<_> = (grid.instances.indexed().zip(outputs))
        .map(|((index, instance), (((own, progress), update), warmup))| {
            let line = &grid.lines[instance.line_index];
            let Reused {
                target,
                set_lists,
                origin: sets_origin,
            } = own;
            let (progress, progress_origin) = progress.unzip();
            let (warmup, warmup_origin) = warmup.unzip();
            let ResolvedDescription { text, reused_from } = descriptions[index];
            let (description, description_origin) = text.unzip();
            let source = |origin: Option<Origin>| Some(origin?.source(&grid, instance.line_index));
            let target_line = target.map(|target| grid.instances[target].line_index);
            Some(ResolvedExercise {
                entry: line.entry,
                header: line.header,
                identity: ExerciseKey::of(line.header, exercises),
                reused: target_line.map(|target_line| grid.lines[target_line].entry),
                set_lists,
                progress,
                progresses_over_range: progressions.is_over_range[index],
                copied_progress: progressions.copied[index].map(|copied| CopiedProgress {
                    by: grid.lines[copied.by].entry,
                    from: ExerciseKey::of(grid.lines[copied.from].header, exercises),
                    here: copied.here,
                }),
                update,
                warmup: warmup.unwrap_or(Warmup::Default),
                description,
                description_reused_from: reused_from.map(|found| grid.lines[found].entry),
                superset: lines[instance.line_index].superset,
                sources: Sources {
                    sets: source(sets_origin),
                    warmup: source(warmup_origin),
                    progression: source(progress_origin),
                    description: source(description_origin),
                },
            })
        })
        .collect();
    let mut weeks = Vec::with_capacity(grid.weeks.len());
    for week in &grid.weeks {
        let mut days = Vec::with_capacity(week.days.len());
        for day in &week.days {
            let (mut shown, mut templates) = (Vec::new(), Vec::new());
            for index in day.instances() {
                let instance = &grid.instances[index];
                let line = &grid.lines[instance.line_index];
                let placed = if line.is_template_in(instance.week_index) {
                    &mut templates
                } else {
                    &mut shown
                };
                placed.extend(resolved[index].take());
            }
            days.push(ResolvedDay {
                heading: day.heading,
                exercises: shown,
                templates: Uncompared(templates),
            });
        }
        weeks.push(ResolvedWeek {
            heading: week.heading,
            days,
        });
    }
    errors.sort_by_key(|error| (error.line, error.column));
    Resolved {
        weeks,
        exercises: exercises.clone(),
        errors,
    }
}

fn unknown_names(
    program: &Program,
    exercises: &ExerciseList,
    grid: &repeats::Grid<'_>,
    errors: &mut Vec<Diagnostic>,
) {
    let entries = program.weeks().iter().flat_map(Week::days);
    for entry in entries.flat_map(Day::entries) {
        let Some(header) = entry.header() else {
            continue;
        };
        if grid.has_template_of(&ExerciseKey::of(header, exercises)) {
            continue;
        }
        for variant in header.variants() {
            if exercises.lookup(variant.name()).is_none() {
                let expected = ResolveExpected::KnownExercise;
                errors.push(line_error(entry, variant.name(), expected, None));
            }
            let equipment = variant.equipment();
            if let Some(equipment) = equipment.filter(|name| !exercises.has_equipment(name)) {
                let expected = ResolveExpected::KnownEquipment;
                errors.push(line_error(entry, equipment, expected, None));
            }
        }
    }
}

/// What makes two lines the same exercise: the label, and the name and
/// equipment of every variant, in order, all lower-cased. A variant written
/// without equipment has its exercise's default. See `repeats` for the rules.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ExerciseKey {
    label: Option<String>,
    names: Vec<String>,
    equipment: Vec<Option<String>>,
}

impl ExerciseKey {
    /// A key from its parts, with one `equipment` for each of `names`.
    pub(crate) fn new(
        label: Option<String>,
        names: Vec<String>,
        equipment: Vec<Option<String>>,
    ) -> Self {
        debug_assert_eq!(names.len(), equipment.len());
        Self {
            label,
            names,
            equipment,
        }
    }

    fn of(header: &Header, exercises: &ExerciseList) -> Self {
        let variants = header.variants().iter();
        let with_equipment =
            |variant: &Variant| Self::equipment_of(variant.name(), variant.equipment(), exercises);
        Self {
            label: header.label().map(fold),
            names: variants
                .clone()
                .map(|variant| fold(variant.name()))
                .collect(),
            equipment: variants.map(with_equipment).collect(),
        }
    }

    fn of_one(
        label: Option<&str>,
        name: &str,
        equipment: Option<&str>,
        exercises: &ExerciseList,
    ) -> Self {
        Self {
            label: label.map(fold),
            names: vec![fold(name)],
            equipment: vec![Self::equipment_of(name, equipment, exercises)],
        }
    }

    fn equipment_of(name: &str, written: Option<&str>, exercises: &ExerciseList) -> Option<String> {
        let default = || exercises.lookup(name)?.default_equipment();
        written.or_else(default).map(fold)
    }

    pub(crate) fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    pub(crate) fn names(&self) -> &[String] {
        &self.names
    }

    pub(crate) fn equipment(&self) -> &[Option<String>] {
        &self.equipment
    }

    pub(crate) fn to_json(&self) -> Value {
        object(vec![
            ("label", self.label().into()),
            ("names", array(&self.names, |name| name.as_str().into())),
            (
                "equipment",
                array(&self.equipment, |name| name.as_deref().into()),
            ),
        ])
    }
}

fn current<T>(items: &[T], is_marked: impl FnMut(&T) -> bool) -> Option<usize> {
    let marked = items.iter().position(is_marked);
    marked.or_else(|| (!items.is_empty()).then_some(0))
}

fn fold(name: &str) -> String {
    name.to_lowercase()
}

/// Whether a line has `used: none`.
fn is_unused(entry: &Entry) -> bool {
    entry.sections().iter().any(|section| {
        matches!(
            section.kind(),
            SectionKind::Property(property) if *property.value() == crate::PropertyValue::Unused
        )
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

fn line_error(
    entry: &Entry,
    found: &str,
    expected: ResolveExpected,
    week_index: Option<usize>,
) -> Diagnostic {
    let text = entry.header_text();
    let indent = &text[..text.len() - text.after_spaces().len()];
    let start = entry.header_span().start();
    let found = found.split('\n').next().unwrap_or_default();
    error_at(
        start,
        utf16_len(indent),
        found.before_spaces(),
        expected,
        week_index,
    )
}

fn section_error(
    section: &Section,
    expected: ResolveExpected,
    week_index: Option<usize>,
) -> Diagnostic {
    let text = section.text();
    let found = text.trim_start_matches(is_space_or_continuation);
    let before = &text[..text.len() - found.len()];
    let start = section.span().start();
    let found = first_line(found);
    error_at(start, utf16_len(before), found, expected, week_index)
}

fn first_line(text: &str) -> &str {
    let line = text.find('\n').map_or(text, |end| &text[..end]);
    line.trim_end_matches(is_space_or_continuation)
}

pub(crate) fn widen(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Program;
    use crate::parse;
    use crate::testing::{check, known, resolved};

    #[test]
    fn an_exercise_that_is_not_in_the_list_is_an_error_at_the_start_of_its_line() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1x1\n  Keg Toss / 1x1\nsquat | KEG toss | Lunge / 1x1\n",
                    &[
                        "1.1 Squat | 1x1",
                        "1.1 Keg Toss | 1x1",
                        "1.1 squat | KEG toss | Lunge | 1x1",
                        "4:2 \"Keg Toss\" => Resolve(KnownExercise)",
                        "5:0 \"KEG toss\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat  / 1x1\nBench  Press / 1x1\n",
                    &[
                        "1.1 Squat | 1x1",
                        "1.1 Bench  Press | 1x1",
                        "4:0 \"Bench  Press\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn names_match_without_regard_to_case() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSQUAT / 1x1\nbench press / 1x1\n",
                &["1.1 SQUAT | 1x1", "1.1 bench press | 1x1"],
            )],
        );
    }

    #[test]
    fn equipment_is_known_by_its_written_name_and_goes_with_any_exercise() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat, dumbbell / 1x1\nPlank, Trap Bar / 1x1\nLunge, trap  bar / 1x1\nDeadlift, kettle / 1x1\nBench Press | Chin Up, sandbag / 1x1\n",
                &[
                    "1.1 Squat, dumbbell | 1x1",
                    "1.1 Plank, Trap Bar | 1x1",
                    "1.1 Lunge, trap  bar | 1x1",
                    "1.1 Deadlift, kettle | 1x1",
                    "1.1 Bench Press | Chin Up, sandbag | 1x1",
                    "5:0 \"trap  bar\" => Resolve(KnownEquipment)",
                    "6:0 \"kettle\" => Resolve(KnownEquipment)",
                    "7:0 \"sandbag\" => Resolve(KnownEquipment)",
                ],
            )],
        );
    }

    #[test]
    fn a_label_is_not_checked_and_every_variant_is() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nodd one: Squat | !Keg Toss / 1x1\n",
                &[
                    "1.1 odd one: Squat | !Keg Toss | 1x1",
                    "3:0 \"Keg Toss\" => Resolve(KnownExercise)",
                ],
            )],
        );
    }

    #[test]
    fn each_unknown_name_is_an_error_of_its_own_in_the_order_of_the_line() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\n  odd one: Yoke Walk, rope | Squat | Keg Toss, barbell | !Plank, chain / 1x1\n",
                    &[
                        "1.1 odd one: Yoke Walk, rope | Squat | Keg Toss, barbell | !Plank, chain | 1x1",
                        "3:2 \"Yoke Walk\" => Resolve(KnownExercise)",
                        "3:2 \"rope\" => Resolve(KnownEquipment)",
                        "3:2 \"Keg Toss\" => Resolve(KnownExercise)",
                        "3:2 \"chain\" => Resolve(KnownEquipment)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nKeg Toss | keg toss, rope [2, 1-1] / 1x1\n",
                    &[
                        "1.1 Keg Toss | keg toss, rope [2, 1-1] | 1x1",
                        "3:0 \"Keg Toss\" => Resolve(KnownExercise)",
                        "3:0 \"keg toss\" => Resolve(KnownExercise)",
                        "3:0 \"rope\" => Resolve(KnownEquipment)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn an_empty_name_or_equipment_is_unknown_and_found_as_empty() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nheavy: / 1x1\nSquat, / 1x1\n",
                &[
                    "1.1 heavy: | 1x1",
                    "1.1 Squat, | 1x1",
                    "3:0 \"\" => Resolve(KnownExercise)",
                    "4:0 \"\" => Resolve(KnownEquipment)",
                ],
            )],
        );
    }

    #[test]
    fn errors_at_the_same_position_stay_in_the_order_in_which_they_were_found() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nKeg Toss, rope / 1x1\nKeg Toss, rope / 2x2\n",
                &[
                    "1.1 Keg Toss, rope | 1x1",
                    "3:0 \"Keg Toss\" => Resolve(KnownExercise)",
                    "3:0 \"rope\" => Resolve(KnownEquipment)",
                    "4:0 in week 1 \"Keg Toss, rope\" => Resolve(ExerciseOncePerDay)",
                    "4:0 \"Keg Toss\" => Resolve(KnownExercise)",
                    "4:0 \"rope\" => Resolve(KnownEquipment)",
                ],
            )],
        );
    }

    #[test]
    fn a_template_and_every_line_of_its_exercise_need_no_known_name() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nKeg Toss / used: none / 1x1\nSquat / ...Keg Toss\n# Peak\n## Heavy\nKeg Toss / 2x2\nSquat / 1x1\n",
                    &["1.1 Squat | 1x1 | from Keg Toss", "2.1 Squat | 1x1"],
                ),
                (
                    "# Base\n## Heavy\nKeg Toss / 2x2\n# Peak\n## Heavy\nKeg Toss / used: none / 1x1\nKeg Toss, barbell / 1x1\n",
                    &[
                        "2.1 Keg Toss, barbell | 1x1",
                        "7:0 \"Keg Toss\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_day_keeps_its_templates_apart_from_what_it_shows() {
        let source = "# Base\n## Heavy\nSquat / 1x1\nKeg Toss [1-2] / used: none / ...Squat[1:1]\n# Peak\n## Heavy\nLunge / 1x1\n";
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &known());
        let names = |placed: &[ResolvedExercise<'_>]| -> Vec<_> {
            let headers = placed.iter().map(|placed| placed.entry().header_text());
            headers.map(|header| header.trim().to_owned()).collect()
        };
        let days = resolved.weeks().iter().flat_map(ResolvedWeek::days);
        for (day, shown) in days.zip(["Squat", "Lunge"]) {
            assert_eq!(names(day.exercises()), [shown]);
            assert_eq!(names(day.templates()), ["Keg Toss [1-2]"]);
            let reused = day.templates()[0].reused().map(Entry::header_text);
            assert_eq!(reused, Some("Squat "));
        }
    }

    #[test]
    fn equal_days_can_keep_different_templates() {
        let source = "# Base\n## Heavy\nSquat / 1x1\nKeg Toss / 1x1 / used: none\n";
        let other = source.replace("Keg Toss / 1x1", "Keg Toss / 2x2");
        let [program, other] = [source, &other].map(|text| Program::from_tree(&parse(text).tree));
        let [resolved, other] = [&program, &other].map(|program| resolve(program, &known()));
        let [day, other] = [&resolved, &other].map(|resolved| &resolved.weeks()[0].days()[0]);
        assert_ne!(day.templates(), other.templates());
        assert_eq!(day, other);
    }

    #[test]
    fn a_line_with_a_header_error_is_not_checked() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nKeg, rope | / 1x1\n",
                &["3:11 \" \" => Header(ExerciseName)"],
            )],
        );
    }

    #[test]
    fn a_superset_groups_the_lines_of_its_day_that_write_its_name() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 1x1 / superset: A\nLunge / 1x1\nPlank / 1x1 / superset: b\nDeadlift / 1x1 / superset: A\nChin Up / 1x1 / superset: a\nPush Up / used: none / 1x1 / superset: A\n",
                &[
                    "1.1 Squat | 1x1 | superset A",
                    "1.1 Lunge | 1x1",
                    "1.1 Plank | 1x1 | superset b",
                    "1.1 Deadlift | 1x1 | superset A",
                    "1.1 Chin Up | 1x1 | superset a",
                ],
            )],
        );
    }

    #[test]
    fn a_superset_is_not_reused_or_inherited() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 1x1 / superset: A\nLunge / ...Squat\n# Peak\n## Heavy\nSquat / 1x1\n",
                &[
                    "1.1 Squat | 1x1 | superset A",
                    "1.1 Lunge | 1x1 | from Squat",
                    "2.1 Squat | 1x1",
                ],
            )],
        );
    }

    #[test]
    fn an_exercise_list_looks_up_names_and_equipment_without_regard_to_case() {
        let list = known();
        let squat = list.lookup("SQUAT").expect("the list has it");
        assert_eq!(
            (squat.name(), squat.origin(), squat.default_equipment()),
            ("Squat", ExerciseOrigin::BuiltIn, Some("barbell"))
        );
        let jump = list.lookup("star jump").expect("the list has it");
        assert_eq!(jump.default_equipment(), None);
        assert_eq!(list.lookup("Squat "), None);
        let has =
            ["Trap Bar", "trap  bar", "barbell", "kettlebell"].map(|name| list.has_equipment(name));
        assert_eq!(has, [true, false, true, false]);
        let twice = ExerciseList::new([
            Exercise::new("Row", ExerciseOrigin::Custom),
            Exercise::new("ROW", ExerciseOrigin::BuiltIn),
        ]);
        let row = twice.lookup("row").expect("the list has it");
        assert_eq!((row.name(), row.origin()), ("Row", ExerciseOrigin::Custom));
    }

    #[test]
    fn the_supersets_of_a_day_are_in_the_order_of_their_first_members() {
        let source = "# Base\n## Heavy\nSquat / 1x1 / superset: A\nLunge / 1x1\n\
                      Plank / 1x1 / superset: b\nDeadlift / 1x1 / superset: A\n\
                      Chin Up / 1x1 / superset: a\nPush Up / used: none / 1x1 / superset: A\n";
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &known());
        let day = &resolved.weeks()[0].days()[0];
        let groups: Vec<_> = day
            .supersets()
            .iter()
            .map(|group| {
                let members = group.exercises().iter();
                let names = members.map(|member| member.entry().header_text().trim());
                (group.name(), names.collect::<Vec<_>>())
            })
            .collect();
        assert_eq!(
            groups,
            [
                ("A", vec!["Squat", "Deadlift"]),
                ("b", vec!["Plank"]),
                ("a", vec!["Chin Up"])
            ]
        );
    }
}
