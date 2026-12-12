//! Parses a property: a key, `:` and a value.
//!
//! # Rules
//!
//! - **(doc)** A property is a key, `:` and a value. A key is an ASCII
//!   letter, then ASCII letters, digits and `_`, and whitespace may come
//!   before the `:`. Keys are case-sensitive. (Our own choice for the
//!   characters, the whitespace and the case.)
//! - Each known key has its value parser in one table. The value of any
//!   other key, such as `Progress`, is kept as raw text, without the
//!   whitespace and line continuations around it. (Our own choice.)
//! - Whitespace may come between any two tokens of a value, but not
//!   between a number and its unit or between a `-` and its number. A line
//!   continuation can only end the section, by the rules of the exercise
//!   layer: inside parentheses or braces it is an error there, and after
//!   it only a `/` may follow. (Our own choice.)
//! - A word that names something, such as `none`, `lp` or `tags`, is read
//!   up to the first character that is not a letter, a digit or `_`, so
//!   `nonee` and `noneé` are not `none`. (Our own choice.)
//! - **(doc)** `progress:` takes `none`, a built-in progression `lp`, `dp`
//!   or `sum`, or `custom`. Each but `none` is a call with arguments in
//!   parentheses, separated by `,`. Arguments are positional. (Our own
//!   choice for the positions.)
//!   **(pending)** Whether a name may be written in another case, as in
//!   `LP(…)`, `Custom(…)` or `Tags(…)`. Until then names are lowercase
//!   only.
//!   - **(doc)** `lp` takes up to six arguments, and the later ones may be
//!     left out: the increase, the attempts needed, the current attempt,
//!     the decrease, the failed attempts needed and the current failed
//!     attempt.
//!     **(pending)** Whether `lp()` with no arguments is accepted. Until
//!     then it is an error.
//!     **(doc)** The attempts needed are 1 or more. That is checked when
//!     the program is validated, not here.
//!   - **(doc)** `dp` takes the increase, the minimum reps and the maximum
//!     reps.
//!   - **(doc)** `sum` takes a rep threshold and the increase.
//!   - **(doc)** An increase or a decrease is a weight with `lb` or `kg`,
//!     or a percentage with `%`, and may be negative. Every other argument
//!     is a whole number. One that a unit or letters follow, as in
//!     `sum(5lb, 40)`, is an error at the number. (Our own choice for
//!     whole numbers and the error.)
//!     **(pending)** Whether an increase may have no unit. Until then it is
//!     an error.
//! - **(doc)** `custom` takes state variables as `name: value`, and
//!   `name+: value` asks the user for the value. A value is a number, a
//!   weight with `lb` or `kg`, or a percentage with `%`. Every argument
//!   needs a name, which is written like a key. (Our own choice for names.)
//!   **(pending)** Whether a value may be negative, as in `step: -1`. Until
//!   then it may.
//!   **(pending)** Which other values a state variable may hold. Until then
//!   they are errors.
//! - **(doc)** A script follows `custom(…)`: a script block `{~`…`~}`, or
//!   another exercise's script reused in braces, as in `{ ...Sled Push }`.
//!   The body of a script block is kept verbatim. The reuse is read like a
//!   reuse section, and only whitespace may come between it and the `}`.
//!   At most one script may follow. (Our own choice.)
//!   **(pending)** Whether a script must follow. Until then it may be left
//!   out.
//! - **(doc)** `update:` takes `custom(…)` and its script, like `progress:`.
//! - **(doc)** `warmup:` takes `none`, or a warmup set list, which the set
//!   list parser reads by its own rules.
//! - **(doc)** `superset:` takes a group name, which may be any text: the
//!   rest of the section, without the whitespace and line continuations
//!   around it. (Our own choice for what is left out around it.)
//!   **(pending)** Whether the name may be empty. Until then it is an
//!   error.
//! - **(doc)** `used:` takes `none`, which makes a template that never
//!   appears in a workout.
//! - **(doc)** `id:` takes `tags(…)`, with numeric tags. Tags are whole
//!   numbers. (Our own choice for whole numbers.)
//!   **(pending)** Whether `tags()` may be empty. Until then it is an
//!   error.
//! - A property prints as `key: value`, or as `key:` when the value is
//!   empty, which parses back to an equal property. (Our own choice.)

