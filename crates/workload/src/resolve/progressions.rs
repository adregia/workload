//! Assigns each placed instance its progression and update script, and
//! resolves scripts that reuse another exercise's script.
//!
//! # Rules
//!
//! - **(doc)** Each exercise shares a single progression across the program.
//!   The first `progress:` value other than `none` for an exercise (ordered by
//!   week, day, and position within the day) defines its progression and
//!   applies to every instance of that exercise, including earlier ones. Both
//!   an instance's own `progress:` and one copied via set reuse count. (Our
//!   own choice for the order.)
//! - **(doc)** A subsequent `progress:` for the same exercise that differs
//!   from the first is reported as an error, and the first progression is
//!   retained. Two progressions match when they contain identical values,
//!   regardless of whitespace. The diagnostic points to the `progress:`
//!   section (or to the `...` of the reuse that copied it), quoting that
//!   section's first line as written, and names the first week in which the
//!   conflict occurs (reported once per line). (Our own choice for where and
//!   how often.)
//!   **(pending)** Where upstream reports conflicting progressions for one
//!   exercise.
//! - **(doc)** `progress: none` disables progression for that instance and for
//!   repeated copies of its line in other weeks. It never produces an error.
//!   (Our own choice for the copies.)
//!   **(pending)** Whether upstream disables progression for more than that
//!   line.
//! - An `update:` script belongs only to its own instance (or to an instance
//!   that copies it via set reuse); it doesn't propagate to other instances of
//!   the exercise. (Our own choice.)
//!   **(pending)** Whether upstream propagates an update script across the
//!   program like a progression.
//! - **(doc)** A script written as `{ ...Name }` reuses the script of the
//!   named line and merges its state variables. Lookup follows the same rules
//!   as set reuse and always runs relative to the line where the script is
//!   written: a line that copies a progression or update receives the already
//!   resolved script and performs no lookup of its own. (Our own choice.)
//!   **(pending)** How upstream looks up a reused script.
//! - For a progression, the target name is resolved once in the first week
//!   where its line is placed. A copied progression that matches the copied
//!   line's exercise progression inherits that progression (script included)
//!   across any number of copies; exercises that copy progressions from one
//!   another all share the script resolved by one of their lines. Because the
//!   script comes from the target exercise's progression, matching that same
//!   exercise across multiple days isn't an error, whereas matching distinct
//!   exercises across days (such as one line with variants and one without)
//!   is. (Our own choice.)
//! - For an update, the target name is resolved in the week of each instance
//!   of the line; the script is taken from the target instance's update, and
//!   matching targets on multiple days is an error. (Our own choice.)
//! - Failing to find a target line is an error unless an unplaced line has
//!   that name. Matching a line whose progression or update isn't a `custom`
//!   call with its own `{~`…`~}` script block is also an error. Resolution
//!   follows only one level, so reusing a script that itself reuses another is
//!   an error. The diagnostic points to the `...` inside the braces (quoting
//!   the text from `...` to `}` with trailing whitespace trimmed) and names
//!   the first week in which resolution fails, reported once per written
//!   section. The call is then kept as written. (Our own choice.)
//! - The merged call preserves the target call's state variables in order,
//!   replacing each one (both value and prompt) with the first variable of the
//!   same name from the referencing line. Any remaining variables from the
//!   referencing line whose names don't appear in the target follow in order.
//!   Variable names are matched exactly, and the merged call uses the target's
//!   script block. (Our own choice.)
//!   **(pending)** The variable order and case sensitivity upstream uses when
//!   merging.

use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::ptr;

use super::properties::{Properties, Written};
use super::repeats::Grid;
use super::reuse::{Lookup, Reused, Targets, reuses};
use super::{ResolveExpected, error_at, first_line, section_error};
use crate::diagnostic::Diagnostic;
use crate::model::Section;
use crate::scan::{is_whitespace_or_continuation, utf16_len};
use crate::{CustomCall, CustomScript, Progress, Reuse};

