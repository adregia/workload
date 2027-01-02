//! Prints one piece of program text from its JSON values, so that an editor can
//! convert the contents of its forms into program text.
//!
//! # Rules
//!
//! ## Pieces
//!
//! - A piece has the same shape that [`Program::to_json`] gives the
//!   corresponding value, together with a `kind`. The keys that record source
//!   text (`span`, `text`, `headerText`, `headerSpan`, and the `column` of a
//!   description's reuse) are omitted. (Our own choice.)
//! - Set variations have the shape that [`Resolved::to_json`] gives them, and
//!   print as the set lists of a line that writes them itself. (Our own
//!   choice.)
//! - `custom` progressions and `update`, `id`, and `used` properties aren't
//!   printed. (Our own choice.)
//!
//! ## Text
//!
//! - Each value prints as formatted by its [`Display`](std::fmt::Display)
//!   implementation. (Our own choice.)
//! - The header and sections of an exercise line are separated by ` / `. (Our
//!   own choice.)
//! - A heading prints as its marker (`#` or `##`), one space, and its name, or
//!   as its marker alone when it has no name. (Our own choice.)
//! - Each line of a description starts with `// `, or is `//` alone when it has
//!   no text, and a `! ` before the text marks the current description. A note
//!   starts with `/// `, or is `///` alone when it has no text. (Our own
//!   choice.)
//! - Lines are joined with `\n`, with no line ending after the last one. (Our
//!   own choice.)
//!
//! ## Reading back
//!
//! - The printed text is parsed within the smallest program that can contain
//!   it, and must produce no syntax error and the same JSON as the piece, which
//!   makes a list of allowed characters unnecessary. (Our own choice.)
//! - An `lp` progression with a `null` argument before a later one that isn't
//!   `null` is an error at the first such `null`, since the later argument would
//!   take its place in the text. (Our own choice.)
//!
//! [`Program::to_json`]: crate::model::Program::to_json
//! [`Resolved::to_json`]: crate::Resolved::to_json

pub(crate) mod sets;

use std::iter;

use crate::json::Value;
use crate::model::json::decode::{
    self, JsonError, Path, boolean, field, items, object, optional, ordinal, same, signed, string,
    whole,
};
use crate::model::json::{
    self as encode, array, header_fields, reuse_fields, section_kind, tagged,
};
use crate::model::{heading_line, heading_name};
use crate::resolve::{LineSets, set_variations, variations};
use crate::{
    Annotations, Decimal, Description, DescriptionContent, ExerciseLine, Header, Line, LineKind,
    Load, LoadUnit, Modifier, Position, Reps, Rpe, Section, SectionKind, Timer, Tree, Variant,
    WeekRange, parse,
};
use sets::{Set, Variation, set_lists};

type Frame = (&'static str, &'static str);

const LINE: Frame = ("", "\n");
const SECTION: Frame = ("R / ", "\n");
const ABOVE_EXERCISE: Frame = ("", "\nR\n");
const ABOVE_HEADING: Frame = ("", "\n#\n");

