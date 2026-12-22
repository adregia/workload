//! Writes a completed workout back into program text. After a workout, the
//! rewritten program must resolve to the same state as upstream's rewritten
//! program, while every byte untouched by the workout stays byte-for-byte
//! identical.
//!
//! Write-back operates in three layers: [`evaluate`](crate::evaluate) decides
//! what each performed exercise's progression changes, `target` computes the
//! resulting target sets for every line, and `patch` computes the minimal
//! edits to the source text needed to express those changes.
//!
//! # Rules
//!
//! ## Which sets change
//!
//! - **(observed)** An exercise comprises every line with the same label,
//!   names, and equipment across all weeks, days, and set variations. Lines
//!   with a different label or different equipment belong to a different
//!   exercise and aren't modified.
//! - **(observed)** Let `n` be the number of sets in the performed set
//!   variation. After a raise, set `i` (for `i <= n`) of every set variation
//!   of the exercise gains the same delta that performed set `i` gained over
//!   its written weight. Sets beyond `n` remain unchanged. A set with no
//!   written weight is treated as `0`, so it gains a weight.
//! - **(observed)** After `sum`, set `i` (for `i <= n`) of every set
//!   variation takes the resulting weight of performed set `i`.
//! - **(observed)** After a decrease, every set of the exercise (including
//!   sets beyond `n`) drops by the decrease amount. Weights can go below `0`.
//! - **(observed)** After `dp` increments reps, set `i` (for `i <= n`) of
//!   every set variation takes the new reps of performed set `i`, replacing
//!   its rep count or the lower bound of its rep range. At the maximum, every
//!   set resets to the minimum reps. Ranges preserve their upper bound, and
//!   trailing `+` (AMRAP) markers are kept.
//! - **(observed)** Only the effective weight changes: a section-wide weight
//!   override wins over a group's weight, and when a group has both a weight
//!   and a percentage, the weight wins. RPE, rest, timers, set labels, `auto`,
//!   trailing `+` weight prompts, and warmups are preserved. No built-in
//!   progression moves a `!` marker.
//! - **(observed)** When a line changes, lines of other exercises that reuse
//!   it keep their original sets. A reusing line whose own exercise changes
//!   receives those changes. A line reusing another line of the same exercise
//!   follows the target line.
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
//!   check, or would require conflicting text across repeated weeks of the
//!   same line, it leaves the program unchanged and reports an error. If
//!   validation fails without identifying a specific exercise, every exercise
//!   in the workout is rejected with an error and nothing is changed.
//! - Programs containing parse, structure, or resolution errors aren't
//!   written back.

mod patch;
mod target;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

use patch::LineEdit;
use target::{Variation, changed, meaning};

use crate::evaluate::{Counters, EvaluateError, EvaluateExpected, Outcome, error, evaluate};
use crate::exercise::{self, LineEnd};
use crate::model::{Entry, Program};
use crate::resolve::{ExerciseKey, LineSets};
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
/// This function is pure: identical inputs always produce the same result,
/// without mutating any argument.
pub fn write_back(tree: &Tree, resolved: &Resolved<'_>, workout: &CompletedWorkout) -> WriteBack {
    let source = tree.to_string();
    let structure = Program::from_tree(tree).structure_errors();
    if !resolved.errors.is_empty() || !structure.is_empty() || has_errors(&source, tree.mode()) {
        let error = error(String::new(), EvaluateExpected::ProgramWithoutErrors);
        return WriteBack::unchanged(source, error);
    }
    let evaluation = match evaluate(resolved, workout) {
        Ok(evaluation) => evaluation,
        Err(error) => return WriteBack::unchanged(source, error),
    };
    let mut errors = evaluation.errors;
    let mut outcomes = evaluation.outcomes;
    let text = Text::new(tree);
    let instances = instances(&text, resolved);
    let edits = loop {
        if outcomes.is_empty() {
            break Vec::new();
        }
        match plan(&text, &instances, &outcomes) {
            Ok(edits) => break edits,
            Err(Failures(failed)) => {
                for (&Slot(slot), &expected) in failed.iter().rev() {
                    let outcome = outcomes.remove(slot);
                    let path = format!("exercises[{}]", outcome.index);
                    errors.push((outcome.index, error(path, expected)));
                }
            }
        }
    };
    errors.sort_by_key(|(index, _)| *index);
    let (written, edits) = text.written(&edits);
    WriteBack {
        text: written,
        edits,
        errors: errors.into_iter().map(|(_, error)| error).collect(),
    }
}

fn has_errors(text: &str, mode: crate::ParseMode) -> bool {
    !crate::parse_with_mode(text, mode).errors.is_empty()
}

struct Text<'t> {
    tree: &'t Tree,
    starts: Vec<usize>,
    index_by_physical_line: HashMap<u32, usize>,
}

