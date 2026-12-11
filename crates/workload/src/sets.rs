//! Parses a set list section: set groups separated by `,`.
//!
//! # Rules
//!
//! - **(doc)** A set list is one or more set groups separated by `,`. A `!`
//!   before it marks the current set variation.
//! - **(observed)** A set group is one count `x` reps, with modifiers before
//!   or after it in any order. Modifiers are kept in the order written.
//!   Choosing between a weight and a percentage in one group is left to the
//!   resolver; **(observed)** upstream uses the weight, in either order.
//! - **(observed)** A group may hold a second count `x` reps without a `,`,
//!   as in `3x3 2x4`. Upstream accepts it and shows something unexpected.
//!   The second one is kept as written, apart from the group's own count and
//!   reps, and reading it is left to the resolver.
//!   **(pending)** How upstream reads it.
//!   **(pending)** A third count `x` reps is an error.
//! - **(doc)** Reps may be a range `min-max`, and a `+` after the reps
//!   marks the last set as as-many-as-possible.
//! - **(observed)** `x` is lowercase only, and whitespace around it is
//!   ignored. Units are lowercase only. (Our own choice for `lb` and `kg`.)
//! - **(observed)** Whitespace may come between any two tokens of a set
//!   group, including around `|`, `+` and `-` and after `@`, or not at all,
//!   as in `3x8@8`. A number and its unit are one token, so `100 lb` is an
//!   error.
//!   **(pending)** Whitespace inside `?+` is accepted like any other.
//! - **(observed)** Counts, reps and seconds are whole numbers.
//!   A number above 4294967295 is an error. (Our own choice.)
//!   **(pending)** What upstream does with very large numbers.
//! - **(doc)** Modifiers:
//!   - a weight with `lb` or `kg`, or a percentage of 1RM with `%`, each with
//!     an optional `+` to ask for the weight used;
//!     **(observed)** weights and percentages may be decimals;
//!   - `?+`, to ask for the weight used when none is given;
//!   - `@` and an RPE, with an optional `+` to log the RPE;
//!     **(observed)** the RPE may be a decimal;
//!   - seconds with `s`, which is the rest time;
//!   - a set timer `seconds|rest`, where `rest` is seconds or `?` to keep the
//!     default rest, and `+` after the timer's seconds counts up;
//!     **(pending)** a count-up `+` with no `|` after it, as in `30s+`, is
//!     an error, and so is a rest with no `s`, as in `30s|60`;
//!   - `auto`. A longer word that starts with it, such as `automatic`, is
//!     an error at the start of the word. (Our own choice.)
//!   - a label in parentheses. Its length is checked when the program is
//!     validated, not here. It ends at the `)` that matches its `(` by the
//!     nesting rule of the exercise layer, so it can hold `/`, brackets and
//!     script blocks. A `(` that is closed by a `}` or not at all is an
//!     error at the `(`. (Our own choice.)
//!     **(pending)** An empty label `()` is accepted.
//! - A line continuation is whitespace. The exercise layer reports every
//!   misplaced `\`. An error at the end of a continued section is reported
//!   at its `\`, as the end of that line. (Our own choice.)

use crate::scan::{Cursor, Number, NumberExpected, SyntaxError};
use std::fmt;

/// What the set list parser expected where it found a problem.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetsExpected {
    /// Something that belongs in a set group.
    SetItem,
    /// What may follow a number in a set group.
    CountOrUnit,
    /// The count `x` reps that every set group needs.
    CountAndReps,
    /// A `,` before a third count `x` reps.
    NextSetGroup,
    /// An RPE number after `@`.
    RpeValue,
    /// A `+` after `?`.
    AskLoad,
    /// A `)` closing a set label.
    SetLabelEnd,
    /// A `|` after a count-up `+`.
    RestAfterCountUp,
    /// A rest time or `?` after the `|` of a set timer.
    TimerRest,
    /// An `s` after a number of seconds.
    Seconds,
}

impl fmt::Display for SetsExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SetItem => "count `x` reps, a weight, `@` RPE, a time, `auto` or a set label",
            Self::CountOrUnit => "`x`, `lb`, `kg`, `%` or `s` after the number",
            Self::CountAndReps => "count `x` reps in the set group",
            Self::NextSetGroup => "`,` before another count `x` reps",
            Self::RpeValue => "an RPE number after `@`",
            Self::AskLoad => "`+` after `?`",
            Self::SetLabelEnd => "`)` to close the set label",
            Self::RestAfterCountUp => "`|` and a rest time after the count-up `+`",
            Self::TimerRest => "a rest time or `?` after `|`",
            Self::Seconds => "`s` after the number of seconds",
        })
    }
}