/// Prints one piece of program text from its values, without a trailing line
/// ending.
///
/// A piece is an object identified by its `kind`. Its shape matches the one
/// produced by [`Program::to_json`](crate::model::Program::to_json), omitting
/// the keys that record source text:
///
/// ```text
/// Piece  { kind } and, by kind:
///          "header"          label, variants, order, weeks
///          "sets"            current, groups, wide
///          "overrides"       groups
///          "reuse"           label, name, equipment, week, day
///          "property"        key, value
///          "line"            header (without a kind), sections: [a piece of the four kinds above]
///          "week", "day"     name
///          "description"     above: "exercise" | "heading", current, content
///          "note"            text
///          "set-variations"  variations: an exercise's `setVariations` in
///                            Resolved::to_json
/// ```
///
/// A property's `value` is a `warmup`, a `superset`, or a `progress` whose
/// progression is `none`, `lp`, `dp`, or `sum`. `schemas/builder.schema.json`
/// defines every shape.
///
/// The text is parsed before it's returned, so it always parses back to the
/// same piece. Set variations parse back as the set lists of a line with no
/// other sections.
///
/// ```
/// use workload::json;
///
/// let piece = json::parse(r#"{"kind": "week", "name": "Volume"}"#)?;
/// assert_eq!(workload::print(&piece).as_deref(), Ok("# Volume"));
/// # Ok::<(), json::Error>(())
/// ```
///
/// # Errors
///
/// Returns a [`JsonError`] when the piece doesn't fit its shape, or when its
/// text would parse back to different values, together with the JSON path of
/// the first value that differs.
pub fn print(piece: &Value) -> Result<String, JsonError> {
    let root = &Path::Root;
    let (text, (before, after), read): (_, _, fn(&Tree) -> Value) = match kind(piece, root)? {
        "header" => {
            let keys = ["kind", "label", "variants", "order", "weeks"];
            let [_, fields @ ..] = object(piece, root, keys)?;
            (header(fields, root)?, LINE, read_header)
        }
        "sets" | "overrides" | "reuse" | "property" => {
            (section(piece, root)?, SECTION, read_section)
        }
        "line" => (line(piece, root)?, LINE, read_line),
        "week" => (heading(piece, root, "#")?, LINE, read_heading),
        "day" => (heading(piece, root, "##")?, LINE, read_heading),
        "description" => {
            let (text, frame) = description(piece, root)?;
            (text, frame, read_description)
        }
        "note" => {
            let [_, text] = object(piece, root, ["kind", "text"])?;
            let text = match string(text, &root.key("text"))? {
                "" => "///".to_owned(),
                text => format!("/// {text}"),
            };
            (text, ABOVE_EXERCISE, read_note)
        }
        "set-variations" => {
            let [_, variations] = object(piece, root, ["kind", "variations"])?;
            let variations = items(variations, &root.key("variations"), variation)?;
            (set_lists(&variations), SECTION, read_set_variations)
        }
        other => {
            let kinds = "`header`, `sets`, `overrides`, `reuse`, `property`, `line`, `week`, `day`, `description`, `note`, or `set-variations`";
            return Err(unprintable(other, root, kinds));
        }
    };
    let parse = parse(&format!("{before}{text}{after}"));
    let read = read(&parse.tree);
    let difference = same(&read, piece, root).err();
    let failed = unread(&read);
    let syntax = parse.errors.first();
    let syntax = syntax.filter(|_| difference.as_ref().map(|error| &error.path) == failed.as_ref());
    let (path, reason) = match (syntax, difference) {
        (None, None) => return Ok(text),
        (None, Some(difference)) => (difference.path, difference.message),
        (Some(error), _) => (
            failed.unwrap_or_default(),
            format!("expected {}, found {:?}", error.expected, error.found),
        ),
    };
    Err(JsonError {
        path,
        message: format!("{reason}; the text would be {text:?}"),
    })
}

fn unread(read: &Value) -> Option<String> {
    let named = ["header", "variations"].into_iter();
    let named = named.filter_map(|key| Some((key.to_owned(), read.get(key)?)));
    let sections = match read.get("sections") {
        Some(Value::Array(sections)) => sections.as_slice(),
        _ => &[],
    };
    let sections = sections.iter().enumerate();
    let sections = sections.map(|(index, section)| (format!("sections[{index}]"), section));
    let mut parts = iter::once((String::new(), read))
        .chain(named)
        .chain(sections);
    parts
        .find(|(_, part)| *part == &Value::Null)
        .map(|(path, _)| path)
}

fn kind<'v>(value: &'v Value, path: &Path<'_>) -> Result<&'v str, JsonError> {
    string(field(value, path, "kind")?, &path.key("kind"))
}

fn unprintable(kind: &str, path: &Path<'_>, printed: &str) -> JsonError {
    let message = format!("`{kind}` can't be printed here; expected {printed}");
    path.key("kind").error(message)
}

