//! Resolves set reuse for each placed instance, producing its set lists with
//! all section-wide overrides applied. Its target lookup is also shared by
//! reused scripts and descriptions.
//!
//! # Rules
//!
//! - **(observed)** Reuse is resolved per placed instance in that copy's week,
//!   after repeats have been placed. Targets are matched by label and exercise
//!   name using the same rules as line identity, and a multi-variant line can
//!   be matched by any of its variant names. (Our own choice for variants.)
//! - **(doc)** An unbracketed reuse searches all days of the same week;
//!   `[day]` searches that day of the same week, and `[week:day]` searches
//!   that day of the specified week. **(observed)** Consequently, `[week:day]`
//!   resolves to the same line for every repeated copy.
//! - **(observed, session 13)** For an unbracketed reuse, matching lines on
//!   more than one day of the week is an error that expects a day (or week and
//!   day) selector. Bracketed reuses specify a single day, so ambiguity across
//!   days can't occur there.
//! - A line never matches itself, so its own instance doesn't contribute a
//!   matching day. Each day counts at most once regardless of how many lines
//!   on it match. Within a single day, a single-variant line takes priority
//!   over a multi-variant line, with ties broken by day order. (Our own
//!   choice.)
//!   **(pending)** Whether upstream allows a line to match itself and how it
//!   breaks ties on the same day.
//! - **(observed)** A reuse that finds no target line is an error, as is one
//!   whose target line has a reuse of its own. **(doc)** A multi-variant line
//!   can't be reused, so matching one is also an error. Diagnostics are tested
//!   in this exact order: no matching line, matches on multiple days, a target
//!   with its own reuse, and a target with multiple variants. (Our own choice
//!   for the order.)
//! - Reuse errors point to the `...` on the written line (quoting the reuse
//!   with surrounding whitespace and line continuations trimmed) and name the
//!   week of the failing copy. **(observed)** for the line and the week. Each
//!   written line reports at most one error, for the first week in which its
//!   reuse fails. (Our own choice for the column and for reporting once.) A
//!   line whose reuse fails remains on its day, reuses nothing, and keeps only
//!   its own set lists.
//! - Missing-target errors are suppressed when the referenced name belongs to
//!   an unplaced line (one with a header syntax error or missing week/day
//!   headings), since that line already carries its own error. For a line with
//!   a header syntax error, candidate names are extracted by splitting its
//!   header text on `,`, `\`, and characters disallowed in names. (Our own
//!   choice.)
//! - Otherwise, a missing-target error identifies the invalid component of the
//!   reuse: a `[week:day]` naming an out-of-range week expects a valid week; a
//!   `[week:day]` or `[day]` (in the copy's week) naming an out-of-range day
//!   expects a valid day in that week; anything else expects a matching target
//!   line. Weeks and days follow resolved 1-based numbering, so week 0 and day
//!   0 don't exist. (Our own choice.)
//!   **(pending)** Whether upstream distinguishes an out-of-range week or day
//!   from a missing target line.
//! - Every reuse after the first on a line is reported as an error at its
//!   `...`, naming the week in which the line is written; the first reuse
//!   wins. (Our own choice.)
//!   **(pending)** How upstream handles multiple reuses on a single line.
//! - Reusing a target line that has no set lists produces no set lists. (Our
//!   own choice.)
//!   **(pending)** How upstream handles a target with no set lists.
//! - A line that specifies both a reuse and its own set lists keeps its own
//!   set lists instead of the reused ones. (Our own choice.)
//!   **(pending)** Open question 8.
//! - **(doc)** A template line (`used: none`) is searchable like any other
//!   line, even though it's omitted from resolved days.
//! - Reused scripts and descriptions share the same lookup rules: target week,
//!   bracket selector, excluding the referencing line itself, and single-day
//!   tie-breaking. How they handle multi-day matches, missing targets, and
//!   unplaced lines is documented in `progressions` and `descriptions`. (Our
//!   own choice.)
//! - **(observed)** Section-wide values override values inside set groups as
//!   well as reused values, and later sections override earlier ones. Their
//!   position relative to set lists and the reuse doesn't matter. (Our own
//!   choice for a section before the reuse.)
//!   **(pending)** Whether upstream applies a section-wide override written
//!   before the reuse.
//! - Reused set lists inherit the target line's own section-wide values first,
//!   and the referencing line's section-wide values apply afterward. Each
//!   section-wide override applies to every set list. (Our own choice.)

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::repeats::{Grid, Instance};
use super::{ResolveExpected, fold, section_error, widen};
use crate::diagnostic::Diagnostic;
use crate::header::NOT_IN_NAME;
use crate::model::{Entry, Program, Section};
use crate::sets::SectionWideValues;
use crate::{Header, Reuse, SectionKind, SetList};

