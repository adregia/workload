//! Writes a completed workout back into program text. After a workout, the
//! rewritten program must resolve to the same state as upstream's rewritten
//! program, while every byte untouched by the workout stays byte-for-byte
//! identical.
//!
//! Write-back operates in three layers: [`evaluate`](crate::evaluate) decides
//! what each performed exercise's progression changes, `target` computes the
//! resulting target sets for every line, and `patch` computes the minimal
//! edits to the source text needed to express those changes. When a repeated
//! line needs another text in another week, `unfold` first writes it out in
//! each week.
//!
//! # Rules
//!
//! ## Which sets change
//!
//! - **(observed)** An exercise comprises every line with the same label,
//!   names, and equipment across all weeks, days, and set variations. Lines
//!   with a different label or different equipment belong to a different
//!   exercise and aren't modified.
//! - **(observed)** A weight entered for a performed set `i` with no written
//!   weight becomes the weight of set `i` on every line and set variation of
//!   the exercise, replacing any weight or percentage and keeping its `+`
//!   prompt. The changes below then apply to it.
//! - **(observed)** Let `n` be the number of sets in the performed set
//!   variation. After a raise, set `i` (for `i <= n`) of every set variation
//!   of the exercise gains the same delta that performed set `i` gained over
//!   its written weight. Sets beyond `n` remain unchanged. A set with no
//!   written weight is treated as `0`, so it gains a weight.
//! - **(observed)** After `sum`, set `i` (for `i <= n`) of every set
//!   variation takes the resulting weight of performed set `i`.
//! - **(observed)** After a decrease, every set of the exercise (including
//!   sets beyond `n`) drops by the decrease amount. Weights can go below `0`.
//! - **(observed)** With the athlete's settings, each set takes a raise or a
//!   decrease in the unit of its own weight. A set with no weight becomes the
//!   gain, or the negated decrease, in the change's unit. A set written as a percentage becomes
//!   a weight in the athlete's unit, even when the change is `0`, except that a
//!   percentage decrease subtracts its percentage points and leaves a
//!   percentage.
//! - **(observed)** After `dp` increments reps, set `i` (for `i <= n`) of
//!   every set variation takes the new reps of performed set `i`; when `dp`
//!   raises the weight, every set takes the minimum reps. If the line that
//!   writes the `dp` has a rep range (see [`evaluate`](crate::evaluate)), the
//!   reps replace the lower bound, and a set that isn't a range becomes one
//!   that ends at its old reps. Otherwise, they
//!   replace the upper bound of a range, or the reps of a set that isn't one.
//!   The lower bound can come to exceed the upper. Trailing `+` (AMRAP)
//!   markers are kept.
//! - **(observed)** Only the effective weight changes: a section-wide weight
//!   override wins over a group's weight, and when a group has both a weight
//!   and a percentage, the weight wins. RPE, rest, timers, set labels, `auto`,
//!   trailing `+` weight prompts, and warmups are preserved. No built-in
//!   progression moves a `!` marker.
//! - **(observed)** When a line changes, lines of other exercises that reuse
//!   it keep their original sets. A reusing line whose own exercise changes
//!   receives those changes. A line reusing another line of the same exercise
//!   follows the target line.
//! - **(observed)** A line repeated across weeks that comes to need another
//!   text in another week, because the lines it reuses differ, becomes one
//!   line in each week. See `unfold`. It stays repeated when its sets don't
//!   change, or when one text suits every week.
//! - **(observed)** Set reuse copies a progression, after which each exercise
//!   tracks its own counters independently. Once a reusing exercise's counters
//!   diverge from what its reuse would copy, that line gains its own
//!   `progress:` section. A workout with no progression outcomes leaves the
//!   program text untouched.
//! - **(observed)** A template (`used: none`) doesn't change when another
//!   exercise reuses it and progresses; only the reusing line changes. A
//!   template belonging to the performed exercise also stays unchanged, since
//!   no day displays it. (Our own choice.) **(pending)** Whether upstream
//!   modifies a template of the performed exercise (its harness doesn't
//!   present such an exercise on the day).
//!
//! ## How edits are formatted
//!
//! Upstream reprints every exercise line from its internal model, so its
//! textual layout differs from Workload's even when the two resolve
//! identically; Workload instead applies minimal in-place edits. The rules
//! below are our own choice.
//!
//! - Weights, `count x reps` items, and `lp` counters are replaced in place
//!   whenever the existing token can represent the new value. Numbers are
//!   formatted in their shortest form in the existing unit, without adding a
//!   `+` prompt that wasn't already present.
//! - When sets within a group diverge, the group is reprinted as one group
//!   per contiguous run of identical sets, preserving all modifiers. An empty
//!   set variation is emitted as `0x1` so it preserves its position.
//! - A section-wide weight override is updated in place when every set on the
//!   line shares the same new weight. Otherwise, every section-wide weight
//!   and percentage override on the line is removed (along with its section if
//!   nothing else remains in it), and each set group gets its own weight. A
//!   removed section drops its leading `/` along with any preceding spaces and
//!   line continuation, while keeping trailing spaces intact; a `\` at the end
//!   of the header is part of its name or equipment (see the `exercise`
//!   module) and is preserved. Any set list containing an inline section-wide
//!   weight is reprinted in full.
//! - A reusing line without its own set lists receives a section-wide weight
//!   override right after its last reuse section whenever that alone yields
//!   the exact target sets (sharing both weight and `+` prompt state);
//!   otherwise, full set lists are inserted there.
//! - `lp` preserves all existing arguments as written. Omitted counters are
//!   appended, filling in default values for any earlier omitted arguments.
//! - When an exercise needs its own `progress:` section, it's appended at the
//!   end of the line whose reuse supplies the copied progression (the first
//!   such reusing line, which may not be the exercise's first reuse).
//! - Edits are applied in source order, with insertions placed before
//!   replacements at the same byte offset.
//! - Write-back validates its output: the rewritten text must parse without
//!   errors into the same lines, every line must resolve to its target sets,
//!   every written `progress:` section must match its target progression, and
//!   every edited line must preserve its header. If an exercise fails this
//!   check, or needs a repeated line written out where `unfold` can't, it
//!   leaves the program unchanged and reports an error. If
//!   validation fails without identifying a specific exercise, every exercise
//!   in the workout is rejected with an error and nothing is changed.
//! - Programs containing parse, structure, or resolution errors aren't
//!   written back.

