//! Parses set lists, warmup set lists, and section-wide values.
//!
//! # Rules
//!
//! - **(doc)** A set list consists of one or more set groups separated by `,`,
//!   with an optional leading `!` marking the current set variation.
//! - **(observed)** A set group specifies a count `x` reps with modifiers
//!   before or after it in any order; modifiers are preserved in written
//!   order. Which of several modifiers of one kind a set uses is left to the
//!   resolver.
//! - **(observed)** A group with modifiers and no count `x` reps (as in
//!   `3x8, 60s`) is accepted anywhere in the list. Its modifiers are
//!   section-wide values, as if written in a section of their own. An empty
//!   group is an error immediately after the preceding `,`.
//! - **(observed)** A group may contain further count `x` reps items without a
//!   separating `,` (as in `3x3 2x4` or `3x3 2x4 1x5`). The second item is
//!   retained verbatim alongside the group's primary count and reps, leaving
//!   its interpretation to the resolver. Any later item is parsed and dropped.
//! - **(observed)** A `+` may follow a count before its `x`, with whitespace
//!   on either side (as in `5+x8` or `5 + x 8`). After a group's first count
//!   it has no effect. On a second item, a `+` immediately before the `x` is
//!   kept with the item, and the resolver treats it as the group's AMRAP mark.
//!   In a warmup, a `+` after a number is an error at the `+`.
//! - **(doc)** Reps may be written as a range (`min-max`), and a trailing `+`
//!   marks the group's sets as AMRAP (as many reps as possible).
//! - **(observed)** `x` is strictly lowercase, and surrounding whitespace is
//!   ignored. Units are lowercase only. (Our own choice for `lb` and `kg`.)
//! - **(observed)** Whitespace may appear between any two modifiers, around
//!   `x` and `-`, before a `+`, and after `@`, or be omitted altogether (as in
//!   `3x8@8`). A weight or percentage and its unit form a single token, so
//!   `100 lb` is rejected as an error at the unit. Whitespace may come before
//!   the `s` of a rest, as in `60 s`.
//! - **(observed)** `?+` is a single token: `? +` is rejected as an error at
//!   the `?`.
//! - **(observed)** Counts, reps, and seconds must be whole numbers. A decimal
//!   with no weight unit is rejected as an error at its start. A whole number
//!   followed by neither a unit nor `x` (a bare number) is rejected as an
//!   error. When another bare whole number follows it, the error is at that
//!   second number (`3x8 99 5` is an error at the `5`). When the end of the
//!   section, a `,`, or any other number (such as `60s`, `2x5`, or `1.5`)
//!   follows, the error is immediately after the first number. Otherwise the
//!   error is at the text that follows. With a `+` after the number and no
//!   `x`, the error is immediately after the `+`, unless a bare whole number
//!   follows (the error is at that number) or one of `!`, `)`, `[`, `]`, `{`,
//!   `|`, or `}` does (the error is at that character).
//!   Values exceeding 4294967295 (`u32::MAX`) are rejected as errors. (Our own
//!   choice.)
//! - **(observed)** After an `@`, after the `x` of a count, and after the `-`
//!   of a rep range, a weight, a percentage, or a set timer is an error
//!   immediately after that character, and so is a decimal after `x` or `-`.
//!   One of `!`, `)`, `[`, `]`, `{`, `|`, or `}` there is an error at that
//!   character.
//! - **(observed)** A weight or percentage may have a sign immediately before
//!   its number. A `-` makes it negative (`-0kg` is `0kg`). A `+` prompts for
//!   the weight used, like a `+` after the unit, except in a warmup, where it
//!   has no effect. So `2x9+5kg` and `2x9 +5kg` contain a weight and no AMRAP
//!   mark, `2x9 + 5kg` is AMRAP followed by a weight, and `2x9 -5` is a rep
//!   range. The `-` of a range followed by whitespace and a weight (as in
//!   `2x9 - 5kg`) is an error immediately after the `-`.
//! - **(observed)** After a `,`, text that can't start a set group is
//!   classified by its first token: a decimal with no weight unit, a word, or
//!   a single character. One of `!`, `(`, `)`, `[`, `]`, `{`, `|`, or `}` is
//!   an error at that character. A `,` is an error immediately after the
//!   preceding `,`. Any other token is an error at the token when the rest of
//!   the list parses without it, and immediately after the `,` otherwise. The
//!   first group of a warmup follows the same rule, with the `:` in place of
//!   the `,`. Later in a group, text that can't be parsed is an error where
//!   it starts.
//! - **(doc)** Supported modifiers:
//!   - a weight with `lb` or `kg`, or a percentage of 1RM with `%`, each with
//!     an optional `+` to prompt for the weight used;
//!     **(observed)** weights and percentages may be decimals;
//!   - `?+`, to prompt for the weight used when none is specified;
//!   - `@` followed by an RPE, with an optional `+` to log the RPE reached;
//!     **(observed)** the RPE may be a decimal, and `@+` (with optional
//!     whitespace between) logs the RPE reached without setting a target;
//!   - a duration in seconds with `s`, specifying the rest period;
//!   - a set timer `seconds|rest`, where `rest` is a duration in seconds or
//!     `?` to retain the default rest, and a `+` after the timer's seconds
//!     makes it count up;
//!     **(observed)** a set timer contains no whitespace. A `+` not directly
//!     followed by `|` (as in `30s+` or `30s+ |60s`) is rejected as an error
//!     at the `+`. A `|` not directly followed by `?` or by a whole number
//!     and `s` (as in `30s|60` or `30s| 60s`) is rejected as an error at the
//!     `|`. A `+` or `|` after whitespace (as in `30s |60s`) isn't part of a
//!     set timer, and is rejected as an error where it appears;
//!   - `auto`. Longer words starting with `auto` (such as `automatic`) are
//!     rejected as errors at the start of the word. **(observed)**
//!   - a parenthesized set label. Its length is validated later rather than
//!     during parsing.
//!     **(observed)** The whitespace just inside the parentheses isn't part of
//!     the label, and a label with no other text is rejected as an error at
//!     its `)`. A label can't contain `(`, `/`, `{`, `}`, `[`, `]`, `!`, `|`,
//!     or `#`. A label stopped by `/`, `{`, `}`, `[`, `]`, `!`, or `|` is
//!     rejected as an error at that character. A label stopped by `(`, by
//!     `#`, or by the end of the line is rejected as an error where its text
//!     ends, before any whitespace and line continuation. A `/` with nothing
//!     but whitespace after it counts as the end of the line. A `\` directly
//!     after another label character is label text, unless it ends its line.
//!     A `\` that ends its line leaves the label unclosed: the error is
//!     immediately after the `\` when it directly follows the label's text,
//!     and where the text ends otherwise. A `\` at the start of the label or
//!     after whitespace is rejected as an error at the `\`.
//! - Line continuations are treated as whitespace; the exercise layer reports
//!   any misplaced `\`. An error at the end of a continued section is reported
//!   at its `\` as the end of that line. (Our own choice.)
//! - **(doc)** Section-wide values specify a rest period, weight, percentage,
//!   or RPE applying to every set on the line, using the same syntax as set
//!   group modifiers. **(observed)** A set timer and `auto` are section-wide
//!   values too. `?+` and a set label are accepted: a label has no effect, and
//!   `?+` counts only beside a section-wide weight or percentage (see below). A
//!   leading `!` is accepted and skipped. A `,` separates parts, each kept as a
//!   group of its own, and must have a value on each side. A bare number
//!   produces an error after it. After the `!` or a `,`, a part with no value
//!   is an error immediately after the `!` or `,`, before any whitespace, and
//!   so is text that can't start a value. The error moves to that text when
//!   it's one of `!`, `)`, `[`, `]`, `{`, `|`, or `}`, or when the rest of the
//!   section parses without it (a `!` in the rest doesn't parse). **(pending)**
//!   Upstream sometimes reports the text itself when only part of the rest
//!   parses (open question 91).
//! - **(observed)** A set uses the first modifier of each kind in its group:
//!   the first weight, the first percentage, the first RPE, the first set
//!   timer, the first rest, and the first label. The weight is used over the
//!   percentage, whichever comes first. With a set timer in the group, the
//!   rest is the set timer's, a `?` included, and a rest written alone is
//!   dropped. The set prompts for the weight used when the first weight or
//!   the first percentage has a `+`, or when the group contains `?+`.
//! - **(observed)** The section-wide sections of one line are combined. Each
//!   comma-separated part of a section counts as a section here, as does a
//!   set group with no count and reps, and each supplies values the way a
//!   set group does. The first section that supplies a weight, a percentage,
//!   a set timer, or a rest determines that value, and the weight is still
//!   used over the percentage. Only the first section determines whether to
//!   prompt for the weight used. `auto` in any section applies. The RPE comes
//!   from the first section whose RPE has a number, and it's logged when the
//!   first `@` among the sections has a `+`. When no section's RPE has a
//!   number, no RPE is applied.
//! - **(observed)** Section-wide values replace those of every set group on
//!   the line, wherever their sections are written. A section-wide weight or
//!   percentage replaces a group's weight, percentage, and prompt together.
//!   A section-wide RPE replaces the RPE and its `+`. A section-wide set
//!   timer replaces the timer's seconds and its count-up `+`. A section-wide
//!   rest replaces the rest, also that of a set timer; a set timer with `?`
//!   leaves the group's rest as it is.
//! - **(doc)** A warmup set list uses set list syntax without RPE; its sets
//!   may specify a weight, a percentage, and a rest time.
//!   **(observed)** A warmup set contains reps, at most one weight or
//!   percentage, and at most one rest, in any order. The reps are a count `x`
//!   reps or a bare number, which is one set of that many reps (`0`
//!   included). A weight or percentage with no reps is one set of one rep. A
//!   rest with no reps is an error at the rest. A rep range, a `+` after the
//!   reps or after the weight, `?+`, `auto`, a label, and an `@` are rejected
//!   as errors where they appear, and a set timer at its start. A second
//!   count `x` reps or bare number, a second weight or percentage, and a
//!   second rest are rejected as errors at the start of the set group. A
//!   leading `!` is rejected as an error at the `!`.
//! - **(doc)** `%` denotes a percentage whose base depends on context: 1RM in
//!   a working set group or section-wide override, and the first working set's
//!   weight in a warmup. That distinction is left to the resolver.
//! - Formatting set lists and modifiers produces text that parses back to an
//!   equal value. (Our own choice.)

use crate::scan::{
    Cursor, Number, NumberExpected, STANDALONE, SyntaxError, Trimmed, Uncompared, is_space,
    is_space_or_continuation, is_word_character,
};
use std::fmt;
use std::mem;
use std::ops::Range;

/// The characters that start nothing in a set list. An error for text that
/// starts with one is always at that character.
const STRAY: [char; 7] = ['!', ')', '[', ']', '{', '|', '}'];