/// A section of set groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetList {
    current: bool,
    groups: Vec<SetGroup>,
}

impl SetList {
    /// Whether `!` marks this as the current set variation.
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// The set groups, in order. Never empty.
    pub fn groups(&self) -> &[SetGroup] {
        &self.groups
    }
}

/// A number of sets that share their reps and modifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetGroup {
    count: u32,
    reps: Reps,
    second: Option<(u32, Reps)>,
    modifiers: Vec<Modifier>,
}

impl SetGroup {
    /// How many sets.
    pub fn count(&self) -> u32 {
        self.count
    }

    /// The reps of each set.
    pub fn reps(&self) -> Reps {
        self.reps
    }

    /// A second count and reps written in the group without a `,`, as in
    /// `3x3 2x4`. Upstream accepts this, and how it reads it is not known
    /// yet, so the parser only keeps it.
    pub fn second_count_and_reps(&self) -> Option<(u32, Reps)> {
        self.second
    }

    /// The modifiers, in the order written.
    pub fn modifiers(&self) -> &[Modifier] {
        &self.modifiers
    }
}

/// The reps of each set in a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reps {
    min: u32,
    max: Option<u32>,
    amrap: bool,
}

impl Reps {
    /// The reps, or the low end of a range.
    pub fn min(&self) -> u32 {
        self.min
    }

    /// The high end of a range.
    pub fn max(&self) -> Option<u32> {
        self.max
    }

    /// Whether the last set is done for as many reps as possible.
    pub fn is_amrap(&self) -> bool {
        self.amrap
    }
}

/// A value that applies to every set in a group.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modifier {
    /// A weight or a percentage of 1RM.
    Load(Load),
    /// `?+`: ask for the weight used, with none given.
    AskLoad,
    /// `@` and a rate of perceived exertion.
    Rpe(Rpe),
    /// A rest time in seconds.
    Rest(u32),
    /// How long each set lasts, and the rest after it.
    Timer(Timer),
    /// `auto`.
    Auto,
    /// A label in parentheses, without them.
    Label(String),
}

/// A weight or a percentage of 1RM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Load {
    amount: Decimal,
    unit: LoadUnit,
    ask: bool,
}

impl Load {
    /// The amount.
    pub fn amount(&self) -> &Decimal {
        &self.amount
    }

    /// What the amount is measured in.
    pub fn unit(&self) -> LoadUnit {
        self.unit
    }

    /// Whether `+` asks for the weight used.
    pub fn asks(&self) -> bool {
        self.ask
    }
}

/// What a load is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadUnit {
    /// `lb`.
    Pounds,
    /// `kg`.
    Kilograms,
    /// `%` of 1RM.
    PercentOfMax,
}

/// A rate of perceived exertion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rpe {
    value: Decimal,
    log: bool,
}

impl Rpe {
    /// The RPE.
    pub fn value(&self) -> &Decimal {
        &self.value
    }

    /// Whether `+` asks to log the RPE reached.
    pub fn logs(&self) -> bool {
        self.log
    }
}

/// A set timer and the rest after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timer {
    seconds: u32,
    count_up: bool,
    rest: Option<u32>,
}

impl Timer {
    /// How long each set lasts, in seconds.
    pub fn seconds(&self) -> u32 {
        self.seconds
    }

    /// Whether `+` makes the timer count up until stopped.
    pub fn counts_up(&self) -> bool {
        self.count_up
    }

    /// The rest in seconds, or `None` for `?`, which keeps the default rest.
    pub fn rest(&self) -> Option<u32> {
        self.rest
    }
}

/// A decimal number as written, such as `72.5`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decimal {
    text: String,
}

impl Decimal {
    /// The number as written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The number's value.
    pub fn to_f64(&self) -> f64 {
        self.text
            .parse()
            .expect("a decimal is digits with an optional fraction")
    }
}

/// Parses `text[start..end]` as a set list.
pub(crate) fn parse(text: &str, start: usize, end: usize) -> Result<SetList, SyntaxError> {
    let mut c = Cursor::new(text, start, end);
    c.skip_trivia();
    let current = c.eat("!");
    let mut groups = vec![group(&mut c)?];
    while c.eat(",") {
        groups.push(group(&mut c)?);
    }
    Ok(SetList { current, groups })
}