use crate::reuse::{self, Reuse};
use crate::scan::{Cursor, NumberExpected, SyntaxError, script_block_end};
use crate::sets::{self, Decimal, LoadUnit, SetList, load_unit};
use std::fmt;

/// What the property parser expected where it found a problem.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyExpected {
    /// A progression after `progress:`.
    Progression,
    /// `custom` after `update:`.
    CustomCall,
    /// `none` after `used:`.
    UsedNone,
    /// `tags` after `id:`.
    Tags,
    /// A `(` starting the arguments of a call.
    ArgumentsStart,
    /// A `,` and another argument that the call needs.
    NextArgument,
    /// A `,` or `)` after an argument.
    ArgumentEnd,
    /// A `)` after the last argument a call takes.
    ArgumentsEnd,
    /// An increase or decrease.
    Increment,
    /// The unit of an increase or decrease.
    IncrementUnit,
    /// The name of a state variable.
    VariableName,
    /// A `:` or `+:` after the name of a state variable.
    VariableSeparator,
    /// The value of a state variable.
    VariableValue,
    /// A `}` after the exercise whose script is reused.
    ScriptReuseEnd,
    /// The name of a superset group.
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

/// A property section: a key and its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    key: String,
    value: PropertyValue,
}

impl Property {
    /// The key before `:`, as written.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The value after `:`.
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

/// The value of a property, by its key.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyValue {
    /// `progress:`.
    Progress(Progress),
    /// `update:`, a custom call and its script.
    Update(CustomCall),
    /// `warmup:`, its sets, or `None` for `none`.
    Warmup(Option<SetList>),
    /// `superset:`, the group.
    Superset(SupersetGroup),
    /// `used: none`, a template that never appears in a workout.
    Unused,
    /// `id: tags(…)`, the tags.
    Tags(Tags),
    /// The value of an unknown key, as raw text.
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

/// The group of a `superset:` property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupersetGroup {
    name: String,
}

impl SupersetGroup {
    /// The name of the group, without surrounding whitespace. Never empty.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for SupersetGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// The tags of an `id: tags(…)` property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tags {
    numbers: Vec<u32>,
}

impl Tags {
    /// The tags, in the order written. Never empty.
    pub fn numbers(&self) -> &[u32] {
        &self.numbers
    }
}

impl fmt::Display for Tags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&call("tags", &self.numbers))
    }
}

/// How an exercise progresses.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// `none`.
    None,
    /// `lp(…)`, linear progression.
    Linear(LinearProgression),
    /// `dp(…)`, double progression.
    Double(DoubleProgression),
    /// `sum(…)`.
    Sum(SumProgression),
    /// `custom(…)` and its script.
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

/// The arguments of `lp(…)`. Each optional one is given only if the one
/// before it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinearProgression {
    increase: Increment,
    attempts_needed: Option<u32>,
    current_attempt: Option<u32>,
    decrease: Option<Increment>,
    failed_attempts_needed: Option<u32>,
    current_failed_attempt: Option<u32>,
}

impl LinearProgression {
    /// The increase.
    pub fn increase(&self) -> &Increment {
        &self.increase
    }

    /// The successful attempts needed before an increase.
    pub fn attempts_needed(&self) -> Option<u32> {
        self.attempts_needed
    }

    /// The current successful attempt.
    pub fn current_attempt(&self) -> Option<u32> {
        self.current_attempt
    }

    /// The decrease.
    pub fn decrease(&self) -> Option<&Increment> {
        self.decrease.as_ref()
    }

    /// The failed attempts needed before a decrease.
    pub fn failed_attempts_needed(&self) -> Option<u32> {
        self.failed_attempts_needed
    }

    /// The current failed attempt.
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

/// The arguments of `dp(…)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoubleProgression {
    increase: Increment,
    min_reps: u32,
    max_reps: u32,
}

impl DoubleProgression {
    /// The increase.
    pub fn increase(&self) -> &Increment {
        &self.increase
    }

    /// The minimum reps.
    pub fn min_reps(&self) -> u32 {
        self.min_reps
    }

    /// The maximum reps.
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

/// The arguments of `sum(…)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SumProgression {
    reps_threshold: u32,
    increase: Increment,
}

impl SumProgression {
    /// The rep threshold.
    pub fn reps_threshold(&self) -> u32 {
        self.reps_threshold
    }