pub(crate) mod patch;
pub(crate) mod target;
#[cfg(test)]
mod tests;
mod unfold;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

use patch::LineEdit;
use target::{changed, meaning};

use crate::evaluate::{Counters, EvaluateError, EvaluateExpected, Outcome, error, evaluate};
use crate::exercise::{self, LineEnd};
use crate::model::{Entry, Program, Span};
use crate::print::sets::Variation;
use crate::resolve::{ExerciseKey, LineSets, resolve};
use crate::settings::AthleteSettings;
use crate::workout::CompletedWorkout;
use crate::{ExerciseLine, Progress, PropertyValue, Resolved, ResolvedExercise, SectionKind, Tree};

/// The rewritten program text after a completed workout, along with the edits
/// applied to produce it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteBack {
    text: String,
    edits: Vec<Edit>,
    /// Errors for workout addresses missing from the resolved program and for
    /// exercises skipped during write-back, in workout order. Skipped
    /// exercises leave the program unchanged.
    pub errors: Vec<EvaluateError>,
}

impl WriteBack {
    fn unchanged(text: String, error: EvaluateError) -> Self {
        Self {
            text,
            edits: Vec::new(),
            errors: vec![error],
        }
    }

    /// The rewritten program text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The edits applied, in source order. Outside these ranges, the rewritten
    /// text matches the original text byte-for-byte.
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }
}

/// A single edit mapping a byte range in the original text to its replacement
/// byte range in the rewritten text. Either range may be empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    before: Range<usize>,
    after: Range<usize>,
}

impl Edit {
    /// The replaced byte range in the original text.
    pub fn before(&self) -> Range<usize> {
        self.before.clone()
    }

    /// The replacement byte range in the rewritten text.
    pub fn after(&self) -> Range<usize> {
        self.after.clone()
    }
}

