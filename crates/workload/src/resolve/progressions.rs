//! Assigns each placed instance its progression and update script, and
//! resolves scripts that reuse another exercise's script.
//!
//! # Rules
//!
//! - **(doc)** Each exercise shares a single progression across the program.
//!   **(observed)** The first written `progress:` value other than `none` for
//!   an exercise (ordered by week, day, and position within the day) defines
//!   its progression and applies to every instance of that exercise, including
//!   earlier ones. A line's `progress:` is its last `progress:` section.
//! - **(observed)** A copy repeated into a week before its own line's week
//!   is excluded from that rule: it doesn't count as the first to write a
//!   progression, and it never conflicts. It takes the exercise's progression
//!   only when its own line has a `progress:` section or copies a progression
//!   through a set reuse, and none otherwise. When its line writes a different
//!   progression from the exercise's first, the copy still takes the first,
//!   and the line conflicts in its own week like any other.
//! - **(doc)** A subsequent `progress:` for the same exercise that differs
//!   from the first is reported as an error, and the first progression is
//!   retained. Two progressions match when they contain identical values,
//!   regardless of whitespace, so `custom` calls with different scripts or
//!   script reuses differ. **(observed)** The diagnostic points to the start
//!   of the later line's first `progress:` section, quoting that section's
//!   first line as written. It names the first week in which the conflict
//!   occurs and is reported once per line. (Our own choice for how often.)
//! - **(observed)** A `dp` on a line whose own sets, in any set variation,
//!   include a rep range is a different progression from the same `dp` on a
//!   line without one: it progresses differently (see
//!   [`evaluate`](crate::evaluate)), and an exercise can't write both. Sets
//!   that the line reuses don't count.
//! - **(doc)** `progress: none` disables progression for that instance and for
//!   repeated copies of its line in other weeks. **(observed)** It never
//!   produces an error, and the exercise's other lines keep the progression.
//! - **(doc)** Set reuse copies the target's progression. **(observed)** That
//!   only matters for an exercise that writes no progression of its own
//!   anywhere in the program: a written one always wins over a copied one, and
//!   a copied one never conflicts with it. For such an exercise, the first
//!   instance (in the order above) whose line has no `progress:` section and
//!   whose set reuse resolved supplies the whole exercise with the progression
//!   that the target's exercise writes. A target instance with
//!   `progress: none` supplies nothing, and after it (in the order above) no
//!   later instance of the reusing exercise copies a progression either. An
//!   instance before it still does. A reusing line with its own sets copies
//!   in the same way. A target that is a copy repeated into a week before its
//!   own line's week, on a line with no `progress:`, supplies nothing and
//!   blocks nothing.
//! - **(observed)** A copied progression can't be one whose script is reused
//!   from another exercise. That's an error at the reusing line's first
//!   reuse, or at the first character of that line when the target's instance
//!   belongs to a template exercise. The one exception: when the target is a
//!   template and the script comes from a template that writes it as a block,
//!   the progression is copied with that script. An `update:` script is the
//!   same.
//! - **(observed)** When the target's exercise has only a copied progression
//!   itself, that's an error at the reusing line's first reuse, reported once
//!   per line, and nothing is copied.
//! - **(observed)** An `update:` script belongs to its exercise in the same
//!   way: the first written one applies to every instance, a different later
//!   one is an error at the start of its section, and an exercise that writes
//!   none takes the one of the first set reuse target whose exercise writes
//!   one. A line's `update:` is its last `update:` section.
//! - **(doc)** A script written as `{ ...Name }` reuses the script of the
//!   named exercise. **(observed)** The reuse names an exercise (by label,
//!   name, and equipment, like line identity) and not a line, so the exercise
//!   is found in any week, before or after. The script comes from the
//!   progression (or, for `update:`, the update script) that the named
//!   exercise writes.
//! - **(observed)** It's an error when no line in the program is that
//!   exercise, when the exercise writes no progression (or update script),
//!   when that isn't a `custom` call, and when that call reuses a script
//!   itself. A call that reuses the script of a template exercise, on a line
//!   with no set reuse, is the one exception to the last: a reuse of it takes
//!   the template's script. **(pending)** Whether a reuse through two or
//!   more templates in a row is always an error, and which of an exercise's
//!   lines decides the exception (open questions 89 and 90). Each error is
//!   reported on the line of the first instance that takes the exercise's
//!   progression (so not one with `progress: none`, and not a copy repeated
//!   into an earlier week from a line without one): at that line's first
//!   `progress:` or `update:` section, or at its first character when it has
//!   none. When that line is an earlier-week copy that writes a different
//!   call, the error is at the section that writes the failing call. (Our
//!   own choice: upstream stops at the conflict between the two.) The call
//!   is then kept as written. A missing exercise isn't reported when an
//!   unplaced line has that name. (Our own choice for the unplaced line.)
//!   **(pending)** Whether a copy repeated into an earlier week takes an
//!   `update:` script that another line writes (open question 88). Until
//!   then, it's treated like a progression.
//! - **(observed)** The resolved call contains the state variables of the
//!   reusing line only, with the script block of the named exercise. The named
//!   exercise's own state variables aren't added. **(pending)** What a reused
//!   script sees when it runs and the reusing line doesn't declare one of its
//!   state variables.
//! - **(observed)** When a call names a state variable twice, the last value is
//!   used, in the position of the first.

use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::mem::discriminant;

use super::properties::{Properties, Written, WrittenProgress};
use super::repeats::{Grid, Identity, Instance, InstanceIndex, LineIndex, PerInstance, PerLine};
use super::reuse::{Lookup, Reused, Targets, reuses};
use super::sources::Origin;
use super::{ResolveExpected, line_error, section_error};
use crate::diagnostic::Diagnostic;
use crate::scan::Trimmed;
use crate::{CustomCall, CustomScript, Progress, Reuse, StateVariable};

pub(super) struct Progressions<'p> {
    pub(super) of_instances: PerInstance<Option<(Cow<'p, Progress>, Origin)>>,
    pub(super) copied: PerInstance<Option<Copied>>,
    /// Whether the `dp` that each instance runs is one over a rep range.
    pub(super) is_over_range: PerInstance<bool>,
}

pub(super) fn progressions<'p>(
    grid: &Grid<'p>,
    targets: &Targets<'_>,
    lines: &PerLine<Properties<'p>>,
    reused: &PerInstance<Reused>,
    errors: &mut Vec<Diagnostic>,
) -> Progressions<'p> {
    let kind = Kind {
        of_line: &|line_index| lines[line_index].progress,
        is_none: &|own: &WrittenProgress<'p>| *own.progress == Progress::None,
        script: &|own: &WrittenProgress<'p>| match own.progress {
            Progress::Custom(call) => script_of(grid, targets, call),
            _ => ScriptOf::None,
        },
        conflict: ResolveExpected::OneProgressionPerExercise,
        chain: Some(ResolveExpected::TargetWithOwnProgression),
    };
    let shared = Shared::new(grid, reused, &kind, errors);
    let resolved = shared.resolved(grid, &kind, errors, |own, written, reuses_sets| {
        let progress = own.progress;
        let Progress::Custom(call) = progress else {
            return Lookup::Found(Cow::Borrowed(progress));
        };
        let custom = |identity| match written(identity).map(|first| first.progress) {
            Some(Progress::Custom(first_call)) => Some(first_call),
            _ => None,
        };
        let script = with_script(call, |reuse| {
            let named = targets.exercise(grid, reuse);
            named.and_then(|identity| {
                let supplier = script_supplier(grid, targets, identity, &custom, reuses_sets);
                Lookup::Found(supplier)
            })
        });
        script.and_then(|with_script| {
            Lookup::Found(match with_script {
                Cow::Borrowed(_) => Cow::Borrowed(progress),
                Cow::Owned(changed) => Cow::Owned(Progress::Custom(changed)),
            })
        })
    });
    let copied = grid.instances.indexes().map(|index| {
        let (source, copied, here) = shared.copied(grid, index)?;
        let here = match here {
            None => Supplied::Nothing,
            Some(here) if discriminant(here.progress) == discriminant(copied.progress) => {
                Supplied::SameKind
            }
            Some(_) => Supplied::AnotherKind,
        };
        Some(Copied {
            by: source.by,
            from: source.from,
            here,
        })
    });
    let is_over_range = grid.instances.indexes().map(|index| {
        let run = shared.run_by(grid, index);
        run.is_some_and(|run| run.is_over_range)
    });
    Progressions {
        of_instances: shared.of_instances(grid, &kind, &resolved),
        copied: copied.collect(),
        is_over_range: is_over_range.collect(),
    }
}

