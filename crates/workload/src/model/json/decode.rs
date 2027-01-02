//! Deserializes a [`Program`] from JSON produced by [`Program::to_json`],
//! enforcing the same invariants as the text parser.
//!
//! Because JSON input is untrusted external data, the decoder never takes
//! pre-parsed fields at face value: wherever JSON contains raw source text, it
//! reparses that text and verifies that the accompanying structured fields
//! match.
//!
//! # Rules
//!
//! All of these are our own choice.
//!
//! ## Shape
//!
//! - Every object must contain the exact keys of its schema. Key order doesn't
//!   matter, since JSON objects are unordered.
//! - Every field value must match its schema type. Every whole number that
//!   the decoder reads itself (a line, a column, or a week or day number) must
//!   fit in a `u32`. Numbers within an entry's parsed values, such as the
//!   counts and tags of a call (which may be negative and fit in an `i32`),
//!   are checked by comparison with the reparsed entry.
//! - Every location's line number must be at least 1, and no span may start
//!   after its end.
//!
//! Consequently, re-encoding a decoded program yields identical JSON, with each
//! object's keys normalized to the canonical order produced by
//! [`Program::to_json`].
//!
//! ## Entries
//!
//! Each entry stores its content in two forms: raw text (`headerText` and each
//! section's `text`) and parsed values. The raw text is authoritative:
//!
//! 1. The decoder joins `headerText` and all section texts with `/` and parses
//!    the result as standalone source, which must produce exactly one exercise
//!    line.
//! 2. It shifts that line's spans to begin at the entry's `span.start`. All
//!    line numbers shift uniformly, while columns shift only on the first
//!    physical line. Overflowing `u32::MAX` is rejected as an error.
//! 3. Every field of the entry (except its descriptions and notes) must match
//!    the reparsed and shifted result.
//!
//! ## Headings, notes, and descriptions
//!
//! Each annotation and heading is reconstructed as source text and reparsed:
//!
//! - A heading must remain a single line and parse back to the same name. It
//!   may have at most one description, matching parser output.
//! - A note must remain a single line.
//! - A description is reconstructed as `//` lines above a line of the
//!   corresponding kind (an exercise line for an entry, or a week line for a
//!   heading) and must parse back to the same current marker and content. Reuse
//!   content is reconstructed from its `text`; its `column` must leave room for
//!   `//` and any `!` marker, and is otherwise accepted as-is because original
//!   indentation isn't retained.
//! - Above a week or day line a description is text or empty and is never
//!   marked: a `!` and a `...` are text there, and every line of the text is
//!   trimmed.
//!
//! ## Implicit weeks and days
//!
//! - Only the first week of a program, and the first day of a week, may have a
//!   `null` heading.
//! - Every implicit week must contain at least one day, and every implicit day
//!   must contain at least one entry, matching [`Program::from_tree`].
//!
//! ## Line ordering
//!
//! - Every week, day, and exercise line must start on a strictly later line
//!   than where the preceding one (or any front matter block) ends. This
//!   guarantees that diagnostics derived from array order (such as
//!   [`Program::structure_errors`]) remain in source order.
//! - Lines needn't be adjacent, since blank lines, descriptions, and notes may
//!   intervene.
//!
//! ## Front matter
//!
//! - When `frontMatter` is present, its `span.start` must be line 1, column 0,
//!   its `text` must parse back cleanly between `---` fences in extended mode
//!   (empty or ending in a line break, with no embedded `---` fence line), and
//!   its `span.end` must land on the closing fence line with column at least 3.
//!
//! ## Reparsed text termination
//!
//! Reparsed fragments are terminated with `\r\n`, preventing subsequent lines
//! from merging with them and ensuring any trailing `\r` remains literal text
//! (just as at EOF). An entry that doesn't match when terminated that way is
//! reparsed once more with no terminator, because a `\` that ends the text is
//! an error only there, and the JSON doesn't record which of the two the
//! entry was.

use std::fmt;

use super::{content as encode_content, entry as encode_entry};
use crate::annotation::Gap;
use crate::json::{Object, Value};
use crate::model::{
    Day, Description, Entry, FrontMatter, Heading, Location, Note, Program, Span, Week, entry_text,
    heading_line, heading_name,
};
use crate::{
    Annotations, DescriptionContent, DescriptionReuse, Line, ParseMode, Reuse, Tree, parse,
    parse_with_mode,
};

/// An error returned when JSON is read into a value, such as by
/// [`Program::from_json`], identifying the rejected value and the reason it
/// failed validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    /// JSON path to the offending value from the root (for example,
    /// `weeks[0].days[1].entries[0].headerText`), or empty for the root itself.
    pub path: String,
    /// Explanation of why the value was rejected.
    pub message: String,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}: {}", self.path, self.message)
        }
    }
}

impl std::error::Error for JsonError {}

impl Program {
    /// Deserializes a program from JSON in the format produced by
    /// [`Program::to_json`].
    ///
    /// Any returned program re-encodes to `value` identically, except that
    /// object keys are emitted in `to_json`'s canonical order. Array element
    /// order is significant.
    ///
    /// - Every object must have the exact keys of its schema (in any order),
    ///   and every value must match its schema type.
    /// - Raw text is authoritative for entries: `headerText` and section `text`
    ///   fields are joined with `/` and reparsed, and every other field on the
    ///   entry (except descriptions and notes) must match the parser output
    ///   shifted to `span.start`. An entry may be relocated as long as all of
    ///   its spans shift consistently.
    /// - Week, day, and exercise lines must appear in strictly increasing
    ///   source order, each starting on a later line than the previous one
    ///   ends.
    /// - Heading names, note text, and description markers and content must be
    ///   representable by the parser.
    /// - Only the first week, and the first day of a week, may omit a heading,
    ///   and implicit weeks and days cannot be empty.
    ///
    /// # Errors
    ///
    /// Returns a [`JsonError`] describing the first value that violates these
    /// rules, together with its JSON path.
    pub fn from_json(value: &Value) -> Result<Program, JsonError> {
        program(value, &Path::Root)
    }
}

pub(crate) enum Path<'a> {
    Root,
    Key(&'a Path<'a>, &'a str),
    Index(&'a Path<'a>, usize),
}

impl<'a> Path<'a> {
    pub(crate) fn key(&'a self, key: &'a str) -> Self {
        Self::Key(self, key)
    }

    pub(crate) fn index(&'a self, index: usize) -> Self {
        Self::Index(self, index)
    }

