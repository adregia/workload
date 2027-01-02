//! Parses a property section: a key, `:`, and a value.
//!
//! # Rules
//!
//! - **(doc)** A property consists of a key, `:`, and a value.
//!   **(observed)** A key begins with an ASCII letter or `_`, followed by
//!   ASCII letters, digits, or `_`. Spaces and tabs may come before the `:`.
//!   Keys are case-sensitive.
//! - **(observed)** A section that starts with such a word and has no `:`
//!   after it is an error immediately after the word. When the word is
//!   followed by whitespace and then one of `!`, `(`, `)`, `[`, `]`, `{`,
//!   `|`, or `}`, the error is at that character, and likewise at a `?+`
//!   after the word. The words `auto` and `none` are left to the set parsers.
//! - Each recognized key dispatches to a dedicated value parser in a lookup
//!   table. **(observed)** Any other key (such as `Progress` or `tempo`) is an
//!   error at the key. Its value is parsed first, with the grammar described
//!   under "Function calls", so an error in the value is reported instead.
//! - **(observed)** An empty value is an error immediately after the `:`,
//!   regardless of the key and of any whitespace that follows.
//! - Whitespace may appear between any two tokens of a value, except between a
//!   number and its unit or between `-` and its number. By the exercise
//!   layer's rules, a line continuation may only terminate the section: inside
//!   parentheses or braces it produces an error at the `\`, and only a `/` may
//!   follow it. (Our own choice.)
//!
//! ## Function calls
//!
//! - **(observed)** The values of `progress:`, `update:`, and `id:` are
//!   function calls with one grammar: a name, then optionally a parenthesized,
//!   comma-separated list of arguments. A name begins with an ASCII letter or
//!   `_`, followed by ASCII letters, digits, or `_`. Names are case-sensitive,
//!   so `LP`, `Custom`, and `TAGS` are unknown functions. A call without
//!   parentheses has no arguments.
//! - **(observed)** An argument is a number with an optional unit (`lb`, `kg`,
//!   or `%`), which may be negative, or a state variable written `name: value`
//!   or `name+: value`. One comma may come before the first argument, so
//!   `lp(, 5lb)` is `lp(5lb)`. After any other comma an argument must follow:
//!   `lp(5lb,)` and `lp(,)` are errors at the position just after that comma.
//! - **(observed)** A value that is a list of numbers or a warmup set list
//!   (such as `3x5 60s`) calls no function, and neither does `none` outside
//!   `progress:`. That's an error at the property's key, and text after the
//!   list is an error where it starts. Any other word is a call with no
//!   arguments, so an unknown word is an error at the word.
//! - **(observed)** A list of numbers contains items separated by `,` or by
//!   whitespace. An item is a weight or percentage, which may be a decimal
//!   and may have a sign, or a whole number, optionally followed by `s` or by
//!   `x` and a second whole number. A `,` not followed by an item is an error
//!   immediately after it.
//! - **(observed)** The whole value is parsed before its key determines what
//!   it may contain. So text after a complete call, or after its script, is
//!   an error where it starts, even when the function is unknown. A script
//!   may follow any call, and is ignored after `lp`, `dp`, `sum`, and `tags`.
//! - **(observed)** Text that can't start a value is classified by its first
//!   token: a decimal with no weight unit, a word, or a single character. One
//!   of `!`, `(`, `)`, `[`, `]`, `{`, `|`, or `}` is an error at that
//!   character. Any other token is an error at the token when the rest of
//!   the value parses without it (as in `? lp(5lb)` or `@8`), and immediately
//!   after the `:` otherwise (as in `?` or `.5` alone). An item of a list of
//!   numbers follows the same rule after its `,`.
//! - **(observed)** In the position of a call's first argument, text that
//!   can't start an argument is an error immediately after the `(`. The error
//!   is at the text instead when the text starts with a word character or
//!   with one of the eight characters above, or when its first token is
//!   followed by at most one word and then a `)` or `,` (as in `lp(  ?)` and
//!   `lp(  ? 5lb)`). In any argument, a `+`, `-`, or `@` not directly
//!   followed by a digit is an error immediately after it, except that a
//!   sign followed by whitespace and a number is an error at that number (as
//!   in `lp(- 5lb)`). **(pending)** Upstream's choice between the `(` and
//!   the text when more text follows the first token, as in `lp(  ? ? )`
//!   (open question 92), and a `\` directly after the `(` and whitespace
//!   (open question 93). **(observed)** Upstream also parses several argument
//!   forms that Workload currently rejects as syntax (a leading `+`, an `@`
//!   before a number, a spaced sign before a unitless number, and `1 - 2`),
//!   and treats a tab around the `:` of a state variable differently (keeping
//!   a tab before `:` in the name, and reading the value after `:\t` as `0`);
//!   these are listed under "Observed, not yet applied" in the Parser Design
//!   Notes.
//! - **(observed)** Calling a function that the key doesn't accept is an
//!   error at the function's name, and so is every error in a function's
//!   arguments: their number, an increase without a unit, a state variable
//!   in place of a count (or a number in place of a state variable), a
//!   missing script, and an empty `tags`. In place of an increase or
//!   decrease, a state variable whose value has a unit is accepted and
//!   supplies none, so `lp(a: 5lb)` is `lp()`.
//! - **(observed)** Where a function takes a count (attempts, reps, a rep
//!   threshold, or a tag), the count is the whole part of the number written: a
//!   fraction and a unit are dropped, and a negative number stays negative. A
//!   count with no digit before its decimal point (`.5`) is an error at the
//!   function's name, except as a tag. A count that doesn't fit in 32 bits is
//!   clamped to `i32::MAX` or `i32::MIN`. (Our own choice for the 32 bits.)
//!
//! ## Keys
//!
//! - **(doc)** `progress:` accepts `none`, a built-in progression (`lp`, `dp`,
//!   or `sum`), or `custom`.
//!   - **(doc)** `lp` takes up to six arguments, with trailing arguments
//!     optional: the increase, successful attempts needed, current successful
//!     attempt, decrease, failed attempts needed, and current failed attempt.
//!     **(observed)** With no arguments (`lp()` or `lp`), the increase is
//!     `0lb`. Attempts needed of 0 are accepted.
//!   - **(doc)** `dp` takes an increase, minimum reps, and maximum reps.
//!     **(observed)** A maximum below the minimum is accepted.
//!   - **(doc)** `sum` takes a rep threshold and an increase.
//!   - **(doc)** An increase or decrease is a weight (`lb` or `kg`) or a
//!     percentage (`%`), and may be negative. **(observed)** One without a
//!     unit is an error.
//! - **(doc)** `custom` accepts state variables formatted as `name: value`, or
//!   `name+: value` to prompt the user for the value. A value is a number, a
//!   weight (`lb` or `kg`), or a percentage (`%`). **(observed)** A value may
//!   be negative. Anything else for a value is an error at the value.
//! - **(doc)** `custom(…)` is followed by a script: either a `{~`…`~}` script
//!   block or a braced reference reusing another exercise's script (such as
//!   `{ ...Sled Push }`). **(observed)** A script is required: `custom()`
//!   alone is an error at `custom`. Script block bodies are preserved
//!   verbatim. A script reuse names an exercise by label, name, and equipment,
//!   and takes no week or day: a `[` there is an error. Only whitespace may
//!   come before the closing `}`, and at most one script may follow.
//! - **(doc)** `update:` accepts `custom(…)` and its script. **(observed)**
//!   It takes no state variables: one is an error at `custom`.
//! - **(doc)** `warmup:` accepts `none` or a warmup set list, delegated to the
//!   set list parser. **(observed)** Any one word in place of `none` does the
//!   same.
//! - **(doc)** `superset:` takes a group name consisting of any text: the
//!   remainder of the section with surrounding whitespace and line
//!   continuations trimmed. **(observed)** The name is trimmed of spaces and
//!   tabs only, so a no-break space at its end belongs to it. It can't contain
//!   `!`, `(`, `)`, `[`, `]`, `{`, `|`, or `}`: any of them is an error where
//!   it appears.
//! - **(doc)** `used: none` designates a template that never appears in a
//!   workout. **(observed)** Any value that parses as a property value does
//!   the same: another word, a list of numbers, a warmup set list, or a call
//!   with its script. Text after a word is an error where it starts.
//! - **(doc)** `id:` accepts `tags(…)` with one or more numbers.
//!   **(observed)** `tags()` is an error at `tags`. A call with only named
//!   arguments, as in `tags(a: 1)`, is accepted and has no tags.
//! - Formatting a property produces `key: value`, which parses back to an
//!   equal property. (Our own choice.) The one exception is an empty tag
//!   list, which prints as `tags()`.

use crate::reuse::{self, Reuse};
use crate::scan::{
    Cursor, STANDALONE, SyntaxError, Trimmed, Uncompared, is_space_or_continuation,
    is_word_character, script_block_end,
};
use crate::sets::{self, Decimal, LoadUnit, SetList, SetsExpected, load_ahead, load_unit};
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

/// Syntax elements expected by the property parser when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyExpected {
    /// A progression specification following `progress:`.
    Progression,
    /// A `custom` call following `update:`.
    CustomCall,
    /// A value following `used:`.
    UsedNone,
    /// A `tags` call with at least one tag number following `id:`.
    Tags,
    /// A number, with an optional unit, as a call's argument.
    ArgumentValue,
    /// A `,` or closing `)` following an argument.
    ArgumentEnd,
    /// The number of arguments that the function takes.
    ArgumentCount,
    /// A weight or percentage increment (increase or decrease).
    Increment,
    /// A state variable written as `name: value`.
    VariableName,
    /// A `:` or `+:` separator after a state variable name.
    VariableSeparator,
    /// A numeric or load value for a state variable.
    VariableValue,
    /// A script block or a reused script following `custom(…)`.
    Script,
    /// An `update:` call without state variables.
    NoStateVariables,
    /// A closing `}` after a reused script reference.
    ScriptReuseEnd,
    /// A non-empty superset group name.
    SupersetName,
    /// A `:` after the word that starts a section.
    KeyColon,
    /// A key that names a property.
    KnownKey,
    /// `none`, a number, or a function call as a property's value.
    Value,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `property.progression`.
    PropertyExpected {
        Progression => "property.progression",
        CustomCall => "property.custom-call",
        UsedNone => "property.used-none",
        Tags => "property.tags",
        ArgumentValue => "property.argument-value",
        ArgumentEnd => "property.argument-end",
        ArgumentCount => "property.argument-count",
        Increment => "property.increment",
        VariableName => "property.variable-name",
        VariableSeparator => "property.variable-separator",
        VariableValue => "property.variable-value",
        Script => "property.script",
        NoStateVariables => "property.no-state-variables",
        ScriptReuseEnd => "property.script-reuse-end",
        SupersetName => "property.superset-name",
        KeyColon => "property.key-colon",
        KnownKey => "property.known-key",
        Value => "property.value",
    }
}