enum Item {
    Sets(u32, Reps),
    Modifier(Modifier),
}

fn group(c: &mut Cursor<'_>) -> Result<SetGroup, SyntaxError> {
    let mut sets = Vec::new();
    let mut modifiers = Vec::new();
    loop {
        c.skip_trivia();
        let start = c.pos();
        match item(c)? {
            None => break,
            Some(Item::Modifier(modifier)) => modifiers.push(modifier),
            Some(Item::Sets(..)) if sets.len() == 2 => {
                return Err(c.error_at(start, SetsExpected::NextSetGroup));
            }
            Some(Item::Sets(count, reps)) => sets.push((count, reps)),
        }
    }
    let mut sets = sets.into_iter();
    let Some((count, reps)) = sets.next() else {
        return Err(c.error(SetsExpected::CountAndReps));
    };
    Ok(SetGroup {
        count,
        reps,
        second: sets.next(),
        modifiers,
    })
}

fn item(c: &mut Cursor<'_>) -> Result<Option<Item>, SyntaxError> {
    if let Some(number) = c.number() {
        return after_number(c, &number).map(Some);
    }
    let modifier = if c.eat("@") {
        c.skip_trivia();
        let Some(value) = c.number() else {
            return Err(c.error(SetsExpected::RpeValue));
        };
        c.skip_trivia();
        Modifier::Rpe(Rpe {
            value: decimal(&value),
            log: c.eat("+"),
        })
    } else if c.eat("?") {
        c.skip_trivia();
        if !c.eat("+") {
            return Err(c.error(SetsExpected::AskLoad));
        }
        Modifier::AskLoad
    } else if c.peek() == Some('(') {
        let Some(label) = c.parenthesized() else {
            return Err(c.error(SetsExpected::SetLabelEnd));
        };
        Modifier::Label(label.to_owned())
    } else if c.rest().starts_with("auto") && !c.rest()[4..].starts_with(char::is_alphabetic) {
        c.advance(4);
        Modifier::Auto
    } else if matches!(c.peek(), None | Some(',')) {
        return Ok(None);
    } else {
        return Err(c.error(SetsExpected::SetItem));
    };
    Ok(Some(Item::Modifier(modifier)))
}

fn after_number(c: &mut Cursor<'_>, number: &Number<'_>) -> Result<Item, SyntaxError> {
    let unit = if c.eat("lb") {
        LoadUnit::Pounds
    } else if c.eat("kg") {
        LoadUnit::Kilograms
    } else if c.eat("%") {
        LoadUnit::PercentOfMax
    } else if c.eat("s") {
        return timer(c, number.whole()?).map(Item::Modifier);
    } else {
        return sets(c, number);
    };
    c.skip_trivia();
    Ok(Item::Modifier(Modifier::Load(Load {
        amount: decimal(number),
        unit,
        ask: c.eat("+"),
    })))
}

fn sets(c: &mut Cursor<'_>, count: &Number<'_>) -> Result<Item, SyntaxError> {
    c.skip_trivia();
    if !c.eat("x") {
        return Err(c.error(SetsExpected::CountOrUnit));
    }
    let count = count.whole()?;
    c.skip_trivia();
    let min = c.whole(NumberExpected::WholeNumber)?;
    c.skip_trivia();
    let max = if c.eat("-") {
        c.skip_trivia();
        Some(c.whole(NumberExpected::WholeNumber)?)
    } else {
        None
    };
    c.skip_trivia();
    let amrap = c.eat("+");
    Ok(Item::Sets(count, Reps { min, max, amrap }))
}

fn timer(c: &mut Cursor<'_>, seconds: u32) -> Result<Modifier, SyntaxError> {
    c.skip_trivia();
    let count_up = c.eat("+");
    c.skip_trivia();
    if !c.eat("|") {
        return if count_up {
            Err(c.error(SetsExpected::RestAfterCountUp))
        } else {
            Ok(Modifier::Rest(seconds))
        };
    }
    c.skip_trivia();
    let rest = if c.eat("?") {
        None
    } else {
        let Some(rest) = c.number() else {
            return Err(c.error(SetsExpected::TimerRest));
        };
        if !c.eat("s") {
            c.skip_trivia();
            return Err(c.error(SetsExpected::Seconds));
        }
        Some(rest.whole()?)
    };
    Ok(Modifier::Timer(Timer {
        seconds,
        count_up,
        rest,
    }))
}