pub(super) fn progressions<'p>(
    grid: &Grid<'p>,
    targets: &Targets<'_>,
    written: &[Properties<'p>],
    errors: &mut Vec<Diagnostic>,
) -> Vec<Option<Cow<'p, Progress>>> {
    let mut firsts: Vec<Written<'p, &'p Progress>> = Vec::new();
    let mut by_identity = HashMap::new();
    let mut value_ids = ValueIds::new(grid.lines.len());
    let mut reported = vec![false; grid.lines.len()];
    for (index, instance) in grid.instances.iter().enumerate() {
        let Some(progress) = written[index].progress else {
            continue;
        };
        if *progress.value == Progress::None {
            continue;
        }
        let identity = grid.lines[instance.line_index].identity;
        match by_identity.entry(identity) {
            Entry::Vacant(vacant) => {
                vacant.insert(firsts.len());
                firsts.push(progress);
            }
            Entry::Occupied(first) => {
                let first = firsts[*first.get()];
                if value_ids.of(&first) == value_ids.of(&progress) || reported[instance.line_index]
                {
                    continue;
                }
                reported[instance.line_index] = true;
                let at = match reuses(grid.lines[instance.line_index].entry).next() {
                    Some((reuse, _)) if progress.line_index != instance.line_index => reuse,
                    _ => progress.section,
                };
                let expected = ResolveExpected::OneProgressionPerExercise;
                errors.push(section_error(at, expected, Some(instance.week_index)));
            }
        }
    }
    let mut first_instances = vec![0; grid.lines.len()];
    for (index, instance) in grid.instances.iter().enumerate().rev() {
        first_instances[instance.line_index] = index;
    }
    let ids: Vec<_> = firsts.iter().map(|first| value_ids.of(first)).collect();
    let origins = origins(firsts.len(), |at| {
        let next = by_identity[&grid.lines[firsts[at].line_index].identity];
        (ids[next] == ids[at]).then_some(next)
    });
    let mut reported = vec![false; grid.lines.len()];
    let mut resolved = Vec::with_capacity(firsts.len());
    for (at, progress) in firsts.iter().enumerate() {
        if origins[at] != at {
            resolved.push(None);
            continue;
        }
        let call = match progress.value {
            Progress::Custom(call) => script_reuse(call),
            _ => None,
        };
        let Some((call, reuse)) = call else {
            resolved.push(Some(Cow::Borrowed(progress.value)));
            continue;
        };
        let from_index = first_instances[progress.line_index];
        let found = targets.one_exercise(grid, from_index, reuse);
        let found = found_block(found, |instance_index| {
            let progress = by_identity
                .get(&grid.identity(instance_index))
                .map(|&at| firsts[at].value);
            progress.and_then(|progress| match progress {
                Progress::Custom(call) => Some(call),
                _ => None,
            })
        });
        let week_index = grid.instances[from_index].week_index;
        let merged = found.and_then(|found| Lookup::Found(merge(call, found)));
        let merged = with_script(call, progress, merged, week_index, &mut reported, errors);
        resolved.push(Some(match merged {
            Cow::Owned(call) => Cow::Owned(Progress::Custom(call)),
            Cow::Borrowed(_) => Cow::Borrowed(progress.value),
        }));
    }
    let instances = grid.instances.iter().zip(written);
    instances
        .map(|(instance, written)| {
            if written.progress.is_some_and(|p| *p.value == Progress::None) {
                return None;
            }
            let identity = grid.lines[instance.line_index].identity;
            let &at = by_identity.get(&identity)?;
            resolved[origins[at]].clone()
        })
        .collect()
}

struct ValueIds<'p> {
    by_value: HashMap<&'p Progress, usize>,
    by_line: Vec<Option<usize>>,
}

impl<'p> ValueIds<'p> {
    fn new(line_count: usize) -> Self {
        Self {
            by_value: HashMap::new(),
            by_line: vec![None; line_count],
        }
    }

    fn of(&mut self, progress: &Written<'p, &'p Progress>) -> usize {
        *self.by_line[progress.line_index].get_or_insert_with(|| {
            let next = self.by_value.len();
            *self.by_value.entry(progress.value).or_insert(next)
        })
    }
}