impl fmt::Display for PropertyExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Progression => "`none`, `lp`, `dp`, `sum`, or `custom`",
            Self::CustomCall => "`custom` and its script",
            Self::UsedNone => "`none` after `used:`",
            Self::Tags => "`tags` and at least one tag number",
            Self::ArgumentValue => "a number, with an optional `lb`, `kg`, or `%`, as the argument",
            Self::ArgumentEnd => "`,` or `)` after the argument",
            Self::ArgumentCount => "as many arguments as the function takes",
            Self::Increment => "an increase or decrease with `lb`, `kg`, or `%`",
            Self::VariableName => "a state variable written as `name: value`",
            Self::VariableSeparator => "`:` or `+:` after the state variable name",
            Self::VariableValue => "a number, with an optional `lb`, `kg`, or `%`",
            Self::Script => "a `{~`…`~}` script block or a `{ ...name }` script to reuse",
            Self::NoStateVariables => "no state variables, which belong on `progress:`",
            Self::ScriptReuseEnd => "`}` after the reused exercise",
            Self::SupersetName => "a superset group name",
            Self::KeyColon => "`:` after the property's key",
            Self::KnownKey => {
                "one of the keys `progress`, `update`, `warmup`, `superset`, `used`, or `id`"
            }
            Self::Value => "`none`, a number, or a function call as the value",
        })
    }
}

/// A parsed property section pairing a key with its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    key: String,
    value: PropertyValue,
}

impl Property {
    /// The property key before `:`, preserved as written.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The parsed value following `:`.
    pub fn value(&self) -> &PropertyValue {
        &self.value
    }
}

impl fmt::Display for Property {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.key, self.value)
    }
}

/// The parsed value of a property, determined by its key.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyValue {
    /// A `progress:` progression specification.
    Progress(Progress),
    /// An `update:` custom call and its script.
    Update(CustomCall),
    /// A `warmup:` set list, or `None` for `warmup: none`.
    Warmup(Option<SetList>),
    /// A `superset:` group name.
    Superset(SupersetGroup),
    /// `used: none`, marking a template excluded from workouts.
    Unused,
    /// An `id: tags(…)` tag list.
    Tags(Tags),
}

impl fmt::Display for PropertyValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Progress(progress) => progress.fmt(f),
            Self::Update(custom) => custom.fmt(f),
            Self::Warmup(None) | Self::Unused => f.write_str("none"),
            Self::Warmup(Some(sets)) => sets.fmt(f),
            Self::Superset(group) => group.fmt(f),
            Self::Tags(tags) => tags.fmt(f),
        }
    }
}

/// The group identifier of a `superset:` property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupersetGroup {
    name: String,
}

impl SupersetGroup {
    /// The group name with surrounding whitespace trimmed (guaranteed
    /// non-empty).
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for SupersetGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// The numeric tags of an `id: tags(…)` property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tags {
    numbers: Vec<i32>,
}

impl Tags {
    /// The tag numbers in written order. The list is empty for a call with
    /// only named arguments, such as `tags(a: 1)`.
    pub fn numbers(&self) -> &[i32] {
        &self.numbers
    }
}

impl fmt::Display for Tags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&call("tags", &self.numbers))
    }
}

/// A progression strategy configured via `progress:`.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Progress {
    /// `none`: disables progression.
    None,
    /// `lp(…)`: linear progression.
    Linear(LinearProgression),
    /// `dp(…)`: double progression.
    Double(DoubleProgression),
    /// `sum(…)`: rep-sum progression.
    Sum(SumProgression),
    /// `custom(…)`: custom script-driven progression.
    Custom(CustomCall),
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("none"),
            Self::Linear(linear) => linear.fmt(f),
            Self::Double(double) => double.fmt(f),
            Self::Sum(sum) => sum.fmt(f),
            Self::Custom(custom) => custom.fmt(f),
        }
    }
}

/// Arguments to `lp(…)`. Optional arguments are present only when every
/// preceding argument is also provided.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LinearProgression {
    increase: Increment,
    attempts_needed: Option<i32>,
    current_attempt: Option<i32>,
    decrease: Option<Increment>,
    failed_attempts_needed: Option<i32>,
    current_failed_attempt: Option<i32>,
    spans: Uncompared<CallSpans>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct CallSpans {
    pub(crate) arguments: Vec<Range<usize>>,
}

impl LinearProgression {
    /// The weight or percentage increase applied on success.
    pub fn increase(&self) -> &Increment {
        &self.increase
    }

    /// The number of successful attempts required before increasing.
    pub fn attempts_needed(&self) -> Option<i32> {
        self.attempts_needed
    }

    /// The current successful attempt count.
    pub fn current_attempt(&self) -> Option<i32> {
        self.current_attempt
    }

    /// The weight or percentage decrease applied on failure.
    pub fn decrease(&self) -> Option<&Increment> {
        self.decrease.as_ref()
    }

    /// The number of failed attempts required before decreasing.
    pub fn failed_attempts_needed(&self) -> Option<i32> {
        self.failed_attempts_needed
    }

    /// The current failed attempt count.
    pub fn current_failed_attempt(&self) -> Option<i32> {
        self.current_failed_attempt
    }

    pub(crate) fn spans(&self) -> &CallSpans {
        &self.spans.0
    }

    pub(crate) fn arguments(&self) -> Vec<String> {
        let arguments = [
            Some(self.increase.to_string()),
            self.attempts_needed.as_ref().map(i32::to_string),
            self.current_attempt.as_ref().map(i32::to_string),
            self.decrease.as_ref().map(Increment::to_string),
            self.failed_attempts_needed.as_ref().map(i32::to_string),
            self.current_failed_attempt.as_ref().map(i32::to_string),
        ];
        arguments.into_iter().flatten().collect()
    }

    pub(crate) fn with_counters(&self, current: i32, failed: i32) -> Self {
        let mut changed = self.clone();
        if failed != self.current_failed_attempt.unwrap_or(0) {
            changed.decrease.get_or_insert_with(Increment::none);
            changed.failed_attempts_needed.get_or_insert(1);
            changed.current_failed_attempt = Some(failed);
        }
        if changed.decrease.is_some() || current != self.current_attempt.unwrap_or(0) {
            changed.attempts_needed.get_or_insert(1);
            changed.current_attempt = Some(current);
        }
        changed
    }
}

impl fmt::Display for LinearProgression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&call("lp", self.arguments()))
    }
}

/// Arguments to `dp(…)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DoubleProgression {
    increase: Increment,
    min_reps: i32,
    max_reps: i32,
}

impl DoubleProgression {
    /// The weight or percentage increase applied once the rep ceiling is
    /// reached.
    pub fn increase(&self) -> &Increment {
        &self.increase
    }

    /// The lower bound of the target rep range.
    pub fn min_reps(&self) -> i32 {
        self.min_reps
    }

    /// The upper bound of the target rep range.
    pub fn max_reps(&self) -> i32 {
        self.max_reps
    }
}

impl fmt::Display for DoubleProgression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let args = [
            self.increase.to_string(),
            self.min_reps.to_string(),
            self.max_reps.to_string(),
        ];
        f.write_str(&call("dp", args))
    }
}

/// Arguments to `sum(…)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SumProgression {
    reps_threshold: i32,
    increase: Increment,
}

impl SumProgression {
    /// The total rep threshold required to trigger an increase.
    pub fn reps_threshold(&self) -> i32 {
        self.reps_threshold
    }

    /// The weight or percentage increase applied when the threshold is met.
    pub fn increase(&self) -> &Increment {
        &self.increase
    }
}

impl fmt::Display for SumProgression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let args = [self.reps_threshold.to_string(), self.increase.to_string()];
        f.write_str(&call("sum", args))
    }
}

/// A signed progression delta: a weight or a percentage of the current weight.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Increment {
    value: Decimal,
    unit: LoadUnit,
}

impl Increment {
    /// No increase or decrease: `0lb`.
    fn none() -> Self {
        Self {
            value: Decimal::new("0"),
            unit: LoadUnit::Pounds,
        }
    }

    /// The signed numeric value, including any leading `-`.
    pub fn value(&self) -> &Decimal {
        &self.value
    }

    /// The unit of measurement.
    pub fn unit(&self) -> LoadUnit {
        self.unit
    }
}

impl fmt::Display for Increment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.value, self.unit)
    }
}

/// A `custom(…)` invocation consisting of state variables and a script.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CustomCall {
    variables: Arc<[StateVariable]>,
    script: Arc<CustomScript>,
}

impl CustomCall {
    pub(crate) fn new(variables: Vec<StateVariable>, script: CustomScript) -> Self {
        Self {
            variables: variables.into(),
            script: Arc::new(script),
        }
    }

    pub(crate) fn with_variables(&self, variables: Vec<StateVariable>) -> Self {
        Self {
            variables: variables.into(),
            script: self.script.clone(),
        }
    }

    /// The state variables in written order.
    pub fn variables(&self) -> &[StateVariable] {
        &self.variables
    }

    /// The script block or script reuse following the call.
    pub fn script(&self) -> &CustomScript {
        &self.script
    }
}

impl fmt::Display for CustomCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = call("custom", self.variables.iter());
        write!(f, "{name} {}", self.script)
    }
}

/// A state variable declared in a `custom(…)` call and its initial value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StateVariable {
    name: String,
    prompt: bool,
    value: StateValue,
}

impl StateVariable {
    /// The variable identifier.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether `+` prompts the user for the value.
    pub fn prompts(&self) -> bool {
        self.prompt
    }

    /// The variable's initial value.
    pub fn value(&self) -> &StateValue {
        &self.value
    }
}

impl fmt::Display for StateVariable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prompt = if self.prompt { "+" } else { "" };
        write!(f, "{}{prompt}: {}", self.name, self.value)
    }
}

/// A signed numeric value with an optional unit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StateValue {
    value: Decimal,
    unit: Option<LoadUnit>,
}

impl StateValue {
    /// The signed numeric value, including any leading `-`.
    pub fn value(&self) -> &Decimal {
        &self.value
    }

    /// The unit of measurement, if specified.
    pub fn unit(&self) -> Option<LoadUnit> {
        self.unit
    }
}

impl fmt::Display for StateValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let unit = self.unit.map_or("", LoadUnit::as_str);
        write!(f, "{}{unit}", self.value)
    }
}

/// The script attached to a `custom(…)` call.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CustomScript {
    /// The verbatim body of a `{~`…`~}` script block.
    Block(String),
    /// A script reused from another exercise via `{ ...name }`.
    Reuse(Reuse),
}

impl fmt::Display for CustomScript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Block(body) => write!(f, "{{~{body}~}}"),
            Self::Reuse(reuse) => write!(f, "{{ {reuse} }}"),
        }
    }
}

fn call<T: fmt::Display>(name: &str, args: impl IntoIterator<Item = T>) -> String {
    let args: Vec<_> = args.into_iter().map(|arg| arg.to_string()).collect();
    format!("{name}({})", args.join(", "))
}

/// Where a property's key and value are in its line.
struct Place {
    key: Range<usize>,
    after_colon: usize,
}

