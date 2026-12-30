//! The UniFFI exports behind the `workload-uniffi` npm package.
//!
//! Text goes in, and JSON text comes out. The package's `api.ts` wraps both
//! functions so that TypeScript callers pass and receive plain objects.

use std::error::Error;
use std::fmt;

use workload::json::{self, Object, Value};
use workload::model::Program;
use workload::{Diagnostic, ExerciseList, ParseMode};

uniffi::setup_scaffolding!();

/// Why [`resolve`] can't use an exercise list.
#[derive(Debug, PartialEq, Eq, uniffi::Error)]
pub enum ExerciseListError {
    /// The list isn't JSON text in the format that [`ExerciseList::from_json`] reads.
    Unusable {
        /// The position of the problem, what was expected, and what was found.
        message: String,
    },
}

impl fmt::Display for ExerciseListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Unusable { message } = self;
        f.write_str(message)
    }
}

impl Error for ExerciseListError {}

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
/// Returns [`ExerciseListError::Unusable`] when `exercises` isn't JSON text in
/// the format that [`ExerciseList::from_json`] reads.
#[uniffi::export]
pub fn resolve(
    text: String,
    exercises: String,
    extended: bool,
) -> Result<String, ExerciseListError> {
    let exercises = json::parse(&exercises).map_err(|error| unusable(&error))?;
    let exercises = ExerciseList::from_json(&exercises).map_err(|error| unusable(&error))?;
    let (program, errors) = read(&text, extended);
    if !errors.is_empty() {
        return Ok(result("resolved", Value::Null, &errors));
    }
    let resolved = workload::resolve(&program, &exercises);
    Ok(result("resolved", resolved.to_json(), &resolved.errors))
}

fn unusable(error: &impl ToString) -> ExerciseListError {
    ExerciseListError::Unusable {
        message: error.to_string(),
    }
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
