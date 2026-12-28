//! The WebAssembly exports behind the `workload-wasm` npm package.
//!
//! Text goes in, and JSON text comes out. The package's `index.js` wraps both
//! functions so that JavaScript callers pass and receive plain objects.

use wasm_bindgen::prelude::wasm_bindgen;
use workload::json::{self, Object, Value};
use workload::model::Program;
use workload::{Diagnostic, ExerciseList, ParseMode};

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
    let exercises = json::parse(exercises).map_err(|error| error.to_string())?;
    let exercises = ExerciseList::from_json(&exercises).map_err(|error| error.to_string())?;
    let (program, errors) = read(text, extended);
    if !errors.is_empty() {
        return Ok(result("resolved", Value::Null, &errors));
    }
    let resolved = workload::resolve(&program, &exercises);
    Ok(result("resolved", resolved.to_json(), &resolved.errors))
}

fn read(text: &str, extended: bool) -> (Program, Vec<Diagnostic>) {
    let mode = if extended {
        ParseMode::Extended
    } else {
        ParseMode::Strict
    };
    let parse = workload::parse_with_mode(text, mode);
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