    /// The increase.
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

/// An increase or decrease: a weight, or a percentage of the current
/// weight, which may be negative.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Increment {
    value: Decimal,
    unit: LoadUnit,
}

impl Increment {
    /// The amount, with its sign.
    pub fn value(&self) -> &Decimal {
        &self.value
    }

    /// What the amount is measured in.
    pub fn unit(&self) -> LoadUnit {
        self.unit
    }
}

impl fmt::Display for Increment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.value, self.unit)
    }
}

/// `custom(…)`: state variables and an optional script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomCall {
    variables: Vec<StateVariable>,
    script: Option<CustomScript>,
}

impl CustomCall {
    /// The state variables, in order.
    pub fn variables(&self) -> &[StateVariable] {
        &self.variables
    }

    /// The script after the call.
    pub fn script(&self) -> Option<&CustomScript> {
        self.script.as_ref()
    }
}

impl fmt::Display for CustomCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let script = (self.script.as_ref()).map_or(String::new(), |script| format!(" {script}"));
        write!(f, "{}{script}", call("custom", &self.variables))
    }
}

/// A state variable of a custom progression and its starting value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateVariable {
    name: String,
    prompt: bool,
    value: StateValue,
}

impl StateVariable {
    /// The name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether `+` asks the user for the value.
    pub fn prompts(&self) -> bool {
        self.prompt
    }

    /// The value.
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

/// A number, which may be negative, with an optional unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateValue {
    value: Decimal,
    unit: Option<LoadUnit>,
}

impl StateValue {
    /// The number, with its sign.
    pub fn value(&self) -> &Decimal {
        &self.value
    }

    /// What the number is measured in, if anything.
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

/// The script after `custom(…)`.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomScript {
    /// The body of a `{~`…`~}` block, verbatim.
    Block(String),
    /// Another exercise's script, reused with `{ ...name }`.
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

/// `name(`, the arguments separated by `, `, and `)`.
fn call<T: fmt::Display>(name: &str, args: impl IntoIterator<Item = T>) -> String {
    let args: Vec<_> = args.into_iter().map(|arg| arg.to_string()).collect();
    format!("{name}({})", args.join(", "))
}

type Parser<T> = fn(&mut Cursor<'_>) -> Result<T, SyntaxError>;

/// The value parser of each known key.
const KEYS: [(&str, Parser<PropertyValue>); 6] = [
    ("progress", progress),
    ("update", update),
    ("warmup", warmup),
    ("superset", superset),
    ("used", used),
    ("id", id),
];

/// The parser of each progression, by name.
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

/// The key at the start of `text`, if a `:` follows it, and the length of
/// the text through the `:`.
pub(crate) fn key(text: &str) -> Option<(&str, usize)> {
    let key = identifier(text)?;
    let rest = text[key.len()..].trim_start().strip_prefix(':')?;
    Some((key, text.len() - rest.len()))
}

/// Parses the value of the property `key` at the cursor, which is after the
/// `:`.
pub(crate) fn parse(key: &str, c: &mut Cursor<'_>) -> Result<Property, SyntaxError> {
    c.skip_trivia();
    let parse_value = lookup(&KEYS, key).unwrap_or(unknown);
    let value = parse_value(c)?;
    Ok(Property {
        key: key.to_owned(),
        value,
    })
}

/// The run of letters, digits and `_` at the start of `text`.
fn word(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(text.len());
    &text[..end]
}

/// The run of ASCII letters, digits and `_` at the start of `text`, if it
/// starts with a letter.
fn identifier(text: &str) -> Option<&str> {
    let end = text
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(text.len());
    Some(&text[..end]).filter(|name| name.starts_with(|c: char| c.is_ascii_alphabetic()))
}

/// Reads the word `expected`, or reports `missing`.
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

/// Reads the rest of the section as text, without the whitespace and line
/// continuations at its end.
fn rest_text<'a>(c: &mut Cursor<'a>) -> &'a str {
    let rest = c.rest();
    c.advance(rest.len());
    rest.trim_end_matches(|ch: char| ch.is_whitespace() || ch == '\\')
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

/// Reads the arguments of `custom` and the script after them.
fn custom(c: &mut Cursor<'_>) -> Result<CustomCall, SyntaxError> {
    let mut args = Arguments::open(c)?;
    let mut variables = Vec::new();
    while let Some(variable) = args.optional(variable)? {
        variables.push(variable);
    }
    let script = script(c)?;
    Ok(CustomCall { variables, script })
}

fn variable(c: &mut Cursor<'_>) -> Result<StateVariable, SyntaxError> {
    let Some(name) = identifier(c.rest()) else {
        return Err(c.error(PropertyExpected::VariableName));
    };
    c.advance(name.len());
    c.skip_trivia();
    let prompt = c.eat("+");
    c.skip_trivia();
    if !c.eat(":") {
        return Err(c.error(PropertyExpected::VariableSeparator));
    }
    c.skip_trivia();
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
    c.skip_trivia();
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
    c.skip_trivia();
    let reuse = reuse::parse(c)?;
    c.skip_trivia();
    if !c.eat("}") {
        return Err(c.error(PropertyExpected::ScriptReuseEnd));
    }
    Ok(Some(CustomScript::Reuse(reuse)))
}

/// Reads a whole number that no unit or letters follow.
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
        c.skip_trivia();
        return Err(c.error(PropertyExpected::IncrementUnit));
    };
    Ok(Increment { value, unit })
}

