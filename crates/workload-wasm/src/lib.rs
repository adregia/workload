//! The WebAssembly exports behind the `workload-wasm` npm package.
//!
//! Text goes in, and JSON text comes out. The package's `index.js` wraps the
//! functions so that JavaScript callers pass and receive plain objects.

use wasm_bindgen::prelude::wasm_bindgen;
use workload::json::{self, Object, Value};
use workload::model::Program;
use workload::{Diagnostic, ExerciseList, ParseMode, StructureEdit};

/// Parses a program and returns `{"program": Program, "errors": [Diagnostic]}`
/// as JSON text.
///
/// `program` is in the format of `schemas/program.schema.json`. It's present
/// even when there are errors, so that an editor can show a program that's only
/// partly written. `errors` holds the syntax and structure errors in source order.
#[wasm_bindgen]
pub fn parse(text: &str, extended: bool) -> String {
    let (program, errors) = read(text, extended);
    result("program", program.to_json(), &errors)
}

/// Resolves a program against an exercise list and returns
/// `{"resolved": Resolved | null, "errors": [Diagnostic]}` as JSON text.
///
/// `resolved` is in the format of `schemas/resolved.schema.json`. When the
/// program has syntax or structure errors, `errors` holds those and `resolved`
/// is `null`, because such an error can cause misleading resolver errors on
/// other lines. Resolver errors leave `resolved` in place.
///
/// # Errors
///
/// Returns a message when `exercises` isn't JSON text in the format that
/// [`ExerciseList::from_json`] reads.
#[wasm_bindgen]
pub fn resolve(text: &str, exercises: &str, extended: bool) -> Result<String, String> {
    let exercises = exercise_list(exercises)?;
    let (program, errors) = read(text, extended);
    if !errors.is_empty() {
        return Ok(result("resolved", Value::Null, &errors));
    }
    let resolved = workload::resolve(&program, &exercises);
    Ok(result("resolved", resolved.to_json(), &resolved.errors))
}

/// Prints one piece of program text and returns
/// `{"text": string | null, "error": {"path": string, "message": string} | null}`
/// as JSON text.
///
/// `piece` is JSON text in the format of `schemas/builder.schema.json`. When it
/// can't be printed, `text` is `null` and `error` holds the JSON path of the
/// problem (see [`workload::print`]). This isn't an `Err`, because a name that
/// no program can contain is ordinary input for a form.
#[wasm_bindgen]
pub fn print(piece: &str) -> String {
    let printed = json::parse(piece)
        .map_err(|error| (String::new(), error.to_string()))
        .and_then(|piece| workload::print(&piece).map_err(|error| (error.path, error.message)));
    let (text, error) = match printed {
        Ok(text) => (text.into(), Value::Null),
        Err((path, message)) => {
            let error = object([("path", path.into()), ("message", message.into())]);
            (Value::Null, error)
        }
    };
    object([("text", text), ("error", error)]).to_string()
}

/// Applies an edit to a program's weeks or days and returns
/// `{"text": string | null, "errors": [Diagnostic]}` as JSON text.
///
/// `edit` is JSON text in the format of `StructureEdit` in
/// `schemas/builder.schema.json`. `text` is the entire edited program. When the
/// edit can't be made (including when the program has errors), `text` is `null`
/// and `errors` holds the reasons (see [`workload::edit_structure`]).
///
/// # Errors
///
/// Returns a message when `exercises` isn't JSON text in the format that
/// [`ExerciseList::from_json`] reads, or `edit` isn't in the format that
/// [`StructureEdit::from_json`] reads.
#[wasm_bindgen]
pub fn edit_structure(
    text: &str,
    exercises: &str,
    edit: &str,
    extended: bool,
) -> Result<String, String> {
    let exercises = exercise_list(exercises)?;
    let edit = json::parse(edit).map_err(|error| error.to_string())?;
    let edit = StructureEdit::from_json(&edit).map_err(|error| error.to_string())?;
    let tree = workload::parse_with_mode(text, mode(extended)).tree;
    let program = Program::from_tree(&tree);
    let resolved = workload::resolve(&program, &exercises);
    Ok(match workload::edit_structure(&tree, &resolved, &edit) {
        Ok(edited) => result("text", edited.into(), &[]),
        Err(errors) => result("text", Value::Null, &errors),
    })
}

