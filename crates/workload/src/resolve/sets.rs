//! Expands a resolved exercise's set variations and warmup into concrete sets,
//! with all applicable modifiers resolved.
//!
//! # Rules
//!
//! - A set group expands into `count` sets, each with the group's rep target.
//!   **(observed)** A trailing `+` on the reps marks every set of the group
//!   as AMRAP (as many reps as possible). The documentation describes the
//!   `+` for the last set; upstream's evaluator marks the whole group.
//! - **(observed)** A line with no set lists, its own or reused, has a single
//!   set variation with no sets, and that variation is current.
//! - **(observed)** A set uses the first modifier of each kind in its group,
//!   and the weight over the percentage. With a set timer in the group, the
//!   rest is the set timer's, and a timer with `?` leaves the default rest. The
//!   `sets` module's rules cover the details, and describe how section-wide
//!   values replace a group's.
//! - **(observed)** A set prompts for the load used when the group's first
//!   weight or first percentage has a `+` suffix, or the group includes `?+`.
//!   A group with `?+` and neither a weight nor a percentage has no load.
//! - **(observed)** A second `count x reps` in a group produces no sets of
//!   its own. The digits of its count are appended to the group's reps (to
//!   the upper bound of a rep range), so `3x3 2x4` produces 3 sets of 32 and
//!   `3x3-5 12x4` produces 3 sets of 3 to 512. The rest of the second item is
//!   dropped. When the group's reps end in `+`, nothing is appended and the
//!   sets aren't AMRAP, so `3x3+ 2x4` produces 3 plain sets of 3. A `+`
//!   immediately before the `x` of the second item makes the sets AMRAP, so
//!   `3x8 5+x8` produces 3 sets of 85 or more.
//!   Reps beyond 4294967295 (`u32::MAX`) are clamped to that number. (Our
//!   own choice for the bound.)
//! - **(doc)** Percentages remain unresolved because the resolver has no 1RM
//!   data. In a warmup, a percentage is relative to the first working set's
//!   weight.
//! - **(doc)** `!` marks the current set variation. If none is marked, the
//!   first variation is current; if several are marked, the first marked one
//!   wins. (Our own choice for no mark and for several.)
//! - A list exceeding 1000 sets (which is reported as an error) is truncated
//!   to its first 1000 sets. (Our own choice.)

use super::current;
use crate::sets::Picked;
use crate::{Load, Reps, Rpe, SetGroup, SetList};

pub(super) const MAX_SETS: u16 = 1000;

/// A single set variation of a resolved exercise, with all section-wide
/// overrides applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetVariation<'a> {
    list: Option<&'a SetList>,
    current: bool,
}

impl<'a> SetVariation<'a> {
    /// Whether this is the current set variation (the first marked with `!`, or
    /// the first variation when none is marked).
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// The concrete sets in order. Lists exceeding 1000 sets (which produce an
    /// error) are truncated to their first 1000 sets.
    pub fn sets(&self) -> impl Iterator<Item = ResolvedSet<'a>> + use<'a> {
        self.list.into_iter().flat_map(sets_of)
    }
}

/// A single resolved set with its effective parameters and modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedSet<'a> {
    min_reps: u32,
    max_reps: Option<u32>,
    amrap: bool,
    load: Option<&'a Load>,
    asks_load: bool,
    rpe: Option<&'a Rpe>,
    timer: Option<SetTimer>,
    rest: Option<u32>,
    auto: bool,
    label: Option<&'a str>,
}

impl<'a> ResolvedSet<'a> {
    fn of(group: &'a SetGroup) -> Self {
        let picked = Picked::of(group.modifiers());
        let (min_reps, max_reps, amrap) = reps_with_second_item(group);
        Self {
            min_reps,
            max_reps,
            amrap,
            load: picked.load(),
            asks_load: picked.asks,
            rpe: picked.rpe,
            timer: picked.timer.map(|timer| SetTimer {
                seconds: timer.seconds(),
                counts_up: timer.counts_up(),
            }),
            rest: picked.rest(),
            auto: picked.auto,
            label: picked.label,
        }
    }