fn origins(count: usize, copied_from: impl Fn(usize) -> Option<usize>) -> Vec<usize> {
    let mut origins: Vec<_> = (0..count).collect();
    let mut seen = vec![false; count];
    for start in 0..count {
        let mut chain = Vec::new();
        let mut at = start;
        while !seen[at] {
            seen[at] = true;
            chain.push(at);
            at = copied_from(at).unwrap_or(at);
        }
        let origin = origins[at];
        for copy in chain {
            origins[copy] = origin;
        }
    }
    origins
}

pub(super) fn updates<'p>(
    grid: &Grid<'p>,
    targets: &Targets<'_>,
    reused: &[Reused],
    written: &[Properties<'p>],
    errors: &mut Vec<Diagnostic>,
) -> Vec<Option<Cow<'p, CustomCall>>> {
    let mut merges = HashMap::new();
    let mut reported = vec![false; grid.lines.len()];
    let mut own = Vec::with_capacity(grid.instances.len());
    for (index, instance) in grid.instances.iter().enumerate() {
        let update = written[index].update;
        let Some(update) = update.filter(|u| u.line_index == instance.line_index) else {
            own.push(None);
            continue;
        };
        let Some((call, reuse)) = script_reuse(update.value) else {
            own.push(Some(Cow::Borrowed(update.value)));
            continue;
        };
        let found = targets.on_one_day(grid, index, reuse);
        let found = found_block(found, |instance_index| {
            written[instance_index].update.map(|w| w.value)
        });
        let merged = found.and_then(|found| {
            let merge_of = merges.entry((instance.line_index, ptr::from_ref(found)));
            Lookup::Found(merge_of.or_insert_with(|| merge(call, found)).clone())
        });
        let week_index = instance.week_index;
        let merged = with_script(call, &update, merged, week_index, &mut reported, errors);
        own.push(Some(merged));
    }
    let copied = |reused: &Reused| reused.instance_index.and_then(|at| own[at].clone());
    let instances = own.iter().zip(reused);
    instances
        .map(|(own, reused)| own.clone().or_else(|| copied(reused)))
        .collect()
}

fn script_reuse(call: &CustomCall) -> Option<(&CustomCall, &Reuse)> {
    match call.script() {
        Some(CustomScript::Reuse(reuse)) => Some((call, reuse)),
        _ => None,
    }
}

fn found_block<'a>(
    found: Lookup<usize>,
    call_of: impl FnOnce(usize) -> Option<&'a CustomCall>,
) -> Lookup<&'a CustomCall> {
    found.and_then(|instance_index| {
        let has_block = |call: &&CustomCall| matches!(call.script(), Some(CustomScript::Block(_)));
        let call = call_of(instance_index).filter(has_block);
        call.map_or(
            Lookup::Failed(ResolveExpected::TargetWithScript),
            Lookup::Found,
        )
    })
}

fn with_script<'p, T>(
    call: &'p CustomCall,
    written: &Written<'p, T>,
    merged: Lookup<CustomCall>,
    week_index: usize,
    reported: &mut [bool],
    errors: &mut Vec<Diagnostic>,
) -> Cow<'p, CustomCall> {
    match merged {
        Lookup::Found(merged) => return Cow::Owned(merged),
        Lookup::Failed(expected) if !reported[written.line_index] => {
            reported[written.line_index] = true;
            errors.push(script_error(written.section, expected, week_index));
        }
        _ => {}
    }
    Cow::Borrowed(call)
}

fn merge(own: &CustomCall, found: &CustomCall) -> CustomCall {
    if own.variables().is_empty() {
        return found.clone();
    }
    let mut own_by_name = HashMap::new();
    for variable in own.variables() {
        own_by_name.entry(variable.name()).or_insert(variable);
    }
    let found_names: HashSet<_> = found.variables().iter().map(|v| v.name()).collect();
    let replaced =
        (found.variables().iter()).map(|v| own_by_name.get(v.name()).copied().unwrap_or(v));
    let rest = (own.variables().iter()).filter(|v| !found_names.contains(v.name()));
    found.with_variables(replaced.chain(rest).cloned().collect())
}