fn exercise_list(text: &str) -> Result<ExerciseList, String> {
    let list = json::parse(text).map_err(|error| error.to_string())?;
    ExerciseList::from_json(&list).map_err(|error| error.to_string())
}

fn mode(extended: bool) -> ParseMode {
    if extended {
        ParseMode::Extended
    } else {
        ParseMode::Strict
    }
}

fn read(text: &str, extended: bool) -> (Program, Vec<Diagnostic>) {
    let parse = workload::parse_with_mode(text, mode(extended));
    let program = Program::from_tree(&parse.tree);
    let mut errors = parse.errors;
    errors.extend(program.structure_errors());
    errors.sort_by_key(|error| (error.line, error.column));
    (program, errors)
}

fn result(key: &str, value: Value, errors: &[Diagnostic]) -> String {
    let errors = errors.iter().map(diagnostic).collect();
    object([(key, value), ("errors", Value::Array(errors))]).to_string()
}

fn diagnostic(error: &Diagnostic) -> Value {
    object([
        ("line", error.line.into()),
        ("column", error.column.into()),
        ("found", error.found.as_str().into()),
        ("expected", error.expected.to_string().into()),
        ("week", error.week.into()),
    ])
}

fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    let fields = fields.map(|(key, value)| (key.to_owned(), value));
    Value::Object(Object::new(fields.into()).expect("each key is written once"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXERCISES: &str = r#"{"exercises": ["Ring Dip", "Row"]}"#;

    const NO_ERRORS: &str = "[]";

    fn part(json: &str, key: &str) -> Value {
        let value = json::parse(json).expect("the result is JSON");
        value.get(key).expect("the key is present").clone()
    }

    fn model(text: &str, mode: ParseMode) -> Program {
        Program::from_tree(&workload::parse_with_mode(text, mode).tree)
    }

    #[test]
    fn parse_gives_the_program_and_no_errors() {
        let text = "# Base\n## Push\nRing Dip / 3x8\n";
        let out = parse(text, false);
        let program = Program::from_json(&part(&out, "program"));
        assert_eq!(program, Ok(model(text, ParseMode::Strict)));
        assert_eq!(part(&out, "errors").to_string(), NO_ERRORS);
    }

    #[test]
    fn parse_gives_syntax_and_structure_errors_in_source_order_with_the_program() {
        let text = "Row 🚣 / 3x\n# Base\n## Pull\nRow / 4x6 20y\n";
        let out = parse(text, false);
        let program = Program::from_json(&part(&out, "program"));
        assert_eq!(program, Ok(model(text, ParseMode::Strict)));
        let expected = concat!(
            r#"[{"line":1,"column":0,"found":"Row 🚣 / 3x","expected":"a day line above the exercise line, in the same week","week":null},"#,
            r#"{"line":1,"column":11,"found":"","expected":"a whole number","week":null},"#,
            r#"{"line":4,"column":12,"found":"y","expected":"`x`, `lb`, `kg`, `%`, or `s` after the number","week":null}]"#,
        );
        assert_eq!(part(&out, "errors").to_string(), expected);
    }

    #[test]
    fn front_matter_needs_the_extended_mode() {
        let text = "---\ngoal: strength\n---\n# Base\n## Pull\nRow / 4x6\n";
        let strict = part(&parse(text, false), "errors").to_string();
        assert!(strict.contains(r#""line":1,"column":0,"found":"---""#));
        let out = parse(text, true);
        let program = Program::from_json(&part(&out, "program"));
        assert_eq!(program, Ok(model(text, ParseMode::Extended)));
        assert_eq!(part(&out, "errors").to_string(), NO_ERRORS);
        let resolved = resolve(text, EXERCISES, true).expect("the list is usable");
        assert_eq!(part(&resolved, "errors").to_string(), NO_ERRORS);
    }

    #[test]
    fn resolve_gives_the_resolved_program_with_the_resolver_errors() {
        let text = "# Base\n## Pull\nRow / 4x6\n# Build\n## Pull\nLunge / 2x9\nRow / ...Plank\n";
        let out = resolve(text, EXERCISES, false).expect("the list is usable");
        let program = model(text, ParseMode::Strict);
        let exercises = json::parse(EXERCISES).expect("the list is JSON");
        let exercises = ExerciseList::from_json(&exercises).expect("the list is usable");
        let resolved = workload::resolve(&program, &exercises).to_json();
        assert_eq!(part(&out, "resolved"), resolved);
        let expected = concat!(
            r#"[{"line":6,"column":0,"found":"Lunge","expected":"an exercise and equipment from the exercise list","week":null},"#,
            r#"{"line":7,"column":6,"found":"...Plank","expected":"an exercise line that the reuse names","week":2}]"#,
        );
        assert_eq!(part(&out, "errors").to_string(), expected);
    }

    #[test]
    fn resolve_gives_only_the_syntax_and_structure_errors_when_there_are_any() {
        let text = "# Base\nLunge / 3x\n";
        let out = resolve(text, EXERCISES, false).expect("the list is usable");
        assert_eq!(part(&out, "resolved"), Value::Null);
        assert_eq!(part(&out, "errors"), part(&parse(text, false), "errors"));
    }

    #[test]
    fn print_gives_the_text_of_a_piece_or_an_error_with_its_path() {
        for (piece, expected) in [
            (
                r##"{"kind": "day", "name": "Pull"}"##,
                r###"{"text":"## Pull","error":null}"###,
            ),
            (
                r#"{"kind": "day", "name": 2}"#,
                r#"{"text":null,"error":{"path":"name","message":"expected a string, found a number"}}"#,
            ),
            (
                "{",
                r#"{"text":null,"error":{"path":"","message":"line 1, column 2: expected a key in double quotes, found the end of the input"}}"#,
            ),
        ] {
            assert_eq!(print(piece), expected);
        }
    }

    #[test]
    fn edit_structure_gives_the_edited_text_or_the_errors() {
        let text = "---\n---\n# Base\n## Pull\nRow[1-2] / 4x6\n# Build\n## Pull\n";
        let first = r#"{"kind": "remove-week", "week": 1}"#;
        for (edit, extended, expected) in [
            (
                first,
                true,
                r###"{"text":"---\n---\n# Build\n## Pull\nRow / 4x6\n","errors":[]}"###,
            ),
            (
                first,
                false,
                r#"{"text":null,"errors":[{"line":1,"column":0,"found":"","expected":"a program with no errors","week":null}]}"#,
            ),
            (
                r#"{"kind": "remove-day", "week": 2, "day": 3}"#,
                true,
                r#"{"text":null,"errors":[{"line":6,"column":0,"found":"3","expected":"a day that exists in the week","week":2}]}"#,
            ),
        ] {
            let edited = edit_structure(text, EXERCISES, edit, extended);
            assert_eq!(edited.as_deref(), Ok(expected));
        }
    }

    #[test]
    fn edit_structure_refuses_an_exercise_list_or_an_edit_it_cannot_use() {
        for (exercises, edit, message) in [
            ("{}", "{}", "missing key `exercises`"),
            (
                EXERCISES,
                "",
                "line 1, column 1: expected a JSON value, found the end of the input",
            ),
            (
                EXERCISES,
                r#"{"kind": "remove-week", "week": 0}"#,
                "week: expected a number from 1, found 0",
            ),
        ] {
            let refused = edit_structure("", exercises, edit, false);
            assert_eq!(refused, Err(message.to_owned()));
        }
    }

    #[test]
    fn resolve_refuses_an_exercise_list_it_cannot_use() {
        for (exercises, message) in [
            (
                "[",
                "line 1, column 2: expected a JSON value, found the end of the input",
            ),
            (
                r#"{"exercises": ["Row", 5]}"#,
                "exercises[1]: expected an exercise name or an object, found a number",
            ),
        ] {
            assert_eq!(resolve("", exercises, false), Err(message.to_owned()));
        }
    }
}
