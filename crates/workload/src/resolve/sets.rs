//! Lists the concrete sets of a resolved exercise: each set of each set
//! variation and of its warmup, with the values that apply to it.
//!
//! # Rules
//!
//! - A set group gives `count` sets, each with the group's reps. **(doc)**
//!   A `+` after the reps makes the last set of the group as many reps as
//!   possible, and only that set.
//! - **(observed)** With a weight and a percentage in a group, the set uses
//!   the weight, in either order.
//! - Of several values of one kind in a group, the last one is used: of two
//!   weights, two percentages with no weight, two RPEs, two labels, or two
//!   set timers. (Our own choice, in line with a later section-wide value
//!   overriding an earlier one.)
//!   **(pending)** Which one upstream uses.
//! - Of a rest and a set timer in a group, the later one gives the rest,
//!   and a timer with `?` gives the default rest. That is how a
//!   section-wide rest combines with a set timer too. (Our own choice.)
//! - A set asks for the load used when the load it uses has `+`, or its
//!   group has `?+`. A group with `?+` and no weight or percentage has no
//!   load. (Our own choice for the details.)
//! - A second count `x` reps in a group is ignored, so `3x3 2x4` gives 3
//!   sets of 3. (Our own choice.)
//!   **(pending)** How upstream reads it.
//! - **(doc)** A percentage stays a percentage, because the resolver knows
//!   no 1RM. In a warmup it is a percentage of the first working set's
//!   weight.
//! - **(doc)** `!` marks the current set variation. Without a mark the
//!   first one is current, and of several marked ones the first marked one
//!   is. (Our own choice for no mark and for several.)
//! - A list of more than 1000 sets, which is an error, gives its first
//!   1000. (Our own choice.)

use super::current;
use crate::{Load, LoadUnit, Modifier, Rpe, SetGroup, SetList};

pub(super) const MAX_SETS: u16 = 1000;

/// A set list of a resolved exercise, with its section-wide values
/// applied: one set variation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetVariation<'a> {
    list: &'a SetList,
    current: bool,
}

impl<'a> SetVariation<'a> {
    /// Whether this is the current set variation: the first one marked
    /// `!`, or the first one when none is marked.
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// The sets, in order. A list of more than 1000 sets, which is an
    /// error, gives its first 1000.
    pub fn sets(&self) -> impl Iterator<Item = ResolvedSet<'a>> + use<'a> {
        sets_of(self.list)
    }
}

/// One set to do, with the values that apply to it.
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
        let mut weight = None;
        let mut percentage = None;
        let mut ask_load = false;
        let mut rpe = None;
        let mut timer = None;
        let mut rest = None;
        let mut auto = false;
        let mut label = None;
        for modifier in group.modifiers() {
            match modifier {
                Modifier::Load(load) if load.unit() == LoadUnit::Percent => percentage = Some(load),
                Modifier::Load(load) => weight = Some(load),
                Modifier::AskLoad => ask_load = true,
                Modifier::Rpe(value) => rpe = Some(value),
                Modifier::Rest(seconds) => rest = Some(*seconds),
                Modifier::Timer(value) => {
                    timer = Some(SetTimer {
                        seconds: value.seconds(),
                        counts_up: value.counts_up(),
                    });
                    rest = value.rest();
                }
                Modifier::Auto => auto = true,
                Modifier::Label(text) => label = Some(text.as_str()),
            }
        }
        let load = weight.or(percentage);
        let reps = group.reps();
        Self {
            min_reps: reps.min(),
            max_reps: reps.max(),
            amrap: reps.is_amrap(),
            load,
            asks_load: ask_load || load.is_some_and(Load::asks),
            rpe,
            timer,
            rest,
            auto,
            label,
        }
    }

    /// The reps, or the low end of a range.
    pub fn min_reps(&self) -> u32 {
        self.min_reps
    }

    /// The high end of a range of reps.
    pub fn max_reps(&self) -> Option<u32> {
        self.max_reps
    }

    /// Whether the set is done for as many reps as possible.
    pub fn is_amrap(&self) -> bool {
        self.amrap
    }

    /// The weight or percentage of the set.
    pub fn load(&self) -> Option<&'a Load> {
        self.load
    }

    /// Whether the lifter is asked for the load used.
    pub fn asks_load(&self) -> bool {
        self.asks_load
    }

    /// The target RPE.
    pub fn rpe(&self) -> Option<&'a Rpe> {
        self.rpe
    }

    /// The timer of a timed set.
    pub fn timer(&self) -> Option<SetTimer> {
        self.timer
    }

    /// The rest after the set in seconds, or `None` for the default rest.
    pub fn rest(&self) -> Option<u32> {
        self.rest
    }

    /// Whether the set has `auto`.
    pub fn is_auto(&self) -> bool {
        self.auto
    }

    /// The set label, without its parentheses.
    pub fn label(&self) -> Option<&'a str> {
        self.label
    }
}