fn script_error(section: &Section, expected: ResolveExpected, week_index: usize) -> Diagnostic {
    let text = section.text();
    let open = text.find('{').map_or(0, |brace| brace + 1);
    let reuse = text[open..].trim_start_matches(is_whitespace_or_continuation);
    let before = &text[..text.len() - reuse.len()];
    let found = reuse.find('}').map_or(reuse, |close| &reuse[..close]);
    let start = section.span().start();
    let found = first_line(found);
    error_at(start, utf16_len(before), found, expected, Some(week_index))
}

#[cfg(test)]
mod tests {
    use crate::ResolveExpected::{
        OneProgressionPerExercise, ReuseTarget, TargetOnOneDay, TargetWithScript,
    };
    use crate::resolve::tests::{error_in_week, errors_except_unknown_names, progress, updates};

    #[test]
    fn a_different_progression_on_another_day_is_an_error_and_the_first_is_used() {
        let source = "# Base\n## Heavy\nKeg Load / progress: lp(5lb)\n## Light\nKeg Load / progress: lp(10lb)\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(
                5,
                11,
                1,
                "progress: lp(10lb)",
                OneProgressionPerExercise
            )]
        );
        assert_eq!(progress(source), [vec![vec!["lp(5lb)"], vec!["lp(5lb)"]]]);
    }

    #[test]
    fn a_conflict_is_reported_once_for_each_line_for_the_first_week_across_weeks_and_repeats() {
        let source = "# Base\n## Heavy\nKeg Load / progress: lp(5lb)\n## Light\n\
                      # Build\n## Heavy\n## Light\nKeg Load [1-3] / progress: dp(5lb, 8, 12)\n\
                      # Peak\n## Heavy\nKeg Load / progress: sum(10, 5kg)\n## Light\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_in_week(
                    8,
                    17,
                    1,
                    "progress: dp(5lb, 8, 12)",
                    OneProgressionPerExercise
                ),
                error_in_week(
                    11,
                    11,
                    3,
                    "progress: sum(10, 5kg)",
                    OneProgressionPerExercise
                ),
            ]
        );
        assert_eq!(
            progress(source),
            [
                vec![vec!["lp(5lb)"], vec!["lp(5lb)"]],
                vec![vec![], vec!["lp(5lb)"]],
                vec![vec!["lp(5lb)"], vec!["lp(5lb)"]],
            ]
        );
    }

    #[test]
    fn progressions_with_the_same_values_are_the_same_whatever_the_spacing() {
        let source = "# Base\n## Heavy\nKeg Load / progress: lp(5lb, 3)\n## Light\nKeg Load / progress: lp( 5lb ,3 )\n# Build\n## Heavy\nKeg Load / progress:lp(5lb,3)\n";
        assert_eq!(errors_except_unknown_names(source), []);
        let lp = "lp(5lb, 3)";
        assert_eq!(progress(source), [vec![vec![lp], vec![lp]], vec![vec![lp]]]);
    }

    #[test]
    fn a_copied_progression_that_conflicts_is_an_error_at_the_reuse() {
        let source = "# Base\n## Heavy\nKeg Load / progress: lp(5lb)\nLog Press / progress: dp(5lb, 8, 12)\n## Light\nLog Press / ...Keg Load\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(
                6,
                12,
                1,
                "...Keg Load",
                OneProgressionPerExercise
            )]
        );
        let dp = "dp(5lb, 8, 12)";
        assert_eq!(progress(source), [vec![vec!["lp(5lb)", dp], vec![dp]]]);
    }

    #[test]
    fn progress_none_turns_off_one_line_and_its_repeats_while_the_others_keep_it() {
        let one_week = "# Base\n## Heavy\nKeg Load [1-3] / progress: lp(5lb)\n# Build\n## Heavy\nKeg Load / progress: none\n# Peak\n## Heavy\n";
        assert_eq!(errors_except_unknown_names(one_week), []);
        assert_eq!(
            progress(one_week),
            [vec![vec!["lp(5lb)"]], vec![vec![""]], vec![vec!["lp(5lb)"]]]
        );
        let repeated = "# Base\n## Heavy\nKeg Load / progress: lp(5lb)\n## Light\nKeg Load [1-2] / progress: none\n# Build\n## Heavy\nKeg Load\n## Light\n";
        assert_eq!(errors_except_unknown_names(repeated), []);
        assert_eq!(
            progress(repeated),
            [
                vec![vec!["lp(5lb)"], vec![""]],
                vec![vec!["lp(5lb)"], vec![""]]
            ]
        );
    }

    #[test]
    fn a_progression_written_only_in_a_later_week_applies_to_earlier_weeks_too() {
        let source =
            "# Base\n## Heavy\nKeg Load\n# Build\n## Heavy\nKeg Load / progress: lp(5lb)\n";
        assert_eq!(
            progress(source),
            [vec![vec!["lp(5lb)"]], vec![vec!["lp(5lb)"]]]
        );
    }

    #[test]
    fn a_template_passes_on_its_progression_and_conflicts_like_any_line() {
        let source = "# Base\n## Heavy\nKeg Load / used: none / progress: lp(5lb)\n## Light\nKeg Load\n## Spare\nKeg Load / progress: lp(10lb)\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(
                7,
                11,
                1,
                "progress: lp(10lb)",
                OneProgressionPerExercise
            )]
        );
        assert_eq!(
            progress(source),
            [vec![vec![], vec!["lp(5lb)"], vec!["lp(5lb)"]]]
        );
    }

    #[test]
    fn an_update_belongs_to_its_line_and_does_not_spread_to_the_exercise() {
        let source = "# Base\n## Heavy\nKeg Load [1-2] / update: custom() {~ a ~}\n## Light\nKeg Load\n# Build\n## Heavy\n## Light\n";
        let update = "custom() {~ a ~}";
        assert_eq!(
            updates(source),
            [vec![vec![update], vec![""]], vec![vec![update], vec![]]]
        );
    }

    #[test]
    fn a_reused_progression_script_merges_the_state_variables_of_both_calls() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / progress: custom(step: 5lb, laps+: 3) {~ laps += 1 ~}\n\
                      ## Light\n\
                      Log Press / progress: custom(laps: 8, extra: 1) { ...Keg Load }\n\
                      # Build\n## Light\nLog Press\n";
        assert_eq!(errors_except_unknown_names(source), []);
        let merged = "custom(step: 5lb, laps: 8, extra: 1) {~ laps += 1 ~}";
        assert_eq!(
            progress(source),
            [
                vec![
                    vec!["custom(step: 5lb, laps+: 3) {~ laps += 1 ~}"],
                    vec![merged]
                ],
                vec![vec![merged]],
            ]
        );
    }

    #[test]
    fn a_reused_update_script_is_looked_up_and_merged_in_the_week_of_each_instance() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / update: custom(n: 1, m: 2) {~ n += m ~}\n\
                      Log Press [1-2] / update: custom(n: 5) { ...Keg Load }\n\
                      # Build\n## Heavy\n\
                      Keg Load / update: custom(m: 3) {~ m += 1 ~}\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(
            updates(source),
            [
                vec![vec![
                    "custom(n: 1, m: 2) {~ n += m ~}",
                    "custom(n: 5, m: 2) {~ n += m ~}"
                ]],
                vec![vec![
                    "custom(m: 3, n: 5) {~ m += 1 ~}",
                    "custom(m: 3) {~ m += 1 ~}"
                ]],
            ]
        );
    }

    #[test]
    fn a_reused_script_must_be_found_and_be_a_script_block_of_its_own() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / progress: lp(5lb)\n\
                      Log Press / progress: custom(a: 1) { ...Keg Load }\n\
                      Yoke Walk / progress: custom() { ...Sled Drag }\n\
                      Sled Push / progress: custom() { ...Log Press }\n\
                      Tyre Flip / progress: custom(b: 1)\n\
                      Farmer Hold / progress: custom() { ...Tyre Flip }\n\
                      Atlas Stone / progress: custom() { ...Bike Sprint }\n\
                      Bike Sprint / 3x5\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_in_week(4, 37, 1, "...Keg Load", TargetWithScript),
                error_in_week(5, 33, 1, "...Sled Drag", ReuseTarget),
                error_in_week(6, 33, 1, "...Log Press", TargetWithScript),
                error_in_week(8, 35, 1, "...Tyre Flip", TargetWithScript),
                error_in_week(9, 35, 1, "...Bike Sprint", TargetWithScript),
            ]
        );
        assert_eq!(
            progress(source),
            [vec![vec![
                "lp(5lb)",
                "custom(a: 1) { ...Keg Load }",
                "custom() { ...Sled Drag }",
                "custom() { ...Log Press }",
                "custom(b: 1)",
                "custom() { ...Tyre Flip }",
                "custom() { ...Bike Sprint }",
                "",
            ]]]
        );
    }

    #[test]
    fn a_progression_script_may_be_found_on_several_days_but_an_update_script_may_not() {
        let source = "Sled Drag / 3x5\n# Base\n## Heavy\n\
                      Keg Load / progress: custom(a: 1) {~ a ~} / update: custom(u: 1) {~ u ~}\n\
                      Log Press [1-2] / progress: custom() { ...Keg Load } / update: custom() { ...Keg Load }\n\
                      Yoke Walk / progress: custom(c: 1) { ...Sled Drag }\n\
                      ## Light\n\
                      Keg Load / update: custom(u: 2) {~ u ~}\n\
                      # Build\n## Heavy\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(5, 74, 1, "...Keg Load", TargetOnOneDay)]
        );
        let found = "custom(a: 1) {~ a ~}";
        assert_eq!(
            progress(source),
            [
                vec![
                    vec![found, found, "custom(c: 1) { ...Sled Drag }"],
                    vec![found]
                ],
                vec![vec![found]],
            ]
        );
        let kept = "custom() { ...Keg Load }";
        assert_eq!(
            updates(source),
            [
                vec![
                    vec!["custom(u: 1) {~ u ~}", kept, ""],
                    vec!["custom(u: 2) {~ u ~}"]
                ],
                vec![vec![kept]],
            ]
        );
    }

    #[test]
    fn a_copied_script_is_looked_up_for_the_line_that_has_it_written() {
        for (line, reuse) in [
            ("Keg Load", "...Keg Load[1:1]"),
            ("Keg Load [1-2]", "...Keg Load"),
        ] {
            let source = format!(
                "# Base\n## Heavy\n\
                 Log Press / progress: custom(a: 1) {{~ a ~}}\n\
                 {line} / progress: custom(b: 2) {{ ...Log Press }}\n\
                 # Build\n## Heavy\n\
                 Sled Drag / {reuse}\n"
            );
            assert_eq!(errors_except_unknown_names(&source), [], "{source}");
            let build = &progress(&source)[1][0];
            assert!(
                build.iter().all(|p| p == "custom(a: 1, b: 2) {~ a ~}"),
                "{source}"
            );
        }
        let later = "# Base\n## Heavy\nSled Drag / ...Keg Load[2:1]\n\
                     # Build\n## Heavy\n\
                     Log Press / progress: custom(a: 1) {~ a ~} / update: custom() {~ u ~}\n\
                     Keg Load / progress: custom() { ...Log Press } / update: custom() { ...Log Press }\n";
        assert_eq!(errors_except_unknown_names(later), []);
        assert_eq!(progress(later)[0], [vec!["custom(a: 1) {~ a ~}"]]);
        assert_eq!(updates(later)[0], [vec!["custom() {~ u ~}"]]);
    }

    #[test]
    fn a_copied_update_has_the_script_that_the_line_found_has() {
        let source = "# Base\n## Heavy\n\
                      Log Press / update: custom() {~ one ~}\n\
                      Keg Load / update: custom(n: 1) { ...Log Press }\n\
                      # Build\n## Heavy\n\
                      Log Press / update: custom() {~ two ~}\n\
                      Sled Drag / ...Keg Load[1:1]\n";
        assert_eq!(errors_except_unknown_names(source), []);
        let (one, two) = ("custom() {~ one ~}", "custom() {~ two ~}");
        let merged = "custom(n: 1) {~ one ~}";
        assert_eq!(
            updates(source),
            [vec![vec![one, merged]], vec![vec![two, merged]]]
        );
    }

    #[test]
    fn a_copied_progression_the_same_as_its_exercises_has_the_same_script() {
        let source = "# Base\n## Heavy\n\
                      Log Press / progress: custom() {~ one ~}\n\
                      Keg Load / progress: custom() { ...Log Press }\n\
                      # Build\n## Heavy\n\
                      Log Press | Yoke Walk / progress: custom() {~ two ~}\n\
                      Keg Load / progress: custom() { ...Log Press }\n\
                      Sled Drag / ...Keg Load\n";
        assert_eq!(errors_except_unknown_names(source), []);
        let (one, two) = ("custom() {~ one ~}", "custom() {~ two ~}");
        assert_eq!(
            progress(source),
            [vec![vec![one, one]], vec![vec![two, one, one]]]
        );
    }

    #[test]
    fn a_chain_of_copied_progressions_has_one_script() {
        let chain = "# Base\n## Heavy\n\
                     Log Press / progress: custom() {~ one ~}\n\
                     Keg Load / progress: custom() { ...Log Press }\n\
                     # Build\n## Heavy\n\
                     Log Press | Yoke Walk / progress: custom() {~ two ~}\n\
                     Keg Load / progress: custom() { ...Log Press }\n\
                     Sled Drag / ...Keg Load\n\
                     # Peak\n## Heavy\n\
                     Sled Drag / progress: custom() { ...Log Press }\n\
                     Tyre Flip / ...Sled Drag\n";
        assert_eq!(errors_except_unknown_names(chain), []);
        let (one, two) = ("custom() {~ one ~}", "custom() {~ two ~}");
        assert_eq!(
            progress(chain),
            [
                vec![vec![one, one]],
                vec![vec![two, one, one]],
                vec![vec![one, one]]
            ]
        );
        let through_a_later_week = "# Base\n## Heavy\n\
                                    Keg Load / ...Atlas Stone[3:1]\n\
                                    # Build\n## Heavy\n\
                                    Keg Load / progress: custom() { ...Log Press }\n\
                                    Sled Drag / ...Keg Load\n\
                                    # Peak\n## Heavy\n\
                                    Log Press / progress: custom() {~ one ~}\n\
                                    Atlas Stone / progress: custom() { ...Log Press }\n";
        assert_eq!(errors_except_unknown_names(through_a_later_week), []);
        assert_eq!(
            progress(through_a_later_week),
            [vec![vec![one]], vec![vec![one, one]], vec![vec![one, one]]]
        );
    }

    #[test]
    fn exercises_that_copy_their_progression_from_each_other_have_one_script() {
        let source = "# Base\n## Heavy\n\
                      Tyre Flip / ...Keg Load[2:1]\n\
                      Keg Load / ...Sled Drag[3:1]\n\
                      Sled Drag / ...Keg Load[2:1]\n\
                      # Build\n## Heavy\n\
                      Log Press | Yoke Walk / progress: custom() {~ two ~}\n\
                      Keg Load / progress: custom() { ...Log Press }\n\
                      # Peak\n## Heavy\n\
                      Log Press / progress: custom() {~ three ~}\n\
                      Sled Drag / progress: custom() { ...Log Press }\n";
        assert_eq!(errors_except_unknown_names(source), []);
        let (two, three) = ("custom() {~ two ~}", "custom() {~ three ~}");
        assert_eq!(
            progress(source),
            [
                vec![vec![three, three, three]],
                vec![vec![two, three]],
                vec![vec![three, three]]
            ]
        );
    }

    #[test]
    fn a_copied_progression_its_exercise_does_not_use_keeps_the_script_its_line_names() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / progress: lp(5lb)\n\
                      # Build\n## Heavy\n\
                      Log Press / progress: custom() {~ a ~}\n\
                      Keg Load / progress: custom() { ...Log Press }\n\
                      # Peak\n## Heavy\n\
                      Sled Drag / ...Keg Load[2:1]\n";
        let written = "progress: custom() { ...Log Press }";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(7, 11, 2, written, OneProgressionPerExercise)]
        );
        let script = "custom() {~ a ~}";
        assert_eq!(
            progress(source),
            [
                vec![vec!["lp(5lb)"]],
                vec![vec![script, "lp(5lb)"]],
                vec![vec![script]]
            ]
        );
    }

    #[test]
    fn a_script_that_reuses_its_own_copy_is_the_same_error_in_either_order() {
        for key in ["progress", "update"] {
            let keg = format!("Keg Load / {key}: custom() {{ ...Sled Drag }}\n");
            let sled = "Sled Drag / ...Keg Load\n";
            let column = "Keg Load / : custom() { ".len() + key.len();
            for (line, source) in [
                (3, format!("# Base\n## Heavy\n{keg}{sled}")),
                (4, format!("# Base\n## Heavy\n{sled}{keg}")),
            ] {
                assert_eq!(
                    errors_except_unknown_names(&source),
                    [error_in_week(
                        line,
                        column,
                        1,
                        "...Sled Drag",
                        TargetWithScript
                    )],
                    "{source}"
                );
            }
        }
    }

    #[test]
    fn a_copied_script_that_fails_is_one_error_in_the_first_week_its_own_line_fails() {
        let source = "# Base\n## Heavy\n\
                      Sled Drag / ...Keg Load[3:1]\n\
                      Log Press / update: custom() {~ u ~}\n\
                      Keg Load [1-3] / update: custom() { ...Log Press }\n\
                      # Build\n## Heavy\n# Peak\n## Heavy\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(5, 36, 2, "...Log Press", ReuseTarget)]
        );
        let kept = "custom() { ...Log Press }";
        let own = "custom() {~ u ~}";
        assert_eq!(
            updates(source),
            [
                vec![vec![kept, own, own]],
                vec![vec![kept]],
                vec![vec![kept]]
            ]
        );
    }

    #[test]
    fn a_line_on_one_of_the_several_days_does_not_count_for_its_own_reused_script() {
        let own = "Log Press | Yoke Walk / progress: custom() { ...Log Press }";
        let script = "Log Press / progress: custom() {~ a ~}";
        let other = "Log Press | Sled Drag / progress: custom() {~ b ~}";
        let source = |days: &[&str]| {
            let days: String = days.iter().map(|day| format!("## Day\n{day}\n")).collect();
            format!("# Base\n{days}")
        };
        let both = format!("{own}\n{other}");
        for (days, line) in [
            (vec![own, script, script], None),
            (vec![script, own, script], None),
            (vec![script, script, own], None),
            (vec![other, own, script], Some(5)),
            (vec![script, own, other], Some(5)),
            (vec![own, script, script, other], Some(3)),
            (vec![other, script, script, own], Some(9)),
            (vec![script, &both, script], Some(5)),
        ] {
            let source = source(&days);
            let errors =
                line.map(|line| error_in_week(line, 45, 1, "...Log Press", TargetOnOneDay));
            assert_eq!(
                errors_except_unknown_names(&source),
                errors.into_iter().collect::<Vec<_>>(),
                "{source}"
            );
        }
    }

    #[test]
    fn a_progression_script_found_on_several_days_must_be_of_one_exercise() {
        let source = |heavy: &str, light: &str| {
            format!(
                "# Base\n## Heavy\n{heavy}\n## Light\n{light}\n## Spare\n\
                 Keg Load / progress: custom() {{ ...Log Press }}\n"
            )
        };
        let script = "Log Press / progress: custom() {~ own ~}";
        for variants in [
            "Log Press | Yoke Walk / progress: lp(5lb)",
            "Log Press | Yoke Walk / progress: custom() {~ other ~}",
        ] {
            for source in [source(variants, script), source(script, variants)] {
                assert_eq!(
                    errors_except_unknown_names(&source),
                    [error_in_week(7, 32, 1, "...Log Press", TargetOnOneDay)],
                    "{source}"
                );
                assert_eq!(progress(&source)[0][2], ["custom() { ...Log Press }"]);
            }
        }
        let both = "Log Press | Yoke Walk / progress: custom() {~ both ~}";
        let source = source(both, "log press | yoke walk");
        assert_eq!(errors_except_unknown_names(&source), []);
        assert_eq!(progress(&source)[0][2], ["custom() {~ both ~}"]);
    }
}