    pub(crate) fn error(&self, message: impl Into<String>) -> JsonError {
        JsonError {
            path: self.to_string(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Path<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Root => Ok(()),
            Self::Key(Self::Root, key) => f.write_str(key),
            Self::Key(parent, key) => write!(f, "{parent}.{key}"),
            Self::Index(parent, index) => write!(f, "{parent}[{index}]"),
        }
    }
}

fn program(value: &Value, path: &Path<'_>) -> Result<Program, JsonError> {
    let [front_matter, weeks] = object(value, path, ["frontMatter", "weeks"])?;
    let front_matter = optional(front_matter, &path.key("frontMatter"), self::front_matter)?;
    let weeks_path = path.key("weeks");
    let weeks = items(weeks, &weeks_path, week)?;
    let slots = weeks.iter().map(|week| Slot {
        unwritten: week.heading.is_none(),
        empty: week.days.is_empty(),
    });
    check_unwritten(&weeks_path, slots, &WEEKS)?;
    let after = front_matter.as_ref().map_or(0, |fm| fm.span().end().line());
    check_order(&weeks_path, after, &weeks)?;
    Ok(Program::new(front_matter, weeks))
}

fn front_matter(value: &Value, path: &Path<'_>) -> Result<FrontMatter, JsonError> {
    let [span, text] = object(value, path, ["span", "text"])?;
    let span_path = path.key("span");
    let span = self::span(span, &span_path)?;
    if span.start != Location::new(1, 0) {
        return Err(span_path
            .key("start")
            .error("front matter must start at line 1, column 0"));
    }
    let text_path = path.key("text");
    let text = string(text, &text_path)?;
    let candidate = format!("---\n{text}---");
    let reparsed = parse_with_mode(&candidate, ParseMode::Extended);
    if !reparsed.errors.is_empty() || reparsed.tree.lines().len() != 1 {
        return Err(text_path.error("is not valid front matter body text"));
    }
    let breaks = u32::try_from(text.matches('\n').count()).unwrap_or(u32::MAX);
    let end_line = 2_u32.saturating_add(breaks);
    if span.end.line != end_line {
        let message = format!(
            "ends on line {}, but front matter closes on line {end_line}",
            span.end.line
        );
        return Err(span_path.key("end").key("line").error(message));
    }
    if span.end.column < 3 {
        return Err(span_path
            .key("end")
            .key("column")
            .error("is less than 3, but a closing `---` fence is at least 3 columns wide"));
    }
    Ok(FrontMatter::new(span, text.to_owned()))
}

fn check_order(path: &Path<'_>, mut last: u32, weeks: &[Week]) -> Result<(), JsonError> {
    let mut check = |item_path: &Path<'_>, span: Span| {
        let start = span.start.line;
        if start <= last {
            let message =
                format!("starts on line {start}, but the one before it ends on line {last}");
            return Err(item_path.key("span").error(message));
        }
        last = span.end.line;
        Ok(())
    };
    for (week_index, week) in weeks.iter().enumerate() {
        let path = path.index(week_index);
        if let Some(heading) = &week.heading {
            check(&path.key("heading"), heading.span)?;
        }
        let path = path.key("days");
        for (day_index, day) in week.days.iter().enumerate() {
            let path = path.index(day_index);
            if let Some(heading) = &day.heading {
                check(&path.key("heading"), heading.span)?;
            }
            let path = path.key("entries");
            for (entry_index, entry) in day.entries.iter().enumerate() {
                check(&path.index(entry_index), entry.span)?;
            }
        }
    }
    Ok(())
}

fn week(value: &Value, path: &Path<'_>) -> Result<Week, JsonError> {
    let [heading, days] = object(value, path, ["heading", "days"])?;
    let heading = optional(
        heading,
        &path.key("heading"),
        |heading_value, heading_path| self::heading(heading_value, heading_path, "#"),
    )?;
    let days_path = path.key("days");
    let days = items(days, &days_path, day)?;
    let slots = days.iter().map(|day| Slot {
        unwritten: day.heading.is_none(),
        empty: day.entries.is_empty(),
    });
    check_unwritten(&days_path, slots, &DAYS)?;
    Ok(Week::new(heading, days))
}

fn day(value: &Value, path: &Path<'_>) -> Result<Day, JsonError> {
    let [heading, entries] = object(value, path, ["heading", "entries"])?;
    let heading = optional(
        heading,
        &path.key("heading"),
        |heading_value, heading_path| self::heading(heading_value, heading_path, "##"),
    )?;
    let entries = items(entries, &path.key("entries"), entry)?;
    Ok(Day::new(heading, entries))
}

struct Slot {
    unwritten: bool,
    empty: bool,
}

struct Level {
    name: &'static str,
    items_key: &'static str,
    least: &'static str,
}

const WEEKS: Level = Level {
    name: "week",
    items_key: "days",
    least: "one day",
};

const DAYS: Level = Level {
    name: "day",
    items_key: "entries",
    least: "one entry",
};

fn check_unwritten(
    path: &Path<'_>,
    slots: impl Iterator<Item = Slot>,
    level: &Level,
) -> Result<(), JsonError> {
    let Level {
        name,
        items_key,
        least,
    } = level;
    for (index, slot) in slots.enumerate() {
        let path = path.index(index);
        if slot.unwritten && index > 0 {
            let message = format!("is null, but only the first {name} may be one not written");
            return Err(path.key("heading").error(message));
        }
        if slot.unwritten && slot.empty {
            let message = format!("is empty, but a {name} not written holds at least {least}");
            return Err(path.key(items_key).error(message));
        }
    }
    Ok(())
}

fn heading(value: &Value, path: &Path<'_>, marker: &str) -> Result<Heading, JsonError> {
    let [name, span, descriptions, notes] =
        object(value, path, ["name", "span", "descriptions", "notes"])?;
    let name_path = path.key("name");
    let name = string(name, &name_path)?;
    let line = heading_line(marker, name);
    let reparsed = reparse(&line);
    let [written] = reparsed.lines() else {
        return Err(name_path.error("holds a line break, but a heading is one line"));
    };
    let read = heading_name(written.text());
    if read != name {
        let message = format!("is not a name a heading can have: {line:?} is named {read:?}");
        return Err(name_path.error(message));
    }
    let descriptions_path = path.key("descriptions");
    let descriptions = items(descriptions, &descriptions_path, |item, item_path| {
        description(item, item_path, Gap::JoinsDescriptions)
    })?;
    if descriptions.len() > 1 {
        let count = descriptions.len();
        let message = format!("holds {count} descriptions, but a week or day line has at most one");
        return Err(descriptions_path.error(message));
    }
    Ok(Heading::new(
        name.to_owned(),
        self::span(span, &path.key("span"))?,
        descriptions,
        items(notes, &path.key("notes"), note)?,
    ))
}

fn entry(value: &Value, path: &Path<'_>) -> Result<Entry, JsonError> {
    let [span, _, header_text, _, sections, descriptions, notes] = object(
        value,
        path,
        [
            "span",
            "header",
            "headerText",
            "headerSpan",
            "sections",
            "descriptions",
            "notes",
        ],
    )?;
    let start = self::span(span, &path.key("span"))?.start;
    let header_text = string(header_text, &path.key("headerText"))?;
    let section_texts = items(sections, &path.key("sections"), |section, path| {
        string(field(section, path, "text")?, &path.key("text"))
    })?;
    let text = entry_text(header_text, section_texts);
    let read = |ending: &str| {
        let written = written_entry(&text, ending).map_err(|message| path.error(message))?;
        let moved = moved(written, start).ok_or_else(|| {
            let start_path = path.key("span");
            let start_path = start_path.key("start");
            start_path.error(format!(
                "puts a line or column of the entry past {}",
                u32::MAX
            ))
        })?;
        let entry = Entry {
            descriptions: items(
                descriptions,
                &path.key("descriptions"),
                |item, item_path| description(item, item_path, Gap::SeparatesDescriptions),
            )?,
            notes: items(notes, &path.key("notes"), note)?,
            ..moved
        };
        same(&encode_entry(&entry), value, path)?;
        Ok(entry)
    };
    // A line that ends the text parses differently from one ended by a line
    // break: a `\` at its end is an error. The JSON doesn't record which the
    // entry was, so it may be either.
    read("\r\n").or_else(|with_break| read("").map_err(|_| with_break))
}

fn written_entry(text: &str, ending: &str) -> Result<Entry, String> {
    let tree = parse(&format!("{text}{ending}")).tree;
    let weeks = Program::from_tree(&tree).weeks.into_iter();
    let mut entries = weeks.flat_map(|week| week.days).flat_map(|day| day.entries);
    let joined = "its `headerText` and section texts, joined with `/`,";
    match (tree.lines(), entries.next()) {
        ([_], Some(entry)) => Ok(entry),
        ([line], None) => {
            let kind = format!("{:?}", line.kind()).to_lowercase();
            Err(format!("{joined} make a {kind} line, not an exercise line"))
        }
        (lines, _) => {
            let count = lines.len();
            Err(format!(
                "{joined} make {count} lines, not one exercise line"
            ))
        }
    }
}