/// Syntax elements expected by the set list parser when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetsExpected {
    /// A valid element within a set group.
    SetItem,
    /// `x` or a measurement unit following a number in a set group.
    CountOrUnit,
    /// The required count `x` reps specification in a set group.
    CountAndReps,
    /// An RPE number following `@`, where a `+` alone is also accepted.
    RpeValue,
    /// A `+` directly following `?`.
    AskLoad,
    /// Text inside the parentheses of a set label.
    SetLabelText,
    /// A closing `)` for a parenthesized set label.
    SetLabelEnd,
    /// A `|` separating a rest time after a count-up `+`.
    RestAfterCountUp,
    /// A rest duration or `?` following the `|` of a set timer.
    TimerRest,
    /// A valid element within a warmup set group.
    WarmupItem,
    /// At most one count `x` reps, one load, and one rest in a warmup set.
    WarmupOnce,
    /// A section-wide modifier (excluding count `x` reps).
    SectionWideValue,
    /// A measurement unit following a number in section-wide values.
    Unit,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `sets.set-item`.
    SetsExpected {
        SetItem => "sets.set-item",
        CountOrUnit => "sets.count-or-unit",
        CountAndReps => "sets.count-and-reps",
        RpeValue => "sets.rpe-value",
        AskLoad => "sets.ask-load",
        SetLabelText => "sets.set-label-text",
        SetLabelEnd => "sets.set-label-end",
        RestAfterCountUp => "sets.rest-after-count-up",
        TimerRest => "sets.timer-rest",
        WarmupItem => "sets.warmup-item",
        WarmupOnce => "sets.warmup-once",
        SectionWideValue => "sets.section-wide-value",
        Unit => "sets.unit",
    }
}

impl fmt::Display for SetsExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SetItem => "count `x` reps, a weight, `@` RPE, a time, `auto`, or a set label",
            Self::CountOrUnit => "`x`, `lb`, `kg`, `%`, or `s` after the number",
            Self::CountAndReps => "count `x` reps in the set group",
            Self::RpeValue => "an RPE number after `@`",
            Self::AskLoad => "`+` directly after `?`",
            Self::SetLabelText => "text in the set label",
            Self::SetLabelEnd => "`)` to close the set label",
            Self::RestAfterCountUp => "`|` and a rest time directly after the count-up `+`",
            Self::TimerRest => "a rest time in seconds or `?` directly after `|`",
            Self::WarmupItem => "count `x` reps, a weight, or a rest time",
            Self::WarmupOnce => "one count `x` reps, one weight, and one rest time in a warmup set",
            Self::SectionWideValue => "a weight, `@` RPE, a time, `auto`, or a set label",
            Self::Unit => "`lb`, `kg`, `%`, or `s` after the number",
        })
    }
}

/// A section of one or more set groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetList {
    current: bool,
    groups: Vec<SetGroup>,
    wide: Vec<Vec<Modifier>>,
    wide_spans: Uncompared<Vec<Vec<Range<usize>>>>,
}

impl SetList {
    /// Whether a leading `!` marks this as the current set variation.
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// The set groups in written order (guaranteed non-empty).
    pub fn groups(&self) -> &[SetGroup] {
        &self.groups
    }

    /// The modifiers of each group that has no count and reps, in written
    /// order. Each group supplies section-wide values, as if written in a
    /// section of its own.
    pub fn section_wide(&self) -> &[Vec<Modifier>] {
        &self.wide
    }

    pub(crate) fn section_wide_spans(&self) -> &[Vec<Range<usize>>] {
        &self.wide_spans.0
    }
}

impl fmt::Display for SetList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let current = if self.current { "!" } else { "" };
        let mut groups: Vec<_> = self.groups.iter().map(SetGroup::to_string).collect();
        groups.extend(self.wide.iter().map(|group| spaced(group)));
        write!(f, "{current}{}", groups.join(", "))
    }
}

/// Section-wide modifiers applying to every set on the line (guaranteed
/// non-empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overrides {
    groups: Vec<Vec<Modifier>>,
    spans: Uncompared<Vec<Vec<Range<usize>>>>,
}

impl Overrides {
    /// The modifiers in written order, one group for each part between commas
    /// (every group is non-empty). Each group supplies its values as if written
    /// in a section of its own.
    pub fn groups(&self) -> &[Vec<Modifier>] {
        &self.groups
    }

    pub(crate) fn spans(&self) -> &[Vec<Range<usize>>] {
        &self.spans.0
    }
}

impl fmt::Display for Overrides {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let groups: Vec<_> = self.groups.iter().map(|group| spaced(group)).collect();
        f.write_str(&groups.join(", "))
    }
}

fn spaced(modifiers: &[Modifier]) -> String {
    let modifiers: Vec<_> = modifiers.iter().map(Modifier::to_string).collect();
    modifiers.join(" ")
}

pub(crate) struct Picked<'a> {
    pub(crate) weight: Option<&'a Load>,
    pub(crate) percentage: Option<&'a Load>,
    pub(crate) asks: bool,
    pub(crate) rpe: Option<&'a Rpe>,
    pub(crate) timer: Option<Timer>,
    pub(crate) auto: bool,
    pub(crate) label: Option<&'a str>,
    lone_rest: Option<u32>,
}

impl<'a> Picked<'a> {
    pub(crate) fn of(modifiers: &'a [Modifier]) -> Self {
        let mut picked = Self {
            weight: None,
            percentage: None,
            asks: false,
            rpe: None,
            timer: None,
            auto: false,
            label: None,
            lone_rest: None,
        };
        for modifier in modifiers {
            match modifier {
                Modifier::Load(load) if load.unit == LoadUnit::Percent => {
                    picked.percentage.get_or_insert(load);
                }
                Modifier::Load(load) => {
                    picked.weight.get_or_insert(load);
                }
                Modifier::AskLoad => picked.asks = true,
                Modifier::Rpe(rpe) => {
                    picked.rpe.get_or_insert(rpe);
                }
                Modifier::Rest(seconds) => {
                    picked.lone_rest.get_or_insert(*seconds);
                }
                Modifier::Timer(timer) => {
                    picked.timer.get_or_insert(*timer);
                }
                Modifier::Auto => picked.auto = true,
                Modifier::Label(label) => {
                    picked.label.get_or_insert(label);
                }
            }
        }
        let loads = [picked.weight, picked.percentage];
        picked.asks |= loads.into_iter().flatten().any(|load| load.ask);
        picked
    }

    pub(crate) fn load(&self) -> Option<&'a Load> {
        self.weight.or(self.percentage)
    }

    pub(crate) fn rest(&self) -> Option<u32> {
        self.timer.map_or(self.lone_rest, |timer| timer.rest)
    }
}

pub(crate) struct SectionWideValues {
    load: Option<Load>,
    rpe: Option<Rpe>,
    timer: Option<Timer>,
    rest: Option<u32>,
    auto: bool,
}

impl SectionWideValues {
    pub(crate) fn new<'a>(sections: impl Iterator<Item = &'a [Modifier]>) -> Self {
        let sections: Vec<_> = sections.map(Picked::of).collect();
        let asks = sections.first().is_some_and(|section| section.asks);
        let weight = sections.iter().find_map(|section| section.weight);
        let percentage = sections.iter().find_map(|section| section.percentage);
        Self {
            load: weight.or(percentage).map(|load| Load {
                ask: asks,
                ..load.clone()
            }),
            rpe: section_wide_rpe(&sections),
            timer: sections.iter().find_map(|section| section.timer),
            rest: sections.iter().find_map(Picked::rest),
            auto: sections.iter().any(|section| section.auto),
        }
    }

    /// Gives every group these values in place of its own.
    pub(crate) fn apply(&self, lists: &mut [SetList]) {
        for group in lists.iter_mut().flat_map(|list| &mut list.groups) {
            group.modifiers = self.over(&Picked::of(&group.modifiers));
        }
    }

    /// Gives every group the values among these that it doesn't have itself.
    pub(crate) fn fill(&self, lists: &mut [SetList]) {
        for group in lists.iter_mut().flat_map(|list| &mut list.groups) {
            group.modifiers = self.under(&Picked::of(&group.modifiers));
        }
    }

    fn under(&self, group: &Picked<'_>) -> Vec<Modifier> {
        let wide = self.load.as_ref();
        let wide_weight = wide.filter(|load| load.unit != LoadUnit::Percent);
        let load = (group.weight.or(wide_weight)).or(group.percentage).or(wide);
        let load = match load {
            Some(load) => Some(Modifier::Load(Load {
                ask: group.asks,
                ..load.clone()
            })),
            None => group.asks.then_some(Modifier::AskLoad),
        };
        let rpe = group.rpe.or(self.rpe.as_ref()).cloned();
        let rest = group.rest().or(self.rest);
        let counts_up = self.timer.is_some_and(|timer| timer.count_up);
        let time = match group.timer.or(self.timer) {
            Some(timer) => Some(Modifier::Timer(Timer {
                rest,
                count_up: timer.count_up || counts_up,
                ..timer
            })),
            None => rest.map(Modifier::Rest),
        };
        let auto = (self.auto || group.auto).then_some(Modifier::Auto);
        let label = group.label.map(|label| Modifier::Label(label.to_owned()));
        let modifiers = [load, rpe.map(Modifier::Rpe), time, auto, label];
        modifiers.into_iter().flatten().collect()
    }

    fn over(&self, group: &Picked<'_>) -> Vec<Modifier> {
        let own_load = group.load().map(|load| Load {
            ask: group.asks,
            ..load.clone()
        });
        let load = match self.load.clone().or(own_load) {
            Some(load) => Some(Modifier::Load(load)),
            None => group.asks.then_some(Modifier::AskLoad),
        };
        let rpe = self.rpe.as_ref().or(group.rpe).cloned();
        let rest = self.rest.or(group.rest());
        let time = match self.timer.or(group.timer) {
            Some(timer) => Some(Modifier::Timer(Timer { rest, ..timer })),
            None => rest.map(Modifier::Rest),
        };
        let auto = (self.auto || group.auto).then_some(Modifier::Auto);
        let label = group.label.map(|label| Modifier::Label(label.to_owned()));
        let modifiers = [load, rpe.map(Modifier::Rpe), time, auto, label];
        modifiers.into_iter().flatten().collect()
    }
}

/// The RPE that sections apply to every set: the value of the first section
/// that has one, logged when the first `@` among the sections has a `+`.
fn section_wide_rpe(sections: &[Picked<'_>]) -> Option<Rpe> {
    let mut written = sections.iter().filter_map(|section| section.rpe);
    let log = written.clone().next().is_some_and(|rpe| rpe.log);
    let value = written.find_map(|rpe| rpe.value.clone())?;
    Some(Rpe {
        value: Some(value),
        log,
    })
}

/// A group of sets sharing the same rep scheme and modifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetGroup {
    count: u32,
    reps: Reps,
    second: Option<(u32, bool, Reps)>,
    modifiers: Vec<Modifier>,
    spans: Uncompared<GroupSpans>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct GroupSpans {
    pub(crate) group: Range<usize>,
    pub(crate) count_and_reps: Range<usize>,
    pub(crate) modifiers: Vec<Range<usize>>,
}

impl SetGroup {
    /// The number of sets in the group.
    pub fn count(&self) -> u32 {
        self.count
    }

    /// The rep scheme for each set.
    pub fn reps(&self) -> Reps {
        self.reps
    }

    /// A second count `x` reps written in the same group without a separating
    /// `,` (as in `3x3 2x4`), as written. The resolver decides what it does to
    /// the group's reps.
    pub fn second_count_and_reps(&self) -> Option<(u32, Reps)> {
        self.second.map(|(count, _, reps)| (count, reps))
    }

    /// Whether a `+` is written immediately before the `x` of the second count
    /// `x` reps (as in `3x3 2+x4`).
    pub fn second_count_is_marked(&self) -> bool {
        self.second.is_some_and(|(_, marked, _)| marked)
    }

    /// The group's modifiers in written order.
    pub fn modifiers(&self) -> &[Modifier] {
        &self.modifiers
    }

    pub(crate) fn spans(&self) -> &GroupSpans {
        &self.spans.0
    }
}

/// Formats the count and reps first, followed by any modifiers in written
/// order.
impl fmt::Display for SetGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let second = self.second.map_or(String::new(), |(count, marked, reps)| {
            format!(" {count}{}x{reps}", plus(marked))
        });
        let modifiers: String = self
            .modifiers
            .iter()
            .map(|modifier| format!(" {modifier}"))
            .collect();
        write!(f, "{}x{}{second}{modifiers}", self.count, self.reps)
    }
}