/// How long a timed set lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetTimer {
    seconds: u32,
    counts_up: bool,
}

impl SetTimer {
    /// How long the set lasts, in seconds.
    pub fn seconds(&self) -> u32 {
        self.seconds
    }

    /// Whether the timer counts up until it is stopped.
    pub fn counts_up(&self) -> bool {
        self.counts_up
    }
}

pub(super) fn variations(lists: &[SetList]) -> Vec<SetVariation<'_>> {
    let current = current(lists, SetList::is_current);
    let lists = lists.iter().enumerate();
    lists
        .map(|(index, list)| SetVariation {
            list,
            current: current == Some(index),
        })
        .collect()
}

pub(super) fn sets_of(list: &SetList) -> impl Iterator<Item = ResolvedSet<'_>> {
    let groups = list.groups().iter();
    let sets = groups.flat_map(|group| {
        let set = ResolvedSet::of(group);
        let last = group.count();
        (1..=last).map(move |number| ResolvedSet {
            amrap: set.amrap && number == last,
            ..set
        })
    });
    sets.take(usize::from(MAX_SETS))
}

#[cfg(test)]
mod tests {
    use super::{ResolvedSet, SetVariation};
    use crate::resolve::tests::exercises;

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
    fn a_group_gives_count_sets_and_only_its_last_set_is_as_many_reps_as_possible() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5+, 2x8-10+, 1x4+ / 0x3, 2x1\nLog Press\n";
        assert_eq!(
            first_day(source),
            [vec!["!5, 5, 5+, 8-10, 8-10+, 4+", "1, 1"], vec![]]
        );
    }

    #[test]
    fn a_weight_is_used_over_a_percentage_in_either_order() {
        let source = "# Base\n## Heavy\nKeg Load / 1x5 100kg 80%, 1x5 80% 100lb, 1x5 70%\n";
        assert_eq!(first_day(source), [vec!["!5 100kg, 5 100lb, 5 70%"]]);
    }

    #[test]
    fn of_several_values_of_one_kind_in_a_group_the_last_is_used() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / 1x5 100kg 110kg @7 @8+ (a) (b) 30s|60s 45s+|90s auto, 1x5 70% 75%\n";
        assert_eq!(
            first_day(source),
            [vec!["!5 110kg @8+ 45s+ rest 90s auto (b), 5 75%"]]
        );
    }

    #[test]
    fn the_later_of_a_rest_and_a_set_timer_gives_the_rest() {
        let source =
            "# Base\n## Heavy\nKeg Load / 1x5 60s 30s|90s, 1x5 30s|90s 60s, 1x5 60s 30s|?\n";
        assert_eq!(
            first_day(source),
            [vec!["!5 30s rest 90s, 5 30s rest 60s, 5 30s"]]
        );
    }

    #[test]
    fn a_set_asks_for_the_load_when_the_load_it_uses_has_a_plus_or_its_group_has_ask_load() {
        let source = "# Base\n## Heavy\nKeg Load / 1x5 100kg+, 1x5 ?+, 1x5 ?+ 80%, 1x5 100kg 80%+, 1x5 80%\n";
        assert_eq!(
            first_day(source),
            [vec!["!5 100kg asks, 5 asks, 5 80% asks, 5 100kg, 5 80%"]]
        );
    }

    #[test]
    fn a_second_count_and_reps_is_ignored() {
        let source = "# Base\n## Heavy\nKeg Load / 3x3 2x4 @8\n";
        assert_eq!(first_day(source), [vec!["!3 @8, 3 @8, 3 @8"]]);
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