fn moved(mut entry: Entry, origin: Location) -> Option<Entry> {
    let place = |location: Location| {
        let column = if location.line == 1 {
            origin.column.checked_add(location.column)
        } else {
            Some(location.column)
        };
        let line = (origin.line - 1).checked_add(location.line);
        line.zip(column)
            .map(|(line, column)| Location::new(line, column))
    };
    let mut spans = vec![&mut entry.span, &mut entry.header_span];
    spans.extend(entry.sections.iter_mut().map(|section| &mut section.span));
    for span in spans {
        let (start, end) = place(span.start).zip(place(span.end))?;
        *span = Span::new(start, end);
    }
    Some(entry)
}

pub(crate) fn same(expected: &Value, actual: &Value, path: &Path<'_>) -> Result<(), JsonError> {
    match (expected, actual) {
        (Value::Object(wanted), Value::Object(object)) => {
            for (key, want) in wanted.fields() {
                let missing = || path.error(format!("missing key `{key}`"));
                same(want, actual.get(key).ok_or_else(missing)?, &path.key(key))?;
            }
            let wanted = wanted.fields().iter();
            let keys: Vec<_> = wanted.map(|(key, _)| key.as_str()).collect();
            exact_keys(object, path, &keys)
        }
        (Value::Array(wanted), Value::Array(items)) if wanted.len() != items.len() => {
            let (want, have) = (wanted.len(), items.len());
            let message = format!("the text gives {want} items here, not {have}");
            Err(path.error(message))
        }
        (Value::Array(wanted), Value::Array(items)) => {
            let mut pairs = wanted.iter().zip(items).enumerate();
            pairs.try_for_each(|(index, (want, item))| same(want, item, &path.index(index)))
        }
        _ if expected == actual => Ok(()),
        _ => {
            let message = format!("does not match the text, which gives {expected}");
            Err(path.error(message))
        }
    }
}

fn description(value: &Value, path: &Path<'_>, gap: Gap) -> Result<Description, JsonError> {
    let [span, current, content] = object(value, path, ["span", "current", "content"])?;
    let span = self::span(span, &path.key("span"))?;
    let current = boolean(current, &path.key("current"))?;
    let content_path = path.key("content");
    let content = self::content(content, &content_path)?;
    if let DescriptionContent::Reuse(reuse) = &content {
        let least = 2 + u32::from(current);
        if reuse.column() < least {
            let message = format!("is {}, but is at least {least} here", reuse.column());
            return Err(content_path.key("column").error(message));
        }
    }
    check_written_back(current, &content, gap, &content_path)?;
    Ok(Description::new(span, current, content))
}

fn content(value: &Value, path: &Path<'_>) -> Result<DescriptionContent, JsonError> {
    let kind_path = path.key("kind");
    match string(field(value, path, "kind")?, &kind_path)? {
        "text" => {
            let [_, text] = object(value, path, ["kind", "text"])?;
            let text = string(text, &path.key("text"))?;
            Ok(DescriptionContent::Text(text.to_owned()))
        }
        "reuse" => {
            let keys = [
                "kind",
                "column",
                "text",
                "label",
                "name",
                "equipment",
                "week",
                "day",
            ];
            let [_, column, text, label, name, equipment, week, day] = object(value, path, keys)?;
            let column = whole(column, &path.key("column"))?;
            let text = string(text, &path.key("text"))?.to_owned();
            let target = reuse([label, name, equipment, week, day], path)?;
            Ok(DescriptionContent::Reuse(DescriptionReuse::new(
                target, text, column,
            )))
        }
        "empty" => object(value, path, ["kind"]).map(|_| DescriptionContent::Empty),
        kind => {
            let expected = r#""text", "reuse" or "empty""#;
            Err(kind_path.error(format!("unknown kind {kind:?}; expected {expected}")))
        }
    }
}

pub(crate) fn reuse(
    [label, name, equipment, week, day]: [&Value; 5],
    path: &Path<'_>,
) -> Result<Reuse, JsonError> {
    Ok(Reuse::new(
        optional(label, &path.key("label"), string)?.map(str::to_owned),
        string(name, &path.key("name"))?.to_owned(),
        optional(equipment, &path.key("equipment"), string)?.map(str::to_owned),
        optional(week, &path.key("week"), whole)?,
        optional(day, &path.key("day"), whole)?,
    ))
}

fn check_written_back(
    current: bool,
    content: &DescriptionContent,
    gap: Gap,
    path: &Path<'_>,
) -> Result<(), JsonError> {
    let text = match content {
        DescriptionContent::Text(text) => text.clone(),
        DescriptionContent::Reuse(reuse) => reuse.text().to_owned(),
        DescriptionContent::Empty => String::new(),
    };
    let mark = if current { "!" } else { "" };
    let text = text.replace('\n', "\r\n// ");
    let lines = format!("//{mark} {text}");
    let below = match gap {
        Gap::JoinsDescriptions => "#",
        Gap::SeparatesDescriptions => "R",
    };
    let tree = reparse(&format!("{lines}\r\n{below}"));
    let annotations = tree.lines().iter().filter_map(Line::annotations);
    let read: Vec<_> = annotations
        .flat_map(Annotations::descriptions)
        .map(|description| (description.is_current(), description.content()))
        .collect();
    if matches!(read[..], [(is_current, held)] if is_current == current && same_content(held, content))
    {
        return Ok(());
    }
    let read = read
        .first()
        .map_or(Value::Null, |(_, held)| encode_content(held));
    let message = format!("is not what a description can hold: {lines:?} holds {read}");
    Err(path.error(message))
}

fn same_content(read: &DescriptionContent, given: &DescriptionContent) -> bool {
    match (read, given) {
        (DescriptionContent::Reuse(read), DescriptionContent::Reuse(given)) => {
            read.target() == given.target() && read.text() == given.text()
        }
        _ => read == given,
    }
}

fn note(value: &Value, path: &Path<'_>) -> Result<Note, JsonError> {
    let [span, text] = object(value, path, ["span", "text"])?;
    let span = self::span(span, &path.key("span"))?;
    let text_path = path.key("text");
    let text = string(text, &text_path)?;
    if reparse(&format!("/// {text}")).lines().len() != 1 {
        return Err(text_path.error("holds a line break, but a note is one line"));
    }
    Ok(Note::new(span, text.to_owned()))
}

fn reparse(text: &str) -> Tree {
    parse(&format!("{text}\r\n")).tree
}

fn span(value: &Value, path: &Path<'_>) -> Result<Span, JsonError> {
    let [start, end] = object(value, path, ["start", "end"])?;
    let start = location(start, &path.key("start"))?;
    let end = location(end, &path.key("end"))?;
    if (start.line, start.column) > (end.line, end.column) {
        return Err(path.error("starts after it ends"));
    }
    Ok(Span::new(start, end))
}

fn location(value: &Value, path: &Path<'_>) -> Result<Location, JsonError> {
    let [line, column] = object(value, path, ["line", "column"])?;
    let line_path = path.key("line");
    let line = whole(line, &line_path)?;
    if line == 0 {
        return Err(line_path.error("is 0, but lines count from 1"));
    }
    Ok(Location::new(line, whole(column, &path.key("column"))?))
}

pub(crate) fn object<'v, const N: usize>(
    value: &'v Value,
    path: &Path<'_>,
    keys: [&str; N],
) -> Result<[&'v Value; N], JsonError> {
    let Value::Object(object) = value else {
        return Err(expected(path, "an object", value));
    };
    exact_keys(object, path, &keys)?;
    Ok(keys.map(|key| value.get(key).expect("exact_keys found every key")))
}

