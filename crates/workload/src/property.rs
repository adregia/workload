//! Parses a property section: a key, `:`, and a value.
//!
//! # Rules
//!
//! - **(doc)** A property consists of a key, `:`, and a value. A key begins
//!   with an ASCII letter followed by ASCII letters, digits, or `_`, with
//!   optional whitespace before `:`. Keys are case-sensitive. (Our own choice
//!   for the characters, the whitespace, and the case.)
//! - Each recognized key dispatches to a dedicated value parser in a lookup
//!   table. Any unrecognized key (such as `Progress`) retains its value as raw
//!   text with surrounding whitespace and line continuations trimmed. (Our own
//!   choice.)
//! - Whitespace may appear between any two tokens of a value, except between a
//!   number and its unit or between `-` and its number. By the exercise
//!   layer's rules, a line continuation may only terminate the section: inside
//!   parentheses or braces it produces an error at the `\`, and only a `/` may
//!   follow it. (Our own choice.)
//! - Keyword identifiers (such as `none`, `lp`, or `tags`) are scanned up to
//!   the first character that isn't a letter, digit, or `_`, so `nonee` and
//!   `noneé` don't match `none`. (Our own choice.)
//! - **(doc)** `progress:` accepts `none`, a built-in progression (`lp`, `dp`,
//!   or `sum`), or `custom`. Every variant except `none` is a parenthesized,
//!   comma-separated call with positional arguments. (Our own choice for the
//!   positions.)
//!   **(pending)** Whether names may use other casing (such as `LP(…)`,
//!   `Custom(…)`, or `Tags(…)`). Until then, names are strictly lowercase.
//!   - **(doc)** `lp` takes up to six arguments, with trailing arguments
//!     optional: the increase, successful attempts needed, current successful
//!     attempt, decrease, failed attempts needed, and current failed attempt.
//!     **(pending)** Whether `lp()` with no arguments is accepted. Until then,
//!     it's rejected as an error.
//!     **(doc)** The attempts needed must be at least 1; that constraint is
//!     checked during validation rather than parsing.
//!   - **(doc)** `dp` takes an increase, minimum reps, and maximum reps.
//!   - **(doc)** `sum` takes a rep threshold and an increase.
//!   - **(doc)** An increase or decrease is a weight (`lb` or `kg`) or a
//!     percentage (`%`), and may be negative. All other arguments must be
//!     whole numbers; a trailing unit or letters (as in `sum(5lb, 40)`)
//!     produces an error at the number. (Our own choice for whole numbers and
//!     the error.)
//!     **(pending)** Whether an increase may omit its unit. Until then, it's
//!     rejected as an error.
//! - **(doc)** `custom` accepts state variables formatted as `name: value`, or
//!   `name+: value` to prompt the user for the value. A value is a number, a
//!   weight (`lb` or `kg`), or a percentage (`%`). Each argument requires a
//!   name following the same identifier rules as property keys. (Our own
//!   choice for names.)
//!   **(pending)** Whether a value may be negative (as in `step: -1`). Until
//!   then, negative values are accepted.
//!   **(pending)** Which other value types a state variable may hold. Until
//!   then, they're rejected as errors.
//! - **(doc)** `custom(…)` may be followed by a script: either a `{~`…`~}`
//!   script block or a braced reference reusing another exercise's script
//!   (such as `{ ...Sled Push }`). Script block bodies are preserved verbatim.
//!   Script reuse references follow the reuse section syntax, with only
//!   whitespace allowed before the closing `}`. At most one script may follow.
//!   (Our own choice.)
//!   **(pending)** Whether a script is required. Until then, it may be
//!   omitted.
//! - **(doc)** `update:` accepts `custom(…)` and its script, following the
//!   same rules as `progress:`.
//! - **(doc)** `warmup:` accepts `none` or a warmup set list, delegated to the
//!   set list parser.
//! - **(doc)** `superset:` takes a group name consisting of any text: the
//!   remainder of the section with surrounding whitespace and line
//!   continuations trimmed. (Our own choice for what is trimmed around it.)
//!   **(pending)** Whether the name may be empty. Until then, an empty name is
//!   rejected as an error.
//! - **(doc)** `used:` accepts `none`, designating a template that never
//!   appears in a workout.
//! - **(doc)** `id:` accepts `tags(…)` containing whole-number tags. (Our own
//!   choice for whole numbers.)
//!   **(pending)** Whether `tags()` may be empty. Until then, an empty list is
//!   rejected as an error.
//! - Formatting a property produces `key: value` (or `key:` when the value is
//!   empty), which parses back to an equal property. (Our own choice.)

use crate::reuse::{self, Reuse};
use crate::scan::{
    Cursor, NumberExpected, SyntaxError, is_whitespace_or_continuation, script_block_end,
};
use crate::sets::{self, Decimal, LoadUnit, SetList, load_unit};
use std::fmt;
use std::sync::Arc;