pub(super) fn updates<'p>(
    grid: &Grid<'p>,
    targets: &Targets<'_>,
    lines: &PerLine<Properties<'p>>,
    reused: &PerInstance<Reused>,
    errors: &mut Vec<Diagnostic>,
) -> PerInstance<Option<Cow<'p, CustomCall>>> {
    let kind = Kind {
        of_line: &|line_index| lines[line_index].update,
        is_none: &|_: &&CustomCall| false,
        script: &|call: &&CustomCall| script_of(grid, targets, call),
        conflict: ResolveExpected::OneUpdatePerExercise,
        chain: None,
    };
    let shared = Shared::new(grid, reused, &kind, errors);
    let resolved = shared.resolved(grid, &kind, errors, |call, written, reuses_sets| {
        with_script(call, |reuse| {
            let named = targets.exercise(grid, reuse);
            named.and_then(|identity| {
                let supplier = script_supplier(grid, targets, identity, written, reuses_sets);
                Lookup::Found(supplier)
            })
        })
    });
    let of_instances = shared.of_instances(grid, &kind, &resolved).into_iter();
    of_instances.map(|update| Some(update?.0)).collect()
}

/// What differs between `progress:` and `update:` in the rules they share.
struct Kind<'a, 'p, T> {
    /// What a line writes.
    of_line: &'a dyn Fn(LineIndex) -> Option<Written<'p, T>>,
    /// Whether what a line writes is `none`.
    is_none: &'a dyn Fn(&T) -> bool,
    /// Where the script of what a line writes comes from.
    script: &'a dyn Fn(&T) -> ScriptOf,
    /// The error for a line that writes something else than its exercise's
    /// first.
    conflict: ResolveExpected,
    /// The error for copying from an exercise that only copies itself, when
    /// that's an error.
    chain: Option<ResolveExpected>,
}

/// Where the script of a progression or an update comes from.
enum ScriptOf {
    /// Its own `{~`…`~}` block.
    Block,
    /// Another exercise, which is `None` when the program doesn't have it.
    Reused(Option<Identity>),
    /// It has no script.
    None,
}

fn script_of(grid: &Grid<'_>, targets: &Targets<'_>, call: &CustomCall) -> ScriptOf {
    match call.script() {
        CustomScript::Block(_) => ScriptOf::Block,
        CustomScript::Reuse(reuse) => ScriptOf::Reused(match targets.exercise(grid, reuse) {
            Lookup::Found(identity) => Some(identity),
            _ => None,
        }),
    }
}

/// What an exercise writes first, which all of its instances share.
struct First<'p, T> {
    written: Written<'p, T>,
    line_index: LineIndex,
    week_index: usize,
    /// Whether the line that writes it reuses the sets of another line.
    reuses_sets: bool,
}

/// Whether an instance is repeated from a later week. Such an instance takes
/// nothing that another line of its exercise writes.
fn is_repeated_back(grid: &Grid<'_>, instance: &Instance) -> bool {
    instance.week_index < grid.lines[instance.line_index].week_index
}

/// Provenance for an exercise's copied progression: the line whose reuse
/// supplies it, the target line that defines it, and what the queried
/// instance's own reuse supplies.
#[derive(Debug, Clone, Copy)]
pub(super) struct Copied {
    pub(super) by: LineIndex,
    pub(super) from: LineIndex,
    pub(super) here: Supplied,
}

/// What a single instance's own set reuse supplies for an exercise that copies
/// its progression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Supplied {
    /// No progression (the line has no set reuse, or reuses an exercise that
    /// writes no progression).
    Nothing,
    /// A progression of the same kind as the exercise's copied progression.
    SameKind,
    /// A progression of a different kind from the exercise's copied
    /// progression.
    AnotherKind,
}

/// An instance that may copy what the target of its set reuse has: one of an
/// exercise that writes nothing, on a line that writes nothing.
#[derive(Clone, Copy)]
struct Candidate {
    index: InstanceIndex,
    identity: Identity,
    target: InstanceIndex,
}

/// Where an exercise that writes nothing copies from.
#[derive(Clone, Copy)]
struct Source {
    /// The exercise that writes what is copied.
    exercise: Identity,
    /// The reusing line whose set reuse supplies it.
    by: LineIndex,
    /// The line that the reuse names.
    from: LineIndex,
}

/// What the instances of each exercise share: what the exercise writes first,
/// or else what it copies through a set reuse.
struct Shared<'p, T> {
    /// What each exercise writes first.
    first: HashMap<Identity, First<'p, T>>,
    /// Where each exercise that writes nothing copies from.
    copied: HashMap<Identity, Source>,
    /// For each instance whose own set reuse supplies a progression, the
    /// source exercise that writes it.
    supplied: HashMap<InstanceIndex, Identity>,
    /// The line of each exercise's first instance that takes what the
    /// exercise writes.
    first_lines: HashMap<Identity, LineIndex>,
}

impl<'p, T: Copy + PartialEq> Shared<'p, T> {
    fn new(
        grid: &Grid<'p>,
        reused: &PerInstance<Reused>,
        kind: &Kind<'_, 'p, T>,
        errors: &mut Vec<Diagnostic>,
    ) -> Self {
        let mut shared = Self {
            first: HashMap::new(),
            copied: HashMap::new(),
            supplied: HashMap::new(),
            first_lines: HashMap::new(),
        };
        shared.find_first_written(grid, kind, errors);
        let candidates = shared.candidates(grid, reused, kind);
        shared.copy(grid, kind, &candidates, errors);
        report_chains(grid, &shared.copied, &candidates, kind.chain, errors);
        shared
    }

    /// Finds what each exercise writes first, in the order of the instances,
    /// and the line of its first instance that takes it. A later line of the
    /// exercise that writes something else is an error.
    fn find_first_written(
        &mut self,
        grid: &Grid<'p>,
        kind: &Kind<'_, 'p, T>,
        errors: &mut Vec<Diagnostic>,
    ) {
        let mut reported = HashSet::new();
        for (index, instance) in grid.instances.indexed() {
            let identity = grid.identity(index);
            let own = (kind.of_line)(instance.line_index);
            let is_none = own.is_some_and(|own| (kind.is_none)(&own.value));
            let repeated_back = is_repeated_back(grid, instance);
            // A `none` takes nothing, and neither does a copy repeated into
            // an earlier week from a line that writes nothing.
            if !is_none && (own.is_some() || !repeated_back) {
                let first_line = self.first_lines.entry(identity);
                first_line.or_insert(instance.line_index);
            }
            // Neither a `none` nor a copy repeated into an earlier week is
            // the first to write, and neither conflicts.
            let Some(own) = own.filter(|_| !is_none && !repeated_back) else {
                continue;
            };
            let week_index = instance.week_index;
            match self.first.entry(identity) {
                Entry::Vacant(vacant) => {
                    let entry = grid.lines[instance.line_index].entry;
                    vacant.insert(First {
                        written: own,
                        line_index: instance.line_index,
                        week_index,
                        reuses_sets: reuses(entry).next().is_some(),
                    });
                }
                Entry::Occupied(first) => {
                    let differs = first.get().written.value != own.value;
                    if differs && reported.insert(instance.line_index) {
                        errors.push(section_error(own.section, kind.conflict, Some(week_index)));
                    }
                }
            }
        }
    }

    /// The instances that may copy from the target of their set reuse, in
    /// order. Once a target with `none` supplies nothing to an exercise, no
    /// later instance of that exercise is one.
    fn candidates(
        &self,
        grid: &Grid<'p>,
        reused: &PerInstance<Reused>,
        kind: &Kind<'_, 'p, T>,
    ) -> Vec<Candidate> {
        let mut candidates = Vec::new();
        let mut stopped = HashSet::new();
        for (index, instance) in grid.instances.indexed() {
            let identity = grid.identity(index);
            let has_own = (kind.of_line)(instance.line_index).is_some();
            let Some(target) = reused[index].target else {
                continue;
            };
            if has_own || self.first.contains_key(&identity) {
                continue;
            }
            let target_instance = &grid.instances[target];
            let of_target = (kind.of_line)(target_instance.line_index);
            let target_is_none = of_target.is_some_and(|own| (kind.is_none)(&own.value));
            // A target that is a copy repeated into an earlier week, on a
            // line that writes nothing, supplies nothing and stops nothing.
            let target_takes_nothing = of_target.is_none()
                && self.first.contains_key(&grid.identity(target))
                && is_repeated_back(grid, target_instance);
            if target_is_none {
                stopped.insert(identity);
            } else if !target_takes_nothing && !stopped.contains(&identity) {
                candidates.push(Candidate {
                    index,
                    identity,
                    target,
                });
            }
        }
        candidates
    }