/// The rep specification for each set in a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reps {
    pub(crate) min: u32,
    pub(crate) max: Option<u32>,
    pub(crate) amrap: bool,
}

impl Reps {
    fn exactly(reps: u32) -> Self {
        Self {
            min: reps,
            max: None,
            amrap: false,
        }
    }

    /// The target reps, or the lower bound of a rep range.
    pub fn min(&self) -> u32 {
        self.min
    }

    /// The upper bound of a rep range, if specified.
    pub fn max(&self) -> Option<u32> {
        self.max
    }

    /// Whether a trailing `+` marks the sets as AMRAP (as many reps as
    /// possible).
    pub fn is_amrap(&self) -> bool {
        self.amrap
    }
}

impl fmt::Display for Reps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let max = self.max.map_or(String::new(), |max| format!("-{max}"));
        write!(f, "{}{max}{}", self.min, plus(self.amrap))
    }
}

/// A modifier applying to every set in a group.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modifier {
    /// A weight or percentage load.
    Load(Load),
    /// `?+`: prompt for the weight used without specifying a default.
    AskLoad,
    /// `@` followed by a rate of perceived exertion, or by a `+` alone.
    Rpe(Rpe),
    /// A rest period in seconds.
    Rest(u32),
    /// A set timer specifying the set duration and subsequent rest.
    Timer(Timer),
    /// The `auto` modifier.
    Auto,
    /// A parenthesized set label (stored without the surrounding parentheses
    /// and the whitespace just inside them).
    Label(String),
}

impl fmt::Display for Modifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(load) => load.fmt(f),
            Self::AskLoad => f.write_str("?+"),
            Self::Rpe(rpe) => rpe.fmt(f),
            Self::Rest(seconds) => write!(f, "{seconds}s"),
            Self::Timer(timer) => timer.fmt(f),
            Self::Auto => f.write_str("auto"),
            Self::Label(label) => write!(f, "({label})"),
        }
    }
}

/// A weight or percentage load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Load {
    amount: Decimal,
    unit: LoadUnit,
    ask: bool,
}

impl Load {
    pub(crate) fn new(amount: Decimal, unit: LoadUnit, ask: bool) -> Self {
        Self { amount, unit, ask }
    }

    /// The numeric magnitude of the load.
    pub fn amount(&self) -> &Decimal {
        &self.amount
    }

    /// The unit of measurement.
    pub fn unit(&self) -> LoadUnit {
        self.unit
    }

    /// Whether a trailing `+` prompts for the weight used.
    pub fn asks(&self) -> bool {
        self.ask
    }
}

impl fmt::Display for Load {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}{}", self.amount, self.unit, plus(self.ask))
    }
}

/// The unit of measurement for a load or progression increment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoadUnit {
    /// Pounds (`lb`).
    Pounds,
    /// Kilograms (`kg`).
    Kilograms,
    /// Percentage (`%`). Its reference value depends on context: 1RM in a set
    /// group, the first working set's weight in a warmup, and the current
    /// weight in a progression increment.
    Percent,
}

impl LoadUnit {
    pub(crate) const ALL: [Self; 3] = [Self::Pounds, Self::Kilograms, Self::Percent];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pounds => "lb",
            Self::Kilograms => "kg",
            Self::Percent => "%",
        }
    }
}

impl fmt::Display for LoadUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A rate of perceived exertion (RPE).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rpe {
    pub(crate) value: Option<Decimal>,
    pub(crate) log: bool,
}

impl Rpe {
    /// The numeric RPE value, or `None` for `@+`, which logs the RPE reached
    /// without setting a target.
    pub fn value(&self) -> Option<&Decimal> {
        self.value.as_ref()
    }

    /// Whether a trailing `+` prompts to log the RPE reached.
    pub fn logs(&self) -> bool {
        self.log
    }
}

impl fmt::Display for Rpe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.value.as_ref().map_or("", Decimal::as_str);
        write!(f, "@{value}{}", plus(self.log))
    }
}

/// A set timer specifying set duration and post-set rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timer {
    pub(crate) seconds: u32,
    pub(crate) count_up: bool,
    pub(crate) rest: Option<u32>,
}

impl Timer {
    /// The duration of each set, in seconds.
    pub fn seconds(&self) -> u32 {
        self.seconds
    }

    /// Whether `+` configures the timer to count up until stopped.
    pub fn counts_up(&self) -> bool {
        self.count_up
    }

    /// The rest duration in seconds, or `None` for `?` (retaining the default
    /// rest).
    pub fn rest(&self) -> Option<u32> {
        self.rest
    }
}

impl fmt::Display for Timer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rest = self
            .rest
            .map_or_else(|| "?".to_owned(), |rest| format!("{rest}s"));
        write!(f, "{}s{}|{rest}", self.seconds, plus(self.count_up))
    }
}

/// A decimal number preserved as written (such as `72.5` or `-2.5`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Decimal {
    text: String,
}

impl Decimal {
    pub(crate) fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
        }
    }

    /// The raw decimal text as written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The numeric value parsed as an `f64`.
    pub fn to_f64(&self) -> f64 {
        self.text
            .parse()
            .expect("a decimal is an optional `-`, digits and an optional fraction")
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

fn plus(on: bool) -> &'static str {
    if on { "+" } else { "" }
}

pub(crate) fn parse(c: &mut Cursor<'_>) -> Result<SetList, SyntaxError> {
    let current = c.eat("!");
    let (groups, wide) = groups(c, Place::SetList, Unreadable::AtItsText)?;
    let (wide, wide_spans) = wide.into_iter().unzip();
    Ok(SetList {
        current,
        groups,
        wide,
        wide_spans: Uncompared(wide_spans),
    })
}

pub(crate) fn warmup(c: &mut Cursor<'_>, after_colon: usize) -> Result<SetList, SyntaxError> {
    let (groups, wide) = groups(c, Place::Warmup, Unreadable::After(after_colon, true))?;
    let (wide, wide_spans) = wide.into_iter().unzip();
    Ok(SetList {
        current: false,
        groups,
        wide,
        wide_spans: Uncompared(wide_spans),
    })
}

pub(crate) fn overrides(c: &mut Cursor<'_>) -> Result<Overrides, SyntaxError> {
    c.skip_whitespace_and_continuations();
    let after_mark = c.eat("!").then_some(c.pos());
    section_wide_parts(c, after_mark, false)
}

/// Parses the comma-separated parts of a section-wide section. `after` is
/// the position just past a leading `!`. A probe only answers whether the
/// parts parse, so it skips the work of placing an error.
fn section_wide_parts(
    c: &mut Cursor<'_>,
    mut after: Option<usize>,
    probing: bool,
) -> Result<Overrides, SyntaxError> {
    let end = c.pos() + c.rest().len();
    let mut groups = Vec::new();
    let mut group = Vec::new();
    let mut spans = Vec::new();
    let mut group_spans = Vec::new();
    loop {
        c.skip_whitespace_and_continuations();
        let start = c.pos();
        let after_separator = after.take();
        let unreadable = unreadable_token(c, Place::SectionWide).zip(after_separator);
        let modifier = section_wide_value(c).map_err(|error| match unreadable {
            Some((token, separator_end)) if error.start == start && !probing => {
                let text = &c.text()[start..end];
                let mut rest = Cursor::new(c.text(), start + token, end);
                rest.skip_whitespace_and_continuations();
                let parses = !text.starts_with(',')
                    && !rest.rest().is_empty()
                    && section_wide_parts(&mut rest, None, true).is_ok();
                if text.starts_with(STANDALONE) || parses {
                    return error;
                }
                SyntaxError {
                    start: separator_end,
                    end: separator_end,
                    ..error
                }
            }
            _ => error,
        })?;
        match modifier {
            Some(modifier) => {
                group.push(modifier);
                group_spans.push(c.read_since(start));
            }
            None if after_separator.is_some() || group.is_empty() => {
                // A part with no value is an error immediately after its
                // separator.
                let error = c.error(SetsExpected::SectionWideValue);
                return Err(SyntaxError {
                    start: after_separator.unwrap_or(error.start),
                    end: after_separator.unwrap_or(error.end),
                    ..error
                });
            }
            None => {
                groups.push(group);
                spans.push(group_spans);
                return Ok(Overrides {
                    groups,
                    spans: Uncompared(spans),
                });
            }
        }
        c.skip_whitespace_and_continuations();
        if c.eat(",") {
            groups.push(mem::take(&mut group));
            spans.push(mem::take(&mut group_spans));
            after = Some(c.pos());
        }
    }
}

fn section_wide_value(c: &mut Cursor<'_>) -> Result<Option<Modifier>, SyntaxError> {
    let sign = sign(c);
    let Some(number) = c.number() else {
        return unmeasured(c, Place::SectionWide);
    };
    match measured(c, &number, sign, Place::SectionWide)? {
        Measured::Modifier(modifier) => Ok(Some(modifier)),
        Measured::Bare(_) => {
            let plus = eat_plus(c);
            c.skip_whitespace_and_continuations();
            Err(bare_number(c, &number, plus, SetsExpected::Unit))
        }
    }
}