/// Writes a completed workout back into the program text in `tree`, given its
/// resolved form `resolved`. See the module documentation for the rules.
///
/// `settings` supplies athlete-specific parameters that aren't encoded in the
/// program text. Without them, a change that requires them is reported as an error and leaves its exercise
/// unchanged: a percentage, a weight in another unit, or an increase in `kg`
/// that isn't a whole number of halves.
///
/// This function is pure: identical inputs always produce the same result,
/// without mutating any argument.
pub fn write_back(
    tree: &Tree,
    resolved: &Resolved<'_>,
    workout: &CompletedWorkout,
    settings: Option<&AthleteSettings>,
) -> WriteBack {
    let source = tree.to_string();
    let program = Program::from_tree(tree);
    if !is_without_errors(&source, tree.mode(), &program, resolved) {
        let error = error(String::new(), EvaluateExpected::ProgramWithoutErrors);
        return WriteBack::unchanged(source, error);
    }
    let evaluation = match evaluate(resolved, workout, settings) {
        Ok(evaluation) => evaluation,
        Err(error) => return WriteBack::unchanged(source, error),
    };
    let mut errors = evaluation.errors;
    let mut outcomes = evaluation.outcomes;
    let (written, edits) = loop {
        if outcomes.is_empty() {
            break (source, Vec::new());
        }
        match rewrite(tree, &program, resolved, &outcomes) {
            Ok(written) => break written,
            Err(Failures(failed)) => {
                // Last slot first, so that removing one outcome doesn't move
                // the others that failed.
                for (&Slot(slot), &expected) in failed.iter().rev() {
                    let outcome = outcomes.remove(slot);
                    let path = format!("exercises[{}]", outcome.index);
                    errors.push((outcome.index, error(path, expected)));
                }
            }
        }
    };
    errors.sort_by_key(|(index, _)| *index);
    WriteBack {
        text: written,
        edits,
        errors: errors.into_iter().map(|(_, error)| error).collect(),
    }
}

/// Writes the outcomes into the text, writing out the repeated lines that need
/// another text in another week first.
fn rewrite(
    tree: &Tree,
    program: &Program,
    resolved: &Resolved<'_>,
    outcomes: &[Outcome<'_, '_>],
) -> Result<(String, Vec<Edit>), Failures> {
    let text = Text::new(tree);
    let folded = match plan(&text, &instances(&text, resolved), outcomes)? {
        Planning::Done(edits) => return Ok(text.written(&edits)),
        Planning::Unfold(folded) => folded,
    };
    let lines = folded.keys().copied().collect();
    let Some((unfolded_text, first)) = unfold::unfold(&text, program, resolved, lines) else {
        let slots = folded.into_values().flatten();
        let failures = slots.map(|slot| (slot, EvaluateExpected::OneTextPerLine));
        return Err(Failures::unless_empty(failures.collect())
            .expect_err("an outcome changes every line that needs writing out"));
    };
    let unfolded_tree = crate::parse_with_mode(&unfolded_text, tree.mode()).tree;
    let unfolded_program = Program::from_tree(&unfolded_tree);
    let unfolded = resolve(&unfolded_program, resolved.exercise_list());
    let (written, second) = rewrite(&unfolded_tree, &unfolded_program, &unfolded, outcomes)?;
    Ok((written, composed(&first, &second)))
}