impl Place {
    fn error(&self, expected: PropertyExpected) -> SyntaxError {
        SyntaxError {
            start: self.key.start,
            end: self.key.end,
            expected: expected.into(),
        }
    }
}

type Parser<T> = fn(&mut Cursor<'_>, &Place) -> Result<T, SyntaxError>;

const KEYS: [(&str, Parser<PropertyValue>); 6] = [
    ("progress", progress),
    ("update", update),
    ("warmup", warmup),
    ("superset", superset),
    ("used", used),
    ("id", id),
];

type Progression = fn(&Call) -> Result<Progress, SyntaxError>;

const PROGRESSIONS: [(&str, Progression); 3] = [("lp", linear), ("dp", double), ("sum", sum)];

fn lookup<T: Copy>(table: &[(&str, T)], name: &str) -> Option<T> {
    table
        .iter()
        .find_map(|&(known, value)| (known == name).then_some(value))
}

pub(crate) fn key<'a>(c: &mut Cursor<'a>) -> Option<&'a str> {
    let rest = c.rest();
    let key = identifier(rest)?;
    let after_colon = rest[key.len()..].after_spaces().strip_prefix(':')?;
    c.advance(rest.len() - after_colon.len());
    Some(key)
}

/// The error for a section that starts with a word no `:` follows, where the
/// word is none that a set list or section-wide values start with.
pub(crate) fn key_without_colon(c: &Cursor<'_>) -> Option<SyntaxError> {
    let rest = c.rest();
    let word = identifier(rest).filter(|&word| !matches!(word, "auto" | "none"))?;
    let after = &rest[word.len()..];
    let next = after.trim_start_matches(is_space_or_continuation);
    if next.starts_with(':') {
        return None;
    }
    let at = if next.starts_with(STANDALONE) || next.starts_with("?+") {
        c.pos() + rest.len() - next.len()
    } else {
        c.pos() + word.len()
    };
    Some(c.error_at(at, PropertyExpected::KeyColon))
}

pub(crate) fn parse(
    key: &str,
    key_start: usize,
    c: &mut Cursor<'_>,
) -> Result<Property, SyntaxError> {
    let place = Place {
        key: key_start..key_start + key.len(),
        after_colon: c.pos(),
    };
    c.skip_whitespace_and_continuations();
    let parse_value = lookup(&KEYS, key).unwrap_or(unknown);
    let value = parse_value(c, &place)?;
    Ok(Property {
        key: key.to_owned(),
        value,
    })
}

/// What a property's value contains before an unclosed `{~`.
pub(crate) enum BeforeScript {
    /// A function call, which a script may follow.
    Call,
    /// A function call and then text, which starts here.
    Text(usize),
    /// Anything else.
    NoCall,
}

pub(crate) fn before_script(key: &str, c: &mut Cursor<'_>) -> BeforeScript {
    c.skip_whitespace_and_continuations();
    let Some(name) = identifier(c.rest()).filter(|&name| name != "none") else {
        return BeforeScript::NoCall;
    };
    if matches!(key, "warmup" | "superset") || Call::parse(c, name).is_err() {
        return BeforeScript::NoCall;
    }
    c.skip_space();
    if c.rest().is_empty() {
        return BeforeScript::Call;
    }
    // A `\` between the call and the block leaves the block with no call
    // immediately before it.
    c.skip_whitespace_and_continuations();
    if c.rest().is_empty() {
        BeforeScript::NoCall
    } else {
        BeforeScript::Text(c.pos())
    }
}

fn word(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(text.len());
    &text[..end]
}

fn identifier(text: &str) -> Option<&str> {
    let end = text
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(text.len());
    Some(&text[..end])
        .filter(|name| name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
}

fn rest_text<'a>(c: &mut Cursor<'a>) -> &'a str {
    let rest = c.rest();
    c.advance(rest.len());
    rest.trim_end_matches(is_space_or_continuation)
}

fn unknown(c: &mut Cursor<'_>, place: &Place) -> Result<PropertyValue, SyntaxError> {
    written(c, place, PropertyExpected::Value)?;
    Err(place.error(PropertyExpected::KnownKey))
}

/// What the value of `progress:`, `update:`, `id:`, or an unknown key parses
/// as, before its key determines what it may be.
enum Written {
    None,
    Number,
    Call(Call, Option<CustomScript>),
}

/// Parses a whole value. Text that can't start a value is an error where it
/// starts when the rest of the value parses without it, and immediately after
/// the `:` otherwise. Text after a value is an error where it starts.
fn written(
    c: &mut Cursor<'_>,
    place: &Place,
    expected: PropertyExpected,
) -> Result<Written, SyntaxError> {
    let rest = c.rest();
    if number_item_ahead(rest) || identifier(rest).is_some() {
        return read(c, expected, false);
    }
    // Text that can't start a value: the error is at the text when the rest of
    // the value parses without it, and immediately after the `:` otherwise.
    let end = c.pos() + rest.len();
    let after = rest[unreadable_token(rest)..].after_spaces();
    let mut without = Cursor::new(c.text(), end - after.len(), end);
    let at_its_text = rest.starts_with(STANDALONE)
        || after.starts_with(STANDALONE)
        || !after.is_empty() && read(&mut without, expected, true).is_ok();
    let at = if at_its_text {
        c.pos()
    } else {
        place.after_colon
    };
    Err(c.error_at(at, expected))
}

/// Parses a value. A value that is parsed only to check whether it parses
/// (`probing`) reports each error at its text.
fn read(
    c: &mut Cursor<'_>,
    expected: PropertyExpected,
    probing: bool,
) -> Result<Written, SyntaxError> {
    let rest = c.rest();
    let written = if word(rest) == "none" {
        c.advance("none".len());
        Written::None
    } else if number_item_ahead(rest) {
        number_list(c, expected, probing)?;
        Written::Number
    } else if let Some(name) = identifier(rest) {
        let call = Call::parse(c, name)?;
        Written::Call(call, script(c)?)
    } else {
        return Err(c.error(expected));
    };
    c.skip_whitespace_and_continuations();
    match c.peek() {
        Some(_) => Err(c.error(expected)),
        None => Ok(written),
    }
}

/// The length of the text that no value and no number of a list starts
/// with: a number with a decimal point and no weight unit, a word, or one
/// other character.
fn unreadable_token(text: &str) -> usize {
    let mut c = Cursor::new(text, 0, text.len());
    let number = c.number().map_or(0, |number| number.as_str().len());
    let word = identifier(text).map_or(0, str::len);
    let first = text.chars().next().map_or(0, char::len_utf8);
    number.max(word).max(first)
}

/// Whether the text starts with a number that a list of numbers may hold: a
/// whole number, or a weight (which may have a sign and a decimal point).
fn number_item_ahead(text: &str) -> bool {
    let mut c = Cursor::new(text, 0, text.len());
    load_ahead(&c) || (c.number()).is_some_and(|number| !number.as_str().contains('.'))
}

/// Reads a value that starts with a number: numbers separated by whitespace
/// or commas. Each is a weight, or a whole number with an optional `s`, or
/// with an `x` and a second whole number.
fn number_list(
    c: &mut Cursor<'_>,
    expected: PropertyExpected,
    probing: bool,
) -> Result<(), SyntaxError> {
    let end = c.pos() + c.rest().len();
    let mut after_comma = None;
    loop {
        let item = c.pos();
        let rest = c.rest();
        if !number_item_ahead(rest) {
            let Some(after_comma) = after_comma.filter(|_| !probing) else {
                return Err(c.error_at(item, expected));
            };
            let mut without = Cursor::new(c.text(), item + unreadable_token(rest), end);
            without.skip_whitespace_and_continuations();
            let at_its_text = rest.starts_with(STANDALONE)
                || !rest.starts_with(',')
                    && number_item_ahead(without.rest())
                    && number_list(&mut without, expected, true).is_ok();
            let at = if at_its_text { item } else { after_comma };
            return Err(c.error_at(at, expected));
        }
        if load_ahead(c) {
            c.advance(usize::from(rest.starts_with(['-', '+'])));
            c.number();
            load_unit(c);
        } else {
            c.number();
            if c.eat("s") {
                if c.peek() == Some('|') {
                    return Err(c.error_at(item, expected));
                }
            } else {
                let mut ahead = Cursor::new(c.text(), c.pos(), end);
                ahead.skip_whitespace_and_continuations();
                if ahead.eat("x") {
                    let after_x = ahead.pos();
                    ahead.skip_whitespace_and_continuations();
                    if !number_item_ahead(ahead.rest()) || load_ahead(&ahead) {
                        return Err(c.error_at(after_x, expected));
                    }
                    ahead.number();
                    c.advance(ahead.pos() - c.pos());
                }
            }
        }
        let after = c.pos();
        c.skip_whitespace_and_continuations();
        let comma = c.eat(",");
        let separated = comma || c.pos() > after;
        after_comma = comma.then_some(c.pos());
        c.skip_whitespace_and_continuations();
        match (c.peek(), after_comma) {
            (None, Some(after_comma)) => return Err(c.error_at(after_comma, expected)),
            (None, None) => return Ok(()),
            (Some(_), _) if !separated => return Err(c.error(expected)),
            (Some(_), _) => {}
        }
    }
}

fn progress(c: &mut Cursor<'_>, place: &Place) -> Result<PropertyValue, SyntaxError> {
    let expected = PropertyExpected::Progression;
    let progress = match written(c, place, expected)? {
        Written::None => Progress::None,
        Written::Number => return Err(place.error(expected)),
        Written::Call(call, script) => match &c.text()[call.name.clone()] {
            "custom" => Progress::Custom(custom(&call, script)?),
            name => {
                let Some(progression) = lookup(&PROGRESSIONS, name) else {
                    return Err(call.error(expected));
                };
                progression(&call)?
            }
        },
    };
    Ok(PropertyValue::Progress(progress))
}

fn update(c: &mut Cursor<'_>, place: &Place) -> Result<PropertyValue, SyntaxError> {
    let expected = PropertyExpected::CustomCall;
    let Written::Call(call, script) = written(c, place, expected)? else {
        return Err(place.error(expected));
    };
    if &c.text()[call.name.clone()] != "custom" {
        return Err(call.error(expected));
    }
    let custom = custom(&call, script)?;
    if !custom.variables().is_empty() {
        return Err(call.error(PropertyExpected::NoStateVariables));
    }
    Ok(PropertyValue::Update(custom))
}

fn warmup(c: &mut Cursor<'_>, place: &Place) -> Result<PropertyValue, SyntaxError> {
    if c.rest().is_empty() {
        return Err(c.error_at(place.after_colon, SetsExpected::WarmupItem));
    }
    if let Some(word) = identifier(c.rest()) {
        c.advance(word.len());
        return Ok(PropertyValue::Warmup(None));
    }
    sets::warmup(c, place.after_colon).map(|sets| PropertyValue::Warmup(Some(sets)))
}