pub(super) struct Reused {
    pub(super) instance_index: Option<usize>,
    pub(super) set_lists: Arc<[SetList]>,
}

pub(super) fn resolve(
    grid: &Grid<'_>,
    targets: &Targets<'_>,
    errors: &mut Vec<Diagnostic>,
) -> Vec<Reused> {
    let lines: Vec<_> = (grid.lines.iter())
        .map(|line| LineValues::new(line.entry))
        .collect();
    for line in &grid.lines {
        for (section, _) in reuses(line.entry).skip(1) {
            let expected = ResolveExpected::OneReusePerLine;
            errors.push(section_error(section, expected, Some(line.week_index)));
        }
    }
    let mut reported = vec![false; grid.lines.len()];
    let mut copied = HashMap::new();
    let mut resolved = Vec::with_capacity(grid.instances.len());
    for (index, instance) in grid.instances.iter().enumerate() {
        let line = &lines[instance.line_index];
        let found = line.reuse.map(|(section, reuse)| {
            let target = set_target(targets, grid, &lines, index, reuse);
            (section, target)
        });
        let target_index = match found {
            Some((_, Lookup::Found(target_index))) => Some(target_index),
            Some((section, Lookup::Failed(expected))) if !reported[instance.line_index] => {
                reported[instance.line_index] = true;
                errors.push(section_error(section, expected, Some(instance.week_index)));
                None
            }
            _ => None,
        };
        let set_lists = match target_index {
            Some(target_index) if line.set_lists.is_empty() => {
                let target_line_index = grid.instances[target_index].line_index;
                let copy = copied.entry((instance.line_index, target_line_index));
                let target = &lines[target_line_index].set_lists;
                Arc::clone(copy.or_insert_with(|| line.section_wide.applied_to(target)))
            }
            _ => Arc::clone(&line.set_lists),
        };
        resolved.push(Reused {
            instance_index: target_index,
            set_lists,
        });
    }
    resolved
}

struct LineValues<'p> {
    reuse: Option<(&'p Section, &'p Reuse)>,
    set_lists: Arc<[SetList]>,
    section_wide: SectionWideValues,
}

impl<'p> LineValues<'p> {
    fn new(entry: &'p Entry) -> Self {
        let mut set_lists = Vec::new();
        let mut overrides = Vec::new();
        for section in entry.sections() {
            match section.kind() {
                SectionKind::Sets(list) => set_lists.push(list.clone()),
                SectionKind::Overrides(values) => overrides.push(values),
                _ => {}
            }
        }
        let section_wide = SectionWideValues::new(overrides.into_iter());
        section_wide.apply(&mut set_lists);
        Self {
            reuse: reuses(entry).next(),
            set_lists: set_lists.into(),
            section_wide,
        }
    }
}