/// The edits that do what `first` and then `second` do. Edits that touch or
/// overlap in the text between the two become one.
fn composed(first: &[Edit], second: &[Edit]) -> Vec<Edit> {
    let between = first.iter().map(|edit| &edit.after);
    let between = between.chain(second.iter().map(|edit| &edit.before));
    let mut between: Vec<_> = between.cloned().collect();
    between.sort_by_key(|range| (range.start, range.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(between.len());
    for range in between {
        match merged.last_mut().filter(|last| range.start <= last.end) {
            Some(last) => last.end = last.end.max(range.end),
            None => merged.push(range),
        }
    }
    let to_before = |edit: &Edit| (edit.after.end, edit.before.end);
    let to_after = |edit: &Edit| (edit.before.end, edit.after.end);
    let edits = merged.into_iter().map(|range| Edit {
        before: carried(&range, first, to_before),
        after: carried(&range, second, to_after),
    });
    edits.collect()
}

/// Where a range of the text on one side of `edits` is on the other side.
/// `ends` gives where an edit ends on both sides. The range holds every edit
/// that touches it.
fn carried(
    range: &Range<usize>,
    edits: &[Edit],
    ends: impl Fn(&Edit) -> (usize, usize),
) -> Range<usize> {
    let shifted = |at: usize, is_past: &dyn Fn(usize) -> bool| {
        let past = edits.iter().map(&ends).rfind(|(end, _)| is_past(*end));
        past.map_or(at, |(from, to)| to + (at - from))
    };
    // A place moves with the last edit that ends before it. An edit that ends
    // exactly where the range starts is an insertion there, which the range
    // holds, so the start stays in front of it (`<`). An edit that ends
    // exactly where the range ends is inside the range, so the end moves with
    // it (`<=`).
    let start = shifted(range.start, &|end| end < range.start);
    start..shifted(range.end, &|end| end <= range.end)
}

pub(crate) fn is_without_errors(
    source: &str,
    mode: crate::ParseMode,
    program: &Program,
    resolved: &Resolved<'_>,
) -> bool {
    resolved.errors.is_empty()
        && program.structure_errors().is_empty()
        && crate::parse_with_mode(source, mode).errors.is_empty()
}

/// The tree's lines by their place in the source text. A line of the tree can
/// span several physical lines (a continued line, or one with a script
/// block), and spans count physical lines.
pub(crate) struct Text<'t> {
    pub(crate) tree: &'t Tree,
    /// The byte offset at which each line of the tree starts.
    starts: Vec<usize>,
    /// The line of the tree that starts on each physical line number.
    pub(crate) index_by_physical_line: HashMap<u32, usize>,
}

impl<'t> Text<'t> {
    pub(crate) fn new(tree: &'t Tree) -> Self {
        let mut starts = Vec::with_capacity(tree.lines().len());
        let mut index_by_physical_line = HashMap::new();
        let (mut at, mut number) = (0, 1_u32);
        for (index, line) in tree.lines().iter().enumerate() {
            starts.push(at);
            index_by_physical_line.insert(number, index);
            let ending = line.ending().as_str();
            at += line.text().len() + ending.len();
            let breaks = line.text().matches('\n').count() + ending.matches('\n').count();
            number = number.saturating_add(u32::try_from(breaks).unwrap_or(u32::MAX));
        }
        Self {
            tree,
            starts,
            index_by_physical_line,
        }
    }

    pub(crate) fn line_of(&self, entry: &Entry) -> usize {
        self.line_at(entry.span())
    }

    pub(crate) fn line_at(&self, span: Span) -> usize {
        self.index_by_physical_line[&span.start().line()]
    }

    pub(crate) fn text(&self, line: usize) -> &'t str {
        self.tree.lines()[line].text()
    }

    pub(crate) fn exercise(&self, line: usize) -> &'t ExerciseLine {
        let line = &self.tree.lines()[line];
        line.exercise().expect("an entry is an exercise line")
    }

    fn written(&self, edits: &[(usize, LineEdit)]) -> (String, Vec<Edit>) {
        let source = self.tree.to_string();
        let edits = edits.iter().map(|(line, edit)| {
            let start = self.starts[*line];
            let range = start + edit.range.start..start + edit.range.end;
            (range, edit.text.as_str())
        });
        let (written, made) = patch::splice(&source, edits.collect());
        let made = made.into_iter();
        let made = made.map(|(before, after)| Edit { before, after });
        (written, made.collect())
    }
}

struct Instance<'a, 'p> {
    exercise: &'a ResolvedExercise<'p>,
    line: usize,
    reused: Option<usize>,
}

fn instances<'a, 'p>(text: &Text<'_>, resolved: &'a Resolved<'p>) -> Vec<Instance<'a, 'p>> {
    let days = resolved.weeks().iter().flat_map(|week| week.days());
    let exercises = days.flat_map(|day| day.exercises());
    let instances = exercises.map(|exercise| Instance {
        exercise,
        line: text.line_of(exercise.entry()),
        reused: exercise.reused().map(|entry| text.line_of(entry)),
    });
    instances.collect()
}

/// The index of an outcome among those still being written. `write_back` drops
/// the outcomes that fail, so a slot holds only until the next attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Slot(usize);

/// The outcomes that can't be written, each with the reason. Never empty:
/// `write_back` drops these outcomes and tries again with the rest, so an
/// empty value would have it try the same outcomes forever.
struct Failures(BTreeMap<Slot, EvaluateExpected>);

impl Failures {
    fn unless_empty(failures: BTreeMap<Slot, EvaluateExpected>) -> Result<(), Self> {
        if failures.is_empty() {
            Ok(())
        } else {
            Err(Self(failures))
        }
    }
}