fn superset(c: &mut Cursor<'_>, place: &Place) -> Result<PropertyValue, SyntaxError> {
    let start = c.pos();
    let name = rest_text(c);
    if name.is_empty() {
        return Err(c.error_at(place.after_colon, PropertyExpected::SupersetName));
    }
    if let Some(at) = name.find(STANDALONE) {
        return Err(c.error_at(start + at, PropertyExpected::SupersetName));
    }
    Ok(PropertyValue::Superset(SupersetGroup {
        name: name.to_owned(),
    }))
}

fn used(c: &mut Cursor<'_>, place: &Place) -> Result<PropertyValue, SyntaxError> {
    if c.rest().is_empty() {
        return Err(c.error_at(place.after_colon, PropertyExpected::UsedNone));
    }
    written(c, place, PropertyExpected::UsedNone)?;
    Ok(PropertyValue::Unused)
}

fn id(c: &mut Cursor<'_>, place: &Place) -> Result<PropertyValue, SyntaxError> {
    let expected = PropertyExpected::Tags;
    let Written::Call(call, _) = written(c, place, expected)? else {
        return Err(place.error(expected));
    };
    if &c.text()[call.name.clone()] != "tags" {
        return Err(call.error(expected));
    }
    let numbers = call.arguments.iter().filter_map(|argument| match argument {
        Argument::Value(value) => Some(whole(value)),
        Argument::Variable(_) => None,
    });
    let numbers: Vec<_> = numbers.collect();
    if call.arguments.is_empty() {
        return Err(call.error(expected));
    }
    Ok(PropertyValue::Tags(Tags { numbers }))
}

fn linear(call: &Call) -> Result<Progress, SyntaxError> {
    let arguments = &call.arguments;
    if arguments.len() > 6 {
        return Err(call.error(PropertyExpected::ArgumentCount));
    }
    let increase = arguments.first().map(|argument| call.increment(argument));
    let increase = increase.transpose()?.unwrap_or_else(Increment::none);
    let count = |at: usize| arguments.get(at).map(|argument| call.count(argument));
    Ok(Progress::Linear(LinearProgression {
        increase,
        attempts_needed: count(1).transpose()?,
        current_attempt: count(2).transpose()?,
        decrease: (arguments.get(3).map(|argument| call.increment(argument))).transpose()?,
        failed_attempts_needed: count(4).transpose()?,
        current_failed_attempt: count(5).transpose()?,
        spans: Uncompared(call.spans.clone()),
    }))
}

fn double(call: &Call) -> Result<Progress, SyntaxError> {
    let [increase, min_reps, max_reps] = call.arguments.as_slice() else {
        return Err(call.error(PropertyExpected::ArgumentCount));
    };
    Ok(Progress::Double(DoubleProgression {
        increase: call.increment(increase)?,
        min_reps: call.count(min_reps)?,
        max_reps: call.count(max_reps)?,
    }))
}

fn sum(call: &Call) -> Result<Progress, SyntaxError> {
    let (reps_threshold, increase) = match call.arguments.as_slice() {
        [] | [_, _, _, ..] => return Err(call.error(PropertyExpected::ArgumentCount)),
        [_] => return Err(call.error(PropertyExpected::Increment)),
        [reps_threshold, increase] => (reps_threshold, increase),
    };
    Ok(Progress::Sum(SumProgression {
        reps_threshold: call.count(reps_threshold)?,
        increase: call.increment(increase)?,
    }))
}

fn custom(call: &Call, script: Option<CustomScript>) -> Result<CustomCall, SyntaxError> {
    let mut variables = Vec::with_capacity(call.arguments.len());
    for argument in &call.arguments {
        match argument {
            Argument::Variable(variable) => variables.push(variable.clone()),
            Argument::Value(_) => return Err(call.error(PropertyExpected::VariableName)),
        }
    }
    let Some(script) = script else {
        return Err(call.error(PropertyExpected::Script));
    };
    Ok(CustomCall::new(variables, script))
}

fn script(c: &mut Cursor<'_>) -> Result<Option<CustomScript>, SyntaxError> {
    c.skip_whitespace_and_continuations();
    if c.rest().starts_with("{~") {
        let body = c.pos() + 2;
        let end = script_block_end(c.text(), body)
            .expect("the segment that holds an unclosed script block is not parsed");
        c.advance(end - c.pos());
        return Ok(Some(CustomScript::Block(
            c.text()[body..end - 2].to_owned(),
        )));
    }
    if !c.eat("{") {
        return Ok(None);
    }
    c.skip_whitespace_and_continuations();
    let reuse = reuse::target(c)?;
    c.skip_whitespace_and_continuations();
    if !c.eat("}") {
        return Err(c.error(PropertyExpected::ScriptReuseEnd));
    }
    Ok(Some(CustomScript::Reuse(reuse)))
}

fn whole(value: &StateValue) -> i32 {
    let text = value.value.as_str();
    let digits = text.find('.').map_or(text, |point| &text[..point]);
    let limit = if text.starts_with('-') {
        i32::MIN
    } else {
        i32::MAX
    };
    match digits {
        "" | "-" => 0,
        digits => digits.parse().unwrap_or(limit),
    }
}

enum Argument {
    Value(StateValue),
    Variable(StateVariable),
}

struct Call {
    name: Range<usize>,
    arguments: Vec<Argument>,
    spans: CallSpans,
}

impl Call {
    fn parse(c: &mut Cursor<'_>, name: &str) -> Result<Self, SyntaxError> {
        let start = c.pos();
        c.advance(name.len());
        let name_span = start..c.pos();
        let mut arguments = Vec::new();
        let mut spans = CallSpans::default();
        c.skip_whitespace_and_continuations();
        if !c.eat("(") {
            return Ok(Self {
                name: name_span,
                arguments,
                spans,
            });
        }
        let after_separator = c.pos();
        c.skip_whitespace_and_continuations();
        let mut after_comma = c.eat(",").then(|| c.pos());
        loop {
            c.skip_whitespace_and_continuations();
            match (after_comma, c.peek()) {
                (None, Some(')')) => {
                    c.advance(1);
                    break;
                }
                (Some(after_comma), None | Some(')' | ',')) => {
                    return Err(c.error_at(after_comma, PropertyExpected::ArgumentValue));
                }
                _ => {}
            }
            let after_open = arguments.is_empty().then_some(after_separator);
            if let Some(at) = unreadable_argument(c, after_open) {
                return Err(c.error_at(at, PropertyExpected::ArgumentValue));
            }
            let argument_start = c.pos();
            arguments.push(argument(c)?);
            spans.arguments.push(c.read_since(argument_start));
            c.skip_whitespace_and_continuations();
            if c.eat(")") {
                break;
            }
            if !c.eat(",") {
                return Err(c.error(PropertyExpected::ArgumentEnd));
            }
            after_comma = Some(c.pos());
        }
        Ok(Self {
            name: name_span,
            arguments,
            spans,
        })
    }

    fn error(&self, expected: PropertyExpected) -> SyntaxError {
        SyntaxError {
            start: self.name.start,
            end: self.name.end,
            expected: expected.into(),
        }
    }

    /// A count: the whole part of a number, which must have a digit before
    /// any decimal point. A named argument isn't a count.
    fn count(&self, argument: &Argument) -> Result<i32, SyntaxError> {
        match argument {
            Argument::Value(value)
                if !value
                    .value
                    .as_str()
                    .trim_start_matches('-')
                    .starts_with('.') =>
            {
                Ok(whole(value))
            }
            _ => Err(self.error(PropertyExpected::ArgumentValue)),
        }
    }

    /// An increase or decrease: a number with a unit. A named argument whose
    /// value has a unit is accepted in its place, and supplies none.
    fn increment(&self, argument: &Argument) -> Result<Increment, SyntaxError> {
        let (value, named) = match argument {
            Argument::Value(value) => (value, false),
            Argument::Variable(variable) => (&variable.value, true),
        };
        let Some(unit) = value.unit else {
            return Err(self.error(PropertyExpected::Increment));
        };
        if named {
            return Ok(Increment::none());
        }
        Ok(Increment {
            value: value.value.clone(),
            unit,
        })
    }
}

/// Where the error is for text that can't start an argument: immediately after
/// the `(` when the text is where the first argument goes, and immediately
/// after a sign or `@` not followed by a number. Any other text is left for the
/// argument's own error, which is where the text starts.
fn unreadable_argument(c: &Cursor<'_>, after_open: Option<usize>) -> Option<usize> {
    let rest = c.rest();
    let first = rest.chars().next()?;
    let digit = |text: &str| text.starts_with(|start: char| start.is_ascii_digit());
    let after_first = &rest[first.len_utf8()..];
    match first {
        '.' | '-' if digit(after_first) || rest.starts_with("-.") => None,
        '+' | '-' if digit(after_first.after_spaces()) => {
            Some(c.pos() + rest.len() - after_first.after_spaces().len())
        }
        '+' | '-' | '@' => (!digit(after_first)).then_some(c.pos() + 1),
        _ if is_word_character(first) || STANDALONE.contains(&first) => None,
        _ => {
            let after = after_first.after_spaces();
            let after_word = after.trim_start_matches(is_word_character).after_spaces();
            let call_goes_on = after_word.starts_with([')', ',']);
            after_open.filter(|_| !call_goes_on)
        }
    }
}

fn argument(c: &mut Cursor<'_>) -> Result<Argument, SyntaxError> {
    let Some(name) = identifier(c.rest()) else {
        return value(c, PropertyExpected::ArgumentValue).map(Argument::Value);
    };
    let name_start = c.pos();
    c.advance(name.len());
    c.skip_whitespace_and_continuations();
    let before_plus = c.pos();
    let prompt = c.eat("+");
    c.skip_whitespace_and_continuations();
    if !c.eat(":") {
        return Err(c.error(PropertyExpected::VariableSeparator));
    }
    c.skip_whitespace_and_continuations();
    // The whitespace between a name and its `+` belongs to the name.
    let name = if prompt {
        &c.text()[name_start..before_plus]
    } else {
        name
    };
    Ok(Argument::Variable(StateVariable {
        name: name.to_owned(),
        prompt,
        value: value(c, PropertyExpected::VariableValue)?,
    }))
}

fn value(c: &mut Cursor<'_>, missing: PropertyExpected) -> Result<StateValue, SyntaxError> {
    let rest = c.rest();
    let negative = rest
        .strip_prefix('-')
        .is_some_and(|digits| digits.starts_with(|ch: char| ch.is_ascii_digit() || ch == '.'));
    c.advance(usize::from(negative));
    let Some(number) = c.number() else {
        return Err(c.error_at(c.pos() - usize::from(negative), missing));
    };
    let value = Decimal::new(&rest[..usize::from(negative) + number.as_str().len()]);
    Ok(StateValue {
        value,
        unit: load_unit(c),
    })
}

#[cfg(test)]
mod tests {
    use crate::testing::{check, parsed};