    /// The target rep count, or the lower bound of a rep range.
    pub fn min_reps(&self) -> u32 {
        self.min_reps
    }

    /// The upper bound of a rep range, if specified.
    pub fn max_reps(&self) -> Option<u32> {
        self.max_reps
    }

    /// Whether the set is AMRAP (as many reps as possible).
    pub fn is_amrap(&self) -> bool {
        self.amrap
    }

    /// The target weight or percentage for the set, if specified.
    pub fn load(&self) -> Option<&'a Load> {
        self.load
    }

    /// Whether the lifter is prompted to record the load used.
    pub fn asks_load(&self) -> bool {
        self.asks_load
    }

    /// The target RPE, if specified.
    pub fn rpe(&self) -> Option<&'a Rpe> {
        self.rpe
    }

    /// The duration timer for a timed set, if specified.
    pub fn timer(&self) -> Option<SetTimer> {
        self.timer
    }

    /// The rest duration after the set in seconds, or `None` for the default
    /// rest.
    pub fn rest(&self) -> Option<u32> {
        self.rest
    }

    /// Whether the set carries the `auto` modifier.
    pub fn is_auto(&self) -> bool {
        self.auto
    }

    /// The set label with its enclosing parentheses removed, if specified.
    pub fn label(&self) -> Option<&'a str> {
        self.label
    }
}

/// Duration configuration for a timed set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetTimer {
    seconds: u32,
    counts_up: bool,
}

impl SetTimer {
    /// The target duration of the set in seconds.
    pub fn seconds(&self) -> u32 {
        self.seconds
    }

    /// Whether the timer counts upward until manually stopped.
    pub fn counts_up(&self) -> bool {
        self.counts_up
    }
}

pub(crate) fn variations(lists: &[SetList]) -> Vec<SetVariation<'_>> {
    let Some(current) = current(lists, SetList::is_current) else {
        return vec![SetVariation {
            list: None,
            current: true,
        }];
    };
    let lists = lists.iter().enumerate();
    lists
        .map(|(index, list)| SetVariation {
            list: Some(list),
            current: current == index,
        })
        .collect()
}

pub(super) fn sets_of(list: &SetList) -> impl Iterator<Item = ResolvedSet<'_>> {
    let groups = list.groups().iter();
    let sets = groups.flat_map(|group| {
        let set = ResolvedSet::of(group);
        (0..group.count()).map(move |_| set)
    });
    sets.take(usize::from(MAX_SETS))
}

fn reps_with_second_item(group: &SetGroup) -> (u32, Option<u32>, bool) {
    let reps: Reps = group.reps();
    let (min, max) = (reps.min(), reps.max());
    let Some((second_count, _)) = group.second_count_and_reps() else {
        return (min, max, reps.is_amrap());
    };
    let amrap = group.second_count_is_marked();
    if reps.is_amrap() {
        return (min, max, amrap);
    }
    let with_digits = |count: u32| {
        let joined = format!("{count}{second_count}");
        joined.parse().unwrap_or(u32::MAX)
    };
    match max {
        Some(max) => (min, Some(with_digits(max)), amrap),
        None => (with_digits(min), None, amrap),
    }
}

#[cfg(test)]
mod tests {
    use super::{ResolvedSet, SetVariation};
    use crate::testing::exercises;

    fn described(set: &ResolvedSet<'_>) -> String {
        let max = set
            .max_reps()
            .map_or(String::new(), |max| format!("-{max}"));
        let amrap = if set.is_amrap() { "+" } else { "" };
        let mut parts = vec![format!("{}{max}{amrap}", set.min_reps())];
        if let Some(load) = set.load() {
            parts.push(format!("{}{}", load.amount(), load.unit()));
        }
        if set.asks_load() {
            parts.push("asks".to_owned());
        }
        if let Some(rpe) = set.rpe() {
            parts.push(rpe.to_string());
        }
        if let Some(timer) = set.timer() {
            let up = if timer.counts_up() { "+" } else { "" };
            parts.push(format!("{}s{up}", timer.seconds()));
        }
        if let Some(rest) = set.rest() {
            parts.push(format!("rest {rest}s"));
        }
        if set.is_auto() {
            parts.push("auto".to_owned());
        }
        if let Some(label) = set.label() {
            parts.push(format!("({label})"));
        }
        parts.join(" ")
    }