/// Syntax elements expected by the property parser when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyExpected {
    /// A progression specification following `progress:`.
    Progression,
    /// A `custom` call following `update:`.
    CustomCall,
    /// The `none` keyword following `used:`.
    UsedNone,
    /// A `tags` call following `id:`.
    Tags,
    /// An opening `(` for a call's argument list.
    ArgumentsStart,
    /// A `,` followed by another required argument.
    NextArgument,
    /// A `,` or closing `)` following an argument.
    ArgumentEnd,
    /// A closing `)` after the final accepted argument.
    ArgumentsEnd,
    /// A weight or percentage increment (increase or decrease).
    Increment,
    /// A unit (`lb`, `kg`, or `%`) for an increment.
    IncrementUnit,
    /// A state variable identifier.
    VariableName,
    /// A `:` or `+:` separator after a state variable name.
    VariableSeparator,
    /// A numeric or load value for a state variable.
    VariableValue,
    /// A closing `}` after a reused script reference.
    ScriptReuseEnd,
    /// A non-empty superset group name.
    SupersetName,
}

impl fmt::Display for PropertyExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Progression => "`none`, `lp`, `dp`, `sum` or `custom`",
            Self::CustomCall => "`custom` and its arguments",
            Self::UsedNone => "`none` after `used:`",
            Self::Tags => "`tags` and the tag numbers",
            Self::ArgumentsStart => "`(` after the function name",
            Self::NextArgument => "`,` and another argument",
            Self::ArgumentEnd => "`,` or `)` after the argument",
            Self::ArgumentsEnd => "`)` after the last argument",
            Self::Increment => "an increase or decrease with `lb`, `kg` or `%`",
            Self::IncrementUnit => "`lb`, `kg` or `%` after the number",
            Self::VariableName => "a state variable name",
            Self::VariableSeparator => "`:` or `+:` after the state variable name",
            Self::VariableValue => "a number, with an optional `lb`, `kg` or `%`",
            Self::ScriptReuseEnd => "`}` after the reused exercise",
            Self::SupersetName => "a superset group name",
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
        let value = self.value.to_string();
        let space = if value.is_empty() { "" } else { " " };
        write!(f, "{}:{space}{value}", self.key)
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
    /// The raw text value of an unrecognized property key.
    Unknown(String),
}

impl fmt::Display for PropertyValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Progress(progress) => progress.fmt(f),
            Self::Update(custom) => custom.fmt(f),
            Self::Warmup(None) | Self::Unused => f.write_str("none"),
            Self::Warmup(Some(sets)) => sets.fmt(f),
            Self::Superset(group) => group.fmt(f),
            Self::Unknown(text) => f.write_str(text),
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
    numbers: Vec<u32>,
}

impl Tags {
    /// The tag numbers in written order (guaranteed non-empty).
    pub fn numbers(&self) -> &[u32] {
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
    attempts_needed: Option<u32>,
    current_attempt: Option<u32>,
    decrease: Option<Increment>,
    failed_attempts_needed: Option<u32>,
    current_failed_attempt: Option<u32>,
}

impl LinearProgression {
    /// The weight or percentage increase applied on success.
    pub fn increase(&self) -> &Increment {
        &self.increase
    }

    /// The number of successful attempts required before increasing.
    pub fn attempts_needed(&self) -> Option<u32> {
        self.attempts_needed
    }

    /// The current successful attempt count.
    pub fn current_attempt(&self) -> Option<u32> {
        self.current_attempt
    }

    /// The weight or percentage decrease applied on failure.
    pub fn decrease(&self) -> Option<&Increment> {
        self.decrease.as_ref()
    }

    /// The number of failed attempts required before decreasing.
    pub fn failed_attempts_needed(&self) -> Option<u32> {
        self.failed_attempts_needed
    }

    /// The current failed attempt count.
    pub fn current_failed_attempt(&self) -> Option<u32> {
        self.current_failed_attempt
    }
}

impl fmt::Display for LinearProgression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let args = [
            Some(self.increase.to_string()),
            self.attempts_needed.as_ref().map(u32::to_string),
            self.current_attempt.as_ref().map(u32::to_string),
            self.decrease.as_ref().map(Increment::to_string),
            self.failed_attempts_needed.as_ref().map(u32::to_string),
            self.current_failed_attempt.as_ref().map(u32::to_string),
        ];
        f.write_str(&call("lp", args.iter().flatten()))
    }
}

/// Arguments to `dp(…)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DoubleProgression {
    increase: Increment,
    min_reps: u32,
    max_reps: u32,
}

impl DoubleProgression {
    /// The weight or percentage increase applied once the rep ceiling is
    /// reached.
    pub fn increase(&self) -> &Increment {
        &self.increase
    }

    /// The lower bound of the target rep range.
    pub fn min_reps(&self) -> u32 {
        self.min_reps
    }