enum Planning {
    Done(Vec<(usize, LineEdit)>),
    /// The repeated lines that need another text in another week, each with
    /// the outcomes that need it.
    Unfold(BTreeMap<usize, BTreeSet<Slot>>),
}

fn plan<'p>(
    text: &Text<'_>,
    instances: &[Instance<'_, 'p>],
    outcomes: &[Outcome<'_, 'p>],
) -> Result<Planning, Failures> {
    let mut plan = Plan::new(text, instances, outcomes)?;
    plan.own_lists();
    plan.counters();
    // Reads the lines as the edits above leave them, so it comes after them.
    plan.reused_lists();
    if !plan.folded.is_empty() {
        return Ok(Planning::Unfold(plan.folded));
    }
    plan.copied_progressions();
    plan.check()?;
    Ok(Planning::Done(plan.edits))
}

/// The edits that write the outcomes into the text, as they're worked out. A
/// line here is the index of a line of the tree, and an instance is an index
/// into `instances`.
struct Plan<'x, 't, 'a, 'p, 'o> {
    text: &'x Text<'t>,
    instances: &'x [Instance<'a, 'p>],
    outcomes: &'x [Outcome<'o, 'p>],
    /// The outcome of each exercise that has one.
    slots: HashMap<&'x ExerciseKey, Slot>,
    /// What each instance must come to mean, in the order of `instances`.
    targets: Vec<Target>,
    /// The repeated lines that need another text in another week, each with
    /// the outcomes that need it.
    folded: BTreeMap<usize, BTreeSet<Slot>>,
    /// The instances of each line, one for each week the line is in.
    by_line: BTreeMap<usize, Vec<usize>>,
    /// The edits planned so far, each with its line.
    edits: Vec<(usize, LineEdit)>,
    /// The outcomes that each edited line is edited for.
    owners: HashMap<usize, BTreeSet<Slot>>,
    /// The progression that each line with an edited `progress:` must come
    /// to have.
    progressions: Vec<(usize, Progress)>,
}

/// The sets that an instance must have, and whether its exercise's progression
/// changes them.
struct Target {
    sets: Vec<Variation>,
    is_changed: bool,
}

impl<'x, 't, 'a, 'p, 'o> Plan<'x, 't, 'a, 'p, 'o> {
    fn new(
        text: &'x Text<'t>,
        instances: &'x [Instance<'a, 'p>],
        outcomes: &'x [Outcome<'o, 'p>],
    ) -> Result<Self, Failures> {
        let slots = (outcomes.iter().enumerate())
            .map(|(slot, outcome)| (outcome.exercise.identity(), Slot(slot)))
            .collect();
        let mut plan = Self {
            text,
            instances,
            outcomes,
            slots,
            targets: Vec::with_capacity(instances.len()),
            folded: BTreeMap::new(),
            by_line: BTreeMap::new(),
            edits: Vec::new(),
            owners: HashMap::new(),
            progressions: Vec::new(),
        };
        let mut failures = BTreeMap::new();
        for (index, instance) in instances.iter().enumerate() {
            let old = meaning(instance.exercise.set_lists());
            let sets = match plan.slot(instance) {
                Some(slot) => changed(&old, &outcomes[slot.0].change).unwrap_or_else(|expected| {
                    failures.entry(slot).or_insert(expected);
                    old.clone()
                }),
                None => old.clone(),
            };
            let is_changed = sets != old;
            plan.targets.push(Target { sets, is_changed });
            plan.by_line.entry(instance.line).or_default().push(index);
        }
        Failures::unless_empty(failures)?;
        Ok(plan)
    }

    fn slot(&self, instance: &Instance<'_, '_>) -> Option<Slot> {
        self.slots.get(instance.exercise.identity()).copied()
    }

    /// The outcomes that change the sets of an instance or of the line it
    /// reuses.
    fn changing(&self, index: usize) -> impl Iterator<Item = Slot> {
        let reused = self.instances[index].reused;
        let reused = reused.and_then(|line| self.by_line.get(&line)?.first().copied());
        let involved = [Some(index), reused].into_iter().flatten();
        let changed = involved.filter(|&instance_index| self.targets[instance_index].is_changed);
        changed.filter_map(|instance_index| self.slot(&self.instances[instance_index]))
    }

    fn add(&mut self, line: usize, edits: Vec<LineEdit>, owners: impl Iterator<Item = Slot>) {
        if edits.is_empty() {
            return;
        }
        self.owners.entry(line).or_default().extend(owners);
        self.edits
            .extend(edits.into_iter().map(|edit| (line, edit)));
    }