    fn variation(variation: &SetVariation<'_>) -> String {
        let sets: Vec<_> = variation.sets().map(|set| described(&set)).collect();
        let current = if variation.is_current() { "!" } else { "" };
        format!("{current}{}", sets.join(", "))
    }

    fn sets(source: &str) -> Vec<Vec<Vec<Vec<String>>>> {
        exercises(source, |exercise| {
            let variations = exercise.set_variations();
            variations.iter().map(variation).collect()
        })
    }

    fn first_day(source: &str) -> Vec<Vec<String>> {
        sets(source).swap_remove(0).swap_remove(0)
    }

    #[test]
    fn a_group_expands_to_count_sets_and_a_plus_makes_each_of_them_amrap() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5+, 2x8-10+, 1x4+ / 0x3, 2x1\nLog Press\n";
        assert_eq!(
            first_day(source),
            [vec!["!5+, 5+, 5+, 8-10+, 8-10+, 4+", "1, 1"], vec!["!"]]
        );
    }

    #[test]
    fn a_plus_immediately_before_the_x_of_a_second_count_makes_the_sets_amrap() {
        let source =
            "# Base\n## Heavy\nKeg Load / 1x8 5+x8, 1x8 5+ x8, 1x8+ 5+x8, 1x8-10 5 +x8, 2+x4\n";
        assert_eq!(first_day(source), [vec!["!85+, 85, 8+, 8-105+, 4, 4"]]);
    }

    #[test]
    fn an_rpe_of_a_plus_alone_is_logged_and_has_no_number() {
        let source = "# Base\n## Heavy\nKeg Load / 1x5 @+, 1x5 @+ @8, 1x5 @8 @+\n\
                      Log Press / 1x5 @7, 1x5 / @+ / @9\nSled Push / 1x5 @7 / @+\n\
                      Tire Flip / 1x5 @7 / @9, @+\n";
        assert_eq!(
            first_day(source),
            [
                vec!["!5 @+, 5 @+, 5 @8"],
                vec!["!5 @9+, 5 @9+"],
                vec!["!5 @7"],
                vec!["!5 @9"]
            ]
        );
    }

    #[test]
    fn each_part_between_commas_has_its_own_section_wide_values() {
        let source = "# Base\n## Heavy\nKeg Load / 1x5 / 60s, 20s|40s\nLog Press / 1x5 / 60s 20s|40s\n\
                      Sled Push / 1x5 / 5kg, ?+\nTire Flip / 1x5, 60s, 20s|40s\n";
        assert_eq!(
            first_day(source),
            [
                vec!["!5 20s rest 60s"],
                vec!["!5 20s rest 40s"],
                vec!["!5 5kg"],
                vec!["!5 20s rest 60s"]
            ]
        );
    }

    #[test]
    fn a_weight_is_used_over_a_percentage_in_either_order() {
        let source = "# Base\n## Heavy\nKeg Load / 1x5 100kg 80%, 1x5 80% 100lb, 1x5 70%\n";
        assert_eq!(first_day(source), [vec!["!5 100kg, 5 100lb, 5 70%"]]);
    }

    #[test]
    fn of_several_values_of_one_kind_in_a_group_the_first_is_used() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / 1x5 100kg 110kg @7 @8+ (a) (b) 30s|60s 45s+|90s auto, 1x5 70% 75%\n";
        assert_eq!(
            first_day(source),
            [vec!["!5 100kg @7 30s rest 60s auto (a), 5 70%"]]
        );
    }

    #[test]
    fn the_rest_of_a_set_timer_is_used_over_a_rest_written_alone() {
        let source =
            "# Base\n## Heavy\nKeg Load / 1x5 60s 30s|90s, 1x5 30s|90s 60s, 1x5 60s 30s+|?\n";
        assert_eq!(
            first_day(source),
            [vec!["!5 30s rest 90s, 5 30s rest 90s, 5 30s+"]]
        );
    }

    #[test]
    fn a_set_asks_for_the_load_when_a_load_of_its_group_has_a_plus_or_its_group_has_ask_load() {
        let source = "# Base\n## Heavy\nKeg Load / 1x5 100kg+, 1x5 ?+, 1x5 ?+ 80%, 1x5 100kg 80%+, 1x5 80%\n";
        assert_eq!(
            first_day(source),
            [vec![
                "!5 100kg asks, 5 asks, 5 80% asks, 5 100kg asks, 5 80%"
            ]]
        );
    }

    #[test]
    fn the_count_of_a_second_count_and_reps_joins_the_reps_as_digits() {
        let source = "# Base\n## Heavy\nKeg Load / 3x3 2x4 @8, 1x3-5 12x4, 1x3+ 2x4\n";
        assert_eq!(first_day(source), [vec!["!32 @8, 32 @8, 32 @8, 3-512, 3"]]);
    }

    #[test]
    fn reps_joined_past_the_largest_whole_number_are_clamped_to_it() {
        let source = "# Base\n## Heavy\nKeg Load / 1x4294967295 9x1, 1x1-4294967295 9x1\n";
        assert_eq!(first_day(source), [vec!["!4294967295, 1-4294967295"]]);
    }

    #[test]
    fn a_line_with_no_set_lists_has_one_current_variation_with_no_sets() {
        let source = "# Base\n## Heavy\nKeg Load\n";
        assert_eq!(first_day(source), [vec!["!"]]);
    }

    #[test]
    fn section_wide_values_apply_to_every_set() {
        let source = "# Base\n## Heavy\nKeg Load / 2x5 100kg 30s|? / 90kg 60s\n";
        assert_eq!(
            first_day(source),
            [vec!["!5 90kg 30s rest 60s, 5 90kg 30s rest 60s"]]
        );
    }

    #[test]
    fn a_group_with_no_count_and_reps_has_only_section_wide_values() {
        let source = "# Base\n## Heavy\nKeg Load / 2x5 100kg, 90kg 60s / 1x3, @8\n";
        assert_eq!(
            first_day(source),
            [vec![
                "!5 90kg @8 rest 60s, 5 90kg @8 rest 60s",
                "3 90kg @8 rest 60s"
            ]]
        );
    }

    #[test]
    fn the_current_variation_is_the_first_marked_one_or_else_the_first() {
        let source = "# Base\n## Heavy\nKeg Load / 1x1 / !1x2 / !1x3\nLog Press / 1x1 / 1x2\n";
        assert_eq!(first_day(source), [vec!["1", "!2", "3"], vec!["!1", "2"]]);
    }

    #[test]
    fn a_list_of_more_than_1000_sets_gives_its_first_1000() {
        let source = "# Base\n## Heavy\nKeg Load / 4294967295x8 / 999x1, 5x2 / warmup: 1001x3\n";
        let program = crate::model::Program::from_tree(&crate::parse(source).tree);
        let resolved = crate::resolve(&program, &crate::ExerciseList::default());
        let exercise = &resolved.weeks()[0].days()[0].exercises()[0];
        let lists: Vec<Vec<_>> = (exercise.set_variations().iter())
            .map(|variation| variation.sets().collect())
            .collect();
        assert_eq!(lists.iter().map(Vec::len).collect::<Vec<_>>(), [1000, 1000]);
        assert_eq!(lists[1][998].min_reps(), 1);
        assert_eq!(lists[1][999].min_reps(), 2);
        assert_eq!(exercise.warmup().sets().count(), 1000);
    }

    #[test]
    fn warmup_sets_are_listed_and_the_default_warmup_or_none_lists_none() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / 3x5 100kg / warmup: 1x5 40%, 2x3 50kg 60s\n\
                      Log Press / 3x5 / warmup: none\n\
                      Yoke Walk / 3x5\n";
        let warmups = exercises(source, |exercise| {
            let sets: Vec<_> = exercise
                .warmup()
                .sets()
                .map(|set| described(&set))
                .collect();
            sets.join(", ")
        });
        assert_eq!(
            warmups,
            [vec![vec![
                "5 40%, 3 50kg rest 60s, 3 50kg rest 60s",
                "",
                ""
            ]]]
        );
    }
}