fn header(
    [label, variants, order, weeks]: [&Value; 4],
    path: &Path<'_>,
) -> Result<String, JsonError> {
    let order = optional(order, &path.key("order"), whole)?;
    let weeks = optional(weeks, &path.key("weeks"), |weeks, path| {
        let [first, last] = object(weeks, path, ["first", "last"])?;
        Ok(WeekRange {
            first: whole(first, &path.key("first"))?,
            last: whole(last, &path.key("last"))?,
        })
    })?;
    let header = Header {
        label: optional(label, &path.key("label"), string)?.map(str::to_owned),
        variants: items(variants, &path.key("variants"), variant)?,
        position: (order.is_some() || weeks.is_some()).then_some(Position { order, weeks }),
    };
    Ok(header.to_string())
}

fn variant(value: &Value, path: &Path<'_>) -> Result<Variant, JsonError> {
    let [name, equipment, current] = object(value, path, ["name", "equipment", "current"])?;
    Ok(Variant {
        name: string(name, &path.key("name"))?.to_owned(),
        equipment: optional(equipment, &path.key("equipment"), string)?.map(str::to_owned),
        current: boolean(current, &path.key("current"))?,
    })
}

fn line(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    let [_, header, sections] = object(value, path, ["kind", "header", "sections"])?;
    let header_path = path.key("header");
    let fields = object(
        header,
        &header_path,
        ["label", "variants", "order", "weeks"],
    )?;
    let mut parts = vec![self::header(fields, &header_path)?];
    parts.extend(items(sections, &path.key("sections"), section)?);
    Ok(parts.join(" / "))
}

fn section(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    match kind(value, path)? {
        "sets" => {
            let [_, fields @ ..] = object(value, path, ["kind", "current", "groups", "wide"])?;
            set_list(fields, path)
        }
        "overrides" => {
            let [_, groups] = object(value, path, ["kind", "groups"])?;
            Ok(items(groups, &path.key("groups"), modifiers)?.join(", "))
        }
        "reuse" => reuse(value, path),
        "property" => {
            let [_, key, value] = object(value, path, ["kind", "key", "value"])?;
            let key = string(key, &path.key("key"))?;
            let value = property_value(value, &path.key("value"))?;
            Ok(format!("{key}: {value}"))
        }
        other => Err(unprintable(
            other,
            path,
            "`sets`, `overrides`, `reuse`, or `property`",
        )),
    }
}

fn set_list([current, groups, wide]: [&Value; 3], path: &Path<'_>) -> Result<String, JsonError> {
    let mark = if boolean(current, &path.key("current"))? {
        "!"
    } else {
        ""
    };
    let mut parts = items(groups, &path.key("groups"), set_group)?;
    parts.extend(items(wide, &path.key("wide"), modifiers)?);
    Ok(format!("{mark}{}", parts.join(", ")))
}

fn set_group(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    let keys = ["count", "reps", "second", "modifiers"];
    let [count, reps, second, modifiers] = object(value, path, keys)?;
    let count = whole(count, &path.key("count"))?;
    let reps = self::reps(reps, &path.key("reps"))?;
    let mut parts = vec![format!("{count}x{reps}")];
    parts.extend(optional(
        second,
        &path.key("second"),
        second_count_and_reps,
    )?);
    let modifiers = items(modifiers, &path.key("modifiers"), modifier)?;
    parts.extend(modifiers.iter().map(Modifier::to_string));
    Ok(parts.join(" "))
}

fn second_count_and_reps(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    let [count, marked, reps] = object(value, path, ["count", "marked", "reps"])?;
    let count = whole(count, &path.key("count"))?;
    let mark = if boolean(marked, &path.key("marked"))? {
        "+"
    } else {
        ""
    };
    let reps = self::reps(reps, &path.key("reps"))?;
    Ok(format!("{count}{mark}x{reps}"))
}

fn modifiers(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    let modifiers = items(value, path, modifier)?;
    let modifiers: Vec<_> = modifiers.iter().map(Modifier::to_string).collect();
    Ok(modifiers.join(" "))
}