    fn own_lists(&mut self) {
        let lines: Vec<_> = (self.by_line.iter())
            .map(|(&line, of_line)| (line, of_line[0]))
            .collect();
        for (line, index) in lines {
            let instance = &self.instances[index];
            let Target { sets, is_changed } = &self.targets[index];
            if instance.reused.is_some() || !is_changed {
                continue;
            }
            let (written, exercise) = (self.text.text(line), self.text.exercise(line));
            let edits = patch::own_lists(written, exercise, sets, &own_meaning);
            let slot = self.slot(instance);
            self.add(line, edits, slot.into_iter());
        }
    }

    fn counters(&mut self) {
        for (slot, outcome) in self.outcomes.iter().enumerate() {
            let (Some(Progress::Linear(_)), Some(Counters { current, failed })) =
                (outcome.exercise.progress(), outcome.change.counters)
            else {
                continue;
            };
            let identity = outcome.exercise.identity();
            let own = self.instances.iter();
            let own = own.filter(|instance| instance.exercise.identity() == identity);
            let lines: BTreeSet<usize> = own.map(|instance| instance.line).collect();
            for line in lines {
                if let Some(Progress::Linear(written)) = progress_of(self.text.exercise(line)) {
                    let new = written.with_counters(current, failed);
                    let edits = patch::counters(written, &new);
                    self.progressions.push((line, Progress::Linear(new)));
                    self.add(line, edits, [Slot(slot)].into_iter());
                }
            }
        }
    }

    /// Plans the edits to each line that reuses another line's sets. This reads
    /// the reused lines as the edits planned so far leave them, so it runs
    /// after `own_lists`. A line is patched for the first week in which it no
    /// longer means what it must. If the patched text doesn't suit every week
    /// the line is in, the line needs writing out instead.
    fn reused_lists(&mut self) {
        let planned = self.reparsed();
        for (line, of_line) in self.by_line.clone() {
            let sets = planned.sets(line);
            // For each week the line is in: the sets it reuses there, and the
            // sets it must come to mean.
            let weeks = of_line.iter().filter_map(|&index| {
                let reused_sets = planned.sets(self.instances[index].reused?);
                Some((reused_sets, &self.targets[index].sets))
            });
            let weeks: Vec<_> = weeks.collect();
            let mut as_planned = weeks.iter().map(|(reused_sets, wanted)| {
                let now = meaning(&sets.reusing(reused_sets));
                (now, reused_sets, *wanted)
            });
            let stale = as_planned.find(|(now, _, wanted)| now != *wanted);
            let Some((now, reused_sets, wanted)) = stale else {
                continue;
            };
            let (written, exercise) = (self.text.text(line), self.text.exercise(line));
            let reparsed = |candidate: &str| reused_meaning(candidate, reused_sets);
            let edits = if sets.has_own() {
                patch::own_lists(written, exercise, wanted, &reparsed)
            } else {
                patch::reused_lists(written, exercise, &now, wanted, &reparsed)
            };
            let owners: BTreeSet<_> = (of_line.iter())
                .flat_map(|&index| self.changing(index))
                .collect();
            let patched = patch::apply(written, &edits);
            let suits_every_week = weeks.iter().all(|(reused_in_week, wanted_in_week)| {
                reused_meaning(&patched, reused_in_week).as_ref() == Some(*wanted_in_week)
            });
            if weeks.len() > 1 && !suits_every_week {
                self.folded.insert(line, owners);
            } else {
                self.add(line, edits, owners.into_iter());
            }
        }
    }

    fn copied_progressions(&mut self) {
        let instances = self.instances;
        let mut seen = HashSet::new();
        for instance in instances {
            let identity = instance.exercise.identity();
            let copied = instance.exercise.copied_progress();
            let Some(copied) = copied.filter(|_| seen.insert(identity)) else {
                continue;
            };
            let still_copied = if self.slots.contains_key(&copied.from) {
                self.wanted_progression(&copied.from)
            } else {
                self.progression(identity)
            };
            let wanted = self.wanted_progression(identity);
            let Some(wanted) = wanted.filter(|wanted| Some(wanted) != still_copied.as_ref()) else {
                continue;
            };
            let line = self.text.line_of(copied.by);
            let at = patch::line_end(self.text.text(line));
            let section = LineEdit {
                range: at..at,
                text: format!(" / progress: {wanted}"),
            };
            self.progressions.push((line, wanted));
            let owners = [identity, &copied.from].into_iter();
            let owners: Vec<_> = owners
                .filter_map(|key| self.slots.get(key).copied())
                .collect();
            self.add(line, vec![section], owners.into_iter());
        }
    }