    #[test]
    fn a_key_is_a_case_sensitive_ascii_identifier_with_optional_spaces_before_its_colon() {
        check(
            parsed,
            &[
                (
                    "Drag / progress : none / Progress: none / rest_2: x",
                    &[
                        "Drag / property progress: none / invalid / invalid",
                        "1:25 \"Progress\" => Property(KnownKey)",
                        "1:42 \"rest_2\" => Property(KnownKey)",
                    ],
                ),
                (
                    "Drag / tempo-2: x",
                    &["Drag / invalid", "1:12 \"-\" => Property(KeyColon)"],
                ),
            ],
        );
    }

    #[test]
    fn an_unknown_key_is_an_error_at_the_key_once_its_value_parses() {
        check(
            parsed,
            &[
                (
                    "Drag / tempo:  3-1-1 (slow) \\\n/ 2x9",
                    &["Drag / invalid / sets 2x9", "1:16 \"-\" => Property(Value)"],
                ),
                (
                    "Drag / note:",
                    &["Drag / invalid", "1:12 \"\" => Property(Value)"],
                ),
            ],
        );
    }

    #[test]
    fn whitespace_may_come_between_tokens_but_not_inside_a_number_and_its_unit_or_sign() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp ( 5lb , 2 ) ",
                    &["Drag / property progress: lp(5lb, 2)"],
                ),
                (
                    "Drag / progress:lp(5lb,2)",
                    &["Drag / property progress: lp(5lb, 2)"],
                ),
                (
                    "Drag / progress: custom( a + : -1 ) {~~}",
                    &["Drag / property progress: custom(a +: -1) {~~}"],
                ),
                (
                    "Drag / progress: lp(5 lb)",
                    &["Drag / invalid", "1:22 \"lb\" => Property(ArgumentEnd)"],
                ),
                (
                    "Drag / progress: lp(- 5lb)",
                    &["Drag / invalid", "1:22 \"5lb\" => Property(ArgumentValue)"],
                ),
                ("Drag / id: tags (1)", &["Drag / property id: tags(1)"]),
            ],
        );
    }

    #[test]
    fn progress_takes_none_or_a_call_to_lp_dp_sum_or_custom() {
        check(
            parsed,
            &[
                ("Drag / progress: none", &["Drag / property progress: none"]),
                (
                    "Drag / progress: lp(5lb)",
                    &["Drag / property progress: lp(5lb)"],
                ),
                (
                    "Drag / progress: dp(2.5kg, 8, 12)",
                    &["Drag / property progress: dp(2.5kg, 8, 12)"],
                ),
                (
                    "Drag / progress: sum(40, 5%)",
                    &["Drag / property progress: sum(40, 5%)"],
                ),
                (
                    "Drag / progress: custom() {~ go ~}",
                    &["Drag / property progress: custom() {~ go ~}"],
                ),
                (
                    "Drag / progress: linear(5lb)",
                    &["Drag / invalid", "1:17 \"linear\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: LP(5lb)",
                    &["Drag / invalid", "1:17 \"LP\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: Custom() {~~}",
                    &["Drag / invalid", "1:17 \"Custom\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:",
                    &["Drag / invalid", "1:16 \"\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: ?",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
            ],
        );
    }

    #[test]
    fn a_value_that_is_a_number_or_none_calls_nothing() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: 5",
                    &[
                        "Drag / invalid",
                        "1:7 \"progress\" => Property(Progression)",
                    ],
                ),
                (
                    "Drag / progress: 5lb",
                    &[
                        "Drag / invalid",
                        "1:7 \"progress\" => Property(Progression)",
                    ],
                ),
                (
                    "Drag / progress: .5",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / progress: none(1)",
                    &["Drag / invalid", "1:21 \"(\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: none extra",
                    &["Drag / invalid", "1:22 \"extra\" => Property(Progression)"],
                ),
                (
                    "Drag / update: none",
                    &["Drag / invalid", "1:7 \"update\" => Property(CustomCall)"],
                ),
                (
                    "Drag / update: 5",
                    &["Drag / invalid", "1:7 \"update\" => Property(CustomCall)"],
                ),
                (
                    "Drag / update: 5 extra",
                    &["Drag / invalid", "1:17 \"extra\" => Property(CustomCall)"],
                ),
                (
                    "Drag / id: none",
                    &["Drag / invalid", "1:7 \"id\" => Property(Tags)"],
                ),
                (
                    "Drag / id: 7kg",
                    &["Drag / invalid", "1:7 \"id\" => Property(Tags)"],
                ),
                (
                    "Drag / id: none(1)",
                    &["Drag / invalid", "1:15 \"(\" => Property(Tags)"],
                ),
                (
                    "Drag / id: -5",
                    &["Drag / invalid", "1:11 \"-\" => Property(Tags)"],
                ),
                (
                    "Drag / progress: 5.",
                    &["Drag / invalid", "1:18 \".\" => Property(Progression)"],
                ),
                (
                    "Drag / id: .",
                    &["Drag / invalid", "1:10 \" \" => Property(Tags)"],
                ),
                (
                    "Drag / progress: .x",
                    &["Drag / invalid", "1:17 \".\" => Property(Progression)"],
                ),
            ],
        );
    }

    #[test]
    fn a_function_name_ends_at_the_first_character_that_is_not_an_ascii_letter_digit_or_underscore()
    {
        check(
            parsed,
            &[
                (
                    "Drag / progress: nonee",
                    &["Drag / invalid", "1:17 \"nonee\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: noneé",
                    &["Drag / invalid", "1:21 \"é\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: lpé(5lb)",
                    &["Drag / invalid", "1:19 \"é\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: lp_2(5lb)",
                    &["Drag / invalid", "1:17 \"lp_2\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: _lp(5lb)",
                    &["Drag / invalid", "1:17 \"_lp\" => Property(Progression)"],
                ),
                (
                    "Drag / update: customé()",
                    &["Drag / invalid", "1:21 \"é\" => Property(CustomCall)"],
                ),
                (
                    "Drag / id: tagsé(1)",
                    &["Drag / invalid", "1:15 \"é\" => Property(Tags)"],
                ),
            ],
        );
    }

    #[test]
    fn a_call_may_leave_out_its_parentheses_and_what_follows_it_ends_the_section() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp",
                    &["Drag / property progress: lp(0lb)"],
                ),
                (
                    "Drag / progress: lp 5lb",
                    &["Drag / invalid", "1:20 \"5lb\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: dp",
                    &["Drag / invalid", "1:17 \"dp\" => Property(ArgumentCount)"],
                ),
                (
                    "Drag / progress: sum 40",
                    &["Drag / invalid", "1:21 \"40\" => Property(Progression)"],
                ),
                (
                    "Drag / id: tags",
                    &["Drag / invalid", "1:11 \"tags\" => Property(Tags)"],
                ),
                (
                    "Drag / progress: lp(5lb",
                    &["Drag / invalid", "1:23 \"\" => Property(ArgumentEnd)"],
                ),
                (
                    "Drag / progress: lp(5lb) extra",
                    &["Drag / invalid", "1:25 \"extra\" => Property(Progression)"],
                ),
            ],
        );
    }

    #[test]
    fn a_call_may_start_with_one_comma_and_an_argument_follows_every_other_comma() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp(, 5lb)",
                    &["Drag / property progress: lp(5lb)"],
                ),
                (
                    "Drag / progress: lp(,)",
                    &["Drag / invalid", "1:21 \")\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp( ,)",
                    &["Drag / invalid", "1:22 \")\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb,)",
                    &["Drag / invalid", "1:24 \")\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, )",
                    &["Drag / invalid", "1:24 \" \" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb,,2)",
                    &["Drag / invalid", "1:24 \",\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb 3)",
                    &["Drag / invalid", "1:24 \"3\" => Property(ArgumentEnd)"],
                ),
                (
                    "Drag / id: tags(,)",
                    &["Drag / invalid", "1:17 \")\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(,",
                    &["Drag / invalid", "1:21 \"\" => Property(ArgumentValue)"],
                ),
            ],
        );
    }

    #[test]
    fn lp_takes_up_to_six_arguments_and_none_means_an_increase_of_0lb() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp(5lb, 3, 1, -10%, 2, 0)",
                    &["Drag / property progress: lp(5lb, 3, 1, -10%, 2, 0)"],
                ),
                (
                    "Drag / progress: lp(5lb, 3)",
                    &["Drag / property progress: lp(5lb, 3)"],
                ),
                (
                    "Drag / progress: lp(5lb, 0)",
                    &["Drag / property progress: lp(5lb, 0)"],
                ),
                (
                    "Drag / progress: lp()",
                    &["Drag / property progress: lp(0lb)"],
                ),
                (
                    "Drag / progress: lp(5lb, 3, 1, -10%, 2, 0, 1)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentCount)"],
                ),
                (
                    "Drag / progress: lp(5)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(Increment)"],
                ),
                (
                    "Drag / progress: lp(5lb, 3, 1, 5)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(Increment)"],
                ),
                (
                    "Drag / progress: lp(-1.25kg)",
                    &["Drag / property progress: lp(-1.25kg)"],
                ),
            ],
        );
    }

    #[test]
    fn a_count_is_the_whole_part_of_its_number_without_its_unit() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp(5lb, 3.9, 1kg, 5lb, -2, 99999999999)",
                    &["Drag / property progress: lp(5lb, 3, 1, 5lb, -2, 2147483647)"],
                ),
                (
                    "Drag / progress: lp(5lb, -.5, -99999999999)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: dp(5lb, 8.5, 12%)",
                    &["Drag / property progress: dp(5lb, 8, 12)"],
                ),
                (
                    "Drag / progress: sum(40.9lb, 5lb)",
                    &["Drag / property progress: sum(40, 5lb)"],
                ),
                (
                    "Drag / id: tags(1.5, -2, 3kg, .5)",
                    &["Drag / property id: tags(1, -2, 3, 0)"],
                ),
            ],
        );
    }

    #[test]
    fn dp_takes_an_increase_and_the_minimum_and_maximum_reps() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: dp(2.5kg, 8, 12)",
                    &["Drag / property progress: dp(2.5kg, 8, 12)"],
                ),
                (
                    "Drag / progress: dp(2.5kg, 8)",
                    &["Drag / invalid", "1:17 \"dp\" => Property(ArgumentCount)"],
                ),
                (
                    "Drag / progress: dp(2.5kg, 8, 12, 14)",
                    &["Drag / invalid", "1:17 \"dp\" => Property(ArgumentCount)"],
                ),
                (
                    "Drag / progress: dp(5, 8, 12)",
                    &["Drag / invalid", "1:17 \"dp\" => Property(Increment)"],
                ),
                (
                    "Drag / progress: dp(5lb, 12, 8)",
                    &["Drag / property progress: dp(5lb, 12, 8)"],
                ),
            ],
        );
    }

    #[test]
    fn sum_takes_a_rep_threshold_and_an_increase() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: sum(40, 5lb)",
                    &["Drag / property progress: sum(40, 5lb)"],
                ),
                (
                    "Drag / progress: sum()",
                    &["Drag / invalid", "1:17 \"sum\" => Property(ArgumentCount)"],
                ),
                (
                    "Drag / progress: sum(40)",
                    &["Drag / invalid", "1:17 \"sum\" => Property(Increment)"],
                ),
                (
                    "Drag / progress: sum(5lb, 40)",
                    &["Drag / invalid", "1:17 \"sum\" => Property(Increment)"],
                ),
                (
                    "Drag / progress: sum(40, 5lb, 1)",
                    &["Drag / invalid", "1:17 \"sum\" => Property(ArgumentCount)"],
                ),
            ],
        );
    }

    #[test]
    fn a_named_argument_outside_custom_supplies_nothing_and_custom_takes_only_named_arguments() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp(by: 5lb)",
                    &["Drag / property progress: lp(0lb)"],
                ),
                (
                    "Drag / progress: sum(40, by: 5lb)",
                    &["Drag / property progress: sum(40, 0lb)"],
                ),
                ("Drag / id: tags(a: 1)", &["Drag / property id: tags()"]),
                (
                    "Drag / progress: custom(3) {~~}",
                    &[
                        "Drag / invalid",
                        "1:17 \"custom\" => Property(VariableName)",
                    ],
                ),
                (
                    "Drag / progress: lp(x)",
                    &[
                        "Drag / invalid",
                        "1:21 \")\" => Property(VariableSeparator)",
                    ],
                ),
                (
                    "Drag / progress: lp(5lb, x)",
                    &[
                        "Drag / invalid",
                        "1:26 \")\" => Property(VariableSeparator)",
                    ],
                ),
                (
                    "Drag / progress: sum(40, ?)",
                    &["Drag / invalid", "1:25 \"?\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: dp(by: 5lb, 8, 12)",
                    &["Drag / property progress: dp(0lb, 8, 12)"],
                ),
            ],
        );
    }

    #[test]
    fn custom_takes_state_variables_and_a_plus_prompts_for_a_value() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: custom(laps: 3, load+: -12.5kg, ratio: 0.5%) {~ go ~}",
                    &[
                        "Drag / property progress: custom(laps: 3, load+: -12.5kg, ratio: 0.5%) {~ go ~}",
                    ],
                ),
                (
                    "Drag / progress: custom(laps 3) {~~}",
                    &[
                        "Drag / invalid",
                        "1:29 \"3\" => Property(VariableSeparator)",
                    ],
                ),
                (
                    "Drag / progress: custom(laps: x) {~~}",
                    &["Drag / invalid", "1:30 \"x\" => Property(VariableValue)"],
                ),
                (
                    "Drag / progress: custom(laps: 3 4) {~~}",
                    &["Drag / invalid", "1:32 \"4\" => Property(ArgumentEnd)"],
                ),
                (
                    "Drag / progress: custom(laps: 3,) {~~}",
                    &["Drag / invalid", "1:32 \")\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: custom(2nd: 3) {~~}",
                    &["Drag / invalid", "1:25 \"nd\" => Property(ArgumentEnd)"],
                ),
                (
                    "Drag / progress: custom(laps:) {~~}",
                    &["Drag / invalid", "1:29 \")\" => Property(VariableValue)"],
                ),
            ],
        );
    }

    #[test]
    fn custom_needs_a_script_block_or_a_script_reuse() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: custom()",
                    &["Drag / invalid", "1:17 \"custom\" => Property(Script)"],
                ),
                (
                    "Drag / progress: custom",
                    &["Drag / invalid", "1:17 \"custom\" => Property(Script)"],
                ),
                (
                    "Drag / progress: custom() {~ a / b ~}",
                    &["Drag / property progress: custom() {~ a / b ~}"],
                ),
                (
                    "Drag / progress: custom(){~~}",
                    &["Drag / property progress: custom() {~~}"],
                ),
                (
                    "Drag / progress: custom() { ...heavy: Sled Push, harness }",
                    &["Drag / property progress: custom() { ...heavy: Sled Push, harness }"],
                ),
                (
                    "Drag / progress: custom() {...Sled Push",
                    &["Drag / invalid", "1:39 \"\" => Property(ScriptReuseEnd)"],
                ),
                (
                    "Drag / progress: custom() {...Sled Push[1]}",
                    &["Drag / invalid", "1:39 \"[\" => Property(ScriptReuseEnd)"],
                ),
                (
                    "Drag / progress: custom() {~ a ~} {~ b ~}",
                    &["Drag / invalid", "1:34 \"{\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: custom() {Sled Push}",
                    &["Drag / invalid", "1:27 \"Sled\" => Reuse(Start)"],
                ),
            ],
        );
    }

    #[test]
    fn update_takes_custom_with_a_script_and_no_state_variables() {
        check(
            parsed,
            &[
                (
                    "Drag / update: custom() {~ go ~}",
                    &["Drag / property update: custom() {~ go ~}"],
                ),
                (
                    "Drag / update: custom {~ go ~}",
                    &["Drag / property update: custom() {~ go ~}"],
                ),
                (
                    "Drag / update: custom() {...Sled Push}",
                    &["Drag / property update: custom() { ...Sled Push }"],
                ),
                (
                    "Drag / update: custom()",
                    &["Drag / invalid", "1:15 \"custom\" => Property(Script)"],
                ),
                (
                    "Drag / update: custom(a: 1) {~ go ~}",
                    &[
                        "Drag / invalid",
                        "1:15 \"custom\" => Property(NoStateVariables)",
                    ],
                ),
                (
                    "Drag / update: lp(5lb)",
                    &["Drag / invalid", "1:15 \"lp\" => Property(CustomCall)"],
                ),
                (
                    "Drag / update: Custom() {~~}",
                    &["Drag / invalid", "1:15 \"Custom\" => Property(CustomCall)"],
                ),
                (
                    "Drag / update:",
                    &["Drag / invalid", "1:14 \"\" => Property(CustomCall)"],
                ),
                (
                    "Drag / update: ?",
                    &["Drag / invalid", "1:14 \" \" => Property(CustomCall)"],
                ),
            ],
        );
    }

    #[test]
    fn warmup_takes_a_word_or_a_warmup_set_list() {
        check(
            parsed,
            &[
                ("Drag / warmup: none", &["Drag / property warmup: none"]),
                (
                    "Drag / warmup: 1x5 45lb, 2x3 60%",
                    &["Drag / property warmup: 1x5 45lb, 2x3 60%"],
                ),
                (
                    "Drag / warmup: noneé",
                    &["Drag / invalid", "1:19 \"é\" => Exercise(SectionEnd)"],
                ),
                (
                    "Drag / warmup: !1x5",
                    &["Drag / invalid", "1:15 \"!\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup:",
                    &["Drag / invalid", "1:14 \"\" => Sets(WarmupItem)"],
                ),
            ],
        );
    }

    #[test]
    fn superset_takes_the_rest_of_the_section_without_brackets_as_a_group_name() {
        check(
            parsed,
            &[
                (
                    "Drag / superset:  Push / Pull? no: (A)  \\\n/ 2x9",
                    &[
                        "Drag / property superset: Push / invalid / sets 2x9",
                        "1:29 \"?\" => Property(KeyColon)",
                    ],
                ),
                (
                    "Drag / superset: A / superset:",
                    &[
                        "Drag / property superset: A / invalid",
                        "1:30 \"\" => Property(SupersetName)",
                    ],
                ),
                (
                    "Drag / superset: {~ a / b ~}",
                    &["Drag / invalid", "1:17 \"{\" => Property(SupersetName)"],
                ),
            ],
        );
    }

    #[test]
    fn used_takes_one_word() {
        check(
            parsed,
            &[
                ("Drag / used: none", &["Drag / property used: none"]),
                ("Drag / used: any_word", &["Drag / property used: none"]),
                (
                    "Drag / used: noneé",
                    &["Drag / invalid", "1:17 \"é\" => Property(UsedNone)"],
                ),
                (
                    "Drag / used:",
                    &["Drag / invalid", "1:12 \"\" => Property(UsedNone)"],
                ),
                (
                    "Drag / used: none extra",
                    &["Drag / invalid", "1:18 \"extra\" => Property(UsedNone)"],
                ),
                (
                    "Drag / used: ?",
                    &["Drag / invalid", "1:12 \" \" => Property(UsedNone)"],
                ),
            ],
        );
    }

    #[test]
    fn id_takes_tags_with_one_or_more_numbers() {
        check(
            parsed,
            &[
                ("Drag / id: tags(1)", &["Drag / property id: tags(1)"]),
                (
                    "Drag / id: tags(7, 21, 0)",
                    &["Drag / property id: tags(7, 21, 0)"],
                ),
                (
                    "Drag / id: tags()",
                    &["Drag / invalid", "1:11 \"tags\" => Property(Tags)"],
                ),
                (
                    "Drag / id: tags",
                    &["Drag / invalid", "1:11 \"tags\" => Property(Tags)"],
                ),
                (
                    "Drag / id: TAGS(1)",
                    &["Drag / invalid", "1:11 \"TAGS\" => Property(Tags)"],
                ),
                (
                    "Drag / id: lp(5lb)",
                    &["Drag / invalid", "1:11 \"lp\" => Property(Tags)"],
                ),
                (
                    "Drag / id: mark(1)",
                    &["Drag / invalid", "1:11 \"mark\" => Property(Tags)"],
                ),
                (
                    "Drag / id:",
                    &["Drag / invalid", "1:10 \"\" => Property(Tags)"],
                ),
                (
                    "Drag / id: tags(1) extra",
                    &["Drag / invalid", "1:19 \"extra\" => Property(Tags)"],
                ),
                (
                    "Drag / id: tags(x)",
                    &[
                        "Drag / invalid",
                        "1:17 \")\" => Property(VariableSeparator)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_property_prints_as_key_and_value_without_optional_whitespace() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp( 5lb,3 ,1, -10% ,2,0 )",
                    &["Drag / property progress: lp(5lb, 3, 1, -10%, 2, 0)"],
                ),
                (
                    "Drag / progress: custom( a+ : 1lb ){...top: Sled Push[2:1]}",
                    &["Drag / invalid", "1:53 \"[\" => Property(ScriptReuseEnd)"],
                ),
                (
                    "Drag / update: custom(){~x~}",
                    &["Drag / property update: custom() {~x~}"],
                ),
                (
                    "Drag / warmup: 1x5  45lb ,2x3 60%",
                    &["Drag / property warmup: 1x5 45lb, 2x3 60%"],
                ),
                (
                    "Drag / superset:  A  B ",
                    &["Drag / property superset: A  B"],
                ),
                ("Drag / used: none", &["Drag / property used: none"]),
                (
                    "Drag / id: tags( 1 ,2 )",
                    &["Drag / property id: tags(1, 2)"],
                ),
                (
                    "Drag / tempo:  3 1 1 ",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
            ],
        );
    }

    #[test]
    fn a_section_that_starts_with_a_word_needs_a_colon_after_it() {
        check(
            parsed,
            &[
                (
                    "Drag / tempo",
                    &["Drag / invalid", "1:12 \"\" => Property(KeyColon)"],
                ),
                (
                    "Drag / tempo 2x9",
                    &["Drag / invalid", "1:12 \" \" => Property(KeyColon)"],
                ),
                (
                    "Drag / 2x9 / tempo   / 40s",
                    &[
                        "Drag / sets 2x9 / invalid / wide 40s",
                        "1:18 \" \" => Property(KeyColon)",
                    ],
                ),
                (
                    "Drag / 2x9 / tempo_2 x",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:20 \" \" => Property(KeyColon)",
                    ],
                ),
                (
                    "Drag / 2x9 / _",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:14 \"\" => Property(KeyColon)",
                    ],
                ),
                (
                    "Drag / 2x9 / tempo (slow)",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:19 \"(\" => Property(KeyColon)",
                    ],
                ),
                (
                    "Drag / 2x9 / tempo  |",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:20 \"|\" => Property(KeyColon)",
                    ],
                ),
                (
                    "Drag / 2x9 / tempo \\\n/ 40s",
                    &[
                        "Drag / sets 2x9 / invalid / wide 40s",
                        "1:18 \" \" => Property(KeyColon)",
                    ],
                ),
                ("Drag / 2x9 / auto", &["Drag / sets 2x9 / wide auto"]),
                (
                    "Drag / 2x9 / none",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:13 \"none\" => Sets(SectionWideValue)",
                    ],
                ),
                (
                    "Drag / 2x9 / autos",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:18 \"\" => Property(KeyColon)",
                    ],
                ),
                (
                    "Drag / 2x9 / tempo\u{a0}: x",
                    &[
                        "Drag / sets 2x9 / invalid",
                        "1:18 \"\\u{a0}\" => Property(KeyColon)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn the_value_of_an_unknown_key_is_parsed_before_the_key_is_refused() {
        check(
            parsed,
            &[
                (
                    "Drag / tempo: slow",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 3",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 3s",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 1x5 50%",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: slow(1, a: 2) {~ x ~}",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: none",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / _t: x",
                    &["Drag / invalid", "1:7 \"_t\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: slow down",
                    &["Drag / invalid", "1:19 \"down\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3 x",
                    &["Drag / invalid", "1:17 \"\" => Property(Value)"],
                ),
                (
                    "Drag / tempo:",
                    &["Drag / invalid", "1:13 \"\" => Property(Value)"],
                ),
                (
                    "Drag / tempo:   / 2x9",
                    &["Drag / invalid / sets 2x9", "1:13 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: \\\n/ 2x9",
                    &["Drag / invalid / sets 2x9", "1:13 \" \" => Property(Value)"],
                ),
            ],
        );
    }

    #[test]
    fn an_empty_value_is_an_error_immediately_after_the_colon() {
        check(
            parsed,
            &[
                (
                    "Drag / progress:  ",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / update: / 2x9",
                    &[
                        "Drag / invalid / sets 2x9",
                        "1:14 \" \" => Property(CustomCall)",
                    ],
                ),
                (
                    "Drag / id:\t",
                    &["Drag / invalid", "1:10 \"\\t\" => Property(Tags)"],
                ),
                (
                    "Drag / warmup:   ",
                    &["Drag / invalid", "1:14 \" \" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / superset: / 2x9",
                    &[
                        "Drag / invalid / sets 2x9",
                        "1:16 \" \" => Property(SupersetName)",
                    ],
                ),
                (
                    "Drag / used:  \\\n/ 2x9",
                    &[
                        "Drag / invalid / sets 2x9",
                        "1:12 \" \" => Property(UsedNone)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn text_that_cannot_start_a_value_is_an_error_at_it_or_immediately_after_the_colon() {
        check(
            parsed,
            &[
                (
                    "Drag / progress:  ?",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  \"lp\"",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  ülp",
                    &["Drag / invalid", "1:18 \"ülp\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  @",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  @8",
                    &["Drag / invalid", "1:18 \"@\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  -",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  - 5",
                    &["Drag / invalid", "1:18 \"-\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  +5",
                    &["Drag / invalid", "1:18 \"+\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  +x",
                    &["Drag / invalid", "1:18 \"+\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  (lp)",
                    &["Drag / invalid", "1:18 \"(\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  !lp",
                    &["Drag / invalid", "1:18 \"!\" => Property(Progression)"],
                ),
                (
                    "Drag / id:  [1]",
                    &["Drag / invalid", "1:12 \"[\" => Property(Tags)"],
                ),
                (
                    "Drag / update:  |",
                    &["Drag / invalid", "1:16 \"|\" => Property(CustomCall)"],
                ),
            ],
        );
    }

    #[test]
    fn the_whole_value_is_parsed_before_its_function_is_looked_up() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: jump(1) now",
                    &["Drag / invalid", "1:25 \"now\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: jump, 2",
                    &["Drag / invalid", "1:21 \",\" => Property(Progression)"],
                ),
                (
                    "Drag / id: jump(",
                    &["Drag / invalid", "1:16 \"\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / update: jump(1 2)",
                    &["Drag / invalid", "1:22 \"2\" => Property(ArgumentEnd)"],
                ),
                (
                    "Drag / progress: jump {~ x ~} y",
                    &["Drag / invalid", "1:30 \"y\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: jump {~ x ~}",
                    &["Drag / invalid", "1:17 \"jump\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: lp(5lb) {~ x ~}",
                    &["Drag / property progress: lp(5lb)"],
                ),
                (
                    "Drag / progress: dp(5lb, 3, 8) { ...Sled Push }",
                    &["Drag / property progress: dp(5lb, 3, 8)"],
                ),
                (
                    "Drag / id: tags(4) {~ x ~}",
                    &["Drag / property id: tags(4)"],
                ),
            ],
        );
    }

    #[test]
    fn text_where_the_first_argument_goes_is_an_error_at_it_after_any_whitespace() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp(  ?)",
                    &["Drag / invalid", "1:22 \"?\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(  ülb)",
                    &["Drag / invalid", "1:22 \"ülb\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb,  ?)",
                    &["Drag / invalid", "1:26 \"?\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(  +)",
                    &["Drag / invalid", "1:23 \")\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, @)",
                    &["Drag / invalid", "1:26 \")\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(  -.5lb)",
                    &["Drag / property progress: lp(-.5lb)"],
                ),
                (
                    "Drag / progress: lp(  .5lb)",
                    &["Drag / property progress: lp(.5lb)"],
                ),
                (
                    "Drag / progress: lp(  .)",
                    &["Drag / invalid", "1:22 \".\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(  [)",
                    &["Drag / invalid", "1:22 \"[\" => Property(ArgumentValue)"],
                ),
            ],
        );
    }

    #[test]
    fn a_value_that_starts_with_a_number_is_a_number_or_a_warmup_set_list() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: 5",
                    &[
                        "Drag / invalid",
                        "1:7 \"progress\" => Property(Progression)",
                    ],
                ),
                (
                    "Drag / progress: 5kg",
                    &[
                        "Drag / invalid",
                        "1:7 \"progress\" => Property(Progression)",
                    ],
                ),
                (
                    "Drag / progress: 5s",
                    &[
                        "Drag / invalid",
                        "1:7 \"progress\" => Property(Progression)",
                    ],
                ),
                (
                    "Drag / progress: 3x5",
                    &[
                        "Drag / invalid",
                        "1:7 \"progress\" => Property(Progression)",
                    ],
                ),
                (
                    "Drag / progress: 3 x 5 60s",
                    &[
                        "Drag / invalid",
                        "1:7 \"progress\" => Property(Progression)",
                    ],
                ),
                (
                    "Drag / progress: 5 x",
                    &["Drag / invalid", "1:20 \"\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: 5x  ",
                    &["Drag / invalid", "1:19 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / progress: 5abc",
                    &["Drag / invalid", "1:18 \"abc\" => Property(Progression)"],
                ),
                (
                    "Drag / progress: 5 (top)",
                    &["Drag / invalid", "1:19 \"(\" => Property(Progression)"],
                ),
                (
                    "Drag / id: 3x5-8",
                    &["Drag / invalid", "1:14 \"-\" => Property(Tags)"],
                ),
            ],
        );
    }

    #[test]
    fn a_named_argument_supplies_no_increase_and_is_not_a_count() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp(by: 5kg)",
                    &["Drag / property progress: lp(0lb)"],
                ),
                (
                    "Drag / progress: lp(by: 5%, 3lb)",
                    &["Drag / property progress: lp(0lb, 3)"],
                ),
                (
                    "Drag / progress: lp(a+: 5lb)",
                    &["Drag / property progress: lp(0lb)"],
                ),
                (
                    "Drag / progress: lp(by: 5)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(Increment)"],
                ),
                (
                    "Drag / progress: lp(5lb, by: 3)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, 1, by: 3)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, 1, 0, by: 5kg, 2)",
                    &["Drag / property progress: lp(5lb, 1, 0, 0lb, 2)"],
                ),
                (
                    "Drag / progress: lp(5lb, 1, 0, 5lb, by: 1)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, 1, 0, 5lb, 1, by: 1)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: dp(by: 5lb, 8, 12)",
                    &["Drag / property progress: dp(0lb, 8, 12)"],
                ),
                (
                    "Drag / progress: dp(5lb, by: 8, 12)",
                    &["Drag / invalid", "1:17 \"dp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: dp(5lb, 8, by: 12)",
                    &["Drag / invalid", "1:17 \"dp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: sum(40, by: 5lb)",
                    &["Drag / property progress: sum(40, 0lb)"],
                ),
                (
                    "Drag / progress: sum(by: 40, 5lb)",
                    &["Drag / invalid", "1:17 \"sum\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(a: 1, b: 2, c: 3, d: 4, e: 5, f: 6, g: 7)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentCount)"],
                ),
                ("Drag / id: tags(a: 1)", &["Drag / property id: tags()"]),
                (
                    "Drag / id: tags(a: 1, 7, b+: 5lb)",
                    &["Drag / property id: tags(7)"],
                ),
                (
                    "Drag / id: tags()",
                    &["Drag / invalid", "1:11 \"tags\" => Property(Tags)"],
                ),
            ],
        );
    }

    #[test]
    fn a_count_needs_a_digit_before_its_decimal_point() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp(5lb, .5)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, -.5)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, 1.5)",
                    &["Drag / property progress: lp(5lb, 1)"],
                ),
                (
                    "Drag / progress: lp(5lb, -1)",
                    &["Drag / property progress: lp(5lb, -1)"],
                ),
                (
                    "Drag / progress: lp(5lb, 1, .5)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, 1, 1, 1lb, .5)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, 1, 1, 1lb, 1, .5)",
                    &["Drag / invalid", "1:17 \"lp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: dp(5lb, .5, 8)",
                    &["Drag / invalid", "1:17 \"dp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: dp(5lb, 8, .5)",
                    &["Drag / invalid", "1:17 \"dp\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: sum(.5, 5lb)",
                    &["Drag / invalid", "1:17 \"sum\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(-.5lb)",
                    &["Drag / property progress: lp(-.5lb)"],
                ),
            ],
        );
    }

    #[test]
    fn the_whitespace_between_a_state_variable_and_its_plus_belongs_to_its_name() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: custom(a +: 1) {~~}",
                    &["Drag / property progress: custom(a +: 1) {~~}"],
                ),
                (
                    "Drag / progress: custom( a  + : -1 ) {~~}",
                    &["Drag / property progress: custom(a  +: -1) {~~}"],
                ),
                (
                    "Drag / progress: custom(a+ : 1) {~~}",
                    &["Drag / property progress: custom(a+: 1) {~~}"],
                ),
                (
                    "Drag / progress: custom(a : 1) {~~}",
                    &["Drag / property progress: custom(a: 1) {~~}"],
                ),
            ],
        );
    }

    #[test]
    fn text_where_an_argument_goes_is_an_error_at_it_unless_the_call_stops_there() {
        check(
            parsed,
            &[
                (
                    "Drag / progress: lp(  ?)",
                    &["Drag / invalid", "1:22 \"?\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(  ülb)",
                    &["Drag / invalid", "1:22 \"ülb\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(  .)",
                    &["Drag / invalid", "1:22 \".\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp( ü, 2)",
                    &["Drag / invalid", "1:21 \"ü\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(  ?",
                    &["Drag / invalid", "1:20 \" \" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(  \"a\")",
                    &["Drag / invalid", "1:20 \" \" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb,  \"a\")",
                    &["Drag / invalid", "1:26 \"\\\"\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb,  ?)",
                    &["Drag / invalid", "1:26 \"?\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(- 5lb)",
                    &["Drag / invalid", "1:22 \"5lb\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(+  5lb)",
                    &["Drag / invalid", "1:23 \"5lb\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(-  )",
                    &["Drag / invalid", "1:21 \" \" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(- , 2)",
                    &["Drag / invalid", "1:21 \" \" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(5lb, -)",
                    &["Drag / invalid", "1:26 \")\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(  +x)",
                    &["Drag / invalid", "1:23 \"x\" => Property(ArgumentValue)"],
                ),
                (
                    "Drag / progress: lp(@)",
                    &["Drag / invalid", "1:21 \")\" => Property(ArgumentValue)"],
                ),
            ],
        );
    }

    #[test]
    fn text_that_cannot_start_a_value_is_an_error_at_it_when_a_word_follows_its_first_character() {
        check(
            parsed,
            &[
                (
                    "Drag / progress:  ülp",
                    &["Drag / invalid", "1:18 \"ülp\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  +x",
                    &["Drag / invalid", "1:18 \"+\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  .x",
                    &["Drag / invalid", "1:18 \".\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  - x",
                    &["Drag / invalid", "1:18 \"-\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  ?x",
                    &["Drag / invalid", "1:18 \"?\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  ? x",
                    &["Drag / invalid", "1:18 \"?\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  =lp",
                    &["Drag / invalid", "1:18 \"=\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  é(1)",
                    &["Drag / invalid", "1:18 \"é\" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  \"lp\"",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  .5",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  ü",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
                (
                    "Drag / progress:  ? x y",
                    &["Drag / invalid", "1:16 \" \" => Property(Progression)"],
                ),
            ],
        );
    }

    #[test]
    fn a_value_that_starts_with_a_number_may_be_a_list_of_numbers() {
        check(
            parsed,
            &[
                (
                    "Drag / tempo: 3 1 1",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / progress: 3 1 1",
                    &[
                        "Drag / invalid",
                        "1:7 \"progress\" => Property(Progression)",
                    ],
                ),
                (
                    "Drag / tempo: 3x5 2 1",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 60kg 5",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 3, 5",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 3x5 -5kg",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 3 1 x",
                    &["Drag / invalid", "1:19 \"\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3x5 (a)",
                    &["Drag / invalid", "1:18 \"(\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3x5 @8",
                    &["Drag / invalid", "1:18 \"@\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3x5+",
                    &["Drag / invalid", "1:17 \"+\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3-5",
                    &["Drag / invalid", "1:15 \"-\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 5 %",
                    &["Drag / invalid", "1:16 \"%\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3x5 60s|70s",
                    &["Drag / invalid", "1:18 \"60s\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 5sx",
                    &["Drag / invalid", "1:16 \"x\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3,",
                    &["Drag / invalid", "1:16 \"\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3 ?",
                    &["Drag / invalid", "1:16 \"?\" => Property(Value)"],
                ),
            ],
        );
    }

    #[test]
    fn used_and_warmup_take_any_word_and_superset_takes_text_without_brackets() {
        check(
            parsed,
            &[
                ("Drag / used: 5", &["Drag / property used: none"]),
                ("Drag / used: _a", &["Drag / property used: none"]),
                ("Drag / used: a(1)", &["Drag / property used: none"]),
                ("Drag / used: a {~ x ~}", &["Drag / property used: none"]),
                (
                    "Drag / used: 5a",
                    &["Drag / invalid", "1:14 \"a\" => Property(UsedNone)"],
                ),
                (
                    "Drag / used: noneé",
                    &["Drag / invalid", "1:17 \"é\" => Property(UsedNone)"],
                ),
                (
                    "Drag / used:  ?",
                    &["Drag / invalid", "1:12 \" \" => Property(UsedNone)"],
                ),
                (
                    "Drag / used: (a)",
                    &["Drag / invalid", "1:13 \"(\" => Property(UsedNone)"],
                ),
                (
                    "Drag / used: a b",
                    &["Drag / invalid", "1:15 \"b\" => Property(UsedNone)"],
                ),
                ("Drag / warmup: abc", &["Drag / property warmup: none"]),
                ("Drag / warmup: none1", &["Drag / property warmup: none"]),
                (
                    "Drag / warmup: noneé",
                    &["Drag / invalid", "1:19 \"é\" => Exercise(SectionEnd)"],
                ),
                (
                    "Drag / warmup: none x",
                    &["Drag / invalid", "1:20 \"x\" => Exercise(SectionEnd)"],
                ),
                (
                    "Drag / warmup:  ?",
                    &["Drag / invalid", "1:14 \"\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: (a)",
                    &["Drag / invalid", "1:15 \"(\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / warmup: 1x5 ?",
                    &["Drag / invalid", "1:19 \"?\" => Sets(WarmupItem)"],
                ),
                (
                    "Drag / superset: a, b: c ? \"d\" é",
                    &["Drag / property superset: a, b: c ? \"d\" é"],
                ),
                (
                    "Drag / superset: a (b)",
                    &["Drag / invalid", "1:19 \"(\" => Property(SupersetName)"],
                ),
                (
                    "Drag / superset: {a}",
                    &["Drag / invalid", "1:17 \"{\" => Property(SupersetName)"],
                ),
                (
                    "Drag / superset: a ! b",
                    &["Drag / invalid", "1:19 \"!\" => Property(SupersetName)"],
                ),
                (
                    "Drag / superset: a | b",
                    &["Drag / invalid", "1:19 \"|\" => Property(SupersetName)"],
                ),
                (
                    "Drag / superset: [a]",
                    &["Drag / invalid", "1:17 \"[\" => Property(SupersetName)"],
                ),
                (
                    "Drag / superset: A\u{a0}",
                    &["Drag / property superset: A\u{a0}"],
                ),
                (
                    "Drag / superset:\u{a0}A",
                    &["Drag / property superset: \u{a0}A"],
                ),
            ],
        );
    }

    #[test]
    fn a_list_of_numbers_takes_weights_and_whole_numbers() {
        check(
            parsed,
            &[
                (
                    "Drag / tempo: -5kg",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: -5kg 3",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 3 +5kg",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 3x 5 60s, 2",
                    &["Drag / invalid", "1:7 \"tempo\" => Property(KnownKey)"],
                ),
                (
                    "Drag / tempo: 3,",
                    &["Drag / invalid", "1:16 \"\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3 , ",
                    &["Drag / invalid", "1:17 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3,,5",
                    &["Drag / invalid", "1:16 \",\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3, ?",
                    &["Drag / invalid", "1:16 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3, ? 5",
                    &["Drag / invalid", "1:17 \"?\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3, - 5",
                    &["Drag / invalid", "1:17 \"-\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3, )",
                    &["Drag / invalid", "1:17 \")\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3, a",
                    &["Drag / invalid", "1:16 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3, 3.5",
                    &["Drag / invalid", "1:16 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3, 3.5 2",
                    &["Drag / invalid", "1:17 \"3.5\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3, ? 5, ?",
                    &["Drag / invalid", "1:16 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3 -5",
                    &["Drag / invalid", "1:16 \"-\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3 3.5",
                    &["Drag / invalid", "1:16 \"3.5\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3 a",
                    &["Drag / invalid", "1:16 \"a\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3x3.5",
                    &["Drag / invalid", "1:16 \"3.5\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3x5kg",
                    &["Drag / invalid", "1:16 \"5kg\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3x",
                    &["Drag / invalid", "1:16 \"\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 5.",
                    &["Drag / invalid", "1:15 \".\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 60s|",
                    &["Drag / invalid", "1:14 \"60s\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 60s x",
                    &["Drag / invalid", "1:18 \"x\" => Property(Value)"],
                ),
            ],
        );
    }

    #[test]
    fn text_that_cannot_start_a_value_is_an_error_at_it_when_the_rest_parses_without_it() {
        check(
            parsed,
            &[
                (
                    "Drag / tempo: 3.5",
                    &["Drag / invalid", "1:13 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3.5, 2",
                    &["Drag / invalid", "1:13 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3.5 2",
                    &["Drag / invalid", "1:14 \"3.5\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: 3.5x2",
                    &["Drag / invalid", "1:14 \"3.5x2\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: .5",
                    &["Drag / invalid", "1:13 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: -5",
                    &["Drag / invalid", "1:14 \"-\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: -5 kg",
                    &["Drag / invalid", "1:13 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: - 5kg",
                    &["Drag / invalid", "1:14 \"-\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: ? lp(5lb)",
                    &["Drag / invalid", "1:14 \"?\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: ? ? x",
                    &["Drag / invalid", "1:13 \" \" => Property(Value)"],
                ),
                (
                    "Drag / tempo: ? (",
                    &["Drag / invalid", "1:14 \"?\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: (a)",
                    &["Drag / invalid", "1:14 \"(\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: é none",
                    &["Drag / invalid", "1:14 \"é\" => Property(Value)"],
                ),
                (
                    "Drag / tempo: ?",
                    &["Drag / invalid", "1:13 \" \" => Property(Value)"],
                ),
            ],
        );
    }

    #[test]
    fn a_word_with_ask_weight_after_it_is_an_error_at_the_ask_weight() {
        check(
            parsed,
            &[
                (
                    "Drag / x ?+",
                    &["Drag / invalid", "1:9 \"?\" => Property(KeyColon)"],
                ),
                (
                    "Drag / kg ?+",
                    &["Drag / invalid", "1:10 \"?\" => Property(KeyColon)"],
                ),
                (
                    "Drag / x ?",
                    &["Drag / invalid", "1:8 \" \" => Property(KeyColon)"],
                ),
            ],
        );
    }
}
