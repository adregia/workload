//! Places each exercise line onto the days of the resolved program: in the
//! week where it's written and in every week of its repeat range, ordered by
//! its optional order number.
//!
//! # Rules
//!
//! - **(observed)** An exercise line is identified by its label and exercise
//!   name. Exercise names are compared case-insensitively (matching the
//!   exercise list), and lines with distinct labels count as distinct
//!   exercises. Placing the same exercise twice on one day is an error.
//! - Labels are compared verbatim, and equipment isn't part of a line's
//!   identity. A line with multiple variants is identified by all of its
//!   variant names in order. (Our own choice.)
//!   **(pending)** Whether upstream compares labels case-insensitively,
//!   whether equipment distinguishes two lines, and how variants determine a
//!   line's identity.
//! - When two lines for the same exercise appear on one day, the second is
//!   reported as an error at the first non-whitespace character of its header,
//!   quoting the trimmed header and naming the week where it's written. That
//!   duplicate line isn't placed anywhere, so its reuse produces no errors,
//!   though its exercise names are still validated against the exercise list.
//!   (Our own choice.)
//! - Only weeks with a week heading and days with a day heading appear in the
//!   resolved program. Weeks are numbered sequentially from 1, as are the days
//!   within each week, counting only headed weeks and days. Lines in unheaded
//!   weeks or days already carry structural errors and aren't placed; lines
//!   whose headers have syntax errors are likewise skipped. (Our own choice.)
//! - **(observed)** A line is placed in the week where it's written as well as
//!   in every week of its repeat range (both earlier and later). Weeks in the
//!   range that don't exist in the program are omitted.
//! - In each target week, the repeated line lands on the day with the same
//!   ordinal number as its source day; weeks with fewer days receive no copy.
//!   (Our own choice.)
//!   **(pending)** How upstream handles a target week with fewer days.
//! - A repeat range whose start week exceeds its end week adds no weeks, and
//!   week 0 doesn't exist. (Our own choice.)
//!   **(pending)** How upstream handles reversed ranges and week 0.
//! - **(observed)** A line written directly on a day completely overrides any
//!   copy of the same exercise repeated onto that day from another week.
//!   Nothing from the repeated line is retained, even if the written line has
//!   no sections.
//! - When two lines from other weeks repeat the same exercise onto the same
//!   day, the earlier-written line wins the slot. The later-written line
//!   produces a duplicate-exercise error once per line, naming the first week
//!   in which the collision occurs. (Our own choice.)
//!   **(pending)** How upstream resolves colliding repeats.
//! - **(doc)** An order number positions a line within its day.
//! - Unnumbered lines preserve source order, so a line repeated from an
//!   earlier week precedes lines written in the current week, and one repeated
//!   from a later week follows them. An order number `n` places a line at
//!   1-based position `n` within the day, or at the end if the day is shorter.
//!   Ties preserve source order, and order 0 is treated as order 1. (Our own
//!   choice.)
//!   **(pending)** Open question 13: how upstream orders lines with and
//!   without order numbers.
//!
//!   Day ordering is constructed as follows: start with the unnumbered lines
//!   in source order, then process numbered lines sorted by `(order, source
//!   order)`, inserting each at position `n`, immediately after the previously
//!   inserted numbered line if that position is later, or at the end if the
//!   day is shorter.
//! - A template line (`used: none`) is placed like any other line and
//!   participates in the duplicate-exercise and repeat-override rules. Within
//!   its day, it follows all non-template lines in source order and occupies
//!   no numbered slot, so order numbers count only non-template lines. (Our
//!   own choice.)
//!   **(pending)** Whether upstream counts template lines when ordering a day.

use std::collections::{HashMap, HashSet};
use std::iter;
use std::ops::Range;

use super::{ResolveExpected, error_at, fold, is_template, utf16_len, widen};
use crate::diagnostic::Diagnostic;
use crate::model::{Entry, Heading, Program};
use crate::{Header, Position};

pub(super) struct Grid<'p> {
    pub(super) lines: Vec<PlacedLine<'p>>,
    pub(super) instances: Vec<Instance>,
    pub(super) weeks: Vec<GridWeek<'p>>,
}