fn modifier(value: &Value, path: &Path<'_>) -> Result<Modifier, JsonError> {
    match kind(value, path)? {
        "load" => {
            let [_, amount, unit, asks] = object(value, path, ["kind", "amount", "unit", "asks"])?;
            let (amount, unit) = self::amount([amount, unit], path)?;
            let asks = boolean(asks, &path.key("asks"))?;
            Ok(Modifier::Load(Load::new(amount, unit, asks)))
        }
        "ask-load" => object(value, path, ["kind"]).map(|_| Modifier::AskLoad),
        "rpe" => {
            let [_, fields @ ..] = object(value, path, ["kind", "value", "logs"])?;
            rpe(fields, path).map(Modifier::Rpe)
        }
        "rest" => {
            let [_, seconds] = object(value, path, ["kind", "seconds"])?;
            whole(seconds, &path.key("seconds")).map(Modifier::Rest)
        }
        "timer" => {
            let keys = ["kind", "seconds", "countsUp", "rest"];
            let [_, seconds, counts_up, rest] = object(value, path, keys)?;
            Ok(Modifier::Timer(Timer {
                seconds: whole(seconds, &path.key("seconds"))?,
                count_up: boolean(counts_up, &path.key("countsUp"))?,
                rest: optional(rest, &path.key("rest"), whole)?,
            }))
        }
        "auto" => object(value, path, ["kind"]).map(|_| Modifier::Auto),
        "label" => {
            let [_, text] = object(value, path, ["kind", "text"])?;
            string(text, &path.key("text")).map(|text| Modifier::Label(text.to_owned()))
        }
        other => Err(unprintable(
            other,
            path,
            "`load`, `ask-load`, `rpe`, `rest`, `timer`, `auto`, or `label`",
        )),
    }
}

fn reps(value: &Value, path: &Path<'_>) -> Result<Reps, JsonError> {
    let [min, max, amrap] = object(value, path, ["min", "max", "amrap"])?;
    Ok(Reps {
        min: whole(min, &path.key("min"))?,
        max: optional(max, &path.key("max"), whole)?,
        amrap: boolean(amrap, &path.key("amrap"))?,
    })
}

fn amount([amount, unit]: [&Value; 2], path: &Path<'_>) -> Result<(Decimal, LoadUnit), JsonError> {
    let amount = Decimal::new(string(amount, &path.key("amount"))?);
    let unit_path = path.key("unit");
    let written = string(unit, &unit_path)?;
    match LoadUnit::ALL.iter().find(|known| known.as_str() == written) {
        Some(&known) => Ok((amount, known)),
        None => Err(unit_path.error(format!("expected `lb`, `kg`, or `%`, found `{written}`"))),
    }
}

fn rpe([value, logs]: [&Value; 2], path: &Path<'_>) -> Result<Rpe, JsonError> {
    Ok(Rpe {
        value: optional(value, &path.key("value"), string)?.map(Decimal::new),
        log: boolean(logs, &path.key("logs"))?,
    })
}

fn reuse(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    let keys = ["kind", "label", "name", "equipment", "week", "day"];
    let [_, fields @ ..] = object(value, path, keys)?;
    Ok(decode::reuse(fields, path)?.to_string())
}

fn property_value(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    match kind(value, path)? {
        "progress" => {
            let [_, progression] = object(value, path, ["kind", "progression"])?;
            self::progression(progression, &path.key("progression"))
        }
        "warmup" => {
            let [_, sets] = object(value, path, ["kind", "sets"])?;
            let sets = optional(sets, &path.key("sets"), |sets, path| {
                set_list(object(sets, path, ["current", "groups", "wide"])?, path)
            })?;
            Ok(sets.unwrap_or_else(|| "none".to_owned()))
        }
        "superset" => {
            let [_, name] = object(value, path, ["kind", "name"])?;
            string(name, &path.key("name")).map(str::to_owned)
        }
        other => Err(unprintable(
            other,
            path,
            "`progress`, `warmup`, or `superset`",
        )),
    }
}