fn exact_keys(object: &Object, path: &Path<'_>, keys: &[&str]) -> Result<(), JsonError> {
    known_keys(object, path, keys)?;
    let fields = object.fields();
    let missing = keys
        .iter()
        .find(|&&key| fields.iter().all(|(field, _)| field != key));
    match missing {
        Some(key) => Err(path.error(format!("missing key `{key}`"))),
        None => Ok(()),
    }
}

pub(crate) fn known_keys(object: &Object, path: &Path<'_>, keys: &[&str]) -> Result<(), JsonError> {
    for (key, _) in object.fields() {
        if !keys.contains(&key.as_str()) {
            let shape: Vec<_> = keys.iter().map(|known| format!("`{known}`")).collect();
            let message = format!("unknown key; expected only {}", shape.join(", "));
            return Err(path.key(key).error(message));
        }
    }
    Ok(())
}

pub(crate) fn field<'v>(
    value: &'v Value,
    path: &Path<'_>,
    key: &str,
) -> Result<&'v Value, JsonError> {
    match value {
        Value::Object(_) => {
            (value.get(key)).ok_or_else(|| path.error(format!("missing key `{key}`")))
        }
        _ => Err(expected(path, "an object", value)),
    }
}

pub(crate) fn items<'v, T>(
    value: &'v Value,
    path: &Path<'_>,
    read: impl Fn(&'v Value, &Path<'_>) -> Result<T, JsonError>,
) -> Result<Vec<T>, JsonError> {
    let Value::Array(values) = value else {
        return Err(expected(path, "an array", value));
    };
    let values = values.iter().enumerate();
    values
        .map(|(index, item)| read(item, &path.index(index)))
        .collect()
}

pub(crate) fn optional<'v, T>(
    value: &'v Value,
    path: &Path<'_>,
    read: impl FnOnce(&'v Value, &Path<'_>) -> Result<T, JsonError>,
) -> Result<Option<T>, JsonError> {
    match value {
        Value::Null => Ok(None),
        value => read(value, path).map(Some),
    }
}

pub(crate) fn string<'v>(value: &'v Value, path: &Path<'_>) -> Result<&'v str, JsonError> {
    match value {
        Value::String(text) => Ok(text),
        _ => Err(expected(path, "a string", value)),
    }
}

pub(crate) fn boolean(value: &Value, path: &Path<'_>) -> Result<bool, JsonError> {
    match value {
        Value::Bool(value) => Ok(*value),
        _ => Err(expected(path, "`true` or `false`", value)),
    }
}

pub(crate) fn whole(value: &Value, path: &Path<'_>) -> Result<u32, JsonError> {
    let Value::Number(number) = value else {
        return Err(expected(path, "a whole number", value));
    };
    let whole = number.as_u64().and_then(|n| u32::try_from(n).ok());
    whole.ok_or_else(|| {
        let max = u32::MAX;
        let message = format!(
            "expected a whole number from 0 to {max}, found {}",
            number.as_str()
        );
        path.error(message)
    })
}

pub(crate) fn ordinal(value: &Value, path: &Path<'_>) -> Result<u32, JsonError> {
    match whole(value, path)? {
        0 => Err(path.error("expected a number from 1, found 0")),
        number => Ok(number),
    }
}

pub(crate) fn signed(value: &Value, path: &Path<'_>) -> Result<i32, JsonError> {
    let Value::Number(number) = value else {
        return Err(expected(path, "a whole number", value));
    };
    let written = number.as_str();
    let signed = written.parse().ok().filter(|_| written != "-0");
    signed.ok_or_else(|| {
        let (min, max) = (i32::MIN, i32::MAX);
        path.error(format!(
            "expected a whole number from {min} to {max}, found {written}"
        ))
    })
}