impl Grid<'_> {
    pub(super) fn identity(&self, instance_index: usize) -> usize {
        self.lines[self.instances[instance_index].line_index].identity
    }
}

pub(super) struct PlacedLine<'p> {
    pub(super) entry: &'p Entry,
    pub(super) header: &'p Header,
    pub(super) week_index: usize,
    day_index: usize,
    pub(super) identity: usize,
    pub(super) is_template: bool,
}

pub(super) struct Instance {
    pub(super) line_index: usize,
    pub(super) week_index: usize,
    pub(super) day_index: usize,
}

pub(super) struct GridWeek<'p> {
    pub(super) heading: &'p Heading,
    pub(super) days: Vec<GridDay<'p>>,
}

pub(super) struct GridDay<'p> {
    pub(super) heading: &'p Heading,
    pub(super) instances: Range<usize>,
}

pub(super) fn place<'p>(program: &'p Program, errors: &mut Vec<Diagnostic>) -> Grid<'p> {
    let mut identities = HashMap::new();
    let mut written = HashSet::new();
    let mut lines = Vec::new();
    let mut headings = Vec::new();
    for week in program.weeks() {
        let Some(heading) = week.heading() else {
            continue;
        };
        let mut days = Vec::new();
        for day in week.days() {
            let Some(day_heading) = day.heading() else {
                continue;
            };
            for entry in day.entries() {
                let Some(header) = entry.header() else {
                    continue;
                };
                let next = identities.len();
                let identity = *identities.entry(identity_of(header)).or_insert(next);
                let (week_index, day_index) = (headings.len(), days.len());
                if written.insert((week_index, day_index, identity)) {
                    lines.push(PlacedLine {
                        entry,
                        header,
                        week_index,
                        day_index,
                        identity,
                        is_template: is_template(entry),
                    });
                } else {
                    errors.push(same_exercise(entry, week_index));
                }
            }
            days.push(day_heading);
        }
        headings.push((heading, days));
    }
    let mut schedule: Vec<Vec<Vec<usize>>> = (headings.iter())
        .map(|(_, days)| vec![Vec::new(); days.len()])
        .collect();
    let mut repeated = HashSet::new();
    for (index, line) in lines.iter().enumerate() {
        let mut reported = false;
        for week_index in weeks_of(line, schedule.len()) {
            let Some(day) = schedule[week_index].get_mut(line.day_index) else {
                continue;
            };
            let key = (week_index, line.day_index, line.identity);
            if week_index != line.week_index {
                if written.contains(&key) {
                    continue;
                }
                if !repeated.insert(key) {
                    if !reported {
                        errors.push(same_exercise(line.entry, week_index));
                        reported = true;
                    }
                    continue;
                }
            }
            day.push(index);
        }
    }
    let mut instances = Vec::new();
    let mut weeks = Vec::with_capacity(headings.len());
    for (week_index, ((heading, day_headings), days)) in
        headings.into_iter().zip(schedule).enumerate()
    {
        let mut grid_days = Vec::with_capacity(days.len());
        for (day_index, (day_heading, day)) in day_headings.into_iter().zip(days).enumerate() {
            let start = instances.len();
            instances.extend(order(day, &lines).into_iter().map(|line_index| Instance {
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
        instances,
        weeks,
    }
}

pub(super) fn identity_of(header: &Header) -> (Option<&str>, Vec<String>) {
    let names = header.variants().iter().map(|variant| fold(variant.name()));
    (header.label(), names.collect())
}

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

fn order(day: Vec<usize>, lines: &[PlacedLine<'_>]) -> Vec<usize> {
    let mut numbered = Vec::new();
    let mut unnumbered = Vec::new();
    let mut templates = Vec::new();
    for index in day {
        let line = &lines[index];
        if line.is_template {
            templates.push(index);
            continue;
        }
        match line.header.position().and_then(Position::order) {
            Some(order) => numbered.push((order.max(1), index)),
            None => unnumbered.push(index),
        }
    }
    numbered.sort_unstable();
    let mut unnumbered = unnumbered.into_iter();
    let mut placed = Vec::with_capacity(numbered.len() + unnumbered.len() + templates.len());
    for (order, index) in numbered {
        let next = placed.len();
        let at = widen(order - 1).clamp(next, next + unnumbered.len());
        placed.extend(unnumbered.by_ref().take(at - next));
        placed.push(index);
    }
    placed.extend(unnumbered);
    placed.extend(templates);
    placed
}

fn same_exercise(entry: &Entry, week_index: usize) -> Diagnostic {
    let text = entry.header_text();
    let indent = &text[..text.len() - text.trim_start().len()];
    let start = entry.header_span().start();
    let expected = ResolveExpected::ExerciseOncePerDay;
    error_at(
        start,
        utf16_len(indent),
        text.trim(),
        expected,
        Some(week_index),
    )
}

#[cfg(test)]
mod tests {
    use crate::ResolveExpected::ExerciseOncePerDay;
    use crate::model::Program;
    use crate::resolve::tests::{error_in_week, errors_except_unknown_names, placed, set_lists};
    use crate::{ExerciseList, parse, resolve};

    #[test]
    fn the_same_label_and_name_twice_on_a_day_is_an_error_whatever_the_case_of_the_name() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5\nkeg LOAD / 2x2\n## Light\nKeg Load / 1x1\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(4, 0, 1, "keg LOAD", ExerciseOncePerDay)]
        );
        assert_eq!(placed(source), [vec![vec!["Keg Load"], vec!["Keg Load"]]]);
    }

    #[test]
    fn lines_with_different_labels_are_different_exercises() {
        let source = "# Base\n## Heavy\nheavy: Keg Load\nlight: Keg Load\nKeg Load\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(
            placed(source),
            [vec![vec!["heavy: Keg Load", "light: Keg Load", "Keg Load"]]]
        );
    }

    #[test]
    fn labels_compare_exactly_and_equipment_is_not_part_of_the_identity() {
        let source = "# Base\n## Heavy\nheavy: Keg Load\nHeavy: Keg Load\nKeg Load, sandbag\nKeg Load, keg\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(6, 0, 1, "Keg Load, keg", ExerciseOncePerDay)]
        );
        assert_eq!(
            placed(source),
            [vec![vec![
                "heavy: Keg Load",
                "Heavy: Keg Load",
                "Keg Load, sandbag"
            ]]]
        );
    }

    #[test]
    fn a_line_with_variants_is_identified_by_all_its_names_in_order() {
        let source = "# Base\n## Heavy\nKeg Load | Log Press\nLog Press | Keg Load\nKeg Load\n!keg load | LOG PRESS\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(
                6,
                0,
                1,
                "!keg load | LOG PRESS",
                ExerciseOncePerDay
            )]
        );
        assert_eq!(
            placed(source),
            [vec![vec![
                "Keg Load | Log Press",
                "Log Press | Keg Load",
                "Keg Load"
            ]]]
        );
    }

    #[test]
    fn the_second_line_is_reported_at_its_header_and_placed_nowhere() {
        let source = "# Base\n## Heavy\ntop: Keg Load [1-2] / 3x5\n\t top: Keg Load [2, 1-2] / ...Sled Drag / ...Sled Drag\n# Build\n## Heavy\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(
                4,
                2,
                1,
                "top: Keg Load [2, 1-2]",
                ExerciseOncePerDay
            )]
        );
        assert_eq!(
            placed(source),
            [
                vec![vec!["top: Keg Load [1-2]"]],
                vec![vec!["top: Keg Load [1-2]"]]
            ]
        );
    }

    #[test]
    fn only_weeks_and_days_with_a_heading_are_resolved_and_counted() {
        let source = "Sled Drag [1-2]\n## Heavy\nYoke Walk [1-2]\n# Base\nLog Press [1-2]\n## Light\nKeg Load [1-2]\n# Build\n## Light\n";
        let program = Program::from_tree(&parse(source).tree);
        let resolved = resolve(&program, &ExerciseList::default());
        let names: Vec<_> = (resolved.weeks().iter())
            .map(|week| {
                let days = week.days().iter().map(|day| day.heading().name());
                (week.heading().name(), days.collect::<Vec<_>>())
            })
            .collect();
        assert_eq!(names, [("Base", vec!["Light"]), ("Build", vec!["Light"])]);
        assert_eq!(
            placed(source),
            [vec![vec!["Keg Load [1-2]"]], vec![vec!["Keg Load [1-2]"]]]
        );
    }

    #[test]
    fn a_line_whose_header_has_a_syntax_error_is_not_placed() {
        let source = "# Base\n## Heavy\nKeg Load | / 3x5\nLog Press [1-] / 2x2\nYoke Walk\n";
        assert_eq!(parse(source).errors.len(), 2);
        assert_eq!(placed(source), [vec![vec!["Yoke Walk"]]]);
    }

    #[test]
    fn a_line_is_placed_in_its_week_and_its_range_on_either_side_cut_to_the_weeks_that_exist() {
        let source = "# Base\n## Heavy\nLog Press [1-2]\n# Build\n## Heavy\n# Peak\n## Heavy\nKeg Load [2-9]\n# Taper\n## Heavy\n";
        assert_eq!(
            placed(source),
            [
                vec![vec!["Log Press [1-2]"]],
                vec![vec!["Log Press [1-2]", "Keg Load [2-9]"]],
                vec![vec!["Keg Load [2-9]"]],
                vec![vec!["Keg Load [2-9]"]],
            ]
        );
    }

    #[test]
    fn a_line_repeats_on_the_day_with_the_same_number_and_a_week_without_it_gets_no_copy() {
        let source = "# Base\n## Heavy\n## Light\nKeg Load [1-3]\n# Build\n## Heavy\n# Peak\n## Heavy\n## Light\n## Spare\n";
        assert_eq!(
            placed(source),
            [
                vec![vec![], vec!["Keg Load [1-3]"]],
                vec![vec![]],
                vec![vec![], vec!["Keg Load [1-3]"], vec![]],
            ]
        );
    }

    #[test]
    fn a_range_whose_first_week_is_after_its_last_adds_no_weeks_and_week_0_does_not_exist() {
        let source = "# Base\n## Heavy\n# Build\n## Heavy\nKeg Load [3-1]\nLog Press [0-1]\nYoke Walk [0-0]\n# Peak\n## Heavy\n";
        assert_eq!(
            placed(source),
            [
                vec![vec!["Log Press [0-1]"]],
                vec![vec!["Keg Load [3-1]", "Log Press [0-1]", "Yoke Walk [0-0]"]],
                vec![vec![]],
            ]
        );
    }

    #[test]
    fn a_range_is_cut_to_the_weeks_that_exist_before_it_is_walked() {
        let source = "# Base\n## Heavy\nKeg Load [1-4294967295]\n# Build\n## Heavy\nLog Press [4294967295-4294967295]\n";
        assert_eq!(
            placed(source),
            [
                vec![vec!["Keg Load [1-4294967295]"]],
                vec![vec![
                    "Keg Load [1-4294967295]",
                    "Log Press [4294967295-4294967295]"
                ]],
            ]
        );
    }

    #[test]
    fn a_written_line_replaces_the_repeated_copy_completely() {
        let source = "# Base\n## Heavy\nKeg Load [1-3] / 3x5 / 60s\n# Build\n## Heavy\nkeg load, sandbag\n# Peak\n## Heavy\n";
        assert_eq!(
            placed(source),
            [
                vec![vec!["Keg Load [1-3]"]],
                vec![vec!["keg load, sandbag"]],
                vec![vec!["Keg Load [1-3]"]],
            ]
        );
        assert_eq!(
            set_lists(source),
            [vec![vec!["3x5 60s"]], vec![vec![""]], vec![vec!["3x5 60s"]]]
        );
        assert_eq!(errors_except_unknown_names(source), []);
    }

    #[test]
    fn of_two_lines_repeated_onto_one_day_the_first_written_keeps_it_and_the_later_is_an_error_once()
     {
        let source = "# Base\n## Heavy\nKeg Load [1-4] / 3x5\n# Build\n## Heavy\nKeg Load, sandbag [2-4] / 1x1\n# Peak\n## Heavy\n# Taper\n## Heavy\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(
                6,
                0,
                3,
                "Keg Load, sandbag [2-4]",
                ExerciseOncePerDay
            )]
        );
        assert_eq!(
            placed(source),
            [
                vec![vec!["Keg Load [1-4]"]],
                vec![vec!["Keg Load, sandbag [2-4]"]],
                vec![vec!["Keg Load [1-4]"]],
                vec![vec!["Keg Load [1-4]"]],
            ]
        );
        let backwards = "# Base\n## Heavy\nLog Press [1-3]\n# Build\n## Heavy\n# Peak\n## Heavy\nLog Press, cable [1-3]\n";
        assert_eq!(
            errors_except_unknown_names(backwards),
            [error_in_week(
                8,
                0,
                2,
                "Log Press, cable [1-3]",
                ExerciseOncePerDay
            )]
        );
        assert_eq!(
            placed(backwards),
            [
                vec![vec!["Log Press [1-3]"]],
                vec![vec!["Log Press [1-3]"]],
                vec![vec!["Log Press, cable [1-3]"]],
            ]
        );
    }

    #[test]
    fn lines_without_an_order_keep_source_order_across_weeks() {
        let source = "# Base\n## Heavy\nKeg Load [1-2]\nYoke Walk\n# Build\n## Heavy\nLog Press\nSled Drag [1-2]\n";
        assert_eq!(
            placed(source),
            [
                vec![vec!["Keg Load [1-2]", "Yoke Walk", "Sled Drag [1-2]"]],
                vec![vec!["Keg Load [1-2]", "Log Press", "Sled Drag [1-2]"]],
            ]
        );
    }

    #[test]
    fn an_order_number_puts_a_line_at_that_place_or_at_the_end_of_a_shorter_day() {
        let source = "# Base\n## Heavy\nKeg Load\nLog Press [2]\nYoke Walk\nSled Drag [9]\nTyre Flip\n# Build\n## Heavy\nAtlas Stone\nFarmer Hold [1, 1-2]\n";
        assert_eq!(
            placed(source),
            [
                vec![vec![
                    "Farmer Hold [1, 1-2]",
                    "Log Press [2]",
                    "Keg Load",
                    "Yoke Walk",
                    "Tyre Flip",
                    "Sled Drag [9]"
                ]],
                vec![vec!["Farmer Hold [1, 1-2]", "Atlas Stone"]],
            ]
        );
    }

    #[test]
    fn lines_with_the_same_order_keep_source_order_and_order_0_is_the_same_as_1() {
        let source = "# Base\n## Heavy\nKeg Load\nLog Press [2]\nYoke Walk [0]\nSled Drag [1]\nTyre Flip [2]\n";
        assert_eq!(
            placed(source),
            [vec![vec![
                "Yoke Walk [0]",
                "Sled Drag [1]",
                "Log Press [2]",
                "Tyre Flip [2]",
                "Keg Load"
            ]]]
        );
        let zero_written_last = "# Base\n## Heavy\nSled Drag [1]\nYoke Walk [0]\n";
        assert_eq!(
            placed(zero_written_last),
            [vec![vec!["Sled Drag [1]", "Yoke Walk [0]"]]]
        );
    }

    #[test]
    fn a_template_takes_no_place_so_order_numbers_count_only_the_other_lines() {
        let source =
            "# Base\n## Heavy\nBase Pattern [1] / used: none\nKeg Load\nLog Press\nYoke Walk [2]\n";
        assert_eq!(
            placed(source),
            [vec![vec!["Keg Load", "Yoke Walk [2]", "Log Press"]]]
        );
    }

    #[test]
    fn a_template_counts_as_a_line_for_the_same_exercise_rule_and_for_replacing_a_repeat() {
        let twice = "# Base\n## Heavy\nKeg Load / used: none\nkeg load / 3x5\n";
        assert_eq!(
            errors_except_unknown_names(twice),
            [error_in_week(4, 0, 1, "keg load", ExerciseOncePerDay)]
        );
        assert_eq!(placed(twice), [vec![Vec::<String>::new()]]);
        let replaced = "# Base\n## Heavy\nKeg Load [1-2] / 3x5\n# Build\n## Heavy\nKeg Load / used: none\nLog Press\n";
        assert_eq!(
            placed(replaced),
            [vec![vec!["Keg Load [1-2]"]], vec![vec!["Log Press"]]]
        );
    }
}