fn set_target(
    targets: &Targets<'_>,
    grid: &Grid<'_>,
    lines: &[LineValues<'_>],
    from_index: usize,
    reuse: &Reuse,
) -> Lookup<usize> {
    let found = targets.on_one_day(grid, from_index, reuse);
    found.and_then(|instance_index| {
        let line_index = grid.instances[instance_index].line_index;
        if lines[line_index].reuse.is_some() {
            Lookup::Failed(ResolveExpected::TargetWithoutReuse)
        } else if grid.lines[line_index].header.variants().len() > 1 {
            Lookup::Failed(ResolveExpected::TargetWithoutVariants)
        } else {
            Lookup::Found(instance_index)
        }
    })
}

pub(super) struct Targets<'p> {
    name_ids: HashMap<String, usize>,
    matches: HashMap<TargetKey<'p>, Vec<DayMatches>>,
    unplaced_names: HashSet<String>,
}

#[derive(PartialEq, Eq, Hash)]
struct TargetKey<'a> {
    week_index: usize,
    label: Option<&'a str>,
    name_id: usize,
}

pub(super) enum Lookup<T> {
    Found(T),
    Failed(ResolveExpected),
    ExplainedByUnplacedLine,
}

impl<T> Lookup<T> {
    pub(super) fn and_then<U>(self, next: impl FnOnce(T) -> Lookup<U>) -> Lookup<U> {
        match self {
            Self::Found(found) => next(found),
            Self::Failed(expected) => Lookup::Failed(expected),
            Self::ExplainedByUnplacedLine => Lookup::ExplainedByUnplacedLine,
        }
    }
}

impl<'p> Targets<'p> {
    pub(super) fn new(program: &Program, grid: &Grid<'p>) -> Self {
        let mut name_ids = HashMap::new();
        let mut name_id = |name: &str| {
            let next = name_ids.len();
            *name_ids.entry(fold(name)).or_insert(next)
        };
        let line_names: Vec<Vec<usize>> = (grid.lines.iter())
            .map(|line| {
                let variants = line.header.variants().iter();
                let mut ids: Vec<_> = variants.map(|v| name_id(v.name())).collect();
                ids.sort_unstable();
                ids.dedup();
                ids
            })
            .collect();
        let mut matches: HashMap<_, Vec<DayMatches>> = HashMap::new();
        for (index, instance) in grid.instances.iter().enumerate() {
            let header = grid.lines[instance.line_index].header;
            for &name_id in &line_names[instance.line_index] {
                let key = TargetKey {
                    week_index: instance.week_index,
                    label: header.label(),
                    name_id,
                };
                let days = matches.entry(key).or_default();
                if days
                    .last()
                    .is_none_or(|last| last.day_index != instance.day_index)
                {
                    days.push(DayMatches::new(instance.day_index));
                }
                let last = days.len() - 1;
                days[last].add(index, header);
            }
        }
        for days in matches.values_mut() {
            let mut previous = None;
            let mut run = 0;
            for day in days {
                let identity = day.first().map(|index| grid.identity(index));
                run += usize::from(identity != previous);
                previous = identity;
                day.run = run;
            }
        }
        Self {
            name_ids,
            matches,
            unplaced_names: unplaced_names(program),
        }
    }

    pub(super) fn on_one_day(
        &self,
        grid: &Grid<'_>,
        from_index: usize,
        reuse: &Reuse,
    ) -> Lookup<usize> {
        let from = &grid.instances[from_index];
        let days = self.days(from, reuse).iter();
        let mut found = days.filter_map(|day| day.other_than(from.line_index, &grid.instances));
        let first = found.next();
        let is_only = found.next().is_none();
        self.lookup(grid, from, reuse, first, is_only)
    }

    pub(super) fn one_exercise(
        &self,
        grid: &Grid<'_>,
        from_index: usize,
        reuse: &Reuse,
    ) -> Lookup<usize> {
        let from = &grid.instances[from_index];
        let days = self.days(from, reuse);
        let own_day = days.binary_search_by_key(&from.day_index, |day| day.day_index);
        let (start, end) = own_day.map_or_else(|at| (at, at), |at| (at, at + 1));
        let (before, own_day, after) = (&days[..start], &days[start..end], &days[end..]);
        let firsts = [before, own_day, after]
            .into_iter()
            .filter_map(<[_]>::first);
        let mut found = firsts.filter_map(|day| day.other_than(from.line_index, &grid.instances));
        let first = found.next();
        let is_only = is_one_run(before)
            && is_one_run(after)
            && found.all(|other| first.is_some_and(|f| grid.identity(f) == grid.identity(other)));
        self.lookup(grid, from, reuse, first, is_only)
    }