    /// The upper bound of the target rep range.
    pub fn max_reps(&self) -> u32 {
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
    reps_threshold: u32,
    increase: Increment,
}

impl SumProgression {
    /// The total rep threshold required to trigger an increase.
    pub fn reps_threshold(&self) -> u32 {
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

/// A `custom(…)` invocation consisting of state variables and an optional
/// script.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CustomCall {
    variables: Arc<[StateVariable]>,
    script: Option<Arc<CustomScript>>,
}

impl CustomCall {
    pub(crate) fn new(variables: Vec<StateVariable>, script: Option<CustomScript>) -> Self {
        Self {
            variables: variables.into(),
            script: script.map(Arc::new),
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

    /// The script block or script reuse following the call, if present.
    pub fn script(&self) -> Option<&CustomScript> {
        self.script.as_deref()
    }
}

impl fmt::Display for CustomCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let script = (self.script.as_ref()).map_or(String::new(), |script| format!(" {script}"));
        write!(f, "{}{script}", call("custom", self.variables.iter()))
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

type Parser<T> = fn(&mut Cursor<'_>) -> Result<T, SyntaxError>;

const KEYS: [(&str, Parser<PropertyValue>); 6] = [
    ("progress", progress),
    ("update", update),
    ("warmup", warmup),
    ("superset", superset),
    ("used", used),
    ("id", id),
];

const PROGRESSIONS: [(&str, Parser<Progress>); 5] = [
    ("none", no_progress),
    ("lp", linear),
    ("dp", double),
    ("sum", sum),
    ("custom", custom_progress),
];

fn lookup<T: Copy>(table: &[(&str, T)], name: &str) -> Option<T> {
    table
        .iter()
        .find_map(|&(known, value)| (known == name).then_some(value))
}

pub(crate) fn key<'a>(c: &mut Cursor<'a>) -> Option<&'a str> {
    let rest = c.rest();
    let key = identifier(rest)?;
    let after_colon = rest[key.len()..].trim_start().strip_prefix(':')?;
    c.advance(rest.len() - after_colon.len());
    Some(key)
}

pub(crate) fn parse(key: &str, c: &mut Cursor<'_>) -> Result<Property, SyntaxError> {
    c.skip_whitespace_and_continuations();
    let parse_value = lookup(&KEYS, key).unwrap_or(unknown);
    let value = parse_value(c)?;
    Ok(Property {
        key: key.to_owned(),
        value,
    })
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
    Some(&text[..end]).filter(|name| name.starts_with(|c: char| c.is_ascii_alphabetic()))
}

fn keyword(
    c: &mut Cursor<'_>,
    expected: &str,
    missing: PropertyExpected,
) -> Result<(), SyntaxError> {
    if word(c.rest()) != expected {
        return Err(c.error(missing));
    }
    c.advance(expected.len());
    Ok(())
}

fn rest_text<'a>(c: &mut Cursor<'a>) -> &'a str {
    let rest = c.rest();
    c.advance(rest.len());
    rest.trim_end_matches(is_whitespace_or_continuation)
}

fn unknown(c: &mut Cursor<'_>) -> Result<PropertyValue, SyntaxError> {
    Ok(PropertyValue::Unknown(rest_text(c).to_owned()))
}

fn progress(c: &mut Cursor<'_>) -> Result<PropertyValue, SyntaxError> {
    let name = word(c.rest());
    let Some(parse) = lookup(&PROGRESSIONS, name) else {
        return Err(c.error(PropertyExpected::Progression));
    };
    c.advance(name.len());
    parse(c).map(PropertyValue::Progress)
}

fn update(c: &mut Cursor<'_>) -> Result<PropertyValue, SyntaxError> {
    keyword(c, "custom", PropertyExpected::CustomCall)?;
    custom(c).map(PropertyValue::Update)
}

fn warmup(c: &mut Cursor<'_>) -> Result<PropertyValue, SyntaxError> {
    if word(c.rest()) == "none" {
        c.advance("none".len());
        return Ok(PropertyValue::Warmup(None));
    }
    sets::warmup(c).map(|sets| PropertyValue::Warmup(Some(sets)))
}

fn superset(c: &mut Cursor<'_>) -> Result<PropertyValue, SyntaxError> {
    let name = rest_text(c);
    if name.is_empty() {
        return Err(c.error(PropertyExpected::SupersetName));
    }
    Ok(PropertyValue::Superset(SupersetGroup {
        name: name.to_owned(),
    }))
}

fn used(c: &mut Cursor<'_>) -> Result<PropertyValue, SyntaxError> {
    keyword(c, "none", PropertyExpected::UsedNone)?;
    Ok(PropertyValue::Unused)
}

fn id(c: &mut Cursor<'_>) -> Result<PropertyValue, SyntaxError> {
    keyword(c, "tags", PropertyExpected::Tags)?;
    let mut args = Arguments::open(c)?;
    let mut numbers = vec![args.next(count)?];
    while let Some(tag) = args.optional(count)? {
        numbers.push(tag);
    }
    Ok(PropertyValue::Tags(Tags { numbers }))
}

fn no_progress(_: &mut Cursor<'_>) -> Result<Progress, SyntaxError> {
    Ok(Progress::None)
}

fn linear(c: &mut Cursor<'_>) -> Result<Progress, SyntaxError> {
    let mut args = Arguments::open(c)?;
    let increase = args.next(increment)?;
    let attempts_needed = args.optional(count)?;
    let current_attempt = args.optional(count)?;
    let decrease = args.optional(increment)?;
    let failed_attempts_needed = args.optional(count)?;
    let current_failed_attempt = args.optional(count)?;
    args.close()?;
    Ok(Progress::Linear(LinearProgression {
        increase,
        attempts_needed,
        current_attempt,
        decrease,
        failed_attempts_needed,
        current_failed_attempt,
    }))
}

fn double(c: &mut Cursor<'_>) -> Result<Progress, SyntaxError> {
    let mut args = Arguments::open(c)?;
    let increase = args.next(increment)?;
    let min_reps = args.next(count)?;
    let max_reps = args.next(count)?;
    args.close()?;
    Ok(Progress::Double(DoubleProgression {
        increase,
        min_reps,
        max_reps,
    }))
}

fn sum(c: &mut Cursor<'_>) -> Result<Progress, SyntaxError> {
    let mut args = Arguments::open(c)?;
    let reps_threshold = args.next(count)?;
    let increase = args.next(increment)?;
    args.close()?;
    Ok(Progress::Sum(SumProgression {
        reps_threshold,
        increase,
    }))
}

fn custom_progress(c: &mut Cursor<'_>) -> Result<Progress, SyntaxError> {
    custom(c).map(Progress::Custom)
}

fn custom(c: &mut Cursor<'_>) -> Result<CustomCall, SyntaxError> {
    let mut args = Arguments::open(c)?;
    let mut variables = Vec::new();
    while let Some(variable) = args.optional(variable)? {
        variables.push(variable);
    }
    let script = script(c)?;
    Ok(CustomCall::new(variables, script))
}

fn variable(c: &mut Cursor<'_>) -> Result<StateVariable, SyntaxError> {
    let Some(name) = identifier(c.rest()) else {
        return Err(c.error(PropertyExpected::VariableName));
    };
    c.advance(name.len());
    c.skip_whitespace_and_continuations();
    let prompt = c.eat("+");
    c.skip_whitespace_and_continuations();
    if !c.eat(":") {
        return Err(c.error(PropertyExpected::VariableSeparator));
    }
    c.skip_whitespace_and_continuations();
    let value = signed(c, PropertyExpected::VariableValue)?;
    Ok(StateVariable {
        name: name.to_owned(),
        prompt,
        value: StateValue {
            value,
            unit: load_unit(c),
        },
    })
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
    let reuse = reuse::parse(c)?;
    c.skip_whitespace_and_continuations();
    if !c.eat("}") {
        return Err(c.error(PropertyExpected::ScriptReuseEnd));
    }
    Ok(Some(CustomScript::Reuse(reuse)))
}

fn count(c: &mut Cursor<'_>) -> Result<u32, SyntaxError> {
    let start = c.pos();
    let value = c.whole(NumberExpected::WholeNumber)?;
    let tail = c.rest();
    let len = tail
        .find(|ch: char| !ch.is_alphanumeric() && ch != '%')
        .unwrap_or(tail.len());
    if len > 0 {
        return Err(SyntaxError {
            start,
            end: c.pos() + len,
            expected: NumberExpected::WholeNumber.into(),
        });
    }
    Ok(value)
}

fn increment(c: &mut Cursor<'_>) -> Result<Increment, SyntaxError> {
    let value = signed(c, PropertyExpected::Increment)?;
    let Some(unit) = load_unit(c) else {
        c.skip_whitespace_and_continuations();
        return Err(c.error(PropertyExpected::IncrementUnit));
    };
    Ok(Increment { value, unit })
}

fn signed(c: &mut Cursor<'_>, missing: PropertyExpected) -> Result<Decimal, SyntaxError> {
    let rest = c.rest();
    let negative = rest
        .strip_prefix('-')
        .is_some_and(|digits| digits.starts_with(|ch: char| ch.is_ascii_digit()));
    c.advance(usize::from(negative));
    let Some(number) = c.number() else {
        return Err(c.error(missing));
    };
    Ok(Decimal::new(
        &rest[..usize::from(negative) + number.as_str().len()],
    ))
}

struct Arguments<'c, 'a> {
    c: &'c mut Cursor<'a>,
    started: usize,
    closed: bool,
}

impl<'c, 'a> Arguments<'c, 'a> {
    fn open(c: &'c mut Cursor<'a>) -> Result<Self, SyntaxError> {
        c.skip_whitespace_and_continuations();
        if !c.eat("(") {
            return Err(c.error(PropertyExpected::ArgumentsStart));
        }
        c.skip_whitespace_and_continuations();
        Ok(Self {
            c,
            started: 0,
            closed: false,
        })
    }