    /// Gives each exercise the copy of its first candidate whose target's
    /// exercise writes something. A copy whose script is itself reused is an
    /// error, unless a template supplies that script as a block to a target
    /// that is a template too.
    fn copy(
        &mut self,
        grid: &Grid<'p>,
        kind: &Kind<'_, 'p, T>,
        candidates: &[Candidate],
        errors: &mut Vec<Diagnostic>,
    ) {
        for candidate in candidates {
            let exercise = grid.identity(candidate.target);
            let Some(first) = self.first.get(&exercise) else {
                continue;
            };
            self.supplied.insert(candidate.index, exercise);
            let Entry::Vacant(vacant) = self.copied.entry(candidate.identity) else {
                continue;
            };
            let instance = &grid.instances[candidate.index];
            let target = &grid.instances[candidate.target];
            vacant.insert(Source {
                exercise,
                by: instance.line_index,
                from: target.line_index,
            });
            let entry = grid.lines[instance.line_index].entry;
            let to_template = grid.lines[target.line_index].is_template_in(target.week_index);
            let expected = ResolveExpected::TargetWithOwnScript;
            let week_index = Some(instance.week_index);
            match (kind.script)(&first.written.value) {
                ScriptOf::Block | ScriptOf::None => {}
                ScriptOf::Reused(owner)
                    if to_template && self.is_template_with_block(grid, kind, owner) => {}
                ScriptOf::Reused(_) if to_template => {
                    let header = entry.header_text().between_spaces();
                    errors.push(line_error(entry, header, expected, week_index));
                }
                ScriptOf::Reused(_) => {
                    let (section, _) = reuses(entry).next().expect("the line reuses a line");
                    errors.push(section_error(section, expected, week_index));
                }
            }
        }
    }

    /// Whether the exercise is a template that writes its script as a block.
    fn is_template_with_block(
        &self,
        grid: &Grid<'p>,
        kind: &Kind<'_, 'p, T>,
        exercise: Option<Identity>,
    ) -> bool {
        let template = exercise.filter(|&template| grid.has_template(template));
        let first = template.and_then(|template| self.first.get(&template));
        first.is_some_and(|first| matches!((kind.script)(&first.written.value), ScriptOf::Block))
    }

    /// For an instance of an exercise that copies: where the copy comes from,
    /// what is copied, and what this instance's own reuse supplies.
    fn copied(&self, grid: &Grid<'p>, index: InstanceIndex) -> Option<(Source, T, Option<T>)> {
        let source = *self.copied.get(&grid.identity(index))?;
        let written = |exercise: &Identity| self.first[exercise].written.value;
        let here = self.supplied.get(&index).map(written);
        Some((source, written(&source.exercise), here))
    }

    /// What the exercise of this instance writes, or else what the instance's
    /// own set reuse supplies.
    fn run_by(&self, grid: &Grid<'p>, index: InstanceIndex) -> Option<T> {
        let identity = grid.identity(index);
        let exercise = self.supplied.get(&index).unwrap_or(&identity);
        self.first.get(exercise).map(|first| first.written.value)
    }

    /// Resolves what each exercise writes first. `resolve` is given what is
    /// written, what any exercise writes first, and whether the line that
    /// writes an exercise's first reuses sets. An exercise whose value fails
    /// to resolve is an error and maps to `None`.
    fn resolved<R: ToOwned + ?Sized>(
        &self,
        grid: &Grid<'p>,
        kind: &Kind<'_, 'p, T>,
        errors: &mut Vec<Diagnostic>,
        resolve: impl Fn(
            T,
            &dyn Fn(Identity) -> Option<T>,
            &dyn Fn(Identity) -> bool,
        ) -> Lookup<Cow<'p, R>>,
    ) -> HashMap<Identity, Option<Cow<'p, R>>> {
        let written = |identity| {
            let first = self.first.get(&identity);
            first.map(|first| first.written.value)
        };
        let reuses_sets = |identity| {
            let first = self.first.get(&identity);
            first.is_some_and(|first| first.reuses_sets)
        };
        let resolved = self.first.iter().map(|(&identity, first)| {
            let value = match resolve(first.written.value, &written, &reuses_sets) {
                Lookup::Found(value) => Some(value),
                Lookup::Failed(expected) => {
                    let week_index = Some(first.week_index);
                    let line_index = self.first_lines[&identity];
                    errors.push(match (kind.of_line)(line_index) {
                        Some(own) if own.value == first.written.value => {
                            section_error(own.section, expected, week_index)
                        }
                        // A copy repeated into an earlier week from a line
                        // that writes another progression: the failing call
                        // isn't on that line, so it's reported where it's
                        // written.
                        Some(_) => section_error(first.written.section, expected, week_index),
                        None => {
                            let entry = grid.lines[line_index].entry;
                            let header = entry.header_text().between_spaces();
                            line_error(entry, header, expected, week_index)
                        }
                    });
                    None
                }
                Lookup::ExplainedByUnplacedLine => None,
            };
            (identity, value)
        });
        resolved.collect()
    }

    fn of_instances<R>(
        &self,
        grid: &Grid<'p>,
        kind: &Kind<'_, 'p, T>,
        resolved: &HashMap<Identity, Option<Cow<'p, R>>>,
    ) -> PerInstance<Option<(Cow<'p, R>, Origin)>>
    where
        R: ToOwned + ?Sized + 'p,
        T: AsWritten<'p, R>,
    {
        let of_instances = grid.instances.indexed().map(|(index, instance)| {
            let own = (kind.of_line)(instance.line_index);
            if own.is_some_and(|own| (kind.is_none)(&own.value)) {
                return None;
            }
            let identity = grid.identity(index);
            let exercise = (self.copied.get(&identity)).map_or(identity, |source| source.exercise);
            let first = self.first.get(&exercise)?;
            // A copy repeated into an earlier week takes nothing that another
            // line of its exercise writes.
            if exercise == identity && own.is_none() && is_repeated_back(grid, instance) {
                return None;
            }
            let origin = if exercise != identity {
                Origin::written_on(first.line_index).through_reuse()
            } else if own.is_some_and(|own| own.value == first.written.value) {
                Origin::written_on(instance.line_index)
            } else {
                Origin::written_on(first.line_index)
            };
            // A value that failed to resolve is kept as written.
            let as_written = || Cow::Borrowed(first.written.value.unresolved());
            let value = resolved[&exercise].clone().unwrap_or_else(as_written);
            Some((value, origin))
        });
        of_instances.collect()
    }
}

/// Reports each line whose reuse would copy from an exercise that only copies
/// itself, when that's an error (`chain` is the error then).
fn report_chains(
    grid: &Grid<'_>,
    copied: &HashMap<Identity, Source>,
    candidates: &[Candidate],
    chain: Option<ResolveExpected>,
    errors: &mut Vec<Diagnostic>,
) {
    let Some(expected) = chain else {
        return;
    };
    let mut reported = HashSet::new();
    for candidate in candidates {
        let exercise = grid.identity(candidate.target);
        let chained = candidate.identity != exercise && copied.contains_key(&exercise);
        let instance = &grid.instances[candidate.index];
        if chained && reported.insert(instance.line_index) {
            let entry = grid.lines[instance.line_index].entry;
            let (section, _) = reuses(entry).next().expect("the line reuses a line");
            errors.push(section_error(section, expected, Some(instance.week_index)));
        }
    }
}

trait AsWritten<'p, R: ?Sized> {
    fn unresolved(self) -> &'p R;
}

impl<'p, R> AsWritten<'p, R> for &'p R {
    fn unresolved(self) -> &'p R {
        self
    }
}

impl<'p> AsWritten<'p, Progress> for WrittenProgress<'p> {
    fn unresolved(self) -> &'p Progress {
        self.progress
    }
}

/// The call that supplies its script to a reuse of an exercise's script: the
/// call that the exercise writes first, or, when the line that writes it
/// reuses no sets, the call that [`through_template`] finds from there.
fn script_supplier<'p>(
    grid: &Grid<'_>,
    targets: &Targets<'_>,
    exercise: Identity,
    written: &dyn Fn(Identity) -> Option<&'p CustomCall>,
    reuses_sets: &dyn Fn(Identity) -> bool,
) -> Option<&'p CustomCall> {
    let call = written(exercise)?;
    Some(if reuses_sets(exercise) {
        call
    } else {
        through_template(grid, targets, call, written)
    })
}