pub(crate) fn expected(path: &Path<'_>, what: &str, value: &Value) -> JsonError {
    let found = match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    };
    path.error(format!("expected {what}, found {found}"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::tests::inputs;
    use super::*;
    use crate::json::{self, Number};

    const EMPTY: &str = "";
    const HEADINGS_NOTES_AND_DESCRIPTIONS: &str = "/// Plan B.\n// Strength block.\n\n// Week one.\n# Block 1\n//! ...pull: Row[1:3]\n## Pull day\n/// Swap if sore.\n// Brace hard.\n\n//! Then drive.\n//   Through the floor.\n\n//\n\n// ...Rack Pull [x]\n\n// ...Rack Pull[2]\n!pull: Pendlay Row | Seal Row, barbell [2, 1-4] / 4x6 80kg\n";
    const UNWRITTEN_AND_EMPTY_WEEKS_AND_DAYS: &str =
        "Plank\n## Core\nDead Bug\n# Deload\n# \n##  #Rest \n####Mobility\n#";
    const EVERY_SECTION_AND_MODIFIER: &str = "Step-up / 3x8-10+ 22.50kg+ ?+ @8.5+ 90s 30s+|? auto (slow) / !1x5, 2x4 3x2 / 20s|40s 70% / ...legs: Box Squat[1:2] / superset: legs / warmup: none / warmup: 1x8 50%, 1x3 75% / used: none / id: tags(3, 12)";
    const EVERY_PROGRESSION: &str = "Row / progress: lp(5lb, 2, 1, 10%, 3, 0) / progress: lp(2.5kg) / progress: dp(2.5kg, 8, 12) / progress: sum(30, 5lb) / progress: none / progress: custom(step: 5lb, fails+: 1, top: 90%) {~ state.fails += 1 ~} / update: custom() {...pull: Seal Row}";
    const INVALID_HEADER_AND_SECTIONS: &str = "Curl | / 3X8 / / 2x9 \\ more";
    const CONTINUATIONS_AND_SCRIPT_BLOCKS: &str = "# Block 2\r\n   Sled Drag / 3x20 \\\r\n   / 60s\r\nYoke Walk / update: custom() {~\r\n  trips += 1\r\n~} / 4x1\r\nCarry / 2x9 \\\n\n## Day\n";
    const UNCLOSED_SCRIPT_BLOCK: &str = "Bike / 1x1 / pace: {~ steady\nkeep going\n\n";
    const UTF16_COLUMNS_AND_LONE_CR: &str =
        "// Haul the 🛷.\n# Wöche 🛷 2\nPull 🛷 / 3x9 / ;\nPlank\r";

    const SOURCES: [&str; 9] = [
        EMPTY,
        HEADINGS_NOTES_AND_DESCRIPTIONS,
        UNWRITTEN_AND_EMPTY_WEEKS_AND_DAYS,
        EVERY_SECTION_AND_MODIFIER,
        EVERY_PROGRESSION,
        INVALID_HEADER_AND_SECTIONS,
        CONTINUATIONS_AND_SCRIPT_BLOCKS,
        UNCLOSED_SCRIPT_BLOCK,
        UTF16_COLUMNS_AND_LONE_CR,
    ];

    fn model(source: &str) -> Program {
        Program::from_tree(&parse(source).tree)
    }

    fn sources() -> Vec<String> {
        let mut found = Vec::new();
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
        inputs(&folder, &mut found);
        assert!(!found.is_empty());
        let read = |path| fs::read_to_string(path).expect("the input can be read");
        let conformance = found.iter().map(read);
        conformance.chain(SOURCES.map(str::to_owned)).collect()
    }

    fn object_of(fields: Vec<(String, Value)>) -> Value {
        Value::Object(Object::new(fields).expect("no key is repeated"))
    }

    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(object) => {
                let mut fields: Vec<_> = (object.fields().iter())
                    .map(|(key, field)| (key.clone(), sorted(field)))
                    .collect();
                fields.sort_by(|(a, _), (b, _)| a.cmp(b));
                object_of(fields)
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }

    fn reversed(value: &Value) -> Value {
        match value {
            Value::Object(object) => {
                let fields = object.fields().iter().rev();
                object_of(fields.map(|(k, v)| (k.clone(), reversed(v))).collect())
            }
            Value::Array(items) => Value::Array(items.iter().map(reversed).collect()),
            other => other.clone(),
        }
    }

    #[test]
    fn the_model_of_every_source_reads_back_from_its_json_in_any_key_order() {
        for source in sources() {
            let program = model(&source);
            let value = program.to_json();
            assert_eq!(
                Program::from_json(&value),
                Ok(program.clone()),
                "{source:?}"
            );
            let value = reversed(&value);
            assert_eq!(Program::from_json(&value), Ok(program), "{source:?}");
        }
    }

    const FROM_TEXT: [&str; 5] = ["span", "header", "headerText", "headerSpan", "sections"];

    #[derive(Clone, Copy, PartialEq)]
    enum Edit {
        Changes,
        Reshapes,
        Reorders,
    }

    struct Place {
        path: Vec<String>,
        from_text: bool,
        edits: Vec<(Value, Edit)>,
    }

    fn places(value: &mut Value, path: &mut Vec<String>, from_text: bool, found: &mut Vec<Place>) {
        found.push(Place {
            path: path.clone(),
            from_text,
            edits: edits(value),
        });
        let entry = value.get("headerText").is_some();
        for (key, child) in children(value) {
            let from_text = from_text || (entry && FROM_TEXT.contains(&key.as_str()));
            path.push(key);
            places(child, path, from_text, found);
            path.pop();
        }
    }

    fn edits(value: &Value) -> Vec<(Value, Edit)> {
        let other_type = match value {
            Value::String(_) => Value::from(7_u32),
            _ => Value::from("7"),
        };
        let mut edits = vec![(other_type, Edit::Changes)];
        match value {
            Value::Object(object) => {
                let fields = object.fields();
                for index in 0..fields.len() {
                    let mut fewer = fields.to_vec();
                    fewer.remove(index);
                    edits.push((object_of(fewer), Edit::Reshapes));
                }
                let mut more = fields.to_vec();
                more.push(("unknown".to_owned(), Value::Null));
                edits.push((object_of(more), Edit::Reshapes));
                let backwards = fields.iter().rev().cloned().collect();
                edits.push((object_of(backwards), Edit::Reorders));
            }
            Value::Number(number) => {
                let number: i64 = (number.as_str().parse()).expect("the model holds whole numbers");
                for other in [number + 1, number - 1] {
                    let other = match i32::try_from(other) {
                        Ok(other) if other < 0 => Value::from(other),
                        _ => Value::from(other.unsigned_abs()),
                    };
                    edits.push((other, Edit::Changes));
                }
            }
            Value::String(text) => {
                edits.push((format!("{text}x").into(), Edit::Changes));
                edits.push((format!(" {text}").into(), Edit::Changes));
                let first = text.chars().next();
                let rest = first.map(|c| (text[c.len_utf8()..].into(), Edit::Changes));
                edits.extend(rest);
            }
            _ => {}
        }
        edits
    }

    fn children(value: &mut Value) -> Vec<(String, &mut Value)> {
        match value {
            Value::Object(object) => {
                let fields = object.iter_mut();
                fields.map(|(k, v)| (k.to_owned(), v)).collect()
            }
            Value::Array(items) => {
                let items = items.iter_mut().enumerate();
                items
                    .map(|(index, item)| (index.to_string(), item))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    fn at<'v>(value: &'v mut Value, path: &[String]) -> &'v mut Value {
        path.iter().fold(value, |value, key| {
            let mut children = children(value).into_iter();
            let child = children.find(|(found, _)| found == key);
            child.expect("the path leads to a value").1
        })
    }

    fn is_text(path: &[String]) -> bool {
        let mut back = path.iter().rev().map(String::as_str);
        matches!(
            (back.next(), back.next(), back.next()),
            (Some("headerText"), _, _) | (Some("text"), _, Some("sections"))
        )
    }

    #[test]
    fn one_edit_anywhere_is_rejected_or_reads_back_as_the_edited_json() {
        for source in sources() {
            let original = model(&source);
            let value = original.to_json();
            let mut found = Vec::new();
            places(&mut value.clone(), &mut Vec::new(), false, &mut found);
            for place in found {
                for (replacement, edit) in place.edits {
                    let mut edited = value.clone();
                    *at(&mut edited, &place.path) = replacement;
                    let decoded = Program::from_json(&edited);
                    let path = &place.path;
                    if let Ok(program) = &decoded {
                        let encoded = sorted(&program.to_json());
                        assert_eq!(encoded, sorted(&edited), "{source:?} {path:?}");
                    }
                    match edit {
                        Edit::Reorders => {
                            assert_eq!(decoded.as_ref(), Ok(&original), "{source:?} {path:?}");
                        }
                        Edit::Reshapes => {
                            assert!(decoded.is_err(), "{source:?} {path:?}: {edited}");
                        }
                        Edit::Changes if place.from_text && !is_text(path) => {
                            assert!(decoded.is_err(), "{source:?} {path:?}: {edited}");
                        }
                        Edit::Changes => {}
                    }
                }
            }
        }
    }

    fn json(text: &str) -> Value {
        json::parse(text).expect("the test JSON is valid")
    }

    fn rejected(path: &str, message: &str) -> JsonError {
        JsonError {
            path: path.to_owned(),
            message: message.to_owned(),
        }
    }

    fn error(value: &Value) -> JsonError {
        Program::from_json(value).expect_err("the value is rejected")
    }

    fn keys(path: &str) -> Vec<String> {
        path.split('.').map(str::to_owned).collect()
    }

    fn edited(source: &str, path: &str, replacement: Value) -> Value {
        let mut value = model(source).to_json();
        *at(&mut value, &keys(path)) = replacement;
        value
    }

    fn move_to_line(value: &mut Value, line: u32) {
        let first = at(value, &keys("span.start.line")).to_string();
        let first: u32 = first.parse().expect("a line is a whole number");
        shift_lines(value, first, line);
    }

    fn shift_lines(value: &mut Value, from: u32, to: u32) {
        for (key, child) in children(value) {
            if key == "line" {
                let line: u32 = child.to_string().parse().expect("a line is a whole number");
                *child = (line - from + to).into();
            } else {
                shift_lines(child, from, to);
            }
        }
    }

    fn rewritten(source: &str, from: &str, to: &str) -> Value {
        let text = model(source).to_json().to_string();
        assert!(text.contains(from), "{text}");
        json(&text.replacen(from, to, 1))
    }

    #[test]
    fn a_value_of_the_wrong_type_is_an_error_at_its_path() {
        assert_eq!(
            error(&json("[]")),
            rejected("", "expected an object, found an array")
        );
        assert_eq!(
            error(&json(r#"{"frontMatter": null, "weeks": {}}"#)),
            rejected("weeks", "expected an array, found an object")
        );
        let source = "# Base\n/// Felt fine.\n// Brace.\nPlank";
        let cases = [
            (
                "weeks.0.heading.name",
                Value::Null,
                "weeks[0].heading.name",
                "expected a string, found null",
            ),
            (
                "weeks.0.days.0.entries.0.descriptions.0.current",
                "yes".into(),
                "weeks[0].days[0].entries[0].descriptions[0].current",
                "expected `true` or `false`, found a string",
            ),
            (
                "weeks.0.heading.span.start.column",
                true.into(),
                "weeks[0].heading.span.start.column",
                "expected a whole number, found a boolean",
            ),
            (
                "weeks.0.days",
                3_u32.into(),
                "weeks[0].days",
                "expected an array, found a number",
            ),
        ];
        for (path, replacement, at, message) in cases {
            let value = edited(source, path, replacement);
            assert_eq!(error(&value), rejected(at, message), "{path}");
        }
    }

    #[test]
    fn a_whole_number_fits_a_u32() {
        let path = "weeks.0.heading.span.end.column";
        for token in ["4294967296", "-1", "1.0", "1e2"] {
            let number = Value::Number(Number::new(token).expect(token));
            let message = format!("expected a whole number from 0 to 4294967295, found {token}");
            assert_eq!(
                error(&edited("# Base", path, number)),
                rejected("weeks[0].heading.span.end.column", &message)
            );
        }
        let widest = edited("# Base", path, u32::MAX.into());
        let program = Program::from_json(&widest).expect("the widest column is read");
        let heading = program.weeks()[0].heading().expect("the week was written");
        assert_eq!(heading.span().end().column(), u32::MAX);
    }

    #[test]
    fn an_object_has_exactly_the_keys_of_its_shape_in_any_order() {
        let cases = [
            ("{}", "", "missing key `frontMatter`"),
            (r#"{"frontMatter": null}"#, "", "missing key `weeks`"),
            (
                r#"{"frontMatter": null, "weeks": [], "days": []}"#,
                "days",
                "unknown key; expected only `frontMatter`, `weeks`",
            ),
            (
                r#"{"frontMatter": null, "weeks": [{"heading": null}]}"#,
                "weeks[0]",
                "missing key `days`",
            ),
            (
                r#"{"frontMatter": null, "weeks": [{"days": [], "heading": null, "name": ""}]}"#,
                "weeks[0].name",
                "unknown key; expected only `heading`, `days`",
            ),
        ];
        for (text, path, message) in cases {
            assert_eq!(error(&json(text)), rejected(path, message), "{text}");
        }
        let backwards = json(
            r#"{"weeks": [{"days": [], "heading": {"notes": [], "descriptions": [],
                "span": {"end": {"column": 6, "line": 1}, "start": {"column": 0, "line": 1}},
                "name": "Base"}}], "frontMatter": null}"#,
        );
        assert_eq!(Program::from_json(&backwards), Ok(model("# Base")));
    }

    #[test]
    fn a_line_counts_from_1_and_a_span_does_not_start_after_it_ends() {
        let cases = [
            (
                "weeks.0.heading.span.start.line",
                0_u32,
                "weeks[0].heading.span.start.line",
                "is 0, but lines count from 1",
            ),
            (
                "weeks.0.heading.span.start.column",
                7,
                "weeks[0].heading.span",
                "starts after it ends",
            ),
        ];
        for (path, number, at, message) in cases {
            let value = edited("# Base", path, number.into());
            assert_eq!(error(&value), rejected(at, message), "{path}");
        }
    }

    #[test]
    fn only_the_first_week_or_day_may_be_one_not_written_and_it_is_never_empty() {
        let cases = [
            (
                "# Base\n# Peak",
                "weeks.1.heading",
                "weeks[1].heading",
                "is null, but only the first week may be one not written",
            ),
            (
                "# Base",
                "weeks.0.heading",
                "weeks[0].days",
                "is empty, but a week not written holds at least one day",
            ),
            (
                "## Push\n## Pull",
                "weeks.0.days.1.heading",
                "weeks[0].days[1].heading",
                "is null, but only the first day may be one not written",
            ),
            (
                "## Push",
                "weeks.0.days.0.heading",
                "weeks[0].days[0].entries",
                "is empty, but a day not written holds at least one entry",
            ),
        ];
        for (source, path, at, message) in cases {
            let value = edited(source, path, Value::Null);
            assert_eq!(error(&value), rejected(at, message), "{source:?}");
        }
    }

    #[test]
    fn each_line_starts_on_a_later_line_than_the_one_before_it_ends_on() {
        let source = "# Base\n## Push\nSled Push / 3x8 \\\n  / 90s\nYoke Walk\n## Pull\n# Peak";
        let cases = [
            ("weeks.0.days.0.heading", 1, 1),
            ("weeks.0.days.0.entries.0", 2, 2),
            ("weeks.0.days.0.entries.1", 4, 4),
            ("weeks.0.days.0.entries.1", 3, 4),
            ("weeks.0.days.1.heading", 5, 5),
            ("weeks.1.heading", 1, 6),
        ];
        for (path, line, last) in cases {
            let mut value = model(source).to_json();
            move_to_line(at(&mut value, &keys(path)), line);
            let mut shown = String::new();
            for key in keys(path) {
                shown += &match key.parse::<usize>() {
                    Ok(index) => format!("[{index}]"),
                    Err(_) => format!(".{key}"),
                };
            }
            let span = format!("{}.span", &shown[1..]);
            let message =
                format!("starts on line {line}, but the one before it ends on line {last}");
            assert_eq!(error(&value), rejected(&span, &message), "{path} {line}");
        }
        let mut value = model(source).to_json();
        move_to_line(at(&mut value, &keys("weeks.1.heading")), 40);
        let program = Program::from_json(&value).expect("a later line may leave a gap");
        assert_eq!(program.to_json(), value);
    }

    #[test]
    fn diagnostics_of_a_decoded_program_cannot_be_out_of_source_order() {
        let mut value = model("Sled Push\nYoke Walk").to_json();
        move_to_line(at(&mut value, &keys("weeks.0.days.0.entries.0")), 3);
        assert_eq!(
            error(&value),
            rejected(
                "weeks[0].days[0].entries[1].span",
                "starts on line 2, but the one before it ends on line 3"
            )
        );
    }

    #[test]
    fn a_heading_name_is_one_that_its_line_can_have() {
        let source = "# Base\n## Push";
        let cases = [
            (
                "weeks.0.heading.name",
                " Base",
                "weeks[0].heading.name",
                r##"is not a name a heading can have: "#  Base" is named "Base""##,
            ),
            (
                "weeks.0.days.0.heading.name",
                "Push ",
                "weeks[0].days[0].heading.name",
                r###"is not a name a heading can have: "## Push " is named "Push""###,
            ),
            (
                "weeks.0.days.0.heading.name",
                "Push\n## Pull",
                "weeks[0].days[0].heading.name",
                "holds a line break, but a heading is one line",
            ),
        ];
        for (path, name, at, message) in cases {
            let value = edited(source, path, name.into());
            assert_eq!(error(&value), rejected(at, message), "{name:?}");
        }
        for name in ["#Pull", "", "Push #"] {
            let value = edited(source, "weeks.0.days.0.heading.name", name.into());
            let program = Program::from_json(&value).expect(name);
            let day = program.weeks()[0].days()[0].heading();
            assert_eq!(day.map(Heading::name), Some(name));
        }
    }

    #[test]
    fn a_note_is_one_line() {
        let path = "weeks.0.days.0.entries.0.notes.0.text";
        let two_lines = edited(
            "/// Felt fine.\nPlank",
            path,
            "Felt fine.\nSlept well.".into(),
        );
        assert_eq!(
            error(&two_lines),
            rejected(
                "weeks[0].days[0].entries[0].notes[0].text",
                "holds a line break, but a note is one line"
            )
        );
        let one_line = edited("/// Felt fine.\nPlank", path, "  Slept\rwell.\r".into());
        let program = Program::from_json(&one_line).expect("a note of one line is read");
        let entry = &program.weeks()[0].days()[0].entries()[0];
        assert_eq!(entry.notes()[0].text(), "  Slept\rwell.\r");
    }

    #[test]
    fn a_description_holds_only_what_its_lines_can_hold() {
        let source = "// Brace.\nPlank";
        let path = "weeks.0.days.0.entries.0.descriptions.0.content";
        let content_at = "weeks[0].days[0].entries[0].descriptions[0].content";
        let reuse = r#"{"kind":"reuse","column":3,"text":"...Row","label":null,"name":"Row","equipment":null,"week":null,"day":null}"#;
        let cases = [
            (
                r#"{"kind": "text", "text": "...Row"}"#,
                content_at.to_owned(),
                format!(r#"is not what a description can hold: "// ...Row" holds {reuse}"#),
            ),
            (
                r#"{"kind": "text", "text": "  "}"#,
                content_at.to_owned(),
                r#"is not what a description can hold: "//   " holds {"kind":"empty"}"#.to_owned(),
            ),
            (
                r#"{"kind": "text", "text": "!Brace."}"#,
                content_at.to_owned(),
                r#"is not what a description can hold: "// !Brace." holds {"kind":"text","text":"Brace."}"#.to_owned(),
            ),
            (
                r#"{"kind": "reuse", "column": 3, "text": "...Row", "label": null, "name": "Row", "equipment": null, "week": 2, "day": null}"#,
                content_at.to_owned(),
                format!(r#"is not what a description can hold: "// ...Row" holds {reuse}"#),
            ),
            (
                r#"{"kind": "reuse", "column": 3, "text": "...Row", "label": null, "name": " Row", "equipment": null, "week": null, "day": null}"#,
                content_at.to_owned(),
                format!(r#"is not what a description can hold: "// ...Row" holds {reuse}"#),
            ),
            (
                r#"{"kind": "reuse", "column": 3, "text": "...Row ", "label": null, "name": "Row", "equipment": null, "week": null, "day": null}"#,
                content_at.to_owned(),
                format!(r#"is not what a description can hold: "// ...Row " holds {reuse}"#),
            ),
            (
                r#"{"kind": "reuse", "column": 1, "text": "...Row", "label": null, "name": "Row", "equipment": null, "week": null, "day": null}"#,
                format!("{content_at}.column"),
                "is 1, but is at least 2 here".to_owned(),
            ),
            (
                r#"{"kind": "reuse", "column": 3, "text": "...Row", "label": 5, "name": "Row", "equipment": null, "week": null, "day": null}"#,
                format!("{content_at}.label"),
                "expected a string, found a number".to_owned(),
            ),
            (
                r#"{"kind": "reuse", "column": 3, "text": "...Row", "label": null, "name": "Row", "equipment": 5, "week": null, "day": null}"#,
                format!("{content_at}.equipment"),
                "expected a string, found a number".to_owned(),
            ),
            (
                r#"{"kind": "note"}"#,
                format!("{content_at}.kind"),
                r#"unknown kind "note"; expected "text", "reuse" or "empty""#.to_owned(),
            ),
            (
                r#"{"kind": "empty", "text": ""}"#,
                format!("{content_at}.text"),
                "unknown key; expected only `kind`".to_owned(),
            ),
            (
                r#"{"text": "Brace."}"#,
                content_at.to_owned(),
                "missing key `kind`".to_owned(),
            ),
        ];
        for (content, place, message) in cases {
            let value = edited(source, path, json(content));
            assert_eq!(error(&value), rejected(&place, &message), "{content}");
        }
        let accepted = [
            r#"{"kind": "text", "text": "Brace.\n  Breathe."}"#,
            r#"{"kind": "reuse", "column": 9, "text": "...a, b : Row[ 1:2 ]", "label": "a, b", "name": "Row", "equipment": null, "week": 1, "day": 2}"#,
        ];
        for content in accepted {
            for current in [false, true] {
                let mut value = edited(source, path, json(content));
                let mark = &keys("weeks.0.days.0.entries.0.descriptions.0.current");
                *at(&mut value, mark) = current.into();
                let program = Program::from_json(&value).expect(content);
                assert_eq!(program.to_json(), value, "{content}");
            }
        }
    }

    #[test]
    fn a_heading_description_reads_back() {
        let sources = [
            "//\n\n// !Brace\n# Base",
            "//\n\n// ...Row\n# Base\n## Pull",
            "# Base\n//\n\n// ...Row\n## Pull",
            "// !\n\n// ...Row\n# Base",
            "//\n\n// ...Row [x]\n# Base",
            "// \t\n/// Aside.\n//  !Brace\n// hard.\n# Base",
            "//!  !Brace\n# Base",
            "//\n\n// \r!Brace\n# Base",
        ];
        for source in sources {
            assert_eq!(parse(source).errors, [], "{source:?}");
            let program = model(source);
            let value = program.to_json();
            assert_eq!(Program::from_json(&value), Ok(program), "{source:?}");
        }
        let joined = model(sources[0]).to_json().to_string();
        assert!(
            joined.contains(r#""current":false,"content":{"kind":"text","text":"!Brace"}"#),
            "{joined}"
        );
    }

    #[test]
    fn a_heading_description_holds_only_what_its_lines_can_hold() {
        let source = "// Brace.\n# Base";
        let path = "weeks.0.heading.descriptions.0";
        let cases = [
            (
                r#"{"kind": "text", "text": " Brace"}"#,
                false,
                r#"is not what a description can hold: "//  Brace" holds {"kind":"text","text":"Brace"}"#,
            ),
            (
                r#"{"kind": "text", "text": "Brace"}"#,
                true,
                r#"is not what a description can hold: "//! Brace" holds {"kind":"text","text":"! Brace"}"#,
            ),
            (
                r#"{"kind": "reuse", "column": 3, "text": "...Row", "label": null, "name": "Row", "equipment": null, "week": null, "day": null}"#,
                false,
                r#"is not what a description can hold: "// ...Row" holds {"kind":"text","text":"...Row"}"#,
            ),
        ];
        for (content, current, message) in cases {
            let mut value = edited(source, &format!("{path}.content"), json(content));
            *at(&mut value, &keys(&format!("{path}.current"))) = current.into();
            let content_at = "weeks[0].heading.descriptions[0].content";
            assert_eq!(error(&value), rejected(content_at, message), "{content}");
        }
        for text in ["!Brace", "...Row", "One\nTwo"] {
            let content = json(&format!(r#"{{"kind": "text", "text": {text:?}}}"#));
            let value = edited(source, &format!("{path}.content"), content);
            let program = Program::from_json(&value).expect(text);
            assert_eq!(program.to_json(), value, "{text}");
        }
    }

    #[test]
    fn a_heading_has_at_most_one_description() {
        let source = "// Brace.\n# Base";
        let mut value = model(source).to_json();
        let first = at(&mut value, &keys("weeks.0.heading.descriptions.0")).clone();
        let twice = Value::Array(vec![first.clone(), first]);
        *at(&mut value, &keys("weeks.0.heading.descriptions")) = twice;
        assert_eq!(
            error(&value),
            rejected(
                "weeks[0].heading.descriptions",
                "holds 2 descriptions, but a week or day line has at most one"
            )
        );
    }

    #[test]
    fn an_entry_moved_past_the_last_line_or_column_is_an_error() {
        let source = "Sled Push / 3x8 \\\n  / 90s";
        let max = u32::MAX;
        let ends = [((max, 0), (max, 7)), ((1, max), (2, 7))];
        for ((line, column), (end_line, end_column)) in ends {
            let span = format!(
                r#"{{"start": {{"line": {line}, "column": {column}}},
                    "end": {{"line": {end_line}, "column": {end_column}}}}}"#
            );
            let value = edited(source, "weeks.0.days.0.entries.0.span", json(&span));
            assert_eq!(
                error(&value),
                rejected(
                    "weeks[0].days[0].entries[0].span.start",
                    "puts a line or column of the entry past 4294967295"
                )
            );
        }
    }

    #[test]
    fn an_entry_must_hold_what_its_text_gives() {
        let source = "Bench Press, barbell / 3x5 100kg";
        let entry = "weeks[0].days[0].entries[0]";
        let cases = [
            (
                r#""name":"Bench Press""#,
                r#""name":"Floor Press""#,
                "header.variants[0].name",
                r#"does not match the text, which gives "Bench Press""#,
            ),
            (
                r#""kind":"sets""#,
                r#""kind":"overrides""#,
                "sections[0].kind",
                r#"does not match the text, which gives "sets""#,
            ),
            (
                r#""equipment":"barbell""#,
                r#""equipment":"barbell","grip":"wide""#,
                "header.variants[0].grip",
                "unknown key; expected only `name`, `equipment`, `current`",
            ),
            (
                r#""current":false,"#,
                "",
                "sections[0]",
                "missing key `current`",
            ),
            (
                r#""text":" 3x5 100kg""#,
                r#""text":"3x5/ 100kg""#,
                "sections",
                "the text gives 2 items here, not 1",
            ),
        ];
        for (from, to, path, message) in cases {
            let value = rewritten(source, from, to);
            assert_eq!(
                error(&value),
                rejected(&format!("{entry}.{path}"), message),
                "{to}"
            );
        }
    }

    #[test]
    fn an_entrys_text_must_make_one_exercise_line() {
        let source = "Bench Press, barbell / 3x5 100kg";
        let joined = "its `headerText` and section texts, joined with `/`,";
        let cases = [
            (
                r#""headerText":"Bench Press, barbell ""#,
                r#""headerText":"Bench Press,\nbarbell ""#,
                "weeks[0].days[0].entries[0]",
                format!("{joined} make 2 lines, not one exercise line"),
            ),
            (
                r#""headerText":"Bench Press, barbell ""#,
                r##""headerText":"# Bench Press ""##,
                "weeks[0].days[0].entries[0]",
                format!("{joined} make a week line, not an exercise line"),
            ),
            (
                r#""text":" 3x5 100kg","#,
                "",
                "weeks[0].days[0].entries[0].sections[0]",
                "missing key `text`".to_owned(),
            ),
            (
                r#""text":" 3x5 100kg""#,
                r#""text":5"#,
                "weeks[0].days[0].entries[0].sections[0].text",
                "expected a string, found a number".to_owned(),
            ),
        ];
        for (from, to, path, message) in cases {
            let value = rewritten(source, from, to);
            assert_eq!(error(&value), rejected(path, &message), "{to}");
        }
        let path = "weeks.0.days.0.entries.0.sections.0";
        assert_eq!(
            error(&edited(source, path, " 3x5 100kg".into())),
            rejected(
                "weeks[0].days[0].entries[0].sections[0]",
                "expected an object, found a string"
            )
        );
    }

    #[test]
    fn an_entry_may_move_with_all_of_its_spans() {
        let source = "Sled Push / 3x8 \\\n  / 90s";
        let mut value = model(source).to_json();
        let moves = [
            ("span.start", 5, 2),
            ("span.end", 6, 7),
            ("headerSpan.start", 5, 2),
            ("headerSpan.end", 5, 12),
            ("sections.0.span.start", 5, 13),
            ("sections.0.span.end", 6, 2),
            ("sections.1.span.start", 6, 3),
            ("sections.1.span.end", 6, 7),
        ];
        for (path, line, column) in moves {
            let path = keys(&format!("weeks.0.days.0.entries.0.{path}"));
            let place = format!(r#"{{"line": {line}, "column": {column}}}"#);
            *at(&mut value, &path) = json(&place);
        }
        let program = Program::from_json(&value).expect("the moved entry is read");
        assert_eq!(program.to_json(), value);
        let entry = &program.weeks()[0].days()[0].entries()[0];
        let start = entry.sections()[0].span().start();
        assert_eq!((start.line(), start.column()), (5, 13));
        let moved_alone = edited(
            source,
            "weeks.0.days.0.entries.0.span.start.line",
            2_u32.into(),
        );
        assert_eq!(
            error(&moved_alone),
            rejected(
                "weeks[0].days[0].entries[0].span.end.line",
                "does not match the text, which gives 3"
            )
        );
    }

    #[test]
    fn an_error_shows_its_path_and_message() {
        let error = rejected("weeks[0].days", "expected an array, found a number");
        assert_eq!(
            error.to_string(),
            "weeks[0].days: expected an array, found a number"
        );
        let top = rejected("", "missing key `weeks`");
        assert_eq!(top.to_string(), "missing key `weeks`");
        let error: Box<dyn std::error::Error> = Box::new(error);
        assert!(error.source().is_none());
    }

    #[test]
    fn front_matter_decodes_and_validates_strictly() {
        for source in [
            "---\n---\n",
            "---\ntitle: Split\nauthor: Coach\n---\n# Base\n## Mon\nPlank\n",
            "---\r\ntitle: Split\r\n---  \r\n# Base\r\n",
        ] {
            let parsed = parse_with_mode(source, ParseMode::Extended);
            assert_eq!(parsed.errors, [], "{source:?}");
            let program = Program::from_tree(&parsed.tree);
            let value = program.to_json();
            assert_eq!(Program::from_json(&value), Ok(program), "{source:?}");
        }
        let cases = [
            (
                r#"{"frontMatter": {"span": 7, "text": ""}, "weeks": []}"#,
                "frontMatter.span",
                "expected an object, found a number",
            ),
            (
                r#"{"frontMatter": {"span": {"start": {"line": 1, "column": 0}, "end": {"line": 2, "column": 3}}, "text": 7}, "weeks": []}"#,
                "frontMatter.text",
                "expected a string, found a number",
            ),
            (
                r#"{"frontMatter": {"span": {"start": {"line": 2, "column": 0}, "end": {"line": 3, "column": 3}}, "text": ""}, "weeks": []}"#,
                "frontMatter.span.start",
                "front matter must start at line 1, column 0",
            ),
            (
                r#"{"frontMatter": {"span": {"start": {"line": 1, "column": 0}, "end": {"line": 2, "column": 3}}, "text": "missing newline"}, "weeks": []}"#,
                "frontMatter.text",
                "is not valid front matter body text",
            ),
            (
                r#"{"frontMatter": {"span": {"start": {"line": 1, "column": 0}, "end": {"line": 4, "column": 3}}, "text": "a: 1\n---\nb: 2\n"}, "weeks": []}"#,
                "frontMatter.text",
                "is not valid front matter body text",
            ),
            (
                r#"{"frontMatter": {"span": {"start": {"line": 1, "column": 0}, "end": {"line": 4, "column": 3}}, "text": "a: 1\n"}, "weeks": []}"#,
                "frontMatter.span.end.line",
                "ends on line 4, but front matter closes on line 3",
            ),
            (
                r#"{"frontMatter": {"span": {"start": {"line": 1, "column": 0}, "end": {"line": 2, "column": 2}}, "text": ""}, "weeks": []}"#,
                "frontMatter.span.end.column",
                "is less than 3, but a closing `---` fence is at least 3 columns wide",
            ),
            (
                r#"{"frontMatter": {"span": {"start": {"line": 1, "column": 0}, "end": {"line": 3, "column": 3}}, "text": "a: 1\n"}, "weeks": [{"heading": {"name": "Base", "span": {"start": {"line": 3, "column": 0}, "end": {"line": 3, "column": 6}}, "descriptions": [], "notes": []}, "days": []}]}"#,
                "weeks[0].heading.span",
                "starts on line 3, but the one before it ends on line 3",
            ),
        ];
        for (text, path, message) in cases {
            assert_eq!(error(&json(text)), rejected(path, message), "{text}");
        }
    }
}