    fn next<T>(&mut self, read: Parser<T>) -> Result<T, SyntaxError> {
        self.start_argument(PropertyExpected::NextArgument)?;
        read(self.c)
    }

    fn optional<T>(&mut self, read: Parser<T>) -> Result<Option<T>, SyntaxError> {
        if self.closed {
            return Ok(None);
        }
        self.c.skip_whitespace_and_continuations();
        if self.c.eat(")") {
            self.closed = true;
            return Ok(None);
        }
        self.start_argument(PropertyExpected::ArgumentEnd)?;
        read(self.c).map(Some)
    }

    fn start_argument(&mut self, missing: PropertyExpected) -> Result<(), SyntaxError> {
        if self.started > 0 {
            self.c.skip_whitespace_and_continuations();
            if !self.c.eat(",") {
                return Err(self.c.error(missing));
            }
            self.c.skip_whitespace_and_continuations();
        }
        self.started += 1;
        Ok(())
    }

    fn close(self) -> Result<(), SyntaxError> {
        if self.closed {
            return Ok(());
        }
        self.c.skip_whitespace_and_continuations();
        if !self.c.eat(")") {
            return Err(self.c.error(PropertyExpected::ArgumentsEnd));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exercise::tests::{error, exercise};
    use crate::{
        ExerciseExpected, Expected, LineExpected, ReuseExpected, SectionKind, SetsExpected,
    };

    fn properties(source: &str) -> Vec<Property> {
        let mut properties = Vec::new();
        for section in exercise(source).sections() {
            if let SectionKind::Property(property) = section.kind() {
                properties.push(property.clone());
            }
        }
        properties
    }

    fn value(source: &str) -> PropertyValue {
        properties(source)[0].value().clone()
    }

    fn check_errors(cases: &[(&str, usize, usize, &str, Expected)]) {
        for &(source, line, column, found, expected) in cases {
            assert_eq!(
                error(source),
                (line, column, found.to_owned(), expected),
                "{source:?}"
            );
        }
    }

    fn inc(value: &str, unit: LoadUnit) -> Increment {
        Increment {
            value: Decimal::new(value),
            unit,
        }
    }

    fn var(name: &str, prompt: bool, value: &str, unit: Option<LoadUnit>) -> StateVariable {
        StateVariable {
            name: name.to_owned(),
            prompt,
            value: StateValue {
                value: Decimal::new(value),
                unit,
            },
        }
    }

    fn progress(progress: Progress) -> PropertyValue {
        PropertyValue::Progress(progress)
    }

    #[test]
    fn a_key_is_a_case_sensitive_ascii_identifier_with_optional_whitespace_before_its_colon() {
        let found = properties("Drag / progress : none / Progress: none / rest_2: x");
        let keys: Vec<_> = found.iter().map(Property::key).collect();
        assert_eq!(keys, ["progress", "Progress", "rest_2"]);
        assert_eq!(found[0].value(), &progress(Progress::None));
        assert_eq!(found[1].value(), &PropertyValue::Unknown("none".to_owned()));
        let cases = [(
            "Drag / tempo-2: x",
            1,
            7,
            "tempo",
            Expected::Sets(SetsExpected::SectionWideValue),
        )];
        check_errors(&cases);
    }

    #[test]
    fn an_unknown_key_keeps_its_value_as_raw_text() {
        assert_eq!(
            value("Drag / tempo:  3-1-1 (slow) \\\n/ 2x9"),
            PropertyValue::Unknown("3-1-1 (slow)".to_owned())
        );
        assert_eq!(value("Drag / note:"), PropertyValue::Unknown(String::new()));
    }

    #[test]
    fn whitespace_may_come_between_tokens_but_not_inside_a_number_and_its_unit_or_sign() {
        assert_eq!(
            value("Drag / progress: lp ( 5lb , 2 ) "),
            value("Drag / progress:lp(5lb,2)")
        );
        assert_eq!(
            value("Drag / progress: custom( a + : -1 ) \\"),
            value("Drag / progress: custom(a+:-1)")
        );
        let cases = [
            (
                "Drag / progress: lp(5 lb)",
                1,
                22,
                "lb",
                Expected::Property(PropertyExpected::IncrementUnit),
            ),
            (
                "Drag / progress: lp(- 5lb)",
                1,
                20,
                "-",
                Expected::Property(PropertyExpected::Increment),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn progress_takes_none_or_a_call_to_lp_dp_sum_or_custom() {
        let lp = LinearProgression {
            increase: inc("5", LoadUnit::Pounds),
            attempts_needed: None,
            current_attempt: None,
            decrease: None,
            failed_attempts_needed: None,
            current_failed_attempt: None,
        };
        let cases = [
            ("Drag / progress: none", Progress::None),
            ("Drag / progress: lp(5lb)", Progress::Linear(lp)),
            (
                "Drag / progress: dp(2.5kg, 8, 12)",
                Progress::Double(DoubleProgression {
                    increase: inc("2.5", LoadUnit::Kilograms),
                    min_reps: 8,
                    max_reps: 12,
                }),
            ),
            (
                "Drag / progress: sum(40, 5%)",
                Progress::Sum(SumProgression {
                    reps_threshold: 40,
                    increase: inc("5", LoadUnit::Percent),
                }),
            ),
            (
                "Drag / progress: custom()",
                Progress::Custom(CustomCall::new(Vec::new(), None)),
            ),
        ];
        for (source, expected) in cases {
            assert_eq!(value(source), progress(expected), "{source:?}");
        }
        let cases = [
            (
                "Drag / progress: linear(5lb)",
                1,
                17,
                "linear",
                Expected::Property(PropertyExpected::Progression),
            ),
            (
                "Drag / progress:",
                1,
                16,
                "",
                Expected::Property(PropertyExpected::Progression),
            ),
            (
                "Drag / progress: lp 5lb",
                1,
                20,
                "5lb",
                Expected::Property(PropertyExpected::ArgumentsStart),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn a_naming_word_ends_at_the_first_character_that_is_not_a_letter_digit_or_underscore() {
        let progression = Expected::Property(PropertyExpected::Progression);
        let cases = [
            ("Drag / progress: nonee", 1, 17, "nonee", progression),
            ("Drag / progress: noneé", 1, 17, "noneé", progression),
            ("Drag / progress: lpé(5lb)", 1, 17, "lpé", progression),
            ("Drag / progress: lp_2(5lb)", 1, 17, "lp_2", progression),
            ("Drag / progress: _lp(5lb)", 1, 17, "_lp", progression),
            (
                "Drag / used: none_2",
                1,
                13,
                "none_2",
                Expected::Property(PropertyExpected::UsedNone),
            ),
            (
                "Drag / update: customé()",
                1,
                15,
                "customé",
                Expected::Property(PropertyExpected::CustomCall),
            ),
            (
                "Drag / warmup: noneé",
                1,
                15,
                "noneé",
                Expected::Sets(SetsExpected::WarmupItem),
            ),
            (
                "Drag / used: noneé",
                1,
                13,
                "noneé",
                Expected::Property(PropertyExpected::UsedNone),
            ),
            (
                "Drag / id: tagsé(1)",
                1,
                11,
                "tagsé",
                Expected::Property(PropertyExpected::Tags),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn progression_names_are_lowercase_only() {
        let cases = [
            (
                "Drag / id: Tags(1)",
                1,
                11,
                "Tags",
                Expected::Property(PropertyExpected::Tags),
            ),
            (
                "Drag / progress: LP(5lb)",
                1,
                17,
                "LP",
                Expected::Property(PropertyExpected::Progression),
            ),
            (
                "Drag / progress: Custom()",
                1,
                17,
                "Custom",
                Expected::Property(PropertyExpected::Progression),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn lp_takes_one_to_six_arguments() {
        let lp = LinearProgression {
            increase: inc("5", LoadUnit::Pounds),
            attempts_needed: Some(3),
            current_attempt: Some(1),
            decrease: Some(inc("-10", LoadUnit::Percent)),
            failed_attempts_needed: Some(2),
            current_failed_attempt: Some(0),
        };
        assert_eq!(
            value("Drag / progress: lp(5lb, 3, 1, -10%, 2, 0)"),
            progress(Progress::Linear(lp.clone()))
        );
        assert_eq!(
            (
                lp.increase(),
                lp.attempts_needed(),
                lp.current_attempt(),
                lp.decrease(),
                lp.failed_attempts_needed(),
                lp.current_failed_attempt(),
            ),
            (
                &inc("5", LoadUnit::Pounds),
                Some(3),
                Some(1),
                Some(&inc("-10", LoadUnit::Percent)),
                Some(2),
                Some(0),
            )
        );
        let two = LinearProgression {
            attempts_needed: Some(3),
            current_attempt: None,
            decrease: None,
            failed_attempts_needed: None,
            current_failed_attempt: None,
            ..lp
        };
        assert_eq!(
            value("Drag / progress: lp(5lb, 3)"),
            progress(Progress::Linear(two))
        );
        assert_eq!(
            value("Drag / progress: lp(5lb, 0)").to_string(),
            "lp(5lb, 0)"
        );
        let cases = [
            (
                "Drag / progress: lp()",
                1,
                20,
                ")",
                Expected::Property(PropertyExpected::Increment),
            ),
            (
                "Drag / progress: lp(5lb, 3, 1, -10%, 2, 0, 1)",
                1,
                41,
                ",",
                Expected::Property(PropertyExpected::ArgumentsEnd),
            ),
            (
                "Drag / progress: lp(5lb 3)",
                1,
                24,
                "3",
                Expected::Property(PropertyExpected::ArgumentEnd),
            ),
            (
                "Drag / progress: lp(5lb, 3, 1, 5)",
                1,
                32,
                ")",
                Expected::Property(PropertyExpected::IncrementUnit),
            ),
            (
                "Drag / progress: lp(5lb, 3, 1, 5lb, x)",
                1,
                36,
                "x",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / progress: lp(5lb, 3, 1, 5lb, 2, 1.5)",
                1,
                39,
                "1.5",
                Expected::Number(NumberExpected::WholeNumber),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn dp_takes_an_increase_and_the_minimum_and_maximum_reps() {
        let dp = DoubleProgression {
            increase: inc("2.5", LoadUnit::Kilograms),
            min_reps: 8,
            max_reps: 12,
        };
        assert_eq!(
            value("Drag / progress: dp(2.5kg, 8, 12)"),
            progress(Progress::Double(dp.clone()))
        );
        assert_eq!(
            (dp.increase(), dp.min_reps(), dp.max_reps()),
            (&inc("2.5", LoadUnit::Kilograms), 8, 12)
        );
        let cases = [
            (
                "Drag / progress: dp(2.5kg, 8)",
                1,
                28,
                ")",
                Expected::Property(PropertyExpected::NextArgument),
            ),
            (
                "Drag / progress: dp(2.5kg, 8, 12, 14)",
                1,
                32,
                ",",
                Expected::Property(PropertyExpected::ArgumentsEnd),
            ),
            (
                "Drag / progress: dp(2.5kg, 8.5, 12)",
                1,
                27,
                "8.5",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / progress: dp 5lb",
                1,
                20,
                "5lb",
                Expected::Property(PropertyExpected::ArgumentsStart),
            ),
            (
                "Drag / progress: dp(x)",
                1,
                20,
                "x",
                Expected::Property(PropertyExpected::Increment),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn sum_takes_a_rep_threshold_and_an_increase() {
        let sum = SumProgression {
            reps_threshold: 40,
            increase: inc("5", LoadUnit::Pounds),
        };
        assert_eq!(
            value("Drag / progress: sum(40, 5lb)"),
            progress(Progress::Sum(sum.clone()))
        );
        assert_eq!(
            (sum.reps_threshold(), sum.increase()),
            (40, &inc("5", LoadUnit::Pounds))
        );
        let cases = [
            (
                "Drag / progress: sum(40)",
                1,
                23,
                ")",
                Expected::Property(PropertyExpected::NextArgument),
            ),
            (
                "Drag / progress: sum(5lb, 40)",
                1,
                21,
                "5lb",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / progress: lp(5lb, 3%)",
                1,
                25,
                "3%",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / progress: sum 40",
                1,
                21,
                "40",
                Expected::Property(PropertyExpected::ArgumentsStart),
            ),
            (
                "Drag / progress: sum(x)",
                1,
                21,
                "x",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / progress: sum(40, 5lb, 1)",
                1,
                28,
                ",",
                Expected::Property(PropertyExpected::ArgumentsEnd),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn an_increase_needs_a_unit_and_may_be_negative() {
        let increase = inc("-1.25", LoadUnit::Kilograms);
        let lp = LinearProgression {
            increase: increase.clone(),
            attempts_needed: None,
            current_attempt: None,
            decrease: None,
            failed_attempts_needed: None,
            current_failed_attempt: None,
        };
        assert_eq!(
            value("Drag / progress: lp(-1.25kg)"),
            progress(Progress::Linear(lp))
        );
        assert_eq!(
            (increase.value().to_f64(), increase.unit()),
            (-1.25, LoadUnit::Kilograms)
        );
        let cases = [
            (
                "Drag / progress: lp(5)",
                1,
                21,
                ")",
                Expected::Property(PropertyExpected::IncrementUnit),
            ),
            (
                "Drag / progress: lp(x)",
                1,
                20,
                "x",
                Expected::Property(PropertyExpected::Increment),
            ),
            (
                "Drag / progress: sum(40, ?)",
                1,
                25,
                "?",
                Expected::Property(PropertyExpected::Increment),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn custom_takes_named_state_variables_and_a_plus_prompts_for_a_value() {
        let variables = vec![
            var("laps", false, "3", None),
            var("load", true, "-12.5", Some(LoadUnit::Kilograms)),
            var("ratio", false, "0.5", Some(LoadUnit::Percent)),
        ];
        let custom = CustomCall::new(variables, None);
        assert_eq!(
            value("Drag / progress: custom(laps: 3, load+: -12.5kg, ratio: 0.5%)"),
            progress(Progress::Custom(custom.clone()))
        );
        let load = &custom.variables()[1];
        assert_eq!(
            (
                load.name(),
                load.prompts(),
                load.value().value().as_str(),
                load.value().unit()
            ),
            ("load", true, "-12.5", Some(LoadUnit::Kilograms))
        );
        assert_eq!(custom.script(), None);
    }

    #[test]
    fn custom_arguments_need_a_name_a_colon_and_a_number() {
        let cases = [
            (
                "Drag / progress: custom(3)",
                1,
                24,
                "3",
                Expected::Property(PropertyExpected::VariableName),
            ),
            (
                "Drag / progress: custom(laps 3)",
                1,
                29,
                "3",
                Expected::Property(PropertyExpected::VariableSeparator),
            ),
            (
                "Drag / progress: custom(laps: x)",
                1,
                30,
                "x",
                Expected::Property(PropertyExpected::VariableValue),
            ),
            (
                "Drag / progress: custom(laps: 3,)",
                1,
                32,
                ")",
                Expected::Property(PropertyExpected::VariableName),
            ),
            (
                "Drag / progress: custom(laps: 3 4)",
                1,
                32,
                "4",
                Expected::Property(PropertyExpected::ArgumentEnd),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn a_script_block_or_a_script_reuse_may_follow_custom() {
        let script = CustomScript::Block(" laps += 1\n ".to_owned());
        let block = CustomCall::new(Vec::new(), Some(script));
        assert_eq!(
            value("Drag / progress: custom() {~ laps += 1\n ~}"),
            progress(Progress::Custom(block.clone()))
        );
        assert_eq!(
            block.script(),
            Some(&CustomScript::Block(" laps += 1\n ".to_owned()))
        );
        assert_eq!(
            value("Drag / progress: custom() {  ...heavy :Sled Push [2] }").to_string(),
            "custom() { ...heavy: Sled Push[2] }"
        );
    }

    #[test]
    fn at_most_one_script_follows_and_a_script_reuse_ends_at_its_brace() {
        let cases = [
            (
                "Drag / progress: custom() {~ a ~} {~ b ~}",
                1,
                34,
                "{",
                Expected::Exercise(ExerciseExpected::SectionEnd),
            ),
            (
                "Drag / progress: custom() { ...Sled [2] x }",
                1,
                40,
                "x",
                Expected::Property(PropertyExpected::ScriptReuseEnd),
            ),
            (
                "Drag / progress: custom() { ...Sled",
                1,
                35,
                "",
                Expected::Property(PropertyExpected::ScriptReuseEnd),
            ),
            (
                "Drag / progress: custom() { Sled }",
                1,
                28,
                "Sled",
                Expected::Reuse(ReuseExpected::Start),
            ),
        ];
        check_errors(&cases);
        let unclosed = crate::parse("Drag / progress: custom() {~ laps");
        let expected: Vec<_> = unclosed.errors.iter().map(|e| e.expected).collect();
        assert_eq!(expected, [Expected::Line(LineExpected::ScriptBlockClose)]);
    }

    #[test]
    fn update_takes_custom_and_its_script() {
        assert_eq!(
            value("Drag / update: custom(sets+: 3) {~ ~}"),
            PropertyValue::Update(CustomCall::new(
                vec![var("sets", true, "3", None)],
                Some(CustomScript::Block(" ".to_owned())),
            ))
        );
        let cases = [
            (
                "Drag / update: lp(5lb)",
                1,
                15,
                "lp",
                Expected::Property(PropertyExpected::CustomCall),
            ),
            (
                "Drag / update: custom 1",
                1,
                22,
                "1",
                Expected::Property(PropertyExpected::ArgumentsStart),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn warmup_takes_none_or_a_set_list_without_rpe() {
        assert_eq!(value("Drag / warmup: none"), PropertyValue::Warmup(None));
        assert_eq!(
            value("Drag / warmup: 1x5 40%, 1x3 60%").to_string(),
            "1x5 40%, 1x3 60%"
        );
        assert_eq!(
            value("Drag / warmup: 1x5 20kg 30s, 1x3-5+ 60%+ 20s|40s auto (fast) ?+ 2x1")
                .to_string(),
            "1x5 20kg 30s, 1x3-5+ 2x1 60%+ 20s|40s auto (fast) ?+"
        );
        let cases = [
            (
                "Drag / warmup: 1x5 @6",
                1,
                19,
                "@",
                Expected::Sets(SetsExpected::WarmupItem),
            ),
            (
                "Drag / warmup: none 1x5",
                1,
                20,
                "1x5",
                Expected::Exercise(ExerciseExpected::SectionEnd),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn a_bang_before_a_warmup_set_list_is_an_error() {
        let cases = [(
            "Drag / warmup: !1x5",
            1,
            15,
            "!",
            Expected::Sets(SetsExpected::WarmupItem),
        )];
        check_errors(&cases);
    }

    #[test]
    fn superset_takes_the_rest_of_the_section_as_a_group_name() {
        let group = SupersetGroup {
            name: "Pair A (heavy)".to_owned(),
        };
        assert_eq!(group.name(), "Pair A (heavy)");
        assert_eq!(
            value("Drag / superset: Pair A (heavy) \\\n/ 2x9"),
            PropertyValue::Superset(group)
        );
        let cases = [
            (
                "Drag / superset:  ",
                1,
                18,
                "",
                Expected::Property(PropertyExpected::SupersetName),
            ),
            (
                "Drag / superset: \\\n/ 2x9",
                1,
                17,
                "",
                Expected::Property(PropertyExpected::SupersetName),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn used_takes_none() {
        assert_eq!(value("Drag / used: none"), PropertyValue::Unused);
        let cases = [(
            "Drag / used: never",
            1,
            13,
            "never",
            Expected::Property(PropertyExpected::UsedNone),
        )];
        check_errors(&cases);
    }

    #[test]
    fn id_takes_tags_with_one_or_more_whole_numbers() {
        let tags = Tags {
            numbers: vec![1, 20, 300],
        };
        assert_eq!(tags.numbers(), [1, 20, 300]);
        assert_eq!(
            value("Drag / id: tags(1, 20, 300)"),
            PropertyValue::Tags(tags)
        );
        let cases = [
            (
                "Drag / id: tags()",
                1,
                16,
                ")",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / id: tag(1)",
                1,
                11,
                "tag",
                Expected::Property(PropertyExpected::Tags),
            ),
            (
                "Drag / id: tags 1",
                1,
                16,
                "1",
                Expected::Property(PropertyExpected::ArgumentsStart),
            ),
            (
                "Drag / id: tags(1.5)",
                1,
                16,
                "1.5",
                Expected::Number(NumberExpected::WholeNumber),
            ),
            (
                "Drag / id: tags(1 2)",
                1,
                18,
                "2",
                Expected::Property(PropertyExpected::ArgumentEnd),
            ),
        ];
        check_errors(&cases);
    }

    #[test]
    fn a_property_prints_as_key_and_value_and_parses_back_to_it() {
        let cases = [
            ("Drag / progress : none", "progress: none"),
            (
                "Drag / progress: lp( 5lb ,3,1, -10% ,2,0 )",
                "progress: lp(5lb, 3, 1, -10%, 2, 0)",
            ),
            ("Drag / progress: lp(2.5kg, 2)", "progress: lp(2.5kg, 2)"),
            ("Drag / progress: dp(5%,8,12)", "progress: dp(5%, 8, 12)"),
            ("Drag / progress: sum(40,5lb)", "progress: sum(40, 5lb)"),
            (
                "Drag / progress: custom( laps:3 , load+ : -12.5kg ){~ laps += 1 ~}",
                "progress: custom(laps: 3, load+: -12.5kg) {~ laps += 1 ~}",
            ),
            (
                "Drag / update: custom(){ ...heavy:Sled Push[1:2] }",
                "update: custom() { ...heavy: Sled Push[1:2] }",
            ),
            ("Drag / warmup: none", "warmup: none"),
            ("Drag / warmup: 1x5 40%,1x3 60%", "warmup: 1x5 40%, 1x3 60%"),
            ("Drag / superset:  Pair A ", "superset: Pair A"),
            ("Drag / used:none", "used: none"),
            ("Drag / id: tags(1,20)", "id: tags(1, 20)"),
            ("Drag / Tempo:  3-1-1 ", "Tempo: 3-1-1"),
            ("Drag / note :  ", "note:"),
        ];
        for (source, printed) in cases {
            let parsed = properties(source).remove(0);
            assert_eq!(parsed.to_string(), printed);
            assert_eq!(properties(&format!("Drag / {printed}")), [parsed]);
        }
    }
}