pub(crate) fn load_unit(c: &mut Cursor<'_>) -> Option<LoadUnit> {
    LoadUnit::ALL.into_iter().find(|unit| c.eat(unit.as_str()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    SetList,
    Warmup,
    SectionWide,
}

impl Place {
    fn expected(self) -> SetsExpected {
        match self {
            Self::SetList => SetsExpected::SetItem,
            Self::Warmup => SetsExpected::WarmupItem,
            Self::SectionWide => SetsExpected::SectionWideValue,
        }
    }
}

type WideParts = Vec<(Vec<Modifier>, Vec<Range<usize>>)>;

fn groups(
    c: &mut Cursor<'_>,
    place: Place,
    mut unreadable: Unreadable,
) -> Result<(Vec<SetGroup>, WideParts), SyntaxError> {
    let mut groups = Vec::new();
    let mut wide = Vec::new();
    let end = c.pos() + c.rest().len();
    loop {
        c.skip_whitespace_and_continuations();
        let group_start = c.pos();
        let token = unreadable_token(c, place);
        match group(c, place) {
            Ok(Group::Sets(group)) => groups.push(group),
            Ok(Group::Modifiers(modifiers, spans)) => wide.push((modifiers, spans)),
            Err(error) => {
                let (Unreadable::After(before, or_a_word), Some(token)) = (unreadable, token)
                else {
                    return Err(error);
                };
                let rest = Cursor::new(c.text(), group_start + token, end);
                let text = &c.text()[group_start..end];
                let at_its_text = text.starts_with(STANDALONE)
                    || !text.starts_with(',') && parses(rest, place, or_a_word);
                if at_its_text || error.start != group_start {
                    return Err(error);
                }
                return Err(SyntaxError {
                    start: before,
                    end: before,
                    ..error
                });
            }
        }
        if !c.eat(",") {
            break;
        }
        if unreadable != Unreadable::Probing {
            unreadable = Unreadable::After(c.pos(), false);
        }
    }
    if groups.is_empty() && unreadable != Unreadable::Probing {
        return Err(c.error(SetsExpected::CountAndReps));
    }
    Ok((groups, wide))
}

/// Where the error is for a group that starts with text that can't start a
/// group.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unreadable {
    /// At the text.
    AtItsText,
    /// Right after the `:` or `,` before the group (at this place), unless the
    /// rest of the list parses without that text. With the flag, a single word
    /// also counts as a rest that parses.
    After(usize, bool),
    /// At the text, for a list that is parsed only to check whether it parses.
    Probing,
}

/// The length of the text at the cursor when no group of the place starts
/// with it: a number with a decimal point and no weight unit, a word, or one
/// other character. It's empty at the end of the text.
fn unreadable_token(c: &Cursor<'_>, place: Place) -> Option<usize> {
    let rest = c.rest();
    if load_ahead(c) {
        return None;
    }
    let mut ahead = Cursor::new(c.text(), c.pos(), c.pos() + rest.len());
    if let Some(number) = ahead.number() {
        let decimal = number.as_str().contains('.');
        return decimal.then_some(number.as_str().len());
    }
    let auto = rest.starts_with("auto") && !rest[4..].starts_with(is_word_character);
    if place != Place::Warmup && (rest.starts_with(['@', '(']) || rest.starts_with("?+") || auto) {
        return None;
    }
    let word = rest
        .find(|character: char| !is_word_character(character))
        .unwrap_or(rest.len());
    let first = rest.chars().next().map_or(0, char::len_utf8);
    Some(word.max(first))
}

/// Whether the rest of a list parses on its own.
fn parses(mut rest: Cursor<'_>, place: Place, or_a_word: bool) -> bool {
    rest.skip_whitespace_and_continuations();
    let text = rest.rest();
    let word = text
        .find(|character: char| !is_word_character(character))
        .unwrap_or(text.len());
    let is_a_word = word > 0
        && !text.starts_with(|c: char| c.is_ascii_digit())
        && text[word..].between_spaces().is_empty();
    if or_a_word && is_a_word {
        return true;
    }
    !text.is_empty()
        && groups(&mut rest, place, Unreadable::Probing).is_ok()
        && rest.rest().is_empty()
}

/// Whether a weight is at the cursor: a number with an optional sign
/// immediately before it and a weight unit immediately after it.
pub(crate) fn load_ahead(c: &Cursor<'_>) -> bool {
    let rest = c.rest();
    let signed = usize::from(rest.starts_with(['-', '+']));
    let mut ahead = Cursor::new(c.text(), c.pos() + signed, c.pos() + rest.len());
    ahead.number().is_some() && load_unit(&mut ahead).is_some()
}

/// Whether a sign is at the cursor with a weight immediately after it.
fn signed_load_ahead(c: &Cursor<'_>) -> bool {
    c.rest().starts_with(['-', '+']) && load_ahead(c)
}

/// Eats the sign of a weight.
fn sign(c: &mut Cursor<'_>) -> Option<char> {
    let sign = c.peek().filter(|_| signed_load_ahead(c))?;
    c.advance(1);
    Some(sign)
}

/// Eats a `+` that isn't the sign of a weight.
fn eat_plus(c: &mut Cursor<'_>) -> bool {
    !signed_load_ahead(c) && c.eat("+")
}

/// One group of a set list.
enum Group {
    Sets(SetGroup),
    Modifiers(Vec<Modifier>, Vec<Range<usize>>),
}

fn group(c: &mut Cursor<'_>, place: Place) -> Result<Group, SyntaxError> {
    c.skip_whitespace_and_continuations();
    let group_start = c.pos();
    let mut sets = Vec::new();
    let mut modifiers = Vec::new();
    let mut spans = GroupSpans::default();
    loop {
        c.skip_whitespace_and_continuations();
        let start = c.pos();
        let sign = sign(c);
        let modifier = match c.number() {
            Some(number) => match measured(c, &number, sign, place)? {
                Measured::Modifier(modifier) => modifier,
                Measured::Bare(count) => {
                    let plus = c.pos();
                    if eat_plus(c) {
                        if place == Place::Warmup {
                            return Err(c.error_at(plus, place.expected()));
                        }
                        c.skip_whitespace_and_continuations();
                    }
                    let marked = c.pos() == plus + 1;
                    let reps = if c.eat("x") {
                        Some(reps(c, place)?)
                    } else {
                        None
                    };
                    if place == Place::Warmup && !sets.is_empty() {
                        return Err(c.error_at(group_start, SetsExpected::WarmupOnce));
                    }
                    let set = match reps {
                        Some(reps) => (count, marked, reps),
                        None if place == Place::Warmup => (1, false, Reps::exactly(count)),
                        None => {
                            let expected = SetsExpected::CountOrUnit;
                            return Err(bare_number(c, &number, c.pos() > plus, expected));
                        }
                    };
                    if sets.is_empty() {
                        spans.count_and_reps = c.read_since(start);
                    }
                    sets.push(set);
                    continue;
                }
            },
            None => match unmeasured(c, place)? {
                Some(modifier) => modifier,
                None => break,
            },
        };
        spans.modifiers.push(c.read_since(start));
        modifiers.push(modifier);
    }
    spans.group = c.read_since(group_start);
    if place == Place::Warmup && !is_one_load_and_one_rest(&modifiers) {
        return Err(c.error_at(group_start, SetsExpected::WarmupOnce));
    }
    let weighted = (modifiers.iter()).any(|modifier| matches!(modifier, Modifier::Load(_)));
    let mut sets = sets.into_iter();
    let Some((count, _, reps)) = sets.next() else {
        return match place {
            Place::SetList if !modifiers.is_empty() => {
                Ok(Group::Modifiers(modifiers, spans.modifiers))
            }
            Place::Warmup if weighted => Ok(Group::Sets(SetGroup {
                count: 1,
                reps: Reps::exactly(1),
                second: None,
                modifiers,
                spans: Uncompared(spans),
            })),
            _ => Err(c.error_at(group_start, SetsExpected::CountAndReps)),
        };
    };
    Ok(Group::Sets(SetGroup {
        count,
        reps,
        second: sets.next(),
        modifiers,
        spans: Uncompared(spans),
    }))
}

fn is_one_load_and_one_rest(modifiers: &[Modifier]) -> bool {
    let count = |kind: fn(&Modifier) -> bool| modifiers.iter().filter(|m| kind(m)).count();
    count(|modifier| matches!(modifier, Modifier::Load(_))) <= 1
        && count(|modifier| matches!(modifier, Modifier::Rest(_))) <= 1
}

fn unmeasured(c: &mut Cursor<'_>, place: Place) -> Result<Option<Modifier>, SyntaxError> {
    let modifier = if c.peek().is_none() || place != Place::SectionWide && c.peek() == Some(',') {
        return Ok(None);
    } else if place == Place::Warmup {
        return Err(c.error(place.expected()));
    } else if c.eat("@") {
        let after_at = c.pos();
        c.skip_whitespace_and_continuations();
        if c.rest().starts_with(STRAY) {
            return Err(c.error(SetsExpected::RpeValue));
        }
        if one_token_measure_ahead(c) || signed_load_ahead(c) {
            return Err(c.error_at(after_at, SetsExpected::RpeValue));
        }
        let value = c.number().map(|value| Decimal::new(value.as_str()));
        c.skip_whitespace_and_continuations();
        let log = eat_plus(c);
        if value.is_none() && !log {
            return Err(c.error_at(after_at, SetsExpected::RpeValue));
        }
        Modifier::Rpe(Rpe { value, log })
    } else if c.eat("?+") {
        Modifier::AskLoad
    } else if c.peek() == Some('?') {
        return Err(c.error(SetsExpected::AskLoad));
    } else if c.peek() == Some('(') {
        label(c)?
    } else if c.rest().starts_with("auto") && !c.rest()[4..].starts_with(is_word_character) {
        c.advance(4);
        Modifier::Auto
    } else {
        return Err(c.error(place.expected()));
    };
    Ok(Some(modifier))
}

const LABEL_STOPS: [char; 10] = ['(', ')', '/', '{', '}', '[', ']', '!', '|', '#'];

fn label(c: &mut Cursor<'_>) -> Result<Modifier, SyntaxError> {
    c.advance(1);
    let inside = c.pos();
    let rest = c.rest();
    let stops = |(at, character): (usize, char)| {
        if character != '\\' {
            return LABEL_STOPS.contains(&character).then_some(at);
        }
        let after = rest[at + 1..].trim_start_matches([' ', '\t', '\r']);
        let ends_line = after.is_empty() || after.starts_with('\n');
        let detached = rest[..at].chars().next_back().is_none_or(is_space);
        (detached || ends_line).then_some(at)
    };
    let stop = rest.char_indices().find_map(stops).unwrap_or(rest.len());
    let stopped = &rest[stop..];
    let text = rest[..stop].between_spaces();
    if stopped.starts_with(')') {
        if text.is_empty() {
            return Err(c.error_at(inside + stop, SetsExpected::SetLabelText));
        }
        c.advance(stop + 1);
        return Ok(Modifier::Label(text.to_owned()));
    }
    let line_ends_after = |skipped: char| {
        let after = stopped.strip_prefix(skipped)?;
        Some(
            after
                .lines()
                .next()
                .unwrap_or_default()
                .between_spaces()
                .is_empty(),
        )
    };
    let ends_line = stopped.is_empty()
        || line_ends_after('\\') == Some(true)
        || stopped
            .strip_prefix('/')
            .is_some_and(|after| after.between_spaces().is_empty());
    let at_text_end = ends_line || stopped.starts_with(['(', '#']);
    let written = rest[..stop].trim_end_matches(is_space_or_continuation);
    let ends_line_after_word =
        stop > 0 && written.len() == stop && line_ends_after('\\') == Some(true);
    if ends_line_after_word {
        let after_backslash = inside + stop + 1;
        return Err(SyntaxError {
            start: after_backslash,
            end: after_backslash,
            expected: SetsExpected::SetLabelEnd.into(),
        });
    }
    let continues = line_ends_after('\\') == Some(true)
        && stopped[1..].split_once('\n').is_none_or(|(_, below)| {
            below.after_spaces().is_empty() || below.after_spaces().starts_with('/')
        });
    let stray_backslash = stopped.starts_with('\\') && !continues;
    let at = if at_text_end && !stray_backslash {
        written.len()
    } else {
        stop
    };
    Err(c.error_at(inside + at, SetsExpected::SetLabelEnd))
}

/// What a number makes with the unit after it.
enum Measured {
    Modifier(Modifier),
    /// A whole number not followed by a unit. The cursor is past any whitespace
    /// after it.
    Bare(u32),
}

fn measured(
    c: &mut Cursor<'_>,
    number: &Number<'_>,
    sign: Option<char>,
    place: Place,
) -> Result<Measured, SyntaxError> {
    if let Some(unit) = load_unit(c) {
        c.skip_whitespace_and_continuations();
        if place == Place::Warmup && c.peek() == Some('+') && !signed_load_ahead(c) {
            return Err(c.error(place.expected()));
        }
        let amount = Decimal::new(number.as_str());
        let amount = if sign == Some('-') && amount.to_f64() != 0.0 {
            Decimal::new(&format!("-{}", number.as_str()))
        } else {
            amount
        };
        let asked = eat_plus(c);
        return Ok(Measured::Modifier(Modifier::Load(Load {
            amount,
            unit,
            ask: asked || sign == Some('+') && place != Place::Warmup,
        })));
    }
    let whole = number.whole()?;
    if c.eat("s") {
        return timer(c, number, whole, place).map(Measured::Modifier);
    }
    c.skip_whitespace_and_continuations();
    if c.eat("s") {
        return Ok(Measured::Modifier(Modifier::Rest(whole)));
    }
    Ok(Measured::Bare(whole))
}

/// The error for a number that no unit and no `x` follows, with or without a
/// `+` after it. The cursor is at the text after it.
///
/// A whole number alone after it is always an error at that number. After a
/// number with no `+`, any other text is an error at that text, unless it's a
/// `,` or another kind of number (such as `60s`, `2x5`, or `1.5`), where the
/// error is immediately after the first number. After a `+`, the error is
/// immediately after the `+`, unless the text is a character that can't start
/// anything.
fn bare_number(
    c: &Cursor<'_>,
    number: &Number<'_>,
    plus: bool,
    expected: SetsExpected,
) -> SyntaxError {
    let rest = c.rest();
    let at_its_text = if rest.starts_with(|digit: char| digit.is_ascii_digit()) {
        whole_number_alone_ahead(c)
    } else if plus {
        rest.starts_with(STRAY)
    } else {
        !rest.is_empty() && !rest.starts_with(',')
    };
    if at_its_text {
        return c.error(expected);
    }
    let written = c.text()[number.end()..c.pos()].trim_end_matches(is_space_or_continuation);
    c.error_at(number.end() + written.len(), expected)
}

/// Whether a whole number is at the cursor with no unit after it, and no `x`
/// that would make it the count of a set group.
fn whole_number_alone_ahead(c: &Cursor<'_>) -> bool {
    let digits = c
        .rest()
        .trim_start_matches(|digit: char| digit.is_ascii_digit());
    let after = digits.trim_start_matches(is_space_or_continuation);
    let after = after.strip_prefix('+').unwrap_or(after);
    let counts = after
        .trim_start_matches(is_space_or_continuation)
        .starts_with('x');
    let measured =
        digits.starts_with(|unit: char| unit.is_ascii_alphabetic() || unit == '%' || unit == '.');
    !counts && !measured
}

/// Whether a weight, a percentage, or a set timer is at the cursor. Each is
/// one token with its number, so the number is no RPE and no reps.
fn one_token_measure_ahead(c: &Cursor<'_>) -> bool {
    let mut ahead = Cursor::new(c.text(), c.pos(), c.pos() + c.rest().len());
    if ahead.number().is_none() {
        return false;
    }
    let timer = ahead
        .rest()
        .strip_prefix('s')
        .is_some_and(|after| after.strip_prefix('+').unwrap_or(after).starts_with('|'));
    timer || load_unit(&mut ahead).is_some()
}

/// A whole number after an `x` or the `-` of a rep range. Without one, the
/// error is immediately after that character (at `after`), or at a character
/// that can't start anything.
fn whole_after(c: &mut Cursor<'_>, after: usize) -> Result<u32, SyntaxError> {
    c.skip_whitespace_and_continuations();
    if c.rest().starts_with(STRAY) {
        return Err(c.error(NumberExpected::WholeNumber));
    }
    let mut ahead = Cursor::new(c.text(), c.pos(), c.pos() + c.rest().len());
    let whole = ahead
        .number()
        .is_some_and(|number| !number.as_str().contains('.'));
    if !whole || one_token_measure_ahead(c) {
        return Err(c.error_at(after, NumberExpected::WholeNumber));
    }
    c.whole(NumberExpected::WholeNumber)
}

fn reps(c: &mut Cursor<'_>, place: Place) -> Result<Reps, SyntaxError> {
    let after_x = c.pos();
    let min = whole_after(c, after_x)?;
    c.skip_whitespace_and_continuations();
    let signed_load = signed_load_ahead(c);
    if place == Place::Warmup && matches!(c.peek(), Some('-' | '+')) && !signed_load {
        return Err(c.error(place.expected()));
    }
    let max = if !signed_load && c.eat("-") {
        let after_dash = c.pos();
        Some(whole_after(c, after_dash)?)
    } else {
        None
    };
    c.skip_whitespace_and_continuations();
    let amrap = eat_plus(c);
    Ok(Reps { min, max, amrap })
}

fn timer(
    c: &mut Cursor<'_>,
    number: &Number<'_>,
    seconds: u32,
    place: Place,
) -> Result<Modifier, SyntaxError> {
    let count_up = c.rest().starts_with('+');
    if !c.rest()[usize::from(count_up)..].starts_with('|') {
        return if count_up {
            Err(c.error(SetsExpected::RestAfterCountUp))
        } else {
            Ok(Modifier::Rest(seconds))
        };
    }
    if place == Place::Warmup {
        return Err(c.error_at(number.start(), place.expected()));
    }
    c.advance(usize::from(count_up));
    let bar = c.pos();
    c.advance(1);
    let rest = if c.eat("?") {
        None
    } else {
        match c.number() {
            Some(rest) if !rest.as_str().contains('.') && c.eat("s") => Some(rest.whole()?),
            _ => return Err(c.error_at(bar, SetsExpected::TimerRest)),
        }
    };
    Ok(Modifier::Timer(Timer {
        seconds,
        count_up,
        rest,
    }))
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::Decimal;
    use crate::testing::{check, parsed, resolved};

    #[test]
    fn a_set_list_is_set_groups_separated_by_commas_with_an_optional_mark() {
        check(
            parsed,
            &[
                (
                    "Drag / 4x6, 2x10-12+, 1x5+",
                    &["Drag / sets 4x6, 2x10-12+, 1x5+"],
                ),
                (
                    "Drag / ! 2x1 / 3x1 / !1x1",
                    &["Drag / sets !2x1 / sets 3x1 / sets !1x1"],
                ),
                (
                    "Drag / 3x8,",
                    &["Drag / invalid", "1:11 \"\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / 3x8,, 2x2",
                    &["Drag / invalid", "1:11 \"\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / , 3x8",
                    &["Drag / invalid", "1:7 \",\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / 3x8 / , 2x2",
                    &[
                        "Drag / sets 3x8 / invalid",
                        "1:13 \",\" => Sets(CountAndReps)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn modifiers_come_before_or_after_count_and_reps_in_any_order() {
        check(
            parsed,
            &[
                (
                    "Drag / 72.5kg 3x5 @7.5+ 110lb+ 85.5% ?+ auto (top set), @9 2x2",
                    &["Drag / sets 3x5 72.5kg @7.5+ 110lb+ 85.5% ?+ auto (top set), 2x2 @9"],
                ),
                ("Drag / 60kg, 3x8", &["Drag / sets 3x8, 60kg"]),
                ("Drag / @8 60kg", &["Drag / wide @8 60kg"]),
            ],
        );
    }

    #[test]
    fn a_second_count_and_reps_is_kept_and_any_later_one_is_dropped() {
        check(
            parsed,
            &[
                (
                    "Drag / 3x3 2x4 @ 8, 60kg 1x5 2x6-8+, 4x4",
                    &["Drag / sets 3x3 2x4 @8, 1x5 2x6-8+ 60kg, 4x4"],
                ),
                ("Drag / 3x8 2x4 1x1 5x5", &["Drag / sets 3x8 2x4"]),
                (
                    "Drag / 3x8 2x",
                    &["Drag / invalid", "1:13 \"\" => Number(WholeNumber)"],
                ),
            ],
        );
    }

    #[test]
    fn x_is_lowercase_and_units_are_lowercase() {
        check(
            parsed,
            &[
                (
                    "Drag / 3X8",
                    &["Drag / invalid", "1:8 \"X8\" => Sets(Unit)"],
                ),
                (
                    "Drag / 3x8 60KG",
                    &["Drag / invalid", "1:13 \"KG\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 60Lb",
                    &["Drag / invalid", "1:13 \"Lb\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 60S",
                    &["Drag / invalid", "1:13 \"S\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 60 kg",
                    &["Drag / invalid", "1:14 \"kg\" => Sets(CountOrUnit)"],
                ),
            ],
        );
    }

    #[test]
    fn whitespace_is_free_between_modifiers_and_around_x_and_the_range_dash() {
        check(
            parsed,
            &[
                ("Drag / 3 x 7", &["Drag / sets 3x7"]),
                ("Drag /  2 x 9 - 11 +  ", &["Drag / sets 2x9-11+"]),
                ("Drag / 4x6@7 65%60s", &["Drag / sets 4x6 @7 65% 60s"]),
                ("Drag / 4x6 @ 7", &["Drag / sets 4x6 @7"]),
                (
                    "Drag / 3x8 100 lb",
                    &["Drag / invalid", "1:15 \"lb\" => Sets(CountOrUnit)"],
                ),
                ("Drag / 3x8 60 s", &["Drag / sets 3x8 60s"]),
                (
                    "Drag / 3x8 60 %",
                    &["Drag / invalid", "1:14 \"%\" => Sets(CountOrUnit)"],
                ),
            ],
        );
    }

    #[test]
    fn ask_weight_is_one_token() {
        check(
            parsed,
            &[
                ("Drag / 3x8 ?+", &["Drag / sets 3x8 ?+"]),
                (
                    "Drag / 3x8 ? +",
                    &["Drag / invalid", "1:11 \"?\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / 3x8 ?",
                    &["Drag / invalid", "1:11 \"?\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / 3x8 ? 60kg",
                    &["Drag / invalid", "1:11 \"?\" => Sets(AskLoad)"],
                ),
            ],
        );
    }

    #[test]
    fn counts_reps_and_seconds_are_whole_numbers_within_32_bits() {
        check(
            parsed,
            &[
                (
                    "Drag / 3.5x8",
                    &["Drag / invalid", "1:7 \"3.5\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x8.5",
                    &["Drag / invalid", "1:9 \"8.5\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x8, 2x",
                    &["Drag / invalid", "1:14 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x8-",
                    &["Drag / invalid", "1:11 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x8 99",
                    &["Drag / invalid", "1:13 \"\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 99 5",
                    &["Drag / invalid", "1:14 \"5\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 99 lbs",
                    &["Drag / invalid", "1:14 \"lbs\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 30.5s",
                    &["Drag / invalid", "1:11 \"30.5\" => Number(WholeNumber)"],
                ),
                ("Drag / 3x8 .5kg", &["Drag / sets 3x8 .5kg"]),
                (
                    "Drag / 3x8 5.kg",
                    &["Drag / invalid", "1:12 \".\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 4294967295x4294967295",
                    &["Drag / sets 4294967295x4294967295"],
                ),
                (
                    "Drag / 4294967296x8",
                    &[
                        "Drag / invalid",
                        "1:7 \"4294967296\" => Number(SmallerNumber)",
                    ],
                ),
                (
                    "Drag / 3x8 4294967296s",
                    &[
                        "Drag / invalid",
                        "1:11 \"4294967296\" => Number(SmallerNumber)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_weight_a_percentage_and_an_rpe_may_be_decimals() {
        check(
            parsed,
            &[
                (
                    "Drag / 1x1 102.5kg+ 72.25% @7.5",
                    &["Drag / sets 1x1 102.5kg+ 72.25% @7.5"],
                ),
                (
                    "Drag / 1x1 @",
                    &["Drag / invalid", "1:12 \"\" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 1x1 @x",
                    &["Drag / invalid", "1:12 \"x\" => Sets(RpeValue)"],
                ),
                ("Drag / 1x1 @8 +", &["Drag / sets 1x1 @8+"]),
            ],
        );
    }

    #[test]
    fn a_set_timer_contains_no_whitespace() {
        check(
            parsed,
            &[
                (
                    "Drag / 3x1 45s|90s, 2x1 30s+|?, 1x1 120s",
                    &["Drag / sets 3x1 45s|90s, 2x1 30s+|?, 1x1 120s"],
                ),
                (
                    "Drag / 1x1 30s+",
                    &["Drag / invalid", "1:14 \"+\" => Sets(RestAfterCountUp)"],
                ),
                (
                    "Drag / 1x1 30s+ |60s",
                    &["Drag / invalid", "1:14 \"+\" => Sets(RestAfterCountUp)"],
                ),
                (
                    "Drag / 1x1 30s|60",
                    &["Drag / invalid", "1:14 \"|\" => Sets(TimerRest)"],
                ),
                (
                    "Drag / 1x1 30s| 60s",
                    &["Drag / invalid", "1:14 \"|\" => Sets(TimerRest)"],
                ),
                (
                    "Drag / 1x1 30s |60s",
                    &["Drag / invalid", "1:15 \"|\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 1x1 30s|",
                    &["Drag / invalid", "1:14 \"|\" => Sets(TimerRest)"],
                ),
                (
                    "Drag / 1x1 30s|?+",
                    &["Drag / invalid", "1:16 \"+\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 1x1 30s|4294967296s",
                    &[
                        "Drag / invalid",
                        "1:15 \"4294967296\" => Number(SmallerNumber)",
                    ],
                ),
                (
                    "Drag / 1x1 30s|1.5s",
                    &["Drag / invalid", "1:14 \"|\" => Sets(TimerRest)"],
                ),
            ],
        );
    }

    #[test]
    fn auto_is_a_whole_word() {
        check(
            parsed,
            &[
                ("Drag / 3x8 auto@8", &["Drag / sets 3x8 auto @8"]),
                (
                    "Drag / 3x8 automatic",
                    &["Drag / invalid", "1:11 \"automatic\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 3x8 auto1",
                    &["Drag / invalid", "1:11 \"auto1\" => Sets(SetItem)"],
                ),
            ],
        );
    }

    #[test]
    fn a_set_label_is_trimmed_and_cannot_contain_certain_characters() {
        check(
            parsed,
            &[
                (
                    "Drag / 1x1 (12345678), 1x1 (  a long label  )",
                    &["Drag / sets 1x1 (12345678), 1x1 (a long label)"],
                ),
                (
                    "Drag / 1x1 ()",
                    &["Drag / invalid", "1:12 \")\" => Sets(SetLabelText)"],
                ),
                (
                    "Drag / 1x1 (  )",
                    &["Drag / invalid", "1:14 \")\" => Sets(SetLabelText)"],
                ),
                (
                    "Drag / 1x1 (a(b)",
                    &["Drag / invalid", "1:13 \"(\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (a/b)",
                    &["Drag / invalid", "1:13 \"/\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (a{b)",
                    &["Drag / invalid", "1:13 \"{\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (a}b)",
                    &["Drag / invalid", "1:13 \"}\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (a[b)",
                    &["Drag / invalid", "1:13 \"[\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (a]b)",
                    &["Drag / invalid", "1:13 \"]\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (a!b)",
                    &["Drag / invalid", "1:13 \"!\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (a|b)",
                    &["Drag / invalid", "1:13 \"|\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (a#b)",
                    &["Drag / invalid", "1:13 \"#\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (open",
                    &["Drag / invalid", "1:16 \"\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (open  ",
                    &["Drag / invalid", "1:16 \" \" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 1x1 (open / ",
                    &["Drag / invalid", "1:16 \" \" => Sets(SetLabelEnd)"],
                ),
                ("Drag / 1x1 (a\\b)", &["Drag / sets 1x1 (a\\b)"]),
                ("Drag / 1x1 (a\\ b)", &["Drag / sets 1x1 (a\\ b)"]),
                (
                    "Drag / 1x1 (a \\\n/ 2x2",
                    &["Drag / invalid", "1:13 \" \" => Sets(SetLabelEnd)"],
                ),
            ],
        );
    }

    #[test]
    fn an_error_at_the_end_of_a_continued_section_is_at_its_backslash() {
        check(
            parsed,
            &[
                (
                    "Drag / 3x8 @\\\n\n# Base",
                    &["Drag / invalid", "1:12 \"\\\\\" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 3x8 @ \\\n/ 60s",
                    &["Drag / invalid / wide 60s", "1:12 \" \" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 3x8, \\ \n",
                    &["Drag / invalid", "1:11 \"\" => Sets(CountAndReps)"],
                ),
                ("Drag / 3x7 \\ \r\n\n", &["Drag / sets 3x7"]),
            ],
        );
    }

    #[test]
    fn section_wide_values_are_modifiers_with_an_optional_mark_and_commas() {
        check(
            parsed,
            &[
                ("Drag / 3x8 / 60s", &["Drag / sets 3x8 / wide 60s"]),
                (
                    "Drag / 80kg @8+ 45s|90s auto",
                    &["Drag / wide 80kg @8+ 45s|90s auto"],
                ),
                ("Drag / ! 60s", &["Drag / wide 60s"]),
                ("Drag / 60s, 80kg", &["Drag / wide 60s, 80kg"]),
                (
                    "Drag / 60s,",
                    &["Drag / invalid", "1:11 \"\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / 60s,, 80kg",
                    &["Drag / invalid", "1:11 \"\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / , 60s",
                    &["Drag / invalid", "1:7 \",\" => Sets(SectionWideValue)"],
                ),
                ("Drag / ?+ (label) 60s", &["Drag / wide ?+ (label) 60s"]),
                ("Drag / 60", &["Drag / invalid", "1:9 \"\" => Sets(Unit)"]),
                (
                    "Drag / 60 lb",
                    &["Drag / invalid", "1:10 \"lb\" => Sets(Unit)"],
                ),
                (
                    "Drag / rest",
                    &["Drag / invalid", "1:11 \"\" => Property(KeyColon)"],
                ),
                ("Drag / 60s 2x2", &["Drag / sets 2x2 60s"]),
            ],
        );
    }

    #[test]
    fn a_warmup_set_is_one_count_and_reps_with_one_weight_and_one_rest() {
        check(
            parsed,
            &[
                (
                    "Drag / warmup: 1x5 45lb 60s, 2x3 60%, 60s 80% 1x1",
                    &["Drag / property warmup: 1x5 45lb 60s, 2x3 60%, 1x1 60s 80%"],
                ),
                (
                    "Drag / warmup: 1x5-8",
                    &["Drag / invalid", "1:18 \"-\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5+",
                    &["Drag / invalid", "1:18 \"+\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 45lb+",
                    &["Drag / invalid", "1:23 \"+\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 ?+",
                    &["Drag / invalid", "1:19 \"?\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 auto",
                    &["Drag / invalid", "1:19 \"auto\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 (a)",
                    &["Drag / invalid", "1:19 \"(\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 @8",
                    &["Drag / invalid", "1:19 \"@\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 30s|60s",
                    &["Drag / invalid", "1:19 \"30s\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 2x3",
                    &["Drag / invalid", "1:15 \"1x5\" => Sets(WarmupOnce)"],
                ),
                (
                    "Drag / warmup: 1x5 9",
                    &["Drag / invalid", "1:15 \"1x5\" => Sets(WarmupOnce)"],
                ),
                (
                    "Drag / warmup: 1x5 45lb 50%",
                    &["Drag / invalid", "1:15 \"1x5\" => Sets(WarmupOnce)"],
                ),
                (
                    "Drag / warmup: 1x5 60s 90s",
                    &["Drag / invalid", "1:15 \"1x5\" => Sets(WarmupOnce)"],
                ),
                (
                    "Drag / warmup: !1x5",
                    &["Drag / invalid", "1:15 \"!\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5,",
                    &["Drag / invalid", "1:19 \"\" => Sets(CountAndReps)"],
                ),
                ("Drag / warmup: 0x0", &["Drag / property warmup: 0x0"]),
            ],
        );
    }

    #[test]
    fn a_set_list_prints_without_optional_whitespace() {
        check(
            parsed,
            &[(
                "Drag / !3x8  2x4 ,1 x 5 - 6 + 60kg+ 80%+ ?+ @8+ 30s+|? 45s|60s 90s auto ( a b ) / ! 80% , @7",
                &[
                    "Drag / sets !3x8 2x4, 1x5-6+ 60kg+ 80%+ ?+ @8+ 30s+|? 45s|60s 90s auto (a b) / wide 80%, @7",
                ],
            )],
        );
    }

    #[test]
    fn a_set_uses_the_first_modifier_of_each_kind_in_its_group() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1x5 100kg 110kg @7 @8+ (a) (b) 30s|60s 45s+|90s auto, 1x5 70% 75%\n",
                    &["1.1 Squat | 1x5 100kg @7 30s|60s auto (a), 1x5 70%"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x5 80% 100lb, 1x5 100lb 80%, 1x5 60s 30s|90s, 1x5 30s|? 60s\n",
                    &["1.1 Squat | 1x5 100lb, 1x5 100lb, 1x5 30s|90s, 1x5 30s|?"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x5 100lb+ 80%, 1x5 100lb 80%+, 1x5 ?+ 80%, 1x5 ?+\n",
                    &["1.1 Squat | 1x5 100lb+, 1x5 100lb+, 1x5 80%+, 1x5 ?+"],
                ),
            ],
        );
    }

    #[test]
    fn the_first_section_wide_section_that_has_a_value_is_used() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 3x5 / 60s / 90s 100lb / 80% @8 / 50lb+ auto\n",
                    &["1.1 Squat | 3x5 100lb @8 60s auto"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 / 80%+ / 100lb\n",
                    &["1.1 Squat | 3x5 100lb+"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 / 100lb / ?+ 80%\n",
                    &["1.1 Squat | 3x5 100lb"],
                ),
            ],
        );
    }

    #[test]
    fn section_wide_values_replace_those_of_every_set_group() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 100lb / 2x5 80%+ @7+ 20s+|30s, 1x5 50lb / @8 45s|? 120s\n",
                    &["1.1 Squat | 2x5 100lb @8 45s|30s, 1x5 100lb @8 45s|?"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 2x5 100lb+ @7, 1x5 / 80% / 60s\n",
                    &["1.1 Squat | 2x5 80% @7 60s, 1x5 80% 60s"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 2x5 20s|30s, 1x5 20s|?, 1x5 40s / 90s\n",
                    &["1.1 Squat | 2x5 20s|90s, 1x5 20s|90s, 1x5 90s"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 2x5 20s|30s, 1x5 40s / 10s+|?\n",
                    &["1.1 Squat | 2x5 10s+|30s, 1x5 10s+|40s"],
                ),
            ],
        );
    }

    #[test]
    fn a_decimal_gives_its_value_as_a_number() {
        let values = ["102.5", ".5", "0072", "-2.5"].map(|text| Decimal::new(text).to_f64());
        assert_eq!(values, [102.5, 0.5, 72.0, -2.5]);
    }

    #[test]
    fn a_group_with_no_count_and_reps_has_only_section_wide_values() {
        check(
            parsed,
            &[
                ("Drag / 5kg, 2x9", &["Drag / sets 2x9, 5kg"]),
                ("Drag / 2x9, 5kg", &["Drag / sets 2x9, 5kg"]),
                (
                    "Drag / 5kg, 7kg, 2x9 @6, @8 40s",
                    &["Drag / sets 2x9 @6, 5kg, 7kg, @8 40s"],
                ),
                ("Drag / 2x9, (top)", &["Drag / sets 2x9, (top)"]),
                ("Drag / 2x9, auto", &["Drag / sets 2x9, auto"]),
                ("Drag / 2x9, 20s|40s", &["Drag / sets 2x9, 20s|40s"]),
                ("Drag / 5kg, @8", &["Drag / wide 5kg, @8"]),
                (
                    "Drag / 5kg, 2x",
                    &["Drag / invalid", "1:14 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / warmup: 5kg, 1x5",
                    &["Drag / property warmup: 1x1 5kg, 1x5"],
                ),
            ],
        );
    }

    #[test]
    fn nothing_between_two_commas_is_an_error_immediately_after_the_first() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9, , 3x3",
                    &["Drag / invalid", "1:11 \"\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / 2x9,",
                    &["Drag / invalid", "1:11 \"\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / 2x9,  ",
                    &["Drag / invalid", "1:11 \"\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / , 2x9",
                    &["Drag / invalid", "1:7 \",\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / 2x9, ?",
                    &["Drag / invalid", "1:11 \"\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / 2x9, x",
                    &["Drag / invalid", "1:11 \"\" => Sets(SetItem)"],
                ),
                (
                    "Drag / warmup: 1x5, ?",
                    &["Drag / invalid", "1:19 \"\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / 2x9, 7",
                    &["Drag / invalid", "1:13 \"\" => Sets(CountOrUnit)"],
                ),
            ],
        );
    }

    #[test]
    fn an_at_sign_with_no_number_is_an_error_immediately_after_it() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9 @",
                    &["Drag / invalid", "1:12 \"\" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 2x9 @  / 40s",
                    &["Drag / invalid / wide 40s", "1:12 \" \" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 2x9 @ x",
                    &["Drag / invalid", "1:12 \" \" => Sets(RpeValue)"],
                ),
                ("Drag / 2x9 @ 8", &["Drag / sets 2x9 @8"]),
            ],
        );
    }

    #[test]
    fn a_bare_number_is_an_error_at_what_follows_it() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9 7",
                    &["Drag / invalid", "1:12 \"\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 7 ",
                    &["Drag / invalid", "1:12 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 7 3",
                    &["Drag / invalid", "1:13 \"3\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 7 40s",
                    &["Drag / invalid", "1:12 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 7 5kg",
                    &["Drag / invalid", "1:12 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 7 3x3",
                    &["Drag / invalid", "1:12 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 7 @8",
                    &["Drag / invalid", "1:13 \"@\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 7 (top)",
                    &["Drag / invalid", "1:13 \"(\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 7, 3x3",
                    &["Drag / invalid", "1:12 \",\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 2x9 auto1",
                    &["Drag / invalid", "1:11 \"auto1\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9 auto_",
                    &["Drag / invalid", "1:11 \"auto_\" => Sets(SetItem)"],
                ),
            ],
        );
    }

    #[test]
    fn a_backslash_immediately_after_text_in_a_label_is_text() {
        check(
            parsed,
            &[
                ("Drag / 2x9 (a\\ b)", &["Drag / sets 2x9 (a\\ b)"]),
                ("Drag / 2x9 (a\\b)", &["Drag / sets 2x9 (a\\b)"]),
                ("Drag / 2x9 (a\\)", &["Drag / sets 2x9 (a\\)"]),
                ("Drag / 2x9 (a b\\)", &["Drag / sets 2x9 (a b\\)"]),
                (
                    "Drag / 2x9 (\\a)",
                    &["Drag / invalid", "1:12 \"\\\\\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 ( \\a)",
                    &["Drag / invalid", "1:13 \"\\\\\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (a \\b)",
                    &["Drag / invalid", "1:14 \"\\\\\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (a \\ b)",
                    &["Drag / invalid", "1:14 \"\\\\\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (a\\ \\ b)",
                    &["Drag / invalid", "1:15 \"\\\\\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (a \\)",
                    &["Drag / invalid", "1:14 \"\\\\\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (a \\\nb)",
                    &["Drag / invalid", "1:14 \"\\\\\" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (a \\\n/ 40s",
                    &["Drag / invalid", "1:13 \" \" => Sets(SetLabelEnd)"],
                ),
                (
                    "Drag / 2x9 (a\\\nb)",
                    &["Drag / invalid", "1:14 \"\" => Sets(SetLabelEnd)"],
                ),
            ],
        );
    }

    #[test]
    fn a_weight_may_have_a_sign_immediately_before_its_number() {
        check(
            parsed,
            &[
                ("Drag / 2x9 -5kg", &["Drag / sets 2x9 -5kg"]),
                ("Drag / 2x9-5kg", &["Drag / sets 2x9 -5kg"]),
                ("Drag / 2x9 +5kg", &["Drag / sets 2x9 5kg+"]),
                ("Drag / 2x9+5kg", &["Drag / sets 2x9 5kg+"]),
                ("Drag / 2x9 +5kg+", &["Drag / sets 2x9 5kg+"]),
                ("Drag / 2x9 -5kg +", &["Drag / sets 2x9 -5kg+"]),
                ("Drag / 2x9 -.5lb", &["Drag / sets 2x9 -.5lb"]),
                ("Drag / 2x9 -0kg", &["Drag / sets 2x9 0kg"]),
                ("Drag / 2x9 -5%", &["Drag / sets 2x9 -5%"]),
                ("Drag / 2x9 @8 +5kg", &["Drag / sets 2x9 @8 5kg+"]),
                ("Drag / 2x9 +-5kg", &["Drag / sets 2x9+ -5kg"]),
                ("Drag / 2x9 -5 -5kg", &["Drag / sets 2x9-5 -5kg"]),
                ("Drag / 2x9 / -5kg", &["Drag / sets 2x9 / wide -5kg"]),
                ("Drag / -5kg", &["Drag / wide -5kg"]),
                ("Drag / -5kg 2x9", &["Drag / sets 2x9 -5kg"]),
                ("Drag / 2x9, -5kg", &["Drag / sets 2x9, -5kg"]),
                (
                    "Drag / 2x9 - 5kg",
                    &["Drag / invalid", "1:12 \" \" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 2x9 - -5kg",
                    &["Drag / invalid", "1:12 \" \" => Number(WholeNumber)"],
                ),
                ("Drag / 2x9 - 5", &["Drag / sets 2x9-5"]),
                (
                    "Drag / 2x9 -5 kg",
                    &["Drag / invalid", "1:14 \"kg\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9 -60s",
                    &["Drag / invalid", "1:14 \"s\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9 / - 5kg",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:13 \"-\" => Sets(SectionWideValue)",
                    ],
                ),
                (
                    "Drag / 2x9 / -5",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:13 \"-\" => Sets(SectionWideValue)",
                    ],
                ),
                (
                    "Drag / 2x9 +5",
                    &["Drag / invalid", "1:13 \"\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / warmup: 1x5 -5kg",
                    &["Drag / property warmup: 1x5 -5kg"],
                ),
                (
                    "Drag / warmup: 1x5 +5kg",
                    &["Drag / property warmup: 1x5 5kg"],
                ),
                (
                    "Drag / warmup: 1x5 +5kg+",
                    &["Drag / invalid", "1:23 \"+\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 -5",
                    &["Drag / invalid", "1:19 \"-\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 -5kg -6kg",
                    &["Drag / invalid", "1:15 \"1x5\" => Sets(WarmupOnce)"],
                ),
            ],
        );
    }

    #[test]
    fn a_warmup_item_is_reps_a_weight_and_a_rest_in_any_order() {
        check(
            parsed,
            &[
                ("Drag / warmup: 5", &["Drag / property warmup: 1x5"]),
                ("Drag / warmup: 3, 5", &["Drag / property warmup: 1x3, 1x5"]),
                (
                    "Drag / warmup: 3 5kg 40s",
                    &["Drag / property warmup: 1x3 5kg 40s"],
                ),
                (
                    "Drag / warmup: 40s 5kg 3",
                    &["Drag / property warmup: 1x3 40s 5kg"],
                ),
                ("Drag / warmup: 5kg", &["Drag / property warmup: 1x1 5kg"]),
                (
                    "Drag / warmup: 5kg 40s, 50%",
                    &["Drag / property warmup: 1x1 5kg 40s, 1x1 50%"],
                ),
                ("Drag / warmup: 0", &["Drag / property warmup: 1x0"]),
                ("Drag / warmup: 3 x5", &["Drag / property warmup: 3x5"]),
                (
                    "Drag / warmup: 40s",
                    &["Drag / invalid", "1:15 \"40s\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / warmup: 1x5, 40s",
                    &["Drag / invalid", "1:20 \"40s\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / warmup: 3 5",
                    &["Drag / invalid", "1:15 \"3\" => Sets(WarmupOnce)"],
                ),
                (
                    "Drag / warmup: 2x3 5",
                    &["Drag / invalid", "1:15 \"2x3\" => Sets(WarmupOnce)"],
                ),
                (
                    "Drag / warmup: 5 40s 40s",
                    &["Drag / invalid", "1:15 \"5\" => Sets(WarmupOnce)"],
                ),
                (
                    "Drag / warmup: 5kg 6kg",
                    &["Drag / invalid", "1:15 \"5kg\" => Sets(WarmupOnce)"],
                ),
                (
                    "Drag / warmup: 3 @8",
                    &["Drag / invalid", "1:17 \"@\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 3 (a)",
                    &["Drag / invalid", "1:17 \"(\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 3+",
                    &["Drag / invalid", "1:16 \"+\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 3x",
                    &["Drag / invalid", "1:17 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / warmup: 1x5 3.5",
                    &["Drag / invalid", "1:19 \"3.5\" => Number(WholeNumber)"],
                ),
            ],
        );
    }

    #[test]
    fn text_that_cannot_start_a_group_after_a_comma_is_an_error_at_it_when_the_rest_parses() {
        check(
            parsed,
            &[
                (
                    "Drag / 2x9, )",
                    &["Drag / invalid", "1:12 \")\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9, |",
                    &["Drag / invalid", "1:12 \"|\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9, ? 5kg",
                    &["Drag / invalid", "1:12 \"?\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / 2x9, x 5kg",
                    &["Drag / invalid", "1:12 \"x\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9, + 5kg",
                    &["Drag / invalid", "1:12 \"+\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9, +5",
                    &["Drag / invalid", "1:11 \"\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9, ? x",
                    &["Drag / invalid", "1:11 \"\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / 2x9, 3.5",
                    &["Drag / invalid", "1:11 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 2x9, 3.5 5kg",
                    &["Drag / invalid", "1:12 \"3.5\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 2x9, auto1",
                    &["Drag / invalid", "1:11 \"\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 2x9, , 1x1",
                    &["Drag / invalid", "1:11 \"\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / 2x9, ? 5kg, ?",
                    &["Drag / invalid", "1:11 \"\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / warmup: 1x5, -5",
                    &["Drag / invalid", "1:20 \"-\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5, @8",
                    &["Drag / invalid", "1:20 \"@\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5, (a)",
                    &["Drag / invalid", "1:20 \"(\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5, x5",
                    &["Drag / invalid", "1:19 \"\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5, ? x",
                    &["Drag / invalid", "1:19 \"\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5, 3.5",
                    &["Drag / invalid", "1:19 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / warmup: 1x5, 3.5 5kg",
                    &["Drag / invalid", "1:20 \"3.5\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / warmup: 1x5, ",
                    &["Drag / invalid", "1:19 \"\" => Sets(CountAndReps)"],
                ),
                (
                    "Drag / warmup: ? 5",
                    &["Drag / invalid", "1:15 \"?\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: ? x",
                    &["Drag / invalid", "1:15 \"?\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: - none",
                    &["Drag / invalid", "1:15 \"-\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: ? 5, ?",
                    &["Drag / invalid", "1:14 \"\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: -5 kg",
                    &["Drag / invalid", "1:14 \"\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 3.5",
                    &["Drag / invalid", "1:14 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / warmup: 3.5x1",
                    &["Drag / invalid", "1:15 \"3.5\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / warmup: 3.5, 1x5",
                    &["Drag / invalid", "1:14 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / warmup:  (a)",
                    &["Drag / invalid", "1:16 \"(\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup:  ?",
                    &["Drag / invalid", "1:14 \"\" => Sets(WarmupItem)"],
                ),
            ],
        );
    }

    #[test]
    fn a_plus_may_follow_a_count_before_its_x() {
        check(
            parsed,
            &[
                ("Drag / 5+x8", &["Drag / sets 5x8"]),
                ("Drag / 5 + x 8", &["Drag / sets 5x8"]),
                ("Drag / 3x8 5+x8", &["Drag / sets 3x8 5+x8"]),
                ("Drag / 3x8 5+ x8", &["Drag / sets 3x8 5x8"]),
                ("Drag / 3x8 5 +x8+", &["Drag / sets 3x8 5+x8+"]),
                ("Drag / 5+x8 / 60s", &["Drag / sets 5x8 / wide 60s"]),
            ],
        );
    }

    #[test]
    fn a_count_with_a_plus_and_no_x_is_an_error_like_a_bare_number() {
        check(
            parsed,
            &[
                (
                    "Drag / 3x8 5+",
                    &["Drag / invalid", "1:13 \"\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 5 +",
                    &["Drag / invalid", "1:14 \"\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 5+ 5",
                    &["Drag / invalid", "1:14 \"5\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 5+ 2x4",
                    &["Drag / invalid", "1:13 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 5+ 2+x4",
                    &["Drag / invalid", "1:13 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 5+ @8",
                    &["Drag / invalid", "1:13 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 5+ !",
                    &["Drag / invalid", "1:14 \"!\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 5 1.5",
                    &["Drag / invalid", "1:12 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 5 .5",
                    &["Drag / invalid", "1:13 \".\" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 5 ,",
                    &["Drag / invalid", "1:12 \" \" => Sets(CountOrUnit)"],
                ),
                (
                    "Drag / 3x8 / 5+ 5",
                    &["Drag / sets 3x8 / invalid", "1:16 \"5\" => Sets(Unit)"],
                ),
                (
                    "Drag / 3x8 / 5+ 60s",
                    &["Drag / sets 3x8 / invalid", "1:15 \" \" => Sets(Unit)"],
                ),
                (
                    "Drag / 3x8 / warmup: 2+x5",
                    &[
                        "Drag / sets 3x8 / invalid",
                        "1:22 \"+\" => Sets(WarmupItem)",
                    ],
                ),
                (
                    "Drag / 3x8 / warmup: 1x5 2+x3",
                    &[
                        "Drag / sets 3x8 / invalid",
                        "1:26 \"+\" => Sets(WarmupItem)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn an_rpe_may_be_a_plus_alone() {
        check(
            parsed,
            &[
                ("Drag / 3x8 @+", &["Drag / sets 3x8 @+"]),
                ("Drag / 3x8 @ +", &["Drag / sets 3x8 @+"]),
                ("Drag / 3x8 @+ @8", &["Drag / sets 3x8 @+ @8"]),
                ("Drag / 3x8 / @+", &["Drag / sets 3x8 / wide @+"]),
                (
                    "Drag / 3x8 @++",
                    &["Drag / invalid", "1:13 \"+\" => Sets(SetItem)"],
                ),
                (
                    "Drag / 3x8 @+8",
                    &["Drag / invalid", "1:14 \"\" => Sets(CountOrUnit)"],
                ),
            ],
        );
    }

    #[test]
    fn a_weight_a_percentage_and_a_set_timer_are_no_rpe_and_no_reps() {
        check(
            parsed,
            &[
                (
                    "Drag / 3x8 @ 5kg",
                    &["Drag / invalid", "1:12 \" \" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 3x8 @85%",
                    &["Drag / invalid", "1:12 \"85\" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 3x8 @ 30s|60s",
                    &["Drag / invalid", "1:12 \" \" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 3x8 @+5kg",
                    &["Drag / invalid", "1:12 \"+\" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 3x8 @ !",
                    &["Drag / invalid", "1:13 \"!\" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 3x8 @ |",
                    &["Drag / invalid", "1:13 \"|\" => Sets(RpeValue)"],
                ),
                (
                    "Drag / 3x 5kg",
                    &["Drag / invalid", "1:9 \" \" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x85%",
                    &["Drag / invalid", "1:9 \"85\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x 30s+|60s",
                    &["Drag / invalid", "1:9 \" \" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x .5",
                    &["Drag / invalid", "1:9 \" \" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x 5.5",
                    &["Drag / invalid", "1:9 \" \" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x !",
                    &["Drag / invalid", "1:10 \"!\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x8 - @8",
                    &["Drag / invalid", "1:12 \" \" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x8 - 30s|60s",
                    &["Drag / invalid", "1:12 \" \" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x8-1.5",
                    &["Drag / invalid", "1:11 \"1.5\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x8 - |",
                    &["Drag / invalid", "1:13 \"|\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / 3x8 @ 60s",
                    &["Drag / invalid", "1:15 \"s\" => Sets(SetItem)"],
                ),
            ],
        );
    }

    #[test]
    fn the_parts_of_section_wide_values_between_commas_are_kept_apart() {
        check(
            parsed,
            &[
                (
                    "Drag / 3x8 / 60s, 20s|40s",
                    &["Drag / sets 3x8 / wide 60s, 20s|40s"],
                ),
                (
                    "Drag / 3x8, 60s, 20s|40s",
                    &["Drag / sets 3x8, 60s, 20s|40s"],
                ),
                (
                    "Drag / 3x8 / @+, @8 5kg",
                    &["Drag / sets 3x8 / wide @+, @8 5kg"],
                ),
                (
                    "Drag / ! +",
                    &["Drag / invalid", "1:8 \"\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / ! .5",
                    &["Drag / invalid", "1:8 \"\" => Number(WholeNumber)"],
                ),
                (
                    "Drag / ! |",
                    &["Drag / invalid", "1:9 \"|\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / ! 5+",
                    &["Drag / invalid", "1:11 \"\" => Sets(Unit)"],
                ),
                (
                    "Drag / 60s, +",
                    &["Drag / invalid", "1:11 \"\" => Sets(SectionWideValue)"],
                ),
            ],
        );
    }

    #[test]
    fn a_plus_immediately_before_the_x_of_a_second_count_makes_the_sets_amrap() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 3x8 5+x8\n",
                    &["1.1 Squat | 3x8 5+x8"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 5+ x8\n",
                    &["1.1 Squat | 3x8 5x8"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8+ 5+x8\n",
                    &["1.1 Squat | 3x8+ 5+x8"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8-10 5 +x8\n",
                    &["1.1 Squat | 3x8-10 5+x8"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 2+x4 5+x6\n",
                    &["1.1 Squat | 2x4 5+x6"],
                ),
            ],
        );
    }

    #[test]
    fn an_rpe_of_a_plus_alone_logs_and_has_no_value() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 3x8 @+\n",
                    &["1.1 Squat | 3x8 @+"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 @+ @8\n",
                    &["1.1 Squat | 3x8 @+"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 @8 @+\n",
                    &["1.1 Squat | 3x8 @8"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 @+ / @8\n",
                    &["1.1 Squat | 3x8 @8"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 @7 / @+\n",
                    &["1.1 Squat | 3x8 @7"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 / @+ / @9\n",
                    &["1.1 Squat | 3x8 @9+"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 / @+ @9\n",
                    &["1.1 Squat | 3x8"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 / @9 / @+\n",
                    &["1.1 Squat | 3x8 @9"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 / @+, @8\n",
                    &["1.1 Squat | 3x8 @8+"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8, @+, @8\n",
                    &["1.1 Squat | 3x8 @8+, @+, @8"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 @+, 2x4 @6\n",
                    &["1.1 Squat | 3x8 @+, 2x4 @6"],
                ),
            ],
        );
    }

    #[test]
    fn each_part_between_commas_has_its_own_section_wide_values() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 3x8 / 60s, 20s|40s\n",
                    &["1.1 Squat | 3x8 20s|60s"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 / 60s 20s|40s\n",
                    &["1.1 Squat | 3x8 20s|40s"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 / 30s|?, 60s\n",
                    &["1.1 Squat | 3x8 30s|60s"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 / 5kg, ?+\n",
                    &["1.1 Squat | 3x8 5kg"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 / ?+, 5kg\n",
                    &["1.1 Squat | 3x8 5kg+"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8, 60s, 20s|40s\n",
                    &["1.1 Squat | 3x8 20s|60s, 60s, 20s|40s"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x8 60s, 20s|40s / 90s\n",
                    &["1.1 Squat | 3x8 20s|40s, 20s|40s"],
                ),
            ],
        );
    }

    #[test]
    fn a_part_with_nothing_in_it_is_reported_immediately_after_its_separator() {
        check(
            parsed,
            &[
                (
                    "Drag / 60s,   ",
                    &["Drag / invalid", "1:11 \"\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / !   ",
                    &["Drag / invalid", "1:8 \"\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / 60s, ",
                    &["Drag / invalid", "1:11 \"\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / !",
                    &["Drag / invalid", "1:8 \"\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / 60s,  / 3x3",
                    &[
                        "Drag / invalid / sets 3x3",
                        "1:11 \"\" => Sets(SectionWideValue)",
                    ],
                ),
                (
                    "Drag / ! 60s,   ",
                    &["Drag / invalid", "1:13 \"\" => Sets(SectionWideValue)"],
                ),
                (
                    "Drag / 60s, 80kg, ",
                    &["Drag / invalid", "1:17 \"\" => Sets(SectionWideValue)"],
                ),
            ],
        );
    }

    #[test]
    fn a_mark_after_unreadable_text_does_not_make_the_rest_parse() {
        check(
            parsed,
            &[
                (
                    "Drag / ! ? ! 60s",
                    &["Drag / invalid", "1:8 \"\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / 60s, ? ! 80kg",
                    &["Drag / invalid", "1:11 \"\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / ! ? 60s",
                    &["Drag / invalid", "1:9 \"?\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / 60s, ? 80kg",
                    &["Drag / invalid", "1:12 \"?\" => Sets(AskLoad)"],
                ),
                (
                    "Drag / ! ? ,",
                    &["Drag / invalid", "1:8 \"\" => Sets(AskLoad)"],
                ),
            ],
        );
    }

    #[test]
    fn a_long_run_of_unreadable_parts_needs_no_deep_call_stack() {
        let run = || {
            for part in ["! ? ", "60s, ? "] {
                let line = format!("Drag / {}", part.repeat(50_000));
                assert_eq!(parsed(&line).len(), 2, "{part:?}");
            }
        };
        let small = thread::Builder::new().stack_size(256 * 1024);
        small
            .spawn(run)
            .expect("a thread")
            .join()
            .expect("no panic");
    }
}