/// The call that supplies its script to a reuse of `call`'s script: `call`
/// itself, or the call of the template that `call` reuses its own script from.
fn through_template<'p>(
    grid: &Grid<'_>,
    targets: &Targets<'_>,
    call: &'p CustomCall,
    written: &dyn Fn(Identity) -> Option<&'p CustomCall>,
) -> &'p CustomCall {
    let owner = match script_of(grid, targets, call) {
        ScriptOf::Reused(Some(owner)) if grid.has_template(owner) => written(owner),
        _ => None,
    };
    owner.unwrap_or(call)
}

/// Resolves the script of a call. A call with its own block is itself; a call
/// that reuses a script takes the block of the call that `find` supplies, and
/// fails when that call has no block. A state variable named twice keeps its
/// last value, in the place of the first.
fn with_script<'p>(
    call: &'p CustomCall,
    find: impl FnOnce(&Reuse) -> Lookup<Option<&'p CustomCall>>,
) -> Lookup<Cow<'p, CustomCall>> {
    let variables = last_of_each_name(call.variables());
    let CustomScript::Reuse(reuse) = call.script() else {
        return Lookup::Found(match variables {
            Some(variables) => Cow::Owned(call.with_variables(variables)),
            None => Cow::Borrowed(call),
        });
    };
    find(reuse).and_then(|found| {
        let has_block =
            |supplier: &&CustomCall| matches!(supplier.script(), CustomScript::Block(_));
        match found.filter(has_block) {
            Some(supplier) => {
                let variables = variables.unwrap_or_else(|| call.variables().to_vec());
                Lookup::Found(Cow::Owned(supplier.with_variables(variables)))
            }
            None => Lookup::Failed(ResolveExpected::TargetWithScript),
        }
    })
}

/// The variables with only the last of each name, in the place of the first
/// of that name, or `None` when no name is there twice.
fn last_of_each_name(variables: &[StateVariable]) -> Option<Vec<StateVariable>> {
    let mut places = HashMap::new();
    let mut kept: Vec<StateVariable> = Vec::with_capacity(variables.len());
    for variable in variables {
        match places.entry(variable.name()) {
            Entry::Vacant(vacant) => {
                vacant.insert(kept.len());
                kept.push(variable.clone());
            }
            Entry::Occupied(place) => kept[*place.get()] = variable.clone(),
        }
    }
    (kept.len() < variables.len()).then_some(kept)
}

#[cfg(test)]
mod tests {
    use crate::testing::{check, resolved};