    fn progression(&self, identity: &ExerciseKey) -> Option<Progress> {
        let own = self.instances.iter();
        let mut own = own.filter(|instance| instance.exercise.identity() == identity);
        own.find_map(|instance| instance.exercise.progress())
            .cloned()
    }

    fn wanted_progression(&self, identity: &ExerciseKey) -> Option<Progress> {
        let progress = self.progression(identity);
        let slot = self.slots.get(identity);
        let counters = slot.and_then(|slot| self.outcomes[slot.0].change.counters);
        match (progress, counters) {
            (Some(Progress::Linear(linear)), Some(Counters { current, failed })) => {
                Some(Progress::Linear(linear.with_counters(current, failed)))
            }
            (progress, _) => progress,
        }
    }

    fn reparsed(&self) -> Planned {
        let (written, _) = self.text.written(&self.edits);
        let parse = crate::parse_with_mode(&written, self.text.tree.mode());
        Planned {
            tree: parse.tree,
            parses: parse.errors.is_empty(),
        }
    }

    fn check(&self) -> Result<(), Failures> {
        let planned = self.reparsed();
        let sets = (self.instances.iter().enumerate()).map(|(index, instance)| {
            let sets = planned.sets(instance.line);
            let now = match instance.reused {
                Some(reused) => sets.reusing(&planned.sets(reused)),
                None => sets.own(),
            };
            let holds = meaning(&now) == self.targets[index].sets;
            (instance.line, holds, self.changing(index).collect())
        });
        let progressions = self.progressions.iter().map(|(line, wanted)| {
            let now = planned.line(*line).and_then(progress_of);
            (*line, now == Some(wanted), Vec::new())
        });
        let headers = self.edits.iter().map(|(line, _)| {
            let now = planned.line(*line).and_then(ExerciseLine::header);
            (*line, now == self.text.exercise(*line).header(), Vec::new())
        });
        let mut failing = BTreeSet::new();
        let mut blames_every_outcome = !planned.parses;
        for (line, holds, mut blamed) in sets.chain(progressions).chain(headers) {
            if !holds {
                blamed.extend(self.owners.get(&line).into_iter().flatten());
                blames_every_outcome |= blamed.is_empty();
                failing.extend(blamed);
            }
        }
        if blames_every_outcome {
            failing.extend(self.slots.values());
        }
        let failing = failing.into_iter();
        let failing = failing.map(|slot| (slot, EvaluateExpected::WritableChange));
        Failures::unless_empty(failing.collect())
    }
}

struct Planned {
    tree: Tree,
    parses: bool,
}

impl Planned {
    fn line(&self, line: usize) -> Option<&ExerciseLine> {
        self.tree.lines().get(line).and_then(crate::Line::exercise)
    }

    fn sets(&self, line: usize) -> LineSets {
        let sections = self.line(line).into_iter().flat_map(ExerciseLine::sections);
        LineSets::of(sections.map(crate::Section::kind))
    }
}

fn own_meaning(candidate: &str) -> Option<Vec<Variation>> {
    parsed(candidate).map(|line| meaning(&sets_of(&line).own()))
}

fn reused_meaning(candidate: &str, target: &LineSets) -> Option<Vec<Variation>> {
    parsed(candidate).map(|line| meaning(&sets_of(&line).reusing(target)))
}

fn parsed(candidate: &str) -> Option<ExerciseLine> {
    let (line, errors) = exercise::parse(candidate, LineEnd::Break);
    errors.is_empty().then_some(line)
}

fn sets_of(line: &ExerciseLine) -> LineSets {
    LineSets::of(line.sections().iter().map(crate::Section::kind))
}

fn progress_of(line: &ExerciseLine) -> Option<&Progress> {
    let mut sections = line.sections().iter().rev();
    sections.find_map(|section| match section.kind() {
        SectionKind::Property(property) => match property.value() {
            PropertyValue::Progress(progress) => Some(progress),
            _ => None,
        },
        _ => None,
    })
}