impl<'t> Text<'t> {
    fn new(tree: &'t Tree) -> Self {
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

    fn line_of(&self, entry: &Entry) -> usize {
        self.index_by_physical_line[&entry.span().start().line()]
    }

    fn text(&self, line: usize) -> &'t str {
        self.tree.lines()[line].text()
    }

    fn exercise(&self, line: usize) -> &'t ExerciseLine {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Slot(usize);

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

fn plan(
    text: &Text<'_>,
    instances: &[Instance<'_, '_>],
    outcomes: &[Outcome<'_, '_>],
) -> Result<Vec<(usize, LineEdit)>, Failures> {
    let mut plan = Plan::new(text, instances, outcomes)?;
    plan.own_lists();
    plan.counters();
    plan.reused_lists();
    plan.copied_progressions();
    plan.check()?;
    Ok(plan.edits)
}

struct Plan<'x, 't, 'a, 'p, 'o> {
    text: &'x Text<'t>,
    instances: &'x [Instance<'a, 'p>],
    outcomes: &'x [Outcome<'o, 'p>],
    slots: HashMap<&'x ExerciseKey, Slot>,
    targets: Vec<Vec<Variation>>,
    by_line: BTreeMap<usize, Vec<usize>>,
    edits: Vec<(usize, LineEdit)>,
    owners: HashMap<usize, BTreeSet<Slot>>,
    progressions: Vec<(usize, Progress)>,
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
            by_line: BTreeMap::new(),
            edits: Vec::new(),
            owners: HashMap::new(),
            progressions: Vec::new(),
        };
        let mut failures = BTreeMap::new();
        for (index, instance) in instances.iter().enumerate() {
            let old = meaning(instance.exercise.set_lists());
            let target = match plan.slot(instance) {
                Some(slot) => changed(&old, &outcomes[slot.0].change).unwrap_or_else(|expected| {
                    failures.entry(slot).or_insert(expected);
                    old
                }),
                None => old,
            };
            plan.targets.push(target);
            plan.by_line.entry(instance.line).or_default().push(index);
        }
        for of_line in plan.by_line.values() {
            let wanted = &plan.targets[of_line[0]];
            if of_line.iter().any(|&other| plan.targets[other] != *wanted) {
                let slot = plan.slot(&instances[of_line[0]]);
                failures.extend(slot.map(|slot| (slot, EvaluateExpected::OneTextPerLine)));
            }
        }
        Failures::unless_empty(failures)?;
        Ok(plan)
    }

    fn slot(&self, instance: &Instance<'_, '_>) -> Option<Slot> {
        self.slots.get(instance.exercise.identity()).copied()
    }

    fn slot_at(&self, line: usize) -> Option<Slot> {
        let at = self.by_line.get(&line).and_then(|of_line| of_line.first());
        at.and_then(|&index| self.slot(&self.instances[index]))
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
            let wanted = &self.targets[index];
            if instance.reused.is_some() || *wanted == meaning(instance.exercise.set_lists()) {
                continue;
            }
            let (written, exercise) = (self.text.text(line), self.text.exercise(line));
            let edits = patch::own_lists(written, exercise, wanted, &own_meaning);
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

    fn reused_lists(&mut self) {
        let planned = self.reparsed();
        let lines: Vec<_> = (self.by_line.iter())
            .map(|(&line, of_line)| (line, of_line[0]))
            .collect();
        for (line, index) in lines {
            let instance = &self.instances[index];
            let Some(reused) = instance.reused else {
                continue;
            };
            let wanted = &self.targets[index];
            let sets = planned.sets(line);
            let target = planned.sets(reused);
            let now = meaning(&sets.reusing(&target));
            if now == *wanted {
                continue;
            }
            let (written, exercise) = (self.text.text(line), self.text.exercise(line));
            let meaning = |candidate: &str| reused_meaning(candidate, &target);
            let edits = if sets.has_own() {
                patch::own_lists(written, exercise, wanted, &meaning)
            } else {
                patch::reused_lists(written, exercise, &now, wanted, &meaning)
            };
            let owners = self.slot(instance).into_iter().chain(self.slot_at(reused));
            self.add(line, edits, owners);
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
                .filter_map(|identity| self.slots.get(identity).copied())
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
        let sets = (self.instances.iter().zip(&self.targets)).map(|(instance, wanted)| {
            let sets = planned.sets(instance.line);
            let now = match instance.reused {
                Some(reused) => sets.reusing(&planned.sets(reused)),
                None => sets.own(),
            };
            let blamed = self.slot(instance).into_iter();
            let blamed = blamed.chain(instance.reused.and_then(|line| self.slot_at(line)));
            (instance.line, meaning(&now) == *wanted, blamed.collect())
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
