//! The UniFFI exports behind the `workload-uniffi` npm package.
//!
//! Text goes in, and JSON text comes out. The package's `api.ts` wraps the
//! functions so that TypeScript callers pass and receive plain objects.

use std::error::Error;
use std::fmt;

use workload::json::{self, Object, Value};
use workload::model::Program;
use workload::{Diagnostic, ExerciseList, ParseMode, StructureEdit};

uniffi::setup_scaffolding!();

/// Why a function can't use an exercise list or an edit.
#[derive(Debug, PartialEq, Eq, uniffi::Error)]
pub enum InputError {
    /// The input isn't JSON text in the format that [`ExerciseList::from_json`]
    /// or [`StructureEdit::from_json`] reads.
    Unusable {
        /// The position of the problem, what was expected, and what was found.
        message: String,
    },
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Unusable { message } = self;
        f.write_str(message)
    }
}

impl Error for InputError {}

/// Parses a program and returns `{"program": Program, "errors": [Diagnostic]}`
/// as JSON text.
///
/// `program` is in the format of `schemas/program.schema.json`. It's present
/// even when there are errors, so that an editor can show a program that's only
/// partly written. `errors` holds the syntax and structure errors in source order.
#[uniffi::export]
pub fn parse(text: String, extended: bool) -> String {
    let (program, errors) = read(&text, extended);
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
/// Returns [`InputError::Unusable`] when `exercises` isn't JSON text in
/// the format that [`ExerciseList::from_json`] reads.
#[uniffi::export]
pub fn resolve(text: String, exercises: String, extended: bool) -> Result<String, InputError> {
    let exercises = exercise_list(&exercises)?;
    let (program, errors) = read(&text, extended);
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
#[uniffi::export]
pub fn print(piece: String) -> String {
    let printed = json::parse(&piece)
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
/// Returns [`InputError::Unusable`] when `exercises` isn't JSON text in the
/// format that [`ExerciseList::from_json`] reads, or `edit` isn't in the format
/// that [`StructureEdit::from_json`] reads.
#[uniffi::export]
pub fn edit_structure(
    text: String,
    exercises: String,
    edit: String,
    extended: bool,
) -> Result<String, InputError> {
    let exercises = exercise_list(&exercises)?;
    let edit = json::parse(&edit).map_err(|error| unusable(&error))?;
    let edit = StructureEdit::from_json(&edit).map_err(|error| unusable(&error))?;
    let tree = workload::parse_with_mode(&text, mode(extended)).tree;
    let program = Program::from_tree(&tree);
    let resolved = workload::resolve(&program, &exercises);
    Ok(match workload::edit_structure(&tree, &resolved, &edit) {
        Ok(edited) => result("text", edited.into(), &[]),
        Err(errors) => result("text", Value::Null, &errors),
    })
}

fn exercise_list(text: &str) -> Result<ExerciseList, InputError> {
    let list = json::parse(text).map_err(|error| unusable(&error))?;
    ExerciseList::from_json(&list).map_err(|error| unusable(&error))
}

fn unusable(error: &impl ToString) -> InputError {
    InputError::Unusable {
        message: error.to_string(),
    }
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

    const EXERCISES: &str = r#"{"exercises": [{"name": "Step Up", "equipment": "dumbbell"}]}"#;

    const NO_ERRORS: &str = "[]";

    fn parsed(text: &str, extended: bool) -> (Value, String) {
        parts(&parse(text.to_owned(), extended), "program")
    }

    fn resolved(text: &str, extended: bool) -> (Value, String) {
        let out = resolve(text.to_owned(), EXERCISES.to_owned(), extended);
        parts(&out.expect("the list is usable"), "resolved")
    }

    fn parts(json: &str, key: &str) -> (Value, String) {
        let out = json::parse(json).expect("the result is JSON");
        let part = |name| out.get(name).expect("the key is present").clone();
        (part(key), part("errors").to_string())
    }

    fn model(text: &str, mode: ParseMode) -> Program {
        Program::from_tree(&workload::parse_with_mode(text, mode).tree)
    }

    #[test]
    fn parse_gives_the_program_and_no_errors() {
        let text = "# Deload\n## Legs\nStep Up / 3x12 20kg\n";
        let (program, errors) = parsed(text, false);
        assert_eq!(program, model(text, ParseMode::Strict).to_json());
        assert_eq!(errors, NO_ERRORS);
    }

    #[test]
    fn parse_gives_syntax_and_structure_errors_in_source_order_with_the_program() {
        let text = "# Deload\nStep Up 🦵 / 2x\n## Legs\nStep Up / 3x12 20q\n";
        let (program, errors) = parsed(text, false);
        assert_eq!(program, model(text, ParseMode::Strict).to_json());
        let expected = concat!(
            r#"[{"line":2,"column":0,"found":"Step Up 🦵 / 2x","expected":"a day line above the exercise line, in the same week","week":null},"#,
            r#"{"line":2,"column":15,"found":"","expected":"a whole number","week":null},"#,
            r#"{"line":4,"column":17,"found":"q","expected":"`x`, `lb`, `kg`, `%`, or `s` after the number","week":null}]"#,
        );
        assert_eq!(errors, expected);
    }

    #[test]
    fn front_matter_needs_the_extended_mode() {
        let text = "---\nphase: taper\n---\n# Deload\n## Legs\nStep Up / 3x12\n";
        let refused = r#"[{"line":1,"column":0,"found":"---","expected":"a program without front matter (front matter requires extended mode)","week":null}]"#;
        assert_eq!(parsed(text, false).1, refused);
        assert_eq!(resolved(text, false), (Value::Null, refused.to_owned()));

        let (program, errors) = parsed(text, true);
        assert_eq!(program, model(text, ParseMode::Extended).to_json());
        assert_eq!(errors, NO_ERRORS);
        assert_eq!(resolved(text, true).1, NO_ERRORS);
    }

    #[test]
    fn resolve_gives_the_resolved_program_with_the_resolver_errors() {
        let text = "# Deload\n## Legs\nStep Up / 2x12\n# Peak\n## Legs\nSled Drag / 4x5\nStep Up / ...Thruster\n";
        let (program, errors) = resolved(text, false);
        let exercises = json::parse(EXERCISES).expect("the list is JSON");
        let exercises = ExerciseList::from_json(&exercises).expect("the list is usable");
        let source = model(text, ParseMode::Strict);
        assert_eq!(program, workload::resolve(&source, &exercises).to_json());
        let expected = concat!(
            r#"[{"line":6,"column":0,"found":"Sled Drag","expected":"an exercise and equipment from the exercise list","week":null},"#,
            r#"{"line":7,"column":10,"found":"...Thruster","expected":"an exercise line that the reuse names","week":2}]"#,
        );
        assert_eq!(errors, expected);
    }

    #[test]
    fn resolve_gives_only_the_syntax_and_structure_errors_when_there_are_any() {
        let text = "# Deload\nSled Drag / 4x\n";
        let (program, errors) = resolved(text, false);
        assert_eq!(program, Value::Null);
        assert_eq!(errors, parsed(text, false).1);
        assert!(!errors.contains("the exercise list"));
    }

    #[test]
    fn print_gives_the_text_of_a_piece_or_an_error_with_its_path() {
        for (piece, expected) in [
            (
                r##"{"kind": "day", "name": "Legs"}"##,
                r###"{"text":"## Legs","error":null}"###,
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
            assert_eq!(print(piece.to_owned()), expected);
        }
    }

    #[test]
    fn edit_structure_gives_the_edited_text_or_the_errors() {
        let text = "---\n---\n# Peak\n## Legs\nStep Up[1-2] / 3x12\n# Deload\n## Legs\n";
        let first = r#"{"kind": "move-week", "week": 2, "to": 1}"#;
        for (edit, extended, expected) in [
            (
                first,
                true,
                r###"{"text":"---\n---\n# Deload\n## Legs\nStep Up[1-2] / 3x12\n# Peak\n## Legs\n","errors":[]}"###,
            ),
            (
                first,
                false,
                r#"{"text":null,"errors":[{"line":1,"column":0,"found":"","expected":"a program with no errors","week":null}]}"#,
            ),
            (
                r#"{"kind": "move-day", "week": 2, "day": 1, "to": 2}"#,
                true,
                r#"{"text":null,"errors":[{"line":6,"column":0,"found":"2","expected":"a position that the week or day can have","week":2}]}"#,
            ),
        ] {
            let edited = edit_structure(
                text.to_owned(),
                EXERCISES.to_owned(),
                edit.to_owned(),
                extended,
            );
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
                r#"{"kind": "remove-day", "week": "all", "day": 1}"#,
                "week: expected a week number or `\"every\"`, found a string",
            ),
        ] {
            let refused =
                edit_structure(String::new(), exercises.to_owned(), edit.to_owned(), false);
            assert_eq!(refused.expect_err(edit).to_string(), message);
        }
    }

    #[test]
    fn resolve_refuses_an_exercise_list_it_cannot_use() {
        for (exercises, message) in [
            (
                r#"{"exercises":"#,
                "line 1, column 14: expected a JSON value, found the end of the input",
            ),
            (
                r#"{"exercises": [], "gear": []}"#,
                "gear: unknown key; expected only `exercises`, `equipment`",
            ),
        ] {
            let error = resolve(String::new(), exercises.to_owned(), false);
            let error = error.expect_err("the list is unusable");
            assert_eq!(error.to_string(), message);
        }
    }
}