    fn days<'a>(&'a self, from: &Instance, reuse: &'a Reuse) -> &'a [DayMatches] {
        let week_index = reuse.week().map_or(Some(from.week_index), index_of);
        let key =
            week_index
                .zip(self.name_ids.get(&fold(reuse.name())))
                .map(|(week_index, &name_id)| TargetKey {
                    week_index,
                    label: reuse.label(),
                    name_id,
                });
        let days = key.and_then(|key| self.matches.get(&key));
        let days = days.map_or(&[][..], Vec::as_slice);
        match reuse.day() {
            Some(day) => {
                let at = index_of(day).and_then(|day_index| {
                    let at = days.binary_search_by_key(&day_index, |day| day.day_index);
                    at.ok()
                });
                at.map_or(&[][..], |at| &days[at..=at])
            }
            None => days,
        }
    }

    fn lookup(
        &self,
        grid: &Grid<'_>,
        from: &Instance,
        reuse: &Reuse,
        first: Option<usize>,
        is_only: bool,
    ) -> Lookup<usize> {
        match first {
            Some(first) if is_only => Lookup::Found(first),
            Some(_) => Lookup::Failed(ResolveExpected::TargetOnOneDay),
            None if self.unplaced_names.contains(&fold(reuse.name())) => {
                Lookup::ExplainedByUnplacedLine
            }
            None => Lookup::Failed(missing_part(grid, from, reuse)),
        }
    }
}

fn missing_part(grid: &Grid<'_>, from: &Instance, reuse: &Reuse) -> ResolveExpected {
    let week_index = reuse.week().map_or(Some(from.week_index), index_of);
    let Some(week) = week_index.and_then(|at| grid.weeks.get(at)) else {
        return ResolveExpected::WeekInProgram;
    };
    let day_index = reuse.day().map(index_of);
    match day_index {
        Some(day_index) if day_index.is_none_or(|at| at >= week.days.len()) => {
            ResolveExpected::DayInWeek
        }
        _ => ResolveExpected::ReuseTarget,
    }
}

fn is_one_run(days: &[DayMatches]) -> bool {
    let ends = days.first().zip(days.last());
    ends.is_none_or(|(first, last)| first.run == last.run)
}

struct DayMatches {
    day_index: usize,
    run: usize,
    with_one_variant: Vec<usize>,
    with_several_variants: Vec<usize>,
}

impl DayMatches {
    fn new(day_index: usize) -> Self {
        Self {
            day_index,
            run: 0,
            with_one_variant: Vec::new(),
            with_several_variants: Vec::new(),
        }
    }

    fn add(&mut self, instance_index: usize, header: &Header) {
        if header.variants().len() == 1 {
            self.with_one_variant.push(instance_index);
        } else {
            self.with_several_variants.push(instance_index);
        }
    }

    fn in_order(&self) -> impl Iterator<Item = usize> + '_ {
        let found = self.with_one_variant.iter();
        found.chain(&self.with_several_variants).copied()
    }

    fn first(&self) -> Option<usize> {
        self.in_order().next()
    }

    fn other_than(&self, line_index: usize, instances: &[Instance]) -> Option<usize> {
        let mut found = self.in_order();
        found.find(|&other| instances[other].line_index != line_index)
    }
}

fn index_of(number: u32) -> Option<usize> {
    widen(number).checked_sub(1)
}