fn progression(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    match kind(value, path)? {
        "none" => object(value, path, ["kind"]).map(|_| "none".to_owned()),
        "lp" => {
            let keys = [
                "kind",
                "increase",
                "attemptsNeeded",
                "currentAttempt",
                "decrease",
                "failedAttemptsNeeded",
                "currentFailedAttempt",
            ];
            let [
                _,
                increase,
                needed,
                attempt,
                decrease,
                failed_needed,
                failed,
            ] = object(value, path, keys)?;
            let arguments = [
                Some(increment(increase, &path.key("increase"))?),
                optional(needed, &path.key("attemptsNeeded"), count)?,
                optional(attempt, &path.key("currentAttempt"), count)?,
                optional(decrease, &path.key("decrease"), increment)?,
                optional(failed_needed, &path.key("failedAttemptsNeeded"), count)?,
                optional(failed, &path.key("currentFailedAttempt"), count)?,
            ];
            let mut named = keys[1..].iter().zip(&arguments);
            let gap = named.find(|(_, argument)| argument.is_none());
            let later = named.find(|(_, argument)| argument.is_some());
            if let (Some((gap, _)), Some((later, _))) = (gap, later) {
                let message = format!("is null, but `{later}`, a later argument of `lp`, isn't");
                return Err(path.key(gap).error(message));
            }
            let arguments: Vec<_> = arguments.into_iter().flatten().collect();
            Ok(format!("lp({})", arguments.join(", ")))
        }
        "dp" => {
            let keys = ["kind", "increase", "minReps", "maxReps"];
            let [_, increase, min, max] = object(value, path, keys)?;
            let increase = increment(increase, &path.key("increase"))?;
            let min = count(min, &path.key("minReps"))?;
            let max = count(max, &path.key("maxReps"))?;
            Ok(format!("dp({increase}, {min}, {max})"))
        }
        "sum" => {
            let [_, threshold, increase] =
                object(value, path, ["kind", "repsThreshold", "increase"])?;
            let threshold = count(threshold, &path.key("repsThreshold"))?;
            let increase = increment(increase, &path.key("increase"))?;
            Ok(format!("sum({threshold}, {increase})"))
        }
        other => Err(unprintable(other, path, "`none`, `lp`, `dp`, or `sum`")),
    }
}

fn increment(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    let (amount, unit) = amount(object(value, path, ["amount", "unit"])?, path)?;
    Ok(format!("{amount}{unit}"))
}

fn count(value: &Value, path: &Path<'_>) -> Result<String, JsonError> {
    signed(value, path).map(|count| count.to_string())
}

fn heading(value: &Value, path: &Path<'_>, marker: &str) -> Result<String, JsonError> {
    let [_, name] = object(value, path, ["kind", "name"])?;
    Ok(heading_line(marker, string(name, &path.key("name"))?))
}

fn description(value: &Value, path: &Path<'_>) -> Result<(String, Frame), JsonError> {
    let [_, above, current, content] =
        object(value, path, ["kind", "above", "current", "content"])?;
    let above_path = path.key("above");
    let frame = match string(above, &above_path)? {
        "exercise" => ABOVE_EXERCISE,
        "heading" => ABOVE_HEADING,
        other => {
            let message = format!("expected `exercise` or `heading`, found `{other}`");
            return Err(above_path.error(message));
        }
    };
    let mark = if boolean(current, &path.key("current"))? {
        "! "
    } else {
        ""
    };
    let path = path.key("content");
    let text = match kind(content, &path)? {
        "text" => {
            let [_, text] = object(content, &path, ["kind", "text"])?;
            string(text, &path.key("text"))?.to_owned()
        }
        "reuse" => reuse(content, &path)?,
        "empty" => object(content, &path, ["kind"]).map(|_| String::new())?,
        other => return Err(unprintable(other, &path, "`text`, `reuse`, or `empty`")),
    };
    let text = format!("{mark}{text}");
    let lines = text.split('\n').map(|line| {
        let line = format!("// {line}");
        line.trim_end_matches(' ').to_owned()
    });
    Ok((lines.collect::<Vec<_>>().join("\n"), frame))
}

fn variation(value: &Value, path: &Path<'_>) -> Result<Variation, JsonError> {
    let [number, current, sets] = object(value, path, ["variation", "current", "sets"])?;
    ordinal(number, &path.key("variation"))?;
    Ok(Variation {
        current: boolean(current, &path.key("current"))?,
        sets: items(sets, &path.key("sets"), set)?,
    })
}