    #[test]
    fn the_first_written_progression_of_an_exercise_applies_to_every_instance() {
        check(
            resolved,
            &[
                (
                    "# One\n## A\nSquat / 1x1\n## B\nSquat / 1x1 / progress: none\n# Two\n## A\nSquat / 1x1 / progress: lp(5lb)\n## B\nSquat / 1x1 / progress: lp( 5lb )\n",
                    &[
                        "1.1 Squat | 1x1 | progress lp(5lb)",
                        "1.2 Squat | 1x1",
                        "2.1 Squat | 1x1 | progress lp(5lb)",
                        "2.2 Squat | 1x1 | progress lp(5lb)",
                    ],
                ),
                (
                    "# One\n## A\nSquat[1-2] / 1x1 / progress: none\n# Two\n## A\n## B\nSquat / 1x1 / progress: dp(5lb, 3, 5)\n",
                    &[
                        "1.1 Squat[1-2] | 1x1",
                        "2.1 Squat[1-2] | 1x1",
                        "2.2 Squat | 1x1 | progress dp(5lb, 3, 5)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: custom(a: 1, b: 2, a: 3) {~ go ~}\n",
                    &["1.1 Squat | 1x1 | progress custom(a: 3, b: 2) {~ go ~}"],
                ),
            ],
        );
    }

    #[test]
    fn a_later_progression_that_differs_is_an_error_at_its_section() {
        check(
            resolved,
            &[
                (
                    "# One\n## A\nSquat / 1x1 / progress: lp(5lb)\n## B\nSquat[1-2] / 1x1 /  progress: lp(10lb) \\\n  / 60s\n# Two\n## A\n## B\n",
                    &[
                        "1.1 Squat | 1x1 | progress lp(5lb)",
                        "1.2 Squat[1-2] | 1x1 60s | progress lp(5lb)",
                        "2.2 Squat[1-2] | 1x1 60s | progress lp(5lb)",
                        "5:20 in week 1 \"progress: lp(10lb)\" => Resolve(OneProgressionPerExercise)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: custom() {~ a ~}\n## Light\nSquat / 1x1 / progress: custom() {~ a  ~}\n",
                    &[
                        "1.1 Squat | 1x1 | progress custom() {~ a ~}",
                        "1.2 Squat | 1x1 | progress custom() {~ a ~}",
                        "5:14 in week 1 \"progress: custom() {~ a  ~}\" => Resolve(OneProgressionPerExercise)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: lp(5lb)\nSquat, dumbbell / 1x1 / progress: lp(10lb)\n",
                    &[
                        "1.1 Squat | 1x1 | progress lp(5lb)",
                        "1.1 Squat, dumbbell | 1x1 | progress lp(10lb)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn set_reuse_copies_the_progression_of_the_target_for_an_exercise_that_writes_none() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: lp(5lb)\nLunge / ...Squat\nPlank / 2x2 / ...Squat\nDeadlift / ...Squat / progress: dp(5lb, 3, 5)\n",
                    &[
                        "1.1 Squat | 1x1 | progress lp(5lb)",
                        "1.1 Lunge | 1x1 | from Squat | progress lp(5lb)",
                        "1.1 Plank | 2x2 | from Squat | progress lp(5lb)",
                        "1.1 Deadlift | 1x1 | from Squat | progress dp(5lb, 3, 5)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: lp(5lb)\nDeadlift / 1x1 / progress: sum(30, 5lb)\nLunge / ...Squat\n## Light\nLunge / ...Deadlift[1]\nLunge, dumbbell / ...Deadlift[1] / progress: none\n",
                    &[
                        "1.1 Squat | 1x1 | progress lp(5lb)",
                        "1.1 Deadlift | 1x1 | progress sum(30, 5lb)",
                        "1.1 Lunge | 1x1 | from Squat | progress lp(5lb)",
                        "1.2 Lunge | 1x1 | from Deadlift | progress lp(5lb)",
                        "1.2 Lunge, dumbbell | 1x1 | from Deadlift",
                    ],
                ),
                (
                    "# One\n## A\nSquat / 1x1 / progress: none\nLunge[1-2] / ...Squat\n# Two\n## A\nSquat / 1x1 / progress: lp(5lb)\n",
                    &[
                        "1.1 Squat | 1x1",
                        "1.1 Lunge[1-2] | 1x1 | from Squat",
                        "2.1 Squat | 1x1 | progress lp(5lb)",
                        "2.1 Lunge[1-2] | 1x1 | from Squat",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: lp(5lb) / update: custom() {~ a ~}\nLunge / ...Squat\n## Light\nLunge / 2x2\nPlank / ...Lunge[2] / 60s\n",
                    &[
                        "1.1 Squat | 1x1 | progress lp(5lb) | update custom() {~ a ~}",
                        "1.1 Lunge | 1x1 | from Squat | progress lp(5lb) | update custom() {~ a ~}",
                        "1.2 Lunge | 2x2 | progress lp(5lb) | update custom() {~ a ~}",
                        "1.2 Plank | 2x2 60s | from Lunge",
                        "7:8 in week 1 \"...Lunge[2]\" => Resolve(TargetWithOwnProgression)",
                    ],
                ),
                (
                    "# One\n## A\nSquat[1-2] / 1x1 / progress: lp(5lb)\nLunge[1-2] / ...Squat\n## B\nLunge[1-2] / 2x2\nPlank[1-2] / ...Lunge[2]\n# Two\n## A\n## B\n",
                    &[
                        "1.1 Squat[1-2] | 1x1 | progress lp(5lb)",
                        "1.1 Lunge[1-2] | 1x1 | from Squat[1-2] | progress lp(5lb)",
                        "1.2 Lunge[1-2] | 2x2 | progress lp(5lb)",
                        "1.2 Plank[1-2] | 2x2 | from Lunge[1-2]",
                        "2.1 Squat[1-2] | 1x1 | progress lp(5lb)",
                        "2.1 Lunge[1-2] | 1x1 | from Squat[1-2] | progress lp(5lb)",
                        "2.2 Lunge[1-2] | 2x2 | progress lp(5lb)",
                        "2.2 Plank[1-2] | 2x2 | from Lunge[1-2]",
                        "7:13 in week 1 \"...Lunge[2]\" => Resolve(TargetWithOwnProgression)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn an_update_script_belongs_to_its_exercise_like_a_progression() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 1x1\n## Light\nSquat / 1x1 / update: custom() {~ a ~}\nLunge / ...Squat[2]\n## Easy\nSquat / 1x1 / update: custom() {~ b ~}\n",
                &[
                    "1.1 Squat | 1x1 | update custom() {~ a ~}",
                    "1.2 Squat | 1x1 | update custom() {~ a ~}",
                    "1.2 Lunge | 1x1 | from Squat | update custom() {~ a ~}",
                    "1.3 Squat | 1x1 | update custom() {~ a ~}",
                    "8:14 in week 1 \"update: custom() {~ b ~}\" => Resolve(OneUpdatePerExercise)",
                ],
            )],
        );
    }

    #[test]
    fn a_script_reuse_takes_the_script_of_the_named_exercise() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: custom(a: 1, a: 2, b: 3lb) {...Lunge}\n# Peak\n## Heavy\nLunge / 1x1 / progress: custom(c: 1) {~ go ~} / update: custom() {~ up ~}\nPlank / 1x1 / update: custom() {...lunge, BARBELL}\n",
                    &[
                        "1.1 Squat | 1x1 | progress custom(a: 2, b: 3lb) {~ go ~}",
                        "2.1 Lunge | 1x1 | progress custom(c: 1) {~ go ~} | update custom() {~ up ~}",
                        "2.1 Plank | 1x1 | update custom() {~ up ~}",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: custom() {...Keg Toss}\nPlank / 1x1 / update: custom() {...Squat}\nLunge / 1x1 / progress: lp(5lb)\nDeadlift / 1x1 / progress: custom() {...Lunge}\nChin Up / 1x1 / progress: custom() {...Squat}\nPush Up / 1x1 / progress: custom() {...Keg}\nKeg | / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | progress custom() { ...Keg Toss }",
                        "1.1 Plank | 1x1 | update custom() { ...Squat }",
                        "1.1 Lunge | 1x1 | progress lp(5lb)",
                        "1.1 Deadlift | 1x1 | progress custom() { ...Lunge }",
                        "1.1 Chin Up | 1x1 | progress custom() { ...Squat }",
                        "1.1 Push Up | 1x1 | progress custom() { ...Keg }",
                        "3:14 in week 1 \"progress: custom() {...Keg Toss}\" => Resolve(ReuseTarget)",
                        "4:14 in week 1 \"update: custom() {...Squat}\" => Resolve(TargetWithScript)",
                        "6:17 in week 1 \"progress: custom() {...Lunge}\" => Resolve(TargetWithScript)",
                        "7:16 in week 1 \"progress: custom() {...Squat}\" => Resolve(TargetWithScript)",
                        "9:5 \" \" => Header(ExerciseName)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_copy_repeated_into_an_earlier_week_takes_only_the_progression_of_its_own_line() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n# Week 2\n## Day 1\nSquat / 1x6 / progress: lp(5lb)\n# Week 3\n## Day 1\nSquat[1-4]\n",
                    &[
                        "1.1 Squat[1-4] | no sets",
                        "1.1 Bench Press | 1x1",
                        "2.1 Squat | 1x6 | progress lp(5lb)",
                        "3.1 Squat[1-4] | no sets | progress lp(5lb)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n# Week 2\n## Day 1\nSquat[1-3] / 1x6 / progress: lp(5lb)\n# Week 3\n## Day 1\n",
                    &[
                        "1.1 Squat[1-3] | 1x6 | progress lp(5lb)",
                        "1.1 Bench Press | 1x1",
                        "2.1 Squat[1-3] | 1x6 | progress lp(5lb)",
                        "3.1 Squat[1-3] | 1x6 | progress lp(5lb)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n# Week 2\n## Day 1\nBench Press / 1x1\n# Week 3\n## Day 1\nSquat[1-4] / 2x2\n# Week 4\n## Day 1\nSquat / 9x9 / progress: lp(5lb)\n",
                    &[
                        "1.1 Squat[1-4] | 2x2",
                        "1.1 Bench Press | 1x1",
                        "2.1 Squat[1-4] | 2x2",
                        "2.1 Bench Press | 1x1",
                        "3.1 Squat[1-4] | 2x2 | progress lp(5lb)",
                        "4.1 Squat | 9x9 | progress lp(5lb)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat / 1x1 / progress: lp(5lb)\n# Week 2\n## Day 1\n# Week 3\n## Day 1\nSquat[2-3] / 2x2\n",
                    &[
                        "1.1 Squat | 1x1 | progress lp(5lb)",
                        "2.1 Squat[2-3] | 2x2",
                        "3.1 Squat[2-3] | 2x2 | progress lp(5lb)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat[1-2] / 1x1\n# Week 2\n## Day 1\n# Week 3\n## Day 1\nSquat / 2x2 / progress: lp(5lb)\n",
                    &[
                        "1.1 Squat[1-2] | 1x1 | progress lp(5lb)",
                        "2.1 Squat[1-2] | 1x1 | progress lp(5lb)",
                        "3.1 Squat | 2x2 | progress lp(5lb)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n## Day 2\nSquat[1-3] / 2x2\n## Day 3\nSquat / 1x6 / progress: lp(5lb)\n# Week 2\n## Day 1\n## Day 2\n## Day 3\nSquat[1-2] / 3x3\n",
                    &[
                        "1.1 Bench Press | 1x1",
                        "1.2 Squat[1-3] | 2x2 | progress lp(5lb)",
                        "1.3 Squat | 1x6 | progress lp(5lb)",
                        "2.2 Squat[1-3] | 2x2 | progress lp(5lb)",
                        "2.3 Squat[1-2] | 3x3 | progress lp(5lb)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_copy_repeated_into_an_earlier_week_takes_the_progression_its_line_copies() {
        check(
            resolved,
            &[(
                "# Week 1\n## Day 1\nBench Press / 3x5 / progress: lp(5lb)\n# Week 2\n## Day 1\nBench Press / 3x5\nSquat[1-2] / ...Bench Press\n",
                &[
                    "1.1 Bench Press | 3x5 | progress lp(5lb)",
                    "1.1 Squat[1-2] | 3x5 | from Bench Press | progress lp(5lb)",
                    "2.1 Bench Press | 3x5 | progress lp(5lb)",
                    "2.1 Squat[1-2] | 3x5 | from Bench Press | progress lp(5lb)",
                ],
            )],
        );
    }

    #[test]
    fn a_reuse_of_a_copy_in_an_earlier_week_copies_no_progression() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\n## Day 2\nBench Press / ...Squat[_:1]\n# Week 2\n## Day 1\nSquat[1-2] / 2x2\n# Week 3\n## Day 1\nSquat / 3x3 / progress: lp(5lb)\n",
                    &[
                        "1.1 Squat[1-2] | 2x2",
                        "1.2 Bench Press | 2x2 | from Squat[1-2]",
                        "2.1 Squat[1-2] | 2x2 | progress lp(5lb)",
                        "3.1 Squat | 3x3 | progress lp(5lb)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n## Day 2\nBench Press / ...Squat[_:1]\n# Week 2\n## Day 1\nSquat[1-2] / 2x2\n## Day 2\nBench Press / ...Squat[_:1]\n# Week 3\n## Day 1\nSquat / 3x3 / progress: lp(5lb)\n",
                    &[
                        "1.1 Squat[1-2] | 2x2",
                        "1.2 Bench Press | 2x2 | from Squat[1-2] | progress lp(5lb)",
                        "2.1 Squat[1-2] | 2x2 | progress lp(5lb)",
                        "2.2 Bench Press | 2x2 | from Squat[1-2] | progress lp(5lb)",
                        "3.1 Squat | 3x3 | progress lp(5lb)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n# Week 2\n## Day 1\nSquat[1-2] / 1x1\nBench Press[1-2] / ...Squat\n# Week 3\n## Day 1\nSquat / 2x2 / progress: lp(5lb)\n",
                    &[
                        "1.1 Squat[1-2] | 1x1",
                        "1.1 Bench Press[1-2] | 1x1 | from Squat[1-2] | progress lp(5lb)",
                        "2.1 Squat[1-2] | 1x1 | progress lp(5lb)",
                        "2.1 Bench Press[1-2] | 1x1 | from Squat[1-2] | progress lp(5lb)",
                        "3.1 Squat | 2x2 | progress lp(5lb)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn the_first_progression_is_the_one_of_the_first_line_in_its_own_week() {
        check(
            resolved,
            &[(
                "# Week 1\n## Day 1\nBench Press / 1x1\n## Day 2\nPull Up / 2x7 / progress: lp(10lb)\n# Week 2\n## Day 1\nPull Up[1-2] / 3x4 / progress: lp(5lb)\n## Day 2\n",
                &[
                    "1.1 Pull Up[1-2] | 3x4 | progress lp(10lb)",
                    "1.1 Bench Press | 1x1",
                    "1.2 Pull Up | 2x7 | progress lp(10lb)",
                    "2.1 Pull Up[1-2] | 3x4 | progress lp(10lb)",
                    "5:0 \"Pull Up\" => Resolve(KnownExercise)",
                    "8:0 \"Pull Up[1-2]\" => Resolve(KnownExercise)",
                    "8:21 in week 2 \"progress: lp(5lb)\" => Resolve(OneProgressionPerExercise)",
                ],
            )],
        );
    }

    #[test]
    fn an_error_about_a_progression_is_at_the_first_section_of_its_kind() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7\n# Week 2\n## Day 1\nPull Up / 3x4 / progress: custom() { ...Pull Up }\n",
                    &[
                        "1.1 Pull Up | 2x7 | progress custom() { ...Pull Up }",
                        "2.1 Pull Up | 3x4 | progress custom() { ...Pull Up }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 2 \"Pull Up\" => Resolve(TargetWithScript)",
                        "6:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\n  Pull Up / 2x7\n# Week 2\n## Day 1\nPull Up / 3x4 / progress: custom() { ...Pull Up }\n",
                    &[
                        "1.1 Pull Up | 2x7 | progress custom() { ...Pull Up }",
                        "2.1 Pull Up | 3x4 | progress custom() { ...Pull Up }",
                        "3:2 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:2 in week 2 \"Pull Up\" => Resolve(TargetWithScript)",
                        "6:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7 / warmup: none\n# Week 2\n## Day 1\nPull Up / 3x4 / progress: custom() { ...Deadlift }\n",
                    &[
                        "1.1 Pull Up | 2x7 | progress custom() { ...Deadlift } | warmup none",
                        "2.1 Pull Up | 3x4 | progress custom() { ...Deadlift } | warmup none",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 2 \"Pull Up\" => Resolve(ReuseTarget)",
                        "6:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7\nDeadlift / 1x1\n# Week 2\n## Day 1\nPull Up / 3x4 / progress: custom() { ...Deadlift }\n",
                    &[
                        "1.1 Pull Up | 2x7 | progress custom() { ...Deadlift }",
                        "1.1 Deadlift | 1x1",
                        "2.1 Pull Up | 3x4 | progress custom() { ...Deadlift }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 2 \"Pull Up\" => Resolve(TargetWithScript)",
                        "7:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n# Week 2\n## Day 1\nPull Up[1-2] / 3x4 / progress: custom() { ...Deadlift }\n",
                    &[
                        "1.1 Pull Up[1-2] | 3x4 | progress custom() { ...Deadlift }",
                        "1.1 Bench Press | 1x1",
                        "2.1 Pull Up[1-2] | 3x4 | progress custom() { ...Deadlift }",
                        "6:0 \"Pull Up[1-2]\" => Resolve(KnownExercise)",
                        "6:21 in week 2 \"progress: custom() { ...Deadlift }\" => Resolve(ReuseTarget)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7 / update: custom() {~ ~} / update: custom() { ...Deadlift }\n",
                    &[
                        "1.1 Pull Up | 2x7 | update custom() { ...Deadlift }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:16 in week 1 \"update: custom() {~ ~}\" => Resolve(ReuseTarget)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7\n# Week 2\n## Day 1\nPull Up / 3x4 / update: custom() { ...Deadlift }\n",
                    &[
                        "1.1 Pull Up | 2x7 | update custom() { ...Deadlift }",
                        "2.1 Pull Up | 3x4 | update custom() { ...Deadlift }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 2 \"Pull Up\" => Resolve(ReuseTarget)",
                        "6:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7 / update: custom() {~ a ~}\n# Week 2\n## Day 1\nPull Up / 3x4 / update: custom() {~ ~} / update: custom() {~ b ~}\n",
                    &[
                        "1.1 Pull Up | 2x7 | update custom() {~ a ~}",
                        "2.1 Pull Up | 3x4 | update custom() {~ a ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "6:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "6:16 in week 2 \"update: custom() {~ ~}\" => Resolve(OneUpdatePerExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7 / progress: lp(5lb)\n## Day 2\nPull Up / 3x4 / progress: lp(5lb) / progress: lp(10lb)\n",
                    &[
                        "1.1 Pull Up | 2x7 | progress lp(5lb)",
                        "1.2 Pull Up | 3x4 | progress lp(5lb)",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "5:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "5:16 in week 1 \"progress: lp(5lb)\" => Resolve(OneProgressionPerExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7 / progress: lp(10lb)\n## Day 2\nPull Up / 3x4 / progress: lp(5lb) / progress: lp(10lb)\n",
                    &[
                        "1.1 Pull Up | 2x7 | progress lp(10lb)",
                        "1.2 Pull Up | 3x4 | progress lp(10lb)",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "5:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7 / progress: none / progress: custom() { ...Deadlift }\n",
                    &[
                        "1.1 Pull Up | 2x7 | progress custom() { ...Deadlift }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:16 in week 1 \"progress: none\" => Resolve(ReuseTarget)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_copied_progression_or_update_that_reuses_a_script_is_an_error() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:10 in week 1 \"...Overhead Press\" => Resolve(TargetWithOwnScript)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 1 \"Pull Up\" => Resolve(TargetWithOwnScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press / progress: lp(5lb)\nOverhead Press / 1x4 / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress lp(5lb)",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press / progress: none\nOverhead Press / 1x4 / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n## Day 2\nPull Up / 1x1 / progress: lp(5lb)\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress lp(5lb)",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "1.2 Pull Up | 1x1 | progress lp(5lb)",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                        "7:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up[1-2] / ...Overhead Press\nOverhead Press[1-2] / 1x4 / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n# Week 2\n## Day 1\n",
                    &[
                        "1.1 Pull Up[1-2] | 1x4 | from Overhead Press[1-2] | progress custom() {~ ~}",
                        "1.1 Overhead Press[1-2] | 1x4 | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "2.1 Pull Up[1-2] | 1x4 | from Overhead Press[1-2] | progress custom() {~ ~}",
                        "2.1 Overhead Press[1-2] | 1x4 | progress custom() {~ ~}",
                        "3:0 \"Pull Up[1-2]\" => Resolve(KnownExercise)",
                        "3:15 in week 1 \"...Overhead Press\" => Resolve(TargetWithOwnScript)",
                        "4:0 \"Overhead Press[1-2]\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / progress: custom() {~ ~} / update: custom() { ...Squat }\nSquat / 1x1 / update: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~} | update custom() {~ ~}",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~} | update custom() {~ ~}",
                        "1.1 Squat | 1x1 | update custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:10 in week 1 \"...Overhead Press\" => Resolve(TargetWithOwnScript)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / progress: custom() { ...Overhead Press }\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() { ...Overhead Press }",
                        "1.1 Overhead Press | 1x4 | progress custom() { ...Overhead Press }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:10 in week 1 \"...Overhead Press\" => Resolve(TargetWithOwnScript)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                        "4:23 in week 1 \"progress: custom() { ...Overhead Press }\" => Resolve(TargetWithScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press[1:1]\nOverhead Press / 1x4\nSquat / 1x1 / progress: custom() {~ ~}\n## Day 2\nOverhead Press / 1x4 / progress: custom() { ...Squat }\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "1.2 Overhead Press | 1x4 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:10 in week 1 \"...Overhead Press[1:1]\" => Resolve(TargetWithOwnScript)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                        "7:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press[1:1]\nOverhead Press / 1x4\nSquat / 1x1 / progress: custom() {~ ~}\n## Day 2\nOverhead Press / 1x4 / used: none / progress: custom() { ...Squat }\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 1 \"Pull Up\" => Resolve(TargetWithOwnScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() {~ ~} / update: custom() { ...Squat }\nSquat / 1x1 / update: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~} | update custom() {~ ~}",
                        "1.1 Squat | 1x1 | update custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 1 \"Pull Up\" => Resolve(TargetWithOwnScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press / update: custom() {~ ~}\nOverhead Press / 1x4 / progress: custom() {~ ~} / update: custom() { ...Squat }\nSquat / 1x1 / update: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~} | update custom() {~ ~}",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~} | update custom() {~ ~}",
                        "1.1 Squat | 1x1 | update custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 2x2\nOverhead Press / 1x4 / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n## Day 2\nPull Up / ...Overhead Press\n",
                    &[
                        "1.1 Pull Up | 2x2 | progress custom() {~ ~}",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "1.2 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                        "7:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "7:10 in week 1 \"...Overhead Press\" => Resolve(TargetWithOwnScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / progress: custom() {~ ~}\n## Day 2\nPull Up / ...Squat\nSquat / 1x1 / progress: custom() { ...Overhead Press }\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~}",
                        "1.2 Pull Up | 1x1 | from Squat | progress custom() {~ ~}",
                        "1.2 Squat | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                        "6:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_script_reuse_error_is_on_the_line_of_an_earlier_week_copy_that_writes_the_same_call() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n## Day 2\nPull Up / 1x1 / progress: custom() { ...Deadlift }\n# Week 2\n## Day 1\nPull Up[1-2] / 1x1 / progress: custom() { ...Deadlift }\n",
                    &[
                        "1.1 Pull Up[1-2] | 1x1 | progress custom() { ...Deadlift }",
                        "1.1 Bench Press | 1x1",
                        "1.2 Pull Up | 1x1 | progress custom() { ...Deadlift }",
                        "2.1 Pull Up[1-2] | 1x1 | progress custom() { ...Deadlift }",
                        "5:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "8:0 \"Pull Up[1-2]\" => Resolve(KnownExercise)",
                        "8:21 in week 1 \"progress: custom() { ...Deadlift }\" => Resolve(ReuseTarget)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n## Day 2\nPull Up / 1x1 / progress: custom() { ...Deadlift }\n# Week 2\n## Day 1\nPull Up[1-2] / 1x1\n",
                    &[
                        "1.1 Pull Up[1-2] | 1x1",
                        "1.1 Bench Press | 1x1",
                        "1.2 Pull Up | 1x1 | progress custom() { ...Deadlift }",
                        "2.1 Pull Up[1-2] | 1x1 | progress custom() { ...Deadlift }",
                        "5:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "5:16 in week 1 \"progress: custom() { ...Deadlift }\" => Resolve(ReuseTarget)",
                        "8:0 \"Pull Up[1-2]\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_script_reuse_error_is_at_its_own_call_when_an_earlier_week_copy_writes_another() {
        check(
            resolved,
            &[(
                "# Week 1\n## Day 1\nBench Press / 1x1\n## Day 2\nPull Up / 1x1 / progress: custom() { ...Deadlift }\n# Week 2\n## Day 1\nPull Up[1-2] / 1x1 / progress: lp(5lb)\n",
                &[
                    "1.1 Pull Up[1-2] | 1x1 | progress custom() { ...Deadlift }",
                    "1.1 Bench Press | 1x1",
                    "1.2 Pull Up | 1x1 | progress custom() { ...Deadlift }",
                    "2.1 Pull Up[1-2] | 1x1 | progress custom() { ...Deadlift }",
                    "5:0 \"Pull Up\" => Resolve(KnownExercise)",
                    "5:16 in week 1 \"progress: custom() { ...Deadlift }\" => Resolve(ReuseTarget)",
                    "8:0 \"Pull Up[1-2]\" => Resolve(KnownExercise)",
                    "8:21 in week 2 \"progress: lp(5lb)\" => Resolve(OneProgressionPerExercise)",
                ],
            )],
        );
    }

    #[test]
    fn a_script_reuse_error_is_on_the_first_line_that_takes_the_progression() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nPull Up / 2x7 / progress: none\n# Week 2\n## Day 1\nPull Up / 3x4 / progress: custom() { ...Deadlift }\n",
                    &[
                        "1.1 Pull Up | 2x7",
                        "2.1 Pull Up | 3x4 | progress custom() { ...Deadlift }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "6:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "6:16 in week 2 \"progress: custom() { ...Deadlift }\" => Resolve(ReuseTarget)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n## Day 2\n# Week 2\n## Day 1\nPull Up / 3x4 / progress: custom() { ...Deadlift }\n## Day 2\n# Week 3\n## Day 1\n## Day 2\nPull Up[1-3] / 2x2\n",
                    &[
                        "1.1 Bench Press | 1x1",
                        "1.2 Pull Up[1-3] | 2x2",
                        "2.1 Pull Up | 3x4 | progress custom() { ...Deadlift }",
                        "2.2 Pull Up[1-3] | 2x2",
                        "3.2 Pull Up[1-3] | 2x2 | progress custom() { ...Deadlift }",
                        "7:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "7:16 in week 2 \"progress: custom() { ...Deadlift }\" => Resolve(ReuseTarget)",
                        "12:0 \"Pull Up[1-3]\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBench Press / 1x1\n## Day 2\n# Week 2\n## Day 1\nPull Up / 3x4 / progress: custom() { ...Deadlift }\n## Day 2\n# Week 3\n## Day 1\n## Day 2\nPull Up[1-3] / 2x2 / progress: none\n",
                    &[
                        "1.1 Bench Press | 1x1",
                        "1.2 Pull Up[1-3] | 2x2",
                        "2.1 Pull Up | 3x4 | progress custom() { ...Deadlift }",
                        "2.2 Pull Up[1-3] | 2x2",
                        "3.2 Pull Up[1-3] | 2x2",
                        "7:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "7:16 in week 2 \"progress: custom() { ...Deadlift }\" => Resolve(ReuseTarget)",
                        "12:0 \"Pull Up[1-3]\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_progression_copied_from_a_template_may_have_a_template_script() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 1 \"Pull Up\" => Resolve(TargetWithOwnScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / progress: custom() { ...Squat }\nSquat / 1x1 / used: none / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "1.1 Overhead Press | 1x4 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:10 in week 1 \"...Overhead Press\" => Resolve(TargetWithOwnScript)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() { ...Squat }\nSquat / 1x1 / used: none / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom(a: 1) { ...Squat }\nSquat / 1x1 / used: none / progress: custom(a: 1) {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom(a: 1) {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() { ...Deadlift }\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() { ...Deadlift }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 1 \"Pull Up\" => Resolve(TargetWithOwnScript)",
                        "4:36 in week 1 \"progress: custom() { ...Deadlift }\" => Resolve(ReuseTarget)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() {~ ~} / update: custom() { ...Squat }\nSquat / 1x1 / used: none / update: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~} | update custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() { ...Squat }\nSquat / 1x1 / used: none / progress: custom() { ...Deadlift }\nDeadlift / 1x1 / used: none / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 1 \"Pull Up\" => Resolve(TargetWithOwnScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() { ...Squat }\nSquat / 1x1 / used: none / progress: lp(5lb)\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() { ...Squat }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 1 \"Pull Up\" => Resolve(TargetWithOwnScript)",
                        "4:36 in week 1 \"progress: custom() { ...Squat }\" => Resolve(TargetWithScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n## Day 2\nSquat / 1x1 / used: none\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / ...Overhead Press\nOverhead Press / 1x4 / used: none / progress: custom() { ...Squat }\nSquat / 1x1 / used: none\n",
                    &[
                        "1.1 Pull Up | 1x4 | from Overhead Press | progress custom() { ...Squat }",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:0 in week 1 \"Pull Up\" => Resolve(TargetWithOwnScript)",
                        "4:36 in week 1 \"progress: custom() { ...Squat }\" => Resolve(TargetWithScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat, dumbbell / ...Bench Press\n## Day 2\nBench Press\nBent Over Row / used: none\n# Week 2\n## Day 1\nBench Press / used: none / progress: custom() { ...Bent Over Row }\n",
                    &[
                        "1.1 Squat, dumbbell | no sets | from Bench Press | progress custom() { ...Bent Over Row }",
                        "3:0 in week 1 \"Squat, dumbbell\" => Resolve(TargetWithOwnScript)",
                        "5:0 in week 2 \"Bench Press\" => Resolve(TargetWithScript)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_reuse_of_a_script_that_a_template_writes_takes_the_template_script() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nPull Up / 1x1 / progress: custom() { ...Overhead Press }\nOverhead Press / 1x1 / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x1 | progress custom() { ...Overhead Press }",
                        "1.1 Overhead Press | 1x1 | progress custom() {~ ~}",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:16 in week 1 \"progress: custom() { ...Overhead Press }\" => Resolve(TargetWithScript)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 1x1 / progress: custom() { ...Overhead Press }\nOverhead Press / 1x1 / progress: custom() { ...Squat }\nSquat / 1x1 / used: none / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x1 | progress custom() {~ ~}",
                        "1.1 Overhead Press | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 1x1 / progress: custom() { ...Overhead Press }\nOverhead Press / 1x1 / used: none / progress: custom() { ...Squat }\nSquat / 1x1 / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x1 | progress custom() { ...Overhead Press }",
                        "1.1 Squat | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:16 in week 1 \"progress: custom() { ...Overhead Press }\" => Resolve(TargetWithScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 1x1 / progress: custom() { ...Overhead Press }\nOverhead Press / 1x1 / used: none / progress: custom() { ...Squat }\nSquat / 1x1 / used: none / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat / 1x1 / used: none / progress: custom() {~ ~}\nOverhead Press / 1x1 / progress: custom() { ...Squat }\nPull Up / 1x1 / progress: custom() { ...Overhead Press }\n",
                    &[
                        "1.1 Overhead Press | 1x1 | progress custom() {~ ~}",
                        "1.1 Pull Up | 1x1 | progress custom() {~ ~}",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                        "5:0 \"Pull Up\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nPull Up / 1x1 / progress: custom() { ...Overhead Press }\nOverhead Press / 1x1 / progress: custom() { ...Squat }\nSquat / 1x1 / used: none / progress: custom() { ...Deadlift }\nDeadlift / 1x1 / used: none / progress: custom() {~ ~}\n",
                    &[
                        "1.1 Pull Up | 1x1 | progress custom() { ...Overhead Press }",
                        "1.1 Overhead Press | 1x1 | progress custom() {~ ~}",
                        "3:0 \"Pull Up\" => Resolve(KnownExercise)",
                        "3:16 in week 1 \"progress: custom() { ...Overhead Press }\" => Resolve(TargetWithScript)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nSquat / ...Deadlift / progress: custom() {~ ~}\nDeadlift / 1x1\nBench Press / 1x1 / progress: custom() { ...Squat }\n",
                    &[
                        "1.1 Squat | 1x1 | from Deadlift | progress custom() {~ ~}",
                        "1.1 Deadlift | 1x1",
                        "1.1 Bench Press | 1x1 | progress custom() {~ ~}",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / ...Bench Press / progress: custom() { ...Bent Over Row }\nBench Press, barbell\nBench Press, dumbbell / progress: custom() { ...Deadlift }\nBent Over Row, barbell / used: none / progress: custom(a: 1) {~ ~}\n",
                    &[
                        "1.1 Deadlift | no sets | from Bench Press, barbell | progress custom() { ...Bent Over Row }",
                        "1.1 Bench Press, barbell | no sets",
                        "1.1 Bench Press, dumbbell | no sets | progress custom() { ...Deadlift }",
                        "3:28 in week 1 \"progress: custom() { ...Bent Over Row }\" => Resolve(ReuseTarget)",
                        "5:24 in week 1 \"progress: custom() { ...Deadlift }\" => Resolve(TargetWithScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1 / progress: custom() { ...Bent Over Row }\nBench Press, dumbbell / progress: custom() { ...Deadlift }\nBent Over Row, barbell / used: none / progress: custom(a: 1) {~ ~}\n",
                    &[
                        "1.1 Deadlift | 1x1 | progress custom() { ...Bent Over Row }",
                        "1.1 Bench Press, dumbbell | no sets | progress custom() { ...Deadlift }",
                        "3:17 in week 1 \"progress: custom() { ...Bent Over Row }\" => Resolve(ReuseTarget)",
                        "4:24 in week 1 \"progress: custom() { ...Deadlift }\" => Resolve(TargetWithScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / 1x1\n## Day 2\nDeadlift / ...Bench Press / progress: custom() { ...Bent Over Row }\nBench Press, barbell\nBench Press, dumbbell / progress: custom() { ...Deadlift }\nBent Over Row, barbell / used: none / progress: custom(a: 1) {~ ~}\n",
                    &[
                        "1.1 Deadlift | 1x1 | progress custom() { ...Bent Over Row }",
                        "1.2 Deadlift | no sets | from Bench Press, barbell | progress custom() { ...Bent Over Row }",
                        "1.2 Bench Press, barbell | no sets",
                        "1.2 Bench Press, dumbbell | no sets | progress custom() { ...Deadlift }",
                        "3:0 in week 1 \"Deadlift\" => Resolve(ReuseTarget)",
                        "7:24 in week 1 \"progress: custom() { ...Deadlift }\" => Resolve(TargetWithScript)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nDeadlift / ...Bench Press / update: custom() { ...Bent Over Row }\nBench Press, barbell\nBench Press, dumbbell / update: custom() { ...Deadlift }\nBent Over Row, barbell / used: none / update: custom(a: 1) {~ ~}\n",
                    &[
                        "1.1 Deadlift | no sets | from Bench Press, barbell | update custom() { ...Bent Over Row }",
                        "1.1 Bench Press, barbell | no sets",
                        "1.1 Bench Press, dumbbell | no sets | update custom() { ...Deadlift }",
                        "3:28 in week 1 \"update: custom() { ...Bent Over Row }\" => Resolve(ReuseTarget)",
                        "5:24 in week 1 \"update: custom() { ...Deadlift }\" => Resolve(TargetWithScript)",
                        "6:46 \"custom\" => Property(NoStateVariables)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_failed_set_reuse_is_reported_where_it_fails() {
        check(
            resolved,
            &[
                (
                    "# Week 1\n## Day 1\nBench Press[3-4]\n# Week 2\n## Day 1\nDeadlift / update: custom() {~ ~}\nBench Press / ...Bent Over Row / update: custom() { ...Deadlift }\n# Week 3\n## Day 1\n",
                    &[
                        "1.1 Bench Press[3-4] | no sets | update custom() {~ ~}",
                        "2.1 Deadlift | no sets | update custom() {~ ~}",
                        "2.1 Bench Press | no sets | update custom() {~ ~}",
                        "3.1 Bench Press[3-4] | no sets | update custom() {~ ~}",
                        "7:14 in week 2 \"...Bent Over Row\" => Resolve(ReuseTarget)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBench Press, dumbbell / progress: custom() { ...Deadlift }\n## Day 2\nDeadlift / ...Overhead Press / progress: custom(a: 1) {~ ~}\n## Day 3\nBench Press, dumbbell\n",
                    &[
                        "1.1 Bench Press, dumbbell | no sets | progress custom() {~ ~}",
                        "1.2 Deadlift | no sets | progress custom(a: 1) {~ ~}",
                        "1.3 Bench Press, dumbbell | no sets | progress custom() {~ ~}",
                        "5:11 in week 1 \"...Overhead Press\" => Resolve(ReuseTarget)",
                    ],
                ),
                (
                    "# Week 1\n## Day 1\nBent Over Row / progress: none\nOverhead Press / update: custom() {~ ~}\n## Day 2\nBent Over Row, barbell / ...Overhead Press[_:1]\n## Day 3\nBent Over Row, barbell / progress: custom() { ...Bent Over Row }\n",
                    &[
                        "1.1 Bent Over Row | no sets",
                        "1.1 Overhead Press | no sets | update custom() {~ ~}",
                        "1.2 Bent Over Row, barbell | no sets | from Overhead Press | progress custom() { ...Bent Over Row } | update custom() {~ ~}",
                        "1.3 Bent Over Row, barbell | no sets | progress custom() { ...Bent Over Row } | update custom() {~ ~}",
                        "3:0 \"Bent Over Row\" => Resolve(KnownExercise)",
                        "4:0 \"Overhead Press\" => Resolve(KnownExercise)",
                        "6:0 \"Bent Over Row, barbell\" => Resolve(KnownExercise)",
                        "6:0 in week 1 \"Bent Over Row, barbell\" => Resolve(TargetWithScript)",
                        "8:0 \"Bent Over Row, barbell\" => Resolve(KnownExercise)",
                    ],
                ),
            ],
        );
    }
}