fn unplaced_names(program: &Program) -> HashSet<String> {
    let mut names = HashSet::new();
    for week in program.weeks() {
        for day in week.days() {
            let placed = week.heading().is_some() && day.heading().is_some();
            for entry in day.entries() {
                if placed && entry.header().is_some() {
                    continue;
                }
                if let Some(header) = entry.header() {
                    names.extend(header.variants().iter().map(|v| fold(v.name())));
                    continue;
                }
                let text = entry.header_text();
                let pieces = text.split(|c| NOT_IN_NAME.contains(&c) || c == ',' || c == '\\');
                names.extend(pieces.map(str::trim).filter(|p| !p.is_empty()).map(fold));
            }
        }
    }
    names
}

pub(super) fn reuses(entry: &Entry) -> impl Iterator<Item = (&Section, &Reuse)> {
    entry
        .sections()
        .iter()
        .filter_map(|section| match section.kind() {
            SectionKind::Reuse(reuse) => Some((section, reuse)),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use crate::ResolveExpected::{
        DayInWeek, OneReusePerLine, ReuseTarget, TargetOnOneDay, TargetWithoutReuse,
        TargetWithoutVariants, WeekInProgram,
    };
    use crate::resolve::tests::{
        error_in_week, errors_except_unknown_names, placed, reused, set_lists,
    };

    fn header(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[test]
    fn a_reuse_is_resolved_in_the_week_of_each_copy() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5\n## Light\nLog Press [1-2] / ...Keg Load\n# Build\n## Heavy\nKeg Load / 5x1\n## Light\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(
            set_lists(source),
            [
                vec![vec!["3x5"], vec!["3x5"]],
                vec![vec!["5x1"], vec!["5x1"]]
            ]
        );
    }

    #[test]
    fn a_week_and_day_bracket_finds_the_same_line_for_every_copy() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5\nLog Press [1-2] / ...Keg Load[1:1]\n# Build\n## Heavy\nKeg Load / 5x1\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(
            set_lists(source),
            [vec![vec!["3x5", "3x5"]], vec![vec!["3x5", "5x1"]]]
        );
    }

    #[test]
    fn a_reuse_finds_a_line_repeated_from_another_week() {
        let source =
            "# Base\n## Heavy\nKeg Load [1-2] / 3x5\n# Build\n## Heavy\nLog Press / ...Keg Load\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(
            set_lists(source),
            [vec![vec!["3x5"]], vec![vec!["3x5", "3x5"]]]
        );
    }

    #[test]
    fn a_label_or_equipment_of_a_line_that_is_not_placed_does_not_excuse_a_missing_line() {
        let source = "# Base\nheavy: Sled Drag, sandbag / 3x5\n## Heavy\nLog Press / ...Sandbag\nYoke Walk / ...Heavy\nTyre Flip / ...Sled Drag\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_in_week(4, 12, 1, "...Sandbag", ReuseTarget),
                error_in_week(5, 12, 1, "...Heavy", ReuseTarget),
            ]
        );
    }

    #[test]
    fn a_reuse_finds_a_line_by_label_and_name_whatever_the_case_of_the_name() {
        let source = "# Base\n## Heavy\nheavy: Keg Load / 3x5\nKeg Load / 2x2\nLog Press / ...heavy: KEG load\nYoke Walk / ...Heavy: Keg Load\nSled Drag / ...keg load\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(6, 12, 1, "...Heavy: Keg Load", ReuseTarget)]
        );
        assert_eq!(
            set_lists(source),
            [vec![vec!["3x5", "2x2", "3x5", "", "2x2"]]]
        );
    }

    #[test]
    fn without_a_bracket_a_reuse_finds_the_line_on_another_day_of_the_week() {
        let source = "# Base\n## Heavy\nLog Press / ...Keg Load\n## Light\nKeg Load / 3x5\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(set_lists(source), [vec![vec!["3x5"], vec!["3x5"]]]);
    }

    #[test]
    fn without_a_bracket_finding_the_line_on_several_days_is_an_error_and_a_bracket_picks_one() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5\n## Light\nKeg Load / 2x2\n## Spare\nLog Press / ...Keg Load\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(7, 12, 1, "...Keg Load", TargetOnOneDay)]
        );
        assert_eq!(reused(source), [vec![vec![None], vec![None], vec![None]]]);
        let by_day = source.replace("...Keg Load", "...Keg Load[2]");
        assert_eq!(errors_except_unknown_names(&by_day), []);
        assert_eq!(
            set_lists(&by_day),
            [vec![vec!["3x5"], vec!["2x2"], vec!["2x2"]]]
        );
        let by_week_and_day = source.replace("...Keg Load", "...Keg Load[1:1]");
        assert_eq!(errors_except_unknown_names(&by_week_and_day), []);
        assert_eq!(
            set_lists(&by_week_and_day),
            [vec![vec!["3x5"], vec!["2x2"], vec!["3x5"]]]
        );
    }

    #[test]
    fn a_repeated_line_that_finds_several_days_only_in_a_later_week_names_that_week() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5\n## Light\nLog Press [1-2] / ...Keg Load\n# Build\n## Heavy\nKeg Load / 5x1\n## Light\nKeg Load / 1x1\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(5, 18, 2, "...Keg Load", TargetOnOneDay)]
        );
        assert_eq!(
            set_lists(source),
            [
                vec![vec!["3x5"], vec!["3x5"]],
                vec![vec!["5x1"], vec!["", "1x1"]]
            ]
        );
    }

    #[test]
    fn a_line_never_finds_itself() {
        let other_day = "# Base\n## Heavy\nKeg Load / 3x5\n## Light\nKeg Load / ...Keg Load\n";
        assert_eq!(errors_except_unknown_names(other_day), []);
        assert_eq!(
            reused(other_day),
            [vec![vec![None], vec![header("Keg Load")]]]
        );
        let alone =
            "# Base\n## Heavy\nKeg Load / 3x5 / ...Keg Load\nLog Press / 2x2 / ...Log Press[1]\n";
        assert_eq!(
            errors_except_unknown_names(alone),
            [
                error_in_week(3, 17, 1, "...Keg Load", ReuseTarget),
                error_in_week(4, 18, 1, "...Log Press[1]", ReuseTarget),
            ]
        );
        assert_eq!(set_lists(alone), [vec![vec!["3x5", "2x2"]]]);
    }

    #[test]
    fn each_day_counts_once_and_a_line_with_one_variant_is_found_first() {
        let source = "# Base\n## Heavy\nLog Press | Keg Load / 4x4\nKeg Load | Yoke Walk / 2x2\nKeg Load / 3x5\nYoke Walk | Keg Load / 1x1\n## Light\nSled Drag / ...Keg Load\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(
            reused(source),
            [vec![vec![None, None, None, None], vec![header("Keg Load")]]]
        );
        let itself = "# Base\n## Heavy\nKeg Load / 3x5 / ...Keg Load\nYoke Walk | Keg Load / 1x1\n";
        assert_eq!(
            errors_except_unknown_names(itself),
            [error_in_week(
                3,
                17,
                1,
                "...Keg Load",
                TargetWithoutVariants
            )]
        );
    }

    #[test]
    fn finding_no_line_is_an_error_at_the_ellipsis_once_for_the_first_week_where_it_fails() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5\n## Light\n# Build\n## Heavy\n## Light\n\tLog Press [1, 1-2] / 2x2 /  ...Keg Load[2] \\\n  / 60s\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(8, 29, 1, "...Keg Load[2]", ReuseTarget)]
        );
        assert_eq!(
            set_lists(source),
            [
                vec![vec!["3x5"], vec!["2x2 60s"]],
                vec![vec![], vec!["2x2 60s"]]
            ]
        );
        assert_eq!(
            reused(source),
            [vec![vec![None], vec![None]], vec![vec![], vec![None]]]
        );
    }

    #[test]
    fn a_week_or_day_that_does_not_exist_is_named_in_place_of_the_missing_line() {
        let source = "Stone Lap / 1x1\n# Base\n## Heavy\nKeg Load / 3x5\n## Light\n\
                      Log Press / ...Keg Load[0:1]\n\
                      Yoke Walk / ...Keg Load[3:1]\n\
                      Sled Drag / ...Keg Load[1:3]\n\
                      Tyre Flip / ...Keg Load[0]\n\
                      Atlas Stone / ...Keg Load[3]\n\
                      Farmer Hold / ...Keg Load[1:2]\n\
                      Rope Pull / ...Stone Lap[9:9]\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_in_week(6, 12, 1, "...Keg Load[0:1]", WeekInProgram),
                error_in_week(7, 12, 1, "...Keg Load[3:1]", WeekInProgram),
                error_in_week(8, 12, 1, "...Keg Load[1:3]", DayInWeek),
                error_in_week(9, 12, 1, "...Keg Load[0]", DayInWeek),
                error_in_week(10, 14, 1, "...Keg Load[3]", DayInWeek),
                error_in_week(11, 14, 1, "...Keg Load[1:2]", ReuseTarget),
            ]
        );
    }

    #[test]
    fn a_day_is_looked_for_in_the_week_of_each_copy() {
        let source = "# Base\n## Heavy\nLog Press [1-2] / ...Keg Load[2]\n## Light\nKeg Load / 3x5\n# Build\n## Heavy\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(3, 18, 2, "...Keg Load[2]", DayInWeek)]
        );
        assert_eq!(
            set_lists(source),
            [vec![vec!["3x5"], vec!["3x5"]], vec![vec![""]]]
        );
    }

    #[test]
    fn a_reused_description_or_script_names_a_week_or_day_that_does_not_exist_too() {
        let source = "# Base\n## Heavy\n// ...Keg Load[5:1]\nYoke Walk / update: custom() { ...Keg Load[1:4] }\nKeg Load / update: custom() {~ x ~}\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_in_week(3, 3, 1, "...Keg Load[5:1]", WeekInProgram),
                error_in_week(4, 31, 1, "...Keg Load[1:4]", DayInWeek),
            ]
        );
    }

    #[test]
    fn finding_a_line_with_a_reuse_of_its_own_is_an_error() {
        let source =
            "# Base\n## Heavy\nKeg Load / 3x5\nLog Press / ...Keg Load\nYoke Walk / ...Log Press\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(5, 12, 1, "...Log Press", TargetWithoutReuse)]
        );
        assert_eq!(reused(source), [vec![vec![None, header("Keg Load"), None]]]);
        assert_eq!(set_lists(source), [vec![vec!["3x5", "3x5", ""]]]);
    }

    #[test]
    fn finding_a_line_with_several_variants_is_an_error_and_it_is_found_by_any_name() {
        let source = "# Base\n## Heavy\nKeg Load | Log Press / 3x5\nYoke Walk / ...log press\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(
                4,
                12,
                1,
                "...log press",
                TargetWithoutVariants
            )]
        );
    }

    #[test]
    fn the_errors_are_tested_in_order_several_days_then_a_reuse_then_variants() {
        let source = "# Base\n## Heavy\nKeg Load | Log Press / ...Yoke Walk\nYoke Walk / 3x5\nSled Drag / ...Keg Load[1]\n## Light\nKeg Load / ...Yoke Walk[1]\nTyre Flip / ...Keg Load\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_in_week(5, 12, 1, "...Keg Load[1]", TargetWithoutReuse),
                error_in_week(8, 12, 1, "...Keg Load", TargetOnOneDay),
            ]
        );
        assert_eq!(
            set_lists(source),
            [vec![vec!["3x5", "3x5", ""], vec!["3x5", ""]]]
        );
    }

    #[test]
    fn a_line_found_with_no_set_lists_gives_none() {
        let source = "# Base\n## Heavy\nKeg Load\nLog Press / ...Keg Load / 60s\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(reused(source), [vec![vec![None, header("Keg Load")]]]);
        assert_eq!(set_lists(source), [vec![vec!["", ""]]]);
    }

    #[test]
    fn finding_no_line_is_not_an_error_when_the_name_belongs_to_a_line_that_is_not_placed() {
        let source = "Sled Drag / 3x5\n## Heavy\nTyre Flip, sled / 1x1\n# Base\nFarmer Hold / 2x2\n## Heavy\nheavy: Keg Load | / 3x5\nLog Press \\\n/ 2x2\nYoke Walk / ...Sled Drag\nAtlas Stone / ...tyre flip\nStone Lap / ...Farmer Hold\nRope Pull / ...heavy: Keg Load\nProwler / ...Log Press\nBike Sprint / ...Sandbag Carry\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(15, 14, 1, "...Sandbag Carry", ReuseTarget)]
        );
        assert_eq!(
            placed(source),
            [vec![vec![
                "Yoke Walk",
                "Atlas Stone",
                "Stone Lap",
                "Rope Pull",
                "Prowler",
                "Bike Sprint"
            ]]]
        );
    }

    #[test]
    fn every_reuse_after_the_first_on_a_line_is_an_error_and_the_first_is_used() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5\nLog Press / 2x2\nYoke Walk [1-2] / ...Log Press / ...Keg Load / ...Sled Drag\n# Build\n## Heavy\nLog Press / 4x4\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_in_week(5, 33, 1, "...Keg Load", OneReusePerLine),
                error_in_week(5, 47, 1, "...Sled Drag", OneReusePerLine),
            ]
        );
        assert_eq!(
            set_lists(source),
            [vec![vec!["3x5", "2x2", "2x2"]], vec![vec!["4x4", "4x4"]]]
        );
    }

    #[test]
    fn a_line_with_set_lists_of_its_own_keeps_them_in_place_of_the_reused_ones() {
        let source =
            "# Base\n## Heavy\nKeg Load / 3x5 / 100kg\nLog Press / ...Keg Load / 2x2 / @8\n";
        assert_eq!(reused(source), [vec![vec![None, header("Keg Load")]]]);
        assert_eq!(set_lists(source), [vec![vec!["3x5 100kg", "2x2 @8"]]]);
    }

    #[test]
    fn a_template_line_is_left_out_of_its_day_and_still_found_by_a_reuse() {
        let source = "# Base\n## Heavy\nBase Pattern / 3x5 / used: none\nKeg Load / ...Base Pattern\n## Light\nLog Press / ...Base Pattern / 60s\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(placed(source), [vec![vec!["Keg Load"], vec!["Log Press"]]]);
        assert_eq!(set_lists(source), [vec![vec!["3x5"], vec!["3x5 60s"]]]);
        assert_eq!(
            reused(source),
            [vec![
                vec![header("Base Pattern")],
                vec![header("Base Pattern")]
            ]]
        );
    }

    #[test]
    fn section_wide_values_override_set_groups_and_reused_values_and_a_later_section_wins() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5 100kg, 1x3 110kg / 80kg / 90kg\nLog Press / ...Keg Load / 70kg\n";
        assert_eq!(
            set_lists(source),
            [vec![vec!["3x5 90kg, 1x3 90kg", "3x5 70kg, 1x3 70kg"]]]
        );
    }

    #[test]
    fn section_wide_values_apply_to_every_set_list_wherever_they_are_written() {
        let source =
            "# Base\n## Heavy\nKeg Load / 60s / 3x5 / !2x2 @7\nLog Press / @9 / ...Keg Load\n";
        assert_eq!(
            set_lists(source),
            [vec![vec![
                "3x5 60s / !2x2 @7 60s",
                "3x5 60s @9 / !2x2 60s @9"
            ]]]
        );
    }

    #[test]
    fn the_reused_lines_section_wide_values_apply_before_the_lines_own() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5 / 60s / @8\nLog Press / ...Keg Load / 90s\n";
        assert_eq!(set_lists(source), [vec![vec!["3x5 60s @8", "3x5 @8 90s"]]]);
    }
}