/// Reads a number with an optional `-` before it.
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

/// Reads the arguments of a call, from its `(` to its `)`.
struct Arguments<'c, 'a> {
    c: &'c mut Cursor<'a>,
    /// How many arguments were read.
    read: usize,
    /// Whether the `)` was read.
    closed: bool,
}

impl<'c, 'a> Arguments<'c, 'a> {
    /// Reads the `(`.
    fn open(c: &'c mut Cursor<'a>) -> Result<Self, SyntaxError> {
        c.skip_trivia();
        if !c.eat("(") {
            return Err(c.error(PropertyExpected::ArgumentsStart));
        }
        c.skip_trivia();
        Ok(Self {
            c,
            read: 0,
            closed: false,
        })
    }

    /// Reads an argument that the call needs.
    fn next<T>(&mut self, read: Parser<T>) -> Result<T, SyntaxError> {
        self.separator(PropertyExpected::NextArgument)?;
        read(self.c)
    }

    /// Reads an argument, or gives `None` from the `)` on.
    fn optional<T>(&mut self, read: Parser<T>) -> Result<Option<T>, SyntaxError> {
        if !self.more()? {
            return Ok(None);
        }
        read(self.c).map(Some)
    }

    /// Reads the `)`, giving `false`, or what comes before another
    /// argument, giving `true`.
    fn more(&mut self) -> Result<bool, SyntaxError> {
        if self.closed {
            return Ok(false);
        }
        self.c.skip_trivia();
        if self.c.eat(")") {
            self.closed = true;
            return Ok(false);
        }
        self.separator(PropertyExpected::ArgumentEnd)?;
        Ok(true)
    }

    /// Reads the `,` before an argument unless it is the first, or reports
    /// `missing`.
    fn separator(&mut self, missing: PropertyExpected) -> Result<(), SyntaxError> {
        if self.read > 0 {
            self.c.skip_trivia();
            if !self.c.eat(",") {
                return Err(self.c.error(missing));
            }
            self.c.skip_trivia();
        }
        self.read += 1;
        Ok(())
    }

    /// Reads the `)`, unless it was read already.
    fn close(self) -> Result<(), SyntaxError> {
        if self.closed {
            return Ok(());
        }
        self.c.skip_trivia();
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

    /// The properties of `source`, which has no errors.
    fn properties(source: &str) -> Vec<Property> {
        let mut properties = Vec::new();
        for section in exercise(source).sections() {
            if let SectionKind::Property(property) = section.kind() {
                properties.push(property.clone());
            }
        }
        properties
    }

    /// The value of the first property of `source`.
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
                Progress::Custom(CustomCall {
                    variables: Vec::new(),
                    script: None,
                }),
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
        let custom = CustomCall {
            variables: vec![
                var("laps", false, "3", None),
                var("load", true, "-12.5", Some(LoadUnit::Kilograms)),
                var("ratio", false, "0.5", Some(LoadUnit::Percent)),
            ],
            script: None,
        };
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
        let block = CustomCall {
            variables: Vec::new(),
            script: Some(CustomScript::Block(" laps += 1\n ".to_owned())),
        };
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
            PropertyValue::Update(CustomCall {
                variables: vec![var("sets", true, "3", None)],
                script: Some(CustomScript::Block(" ".to_owned())),
            })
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