fn decimal(number: &Number<'_>) -> Decimal {
    Decimal {
        text: number.as_str().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exercise::tests::{error, exercise};
    use crate::{Expected, SectionKind};

    fn set_lists(source: &str) -> Vec<SetList> {
        exercise(source)
            .sections()
            .iter()
            .filter_map(|section| match section.kind() {
                SectionKind::Sets(sets) => Some(sets.clone()),
                _ => None,
            })
            .collect()
    }

    fn groups(source: &str) -> Vec<SetGroup> {
        set_lists(source)[0].groups().to_vec()
    }

    fn reps(min: u32, max: Option<u32>, amrap: bool) -> Reps {
        Reps { min, max, amrap }
    }

    fn load(amount: &str, unit: LoadUnit, ask: bool) -> Modifier {
        Modifier::Load(Load {
            amount: Decimal {
                text: amount.to_owned(),
            },
            unit,
            ask,
        })
    }

    #[test]
    fn count_x_reps_rep_ranges_and_amrap_parse() {
        let groups = groups("Drag / 4x6, 2x10-12+, 1x5+");
        let parsed: Vec<_> = groups.iter().map(|g| (g.count(), g.reps())).collect();
        assert_eq!(
            parsed,
            [
                (4, reps(6, None, false)),
                (2, reps(10, Some(12), true)),
                (1, reps(5, None, true)),
            ]
        );
        let reps = groups[1].reps();
        assert_eq!(
            (reps.min(), reps.max(), reps.is_amrap()),
            (10, Some(12), true)
        );
    }

    #[test]
    fn whitespace_around_x_and_slash_is_ignored() {
        assert_eq!(groups("Drag/3 x 7"), groups("Drag  /  3x7  "));
        assert_eq!(groups("Drag / 2 x 9 - 11 +"), groups("Drag / 2x9-11+"));
    }

    #[test]
    fn modifiers_need_no_whitespace_between_them() {
        assert_eq!(groups("Drag / 4x6@7"), groups("Drag / 4x6 @7"));
        assert_eq!(groups("Drag / 4x6 65%@7"), groups("Drag / 4x6 65% @7"));
    }

    #[test]
    fn modifiers_parse_on_either_side_of_count_and_reps() {
        let groups = groups("Drag / 72.5kg 3x5 @7.5+ 110lb+ 85.5% ?+ auto (top set), @9 2x2");
        assert_eq!(
            groups[0].modifiers(),
            [
                load("72.5", LoadUnit::Kilograms, false),
                Modifier::Rpe(Rpe {
                    value: Decimal {
                        text: "7.5".to_owned()
                    },
                    log: true
                }),
                load("110", LoadUnit::Pounds, true),
                load("85.5", LoadUnit::PercentOfMax, false),
                Modifier::AskLoad,
                Modifier::Auto,
                Modifier::Label("top set".to_owned()),
            ]
        );
        assert_eq!(groups[0].count(), 3);
        let rpe = Rpe {
            value: Decimal {
                text: "9".to_owned(),
            },
            log: false,
        };
        assert_eq!(groups[1].modifiers(), [Modifier::Rpe(rpe.clone())]);
        assert_eq!((rpe.value().as_str(), rpe.logs()), ("9", false));
    }

    #[test]
    fn load_accessors_give_amount_unit_and_ask() {
        let groups = groups("Drag / 1x1 102.5kg+");
        let load = Load {
            amount: Decimal {
                text: "102.5".to_owned(),
            },
            unit: LoadUnit::Kilograms,
            ask: true,
        };
        assert_eq!(groups[0].modifiers(), [Modifier::Load(load.clone())]);
        assert_eq!(load.amount().to_f64(), 102.5);
        assert_eq!((load.unit(), load.asks()), (LoadUnit::Kilograms, true));
    }

    #[test]
    fn rest_set_timer_default_rest_and_count_up_parse() {
        let groups = groups("Plank / 3x1 45s|90s, 2x1 30s+|?, 1x1 120s, 1x1 20s | 5s");
        let modifiers: Vec<_> = groups.iter().map(|g| g.modifiers()[0].clone()).collect();
        let timer = |seconds, count_up, rest| {
            Modifier::Timer(Timer {
                seconds,
                count_up,
                rest,
            })
        };
        assert_eq!(
            modifiers,
            [
                timer(45, false, Some(90)),
                timer(30, true, None),
                Modifier::Rest(120),
                timer(20, false, Some(5)),
            ]
        );
        let t = Timer {
            seconds: 30,
            count_up: true,
            rest: None,
        };
        assert_eq!(modifiers[1], Modifier::Timer(t));
        assert_eq!((t.seconds(), t.counts_up(), t.rest()), (30, true, None));
    }

    #[test]
    fn set_labels_of_any_length_parse_and_are_checked_later() {
        let groups = groups("Plank / 1x1 (12345678), 1x1 (123456789)");
        assert_eq!(
            groups[0].modifiers(),
            [Modifier::Label("12345678".to_owned())]
        );
        assert_eq!(
            groups[1].modifiers(),
            [Modifier::Label("123456789".to_owned())]
        );
    }

    #[test]
    fn bang_marks_the_current_set_variation() {
        let lists = set_lists("Plank / 3x1 / 60s / ! 2x1");
        let current: Vec<_> = lists.iter().map(SetList::is_current).collect();
        assert_eq!(current, [false, true]);
    }

    #[test]
    fn a_second_count_x_reps_without_a_comma_is_kept_for_the_resolver() {
        let groups = groups("Drag / 3x3 2x4 @ 8, 60kg 1x5 2x6-8+, 4x4");
        let second: Vec<_> = groups.iter().map(SetGroup::second_count_and_reps).collect();
        assert_eq!(
            second,
            [
                Some((2, reps(4, None, false))),
                Some((2, reps(6, Some(8), true))),
                None,
            ]
        );
        assert_eq!(
            (groups[0].count(), groups[0].reps()),
            (3, reps(3, None, false))
        );
        assert_eq!(groups[0].modifiers().len(), 1);
    }

    #[test]
    fn a_set_label_ends_at_its_matching_parenthesis() {
        let source = "Drag / 3x8 (a (b/c) {~ ) ~} d) @8 / 2x2 ()";
        let lists = set_lists(source);
        assert_eq!(
            lists[0].groups()[0].modifiers()[0],
            Modifier::Label("a (b/c) {~ ) ~} d".to_owned())
        );
        assert_eq!(
            lists[1].groups()[0].modifiers(),
            [Modifier::Label(String::new())]
        );
    }

    #[test]
    fn a_set_label_closed_by_a_brace_or_not_at_all_is_an_error_at_its_parenthesis() {
        for source in [
            "Drag / 3x8 (a } b) / 2x2",
            "Drag / 3x8 ( {~ ) ~} / 2x2",
            "Drag / 3x8 (a { b) / 2x2",
        ] {
            assert_eq!(
                error(source),
                (
                    1,
                    11,
                    "(".to_owned(),
                    Expected::Sets(SetsExpected::SetLabelEnd)
                ),
                "{source}"
            );
        }
    }

    #[test]
    fn an_error_at_the_end_of_a_continued_section_is_reported_at_its_backslash() {
        let rpe = Expected::Sets(SetsExpected::RpeValue);
        assert_eq!(
            error("Drag / 3x8 @\\\n\n# Base"),
            (1, 12, String::new(), rpe)
        );
        assert_eq!(error("Drag / 3x8 @ \\\n/ 60s"), (1, 13, String::new(), rpe));
        let count = Expected::Sets(SetsExpected::CountAndReps);
        assert_eq!(error("Drag / 3x8, \\ \n"), (1, 12, String::new(), count));
        assert_eq!(
            error("Drag / 1x1, @8 \\\n/ 60s"),
            (1, 15, String::new(), count)
        );
        assert_eq!(
            error("Drag / 1x1, 60s \\\n/ 40s"),
            (1, 16, String::new(), count)
        );
    }

    #[test]
    fn a_missing_seconds_unit_reports_the_next_token_or_the_continuation() {
        let seconds = Expected::Sets(SetsExpected::Seconds);
        let cases = [
            ("Drag / 3x8 30s|60 s", 18, "s"),
            ("Drag / 3x8 30s|60 / 40s", 18, "/"),
            ("Drag / 3x8 30s|60   ", 20, ""),
            ("Drag / 3x8 30s|60\\\n/ 40s", 17, ""),
            ("Drag / 3x8 30s|60 \\\n/ 40s", 18, ""),
        ];
        for (source, column, found) in cases {
            assert_eq!(
                error(source),
                (1, column, found.to_owned(), seconds),
                "{source:?}"
            );
        }
    }

    #[test]
    fn a_word_that_starts_with_auto_is_an_error_at_its_start() {
        assert_eq!(
            error("Drag / 3x8 automatic"),
            (
                1,
                11,
                "automatic".to_owned(),
                Expected::Sets(SetsExpected::SetItem)
            )
        );
        assert_eq!(groups("Drag / 3x8 auto@8")[0].modifiers().len(), 2);
    }

    #[test]
    fn whitespace_inside_ask_weight_is_accepted() {
        assert_eq!(groups("Drag / 3x8 ? +"), groups("Drag / 3x8 ?+"));
    }

    #[test]
    fn a_number_needs_a_digit_on_both_sides_of_its_point() {
        assert_eq!(
            error("Drag / 3x8 .5kg"),
            (1, 11, ".".to_owned(), Expected::Sets(SetsExpected::SetItem))
        );
        assert_eq!(
            error("Drag / 3x8 5.kg"),
            (
                1,
                12,
                ".".to_owned(),
                Expected::Sets(SetsExpected::CountOrUnit)
            )
        );
    }

    #[test]
    fn units_are_lowercase_only() {
        for (source, found) in [
            ("Drag / 3x8 60KG", "KG"),
            ("Drag / 3x8 60Lb", "Lb"),
            ("Drag / 3x8 60S", "S"),
        ] {
            assert_eq!(
                error(source),
                (
                    1,
                    13,
                    found.to_owned(),
                    Expected::Sets(SetsExpected::CountOrUnit)
                ),
                "{source}"
            );
        }
    }

    #[test]
    fn a_continuation_backslash_is_whitespace() {
        assert_eq!(groups("Drag / 3x7 \\ \r\n\n"), groups("Drag / 3x7"));
        assert_eq!(groups("Drag / 3x7 \\"), groups("Drag / 3x7"));
    }

    #[test]
    fn a_malformed_set_list_is_an_error() {
        let cases = [
            (
                "Drag / 3.5x8",
                7,
                "3.5",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / 3x8.5",
                9,
                "8.5",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / 3x8, 2x",
                14,
                "",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / 3x8-",
                11,
                "",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / 3x8 99",
                13,
                "",
                Expected::Sets(SetsExpected::CountOrUnit),
            ),
            (
                "Drag / 3x8 99 lb",
                14,
                "lb",
                Expected::Sets(SetsExpected::CountOrUnit),
            ),
            (
                "Drag / 3x8 2x4 1x1",
                15,
                "1x1",
                Expected::Sets(SetsExpected::NextSetGroup),
            ),
            (
                "Drag / 60kg, 3x8",
                11,
                ",",
                Expected::Sets(SetsExpected::CountAndReps),
            ),
            (
                "Drag / 3x8 @",
                12,
                "",
                Expected::Sets(SetsExpected::RpeValue),
            ),
            (
                "Drag / 3x8 ? 60kg",
                13,
                "60kg",
                Expected::Sets(SetsExpected::AskLoad),
            ),
            (
                "Drag / 3x8 (top / 60s",
                11,
                "(",
                Expected::Sets(SetsExpected::SetLabelEnd),
            ),
            (
                "Drag / 3x8 30s+",
                15,
                "",
                Expected::Sets(SetsExpected::RestAfterCountUp),
            ),
            (
                "Drag / 3x8 30s|",
                15,
                "",
                Expected::Sets(SetsExpected::TimerRest),
            ),
            (
                "Drag / 3x8 30s|60",
                17,
                "",
                Expected::Sets(SetsExpected::Seconds),
            ),
            (
                "Drag / 3x8 30s|6.5s",
                15,
                "6.5",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / 3x8 1.5s",
                11,
                "1.5",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / 3x8 #",
                11,
                "#",
                Expected::Sets(SetsExpected::SetItem),
            ),
            (
                "Drag / 3x8 60s autox",
                15,
                "autox",
                Expected::Sets(SetsExpected::SetItem),
            ),
            (
                "Drag / 9999999999x8",
                7,
                "9999999999",
                Expected::Number(NumberExpected::SmallerNumber),
            ),
        ];
        for (source, column, found, expected) in cases {
            assert_eq!(
                error(source),
                (1, column, found.to_owned(), expected),
                "{source}"
            );
        }
    }
}