fn set(value: &Value, path: &Path<'_>) -> Result<Set, JsonError> {
    let keys = [
        "set", "reps", "load", "asksLoad", "rpe", "timer", "rest", "auto", "label",
    ];
    let [number, reps, load, asks, rpe, timer, rest, auto, label] = object(value, path, keys)?;
    ordinal(number, &path.key("set"))?;
    let reps = self::reps(reps, &path.key("reps"))?;
    Ok(Set {
        min: reps.min,
        max: reps.max,
        amrap: reps.amrap,
        load: optional(load, &path.key("load"), |load, path| {
            amount(object(load, path, ["amount", "unit"])?, path)
        })?,
        asks: boolean(asks, &path.key("asksLoad"))?,
        rpe: optional(rpe, &path.key("rpe"), |rpe, path| {
            self::rpe(object(rpe, path, ["value", "logs"])?, path)
        })?,
        timer: optional(timer, &path.key("timer"), |timer, path| {
            let [seconds, counts_up] = object(timer, path, ["seconds", "countsUp"])?;
            Ok(sets::Timer {
                seconds: whole(seconds, &path.key("seconds"))?,
                counts_up: boolean(counts_up, &path.key("countsUp"))?,
            })
        })?,
        rest: optional(rest, &path.key("rest"), whole)?,
        auto: boolean(auto, &path.key("auto"))?,
        label: optional(label, &path.key("label"), string)?.map(str::to_owned),
    })
}

fn exercise(tree: &Tree) -> Option<&ExerciseLine> {
    tree.lines().first().and_then(Line::exercise)
}

fn section_piece(section: &Section) -> Value {
    if section.kind() == &SectionKind::Invalid {
        return Value::Null;
    }
    let (kind, fields) = section_kind(section.kind());
    tagged(kind, fields)
}

fn read_header(tree: &Tree) -> Value {
    let header = exercise(tree).and_then(ExerciseLine::header);
    header
        .map(|header| tagged("header", header_fields(header)))
        .into()
}

fn read_section(tree: &Tree) -> Value {
    let section = exercise(tree).and_then(|line| line.sections().first());
    section.map(section_piece).into()
}

fn read_line(tree: &Tree) -> Value {
    let piece = |line: &ExerciseLine| {
        let header = line.header().map(header_fields);
        tagged(
            "line",
            vec![
                ("header", header.map(encode::object).into()),
                ("sections", array(line.sections(), section_piece)),
            ],
        )
    };
    exercise(tree).map(piece).into()
}

fn read_heading(tree: &Tree) -> Value {
    let piece = |line: &Line| {
        let kind = if line.kind() == LineKind::Week {
            "week"
        } else {
            "day"
        };
        tagged(kind, vec![("name", heading_name(line.text()).into())])
    };
    tree.lines().first().map(piece).into()
}

fn below(tree: &Tree) -> (Option<&Annotations>, LineKind) {
    let line = tree.lines().last().expect("a line is below the piece");
    (line.annotations(), line.kind())
}

fn content_piece(description: &Description) -> Value {
    match description.content() {
        DescriptionContent::Reuse(reuse) => tagged("reuse", reuse_fields(reuse.target())),
        content => encode::content(content),
    }
}

fn read_description(tree: &Tree) -> Value {
    let (annotations, below) = below(tree);
    let description = annotations.and_then(|annotations| annotations.descriptions().first());
    let above = if below == LineKind::Exercise {
        "exercise"
    } else {
        "heading"
    };
    tagged(
        "description",
        vec![
            ("above", above.into()),
            ("current", description.map(Description::is_current).into()),
            ("content", description.map(content_piece).into()),
        ],
    )
}

fn read_note(tree: &Tree) -> Value {
    let mut annotations = tree.lines().iter().filter_map(Line::annotations);
    let note = annotations.find_map(|annotations| annotations.notes().first());
    let text = note.map(|note| note.text());
    tagged("note", vec![("text", text.into())])
}

fn read_set_variations(tree: &Tree) -> Value {
    let piece = |line: &ExerciseLine| {
        let kinds = || line.sections().iter().map(Section::kind);
        let is_read = kinds().all(|kind| kind != &SectionKind::Invalid);
        let variations = is_read.then(|| set_variations(&variations(&LineSets::of(kinds()).own())));
        tagged("set-variations", vec![("variations", variations.into())])
    };
    exercise(tree).map(piece).into()
}

#[cfg(test)]
mod tests;
