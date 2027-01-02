//! The UniFFI exports behind the `workload-uniffi` npm package.
//!
//! Text goes in, and JSON text comes out. The package's `api.ts` wraps the
//! functions so that TypeScript callers pass and receive plain objects.

use std::error::Error;
use std::fmt;
use std::ops::Range;

use workload::json::{self, Object, Value};
use workload::model::Program;
use workload::{
    AthleteSettings, CompletedWorkout, Diagnostic, EvaluateError, ExerciseList, ParseMode,
    StructureEdit, WriteBack,
};

uniffi::setup_scaffolding!();

/// Why a function can't use an exercise list, an edit, a completed workout, or
/// an athlete's settings.
#[derive(Debug, PartialEq, Eq, uniffi::Error)]
pub enum InputError {
    /// The input isn't JSON text in the format that [`ExerciseList::from_json`],
    /// [`StructureEdit::from_json`], [`CompletedWorkout::from_json`], or
    /// [`AthleteSettings::from_json`] reads.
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
    let (program, errors) = Program::parse(&text, mode(extended));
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
    let (program, errors) = Program::parse(&text, mode(extended));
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
    let edited = workload::edit_structure(&tree, &resolved, &edit);
    Ok(text_or_errors(edited))
}

/// Lays out a program's text consistently and returns
/// `{"text": string | null, "errors": [Diagnostic]}` as JSON text.
///
/// `text` is the entire formatted program. When the program has syntax or
/// structure errors, `text` is `null` and `errors` holds them in source order
/// (see [`workload::format`]).
#[uniffi::export]
pub fn format(text: String, extended: bool) -> String {
    let tree = workload::parse_with_mode(&text, mode(extended)).tree;
    text_or_errors(workload::format(&tree))
}

/// Writes a completed workout back into a program's text and returns
/// `{"text": string, "edits": [Edit], "errors": [{"path": string, "expected": string, "code": string}]}`
/// as JSON text.
///
/// `workout` is JSON text in the format of
/// `schemas/completed-workout.schema.json`. `settings` is JSON text in the format
/// of `schemas/athlete-settings.schema.json`, or `null` for no settings.
///
/// `text` is the entire rewritten program. It's present even when there are
/// errors, because an exercise that can't be written back is skipped and leaves
/// the program unchanged (see [`workload::write_back`]). Each of `errors` holds
/// the JSON path of a problem in the workout.
///
/// Each edit is `{"before": {"start", "end"}, "after": {"start", "end"}}`: the
/// replaced range of the original text and its replacement in the rewritten
/// text, in source order and in UTF-16 code units.
///
/// # Errors
///
/// Returns [`InputError::Unusable`] when `exercises`, `workout`, or `settings`
/// isn't JSON text in the format that [`ExerciseList::from_json`],
/// [`CompletedWorkout::from_json`], or [`AthleteSettings::from_json`] reads.
#[uniffi::export]
pub fn write_back(
    text: String,
    exercises: String,
    workout: String,
    settings: String,
    extended: bool,
) -> Result<String, InputError> {
    let exercises = exercise_list(&exercises)?;
    let workout = json::parse(&workout).map_err(|error| unusable(&error))?;
    let workout = CompletedWorkout::from_json(&workout).map_err(|error| unusable(&error))?;
    let settings = match json::parse(&settings).map_err(|error| unusable(&error))? {
        Value::Null => None,
        settings => Some(AthleteSettings::from_json(&settings).map_err(|error| unusable(&error))?),
    };
    let tree = workload::parse_with_mode(&text, mode(extended)).tree;
    let program = Program::from_tree(&tree);
    let resolved = workload::resolve(&program, &exercises);
    let written = workload::write_back(&tree, &resolved, &workout, settings.as_ref());
    let errors = written.errors.iter().map(workout_error).collect();
    Ok(object([
        ("text", written.text().into()),
        ("edits", edits(&text, &written)),
        ("errors", Value::Array(errors)),
    ])
    .to_string())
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

fn text_or_errors(outcome: Result<String, Vec<Diagnostic>>) -> String {
    match outcome {
        Ok(text) => result("text", text.into(), &[]),
        Err(errors) => result("text", Value::Null, &errors),
    }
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
        ("code", error.expected.code().into()),
        ("week", error.week.into()),
    ])
}

fn workout_error(error: &EvaluateError) -> Value {
    object([
        ("path", error.path.as_str().into()),
        ("expected", error.expected.to_string().into()),
        ("code", error.expected.code().into()),
    ])
}

fn edits(original: &str, written: &WriteBack) -> Value {
    let mut before = Utf16::new(original);
    let mut after = Utf16::new(written.text());
    let edits = written.edits().iter().map(|edit| {
        object([
            ("before", before.range(edit.before())),
            ("after", after.range(edit.after())),
        ])
    });
    Value::Array(edits.collect())
}

/// Converts byte offsets in a text to UTF-16 code units. The offsets must come
/// in ascending order, as those of [`WriteBack::edits`] do, so that the text is
/// counted only once.
struct Utf16<'a> {
    text: &'a str,
    bytes: usize,
    units: usize,
}

impl<'a> Utf16<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: 0,
            units: 0,
        }
    }

    fn range(&mut self, range: Range<usize>) -> Value {
        let mut offset = |bytes| {
            let passed = &self.text[self.bytes..bytes];
            self.units += passed.encode_utf16().count();
            self.bytes = bytes;
            Value::from(self.units)
        };
        object([("start", offset(range.start)), ("end", offset(range.end))])
    }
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
            r#"[{"line":2,"column":0,"found":"Step Up 🦵 / 2x","expected":"a day line above the exercise line, in the same week","code":"program.day-line","week":null},"#,
            r#"{"line":2,"column":15,"found":"","expected":"a whole number","code":"number.whole-number","week":null},"#,
            r#"{"line":4,"column":17,"found":"q","expected":"`x`, `lb`, `kg`, `%`, or `s` after the number","code":"sets.count-or-unit","week":null}]"#,
        );
        assert_eq!(errors, expected);
    }

    #[test]
    fn front_matter_needs_the_extended_mode() {
        let text = "---\nphase: taper\n---\n# Deload\n## Legs\nStep Up / 3x12\n";
        let refused = r#"[{"line":1,"column":0,"found":"---","expected":"a program without front matter (front matter requires extended mode)","code":"line.no-front-matter","week":null}]"#;
        assert_eq!(parsed(text, false).1, refused);
        assert_eq!(resolved(text, false), (Value::Null, refused.to_owned()));

        let (program, errors) = parsed(text, true);
        assert_eq!(program, model(text, ParseMode::Extended).to_json());
        assert_eq!(errors, NO_ERRORS);
        assert_eq!(resolved(text, true).1, NO_ERRORS);
    }

    #[test]
    fn resolve_gives_the_resolved_program_with_the_resolver_errors() {
        let text = "# Deload\n## Legs\nStep Up / 2x12\n# Peak\n## Legs\nSled Drag, harness / 4x5\nStep Up / ...Thruster\n";
        let (program, errors) = resolved(text, false);
        let exercises = json::parse(EXERCISES).expect("the list is JSON");
        let exercises = ExerciseList::from_json(&exercises).expect("the list is usable");
        let source = model(text, ParseMode::Strict);
        assert_eq!(program, workload::resolve(&source, &exercises).to_json());
        let expected = concat!(
            r#"[{"line":6,"column":0,"found":"Sled Drag","expected":"an exercise from the exercise list","code":"resolve.known-exercise","week":null},"#,
            r#"{"line":6,"column":0,"found":"harness","expected":"equipment from the exercise list","code":"resolve.known-equipment","week":null},"#,
            r#"{"line":7,"column":10,"found":"...Thruster","expected":"an exercise line that the reuse names","code":"resolve.reuse-target","week":2}]"#,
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
                r#"{"text":null,"errors":[{"line":1,"column":0,"found":"","expected":"a program with no errors","code":"edit.program-without-errors","week":null}]}"#,
            ),
            (
                r#"{"kind": "move-day", "week": 2, "day": 1, "to": 2}"#,
                true,
                r#"{"text":null,"errors":[{"line":6,"column":0,"found":"2","expected":"a position that the week or day can have","code":"edit.position-in-range","week":2}]}"#,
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
    fn format_gives_the_formatted_text_or_the_syntax_and_structure_errors() {
        let text = "---\n---\n\n\n#Peak\n##Legs\nStep Up/3x12\n";
        let formatted = format(text.to_owned(), true);
        let expected =
            r###"{"text":"---\n---\n\n# Peak\n## Legs\nStep Up / 3x12\n","errors":[]}"###;
        assert_eq!(formatted, expected);
        for refused in [text, "# Deload\nStep Up 🦵/2x\n## Legs\nStep Up/3x12 20q\n"] {
            let result = parts(&format(refused.to_owned(), false), "text");
            assert_eq!(result, (Value::Null, parsed(refused, false).1));
        }
    }

    const WORKOUT: &str = r#"{"week": 1, "day": 1, "exercises": [{"exercise": {"label": null, "names": ["step up"], "equipment": ["dumbbell"]}, "sets": [{"variation": 1, "set": 1, "reps": 12, "weight": null, "rpe": null}]}]}"#;

    fn written(text: &str, settings: &str) -> String {
        let [exercises, workout, settings] = [EXERCISES, WORKOUT, settings].map(str::to_owned);
        let written = write_back(text.to_owned(), exercises, workout, settings, false);
        written.expect("the inputs are usable")
    }

    #[test]
    fn write_back_gives_the_rewritten_text_with_its_edits_in_utf_16_code_units() {
        let text = "// 🦵 é\n# Deload\n## Legs\nStep Up / 1x12 20kg / progress: lp(5kg, 1)\n# Peak\n## Legs 🏔\nStep Up / 1x10 7.5kg\n";
        let expected = concat!(
            r##"{"text":"// 🦵 é\n# Deload\n## Legs\nStep Up / 1x12 25kg / progress: lp(5kg, 1)\n# Peak\n## Legs 🏔\nStep Up / 1x10 12.5kg\n","##,
            r#""edits":[{"before":{"start":40,"end":44},"after":{"start":40,"end":44}},"#,
            r#"{"before":{"start":101,"end":106},"after":{"start":101,"end":107}}],"errors":[]}"#,
        );
        assert_eq!(written(text, "null"), expected);
    }

    #[test]
    fn write_back_without_the_settings_it_needs_gives_the_text_unchanged_and_an_error() {
        let text = "# Deload\n## Legs\nStep Up / 1x12 80% / progress: lp(5kg)\n";
        let skipped = r##"{"text":"# Deload\n## Legs\nStep Up / 1x12 80% / progress: lp(5kg)\n","edits":[],"errors":[{"path":"exercises[0]","expected":"a weight, not a percentage, on a set whose weight changes","code":"evaluate.weight-not-percentage"}]}"##;
        assert_eq!(written(text, "null"), skipped);
        let settings = r#"{"unit": "kg", "exercises": [{"name": "step up", "equipment": "dumbbell", "oneRepMax": {"amount": "50", "unit": "kg"}, "rounding": null}]}"#;
        let expected = "# Deload\n## Legs\nStep Up / 1x12 45kg / progress: lp(5kg)\n";
        assert_eq!(
            parts(&written(text, settings), "text"),
            (expected.into(), NO_ERRORS.to_owned())
        );
    }

    #[test]
    fn write_back_refuses_a_list_a_workout_or_settings_it_cannot_use() {
        for (exercises, workout, settings, message) in [
            ("{}", "{}", "{}", "missing key `exercises`"),
            (
                EXERCISES,
                "",
                "null",
                "line 1, column 1: expected a JSON value, found the end of the input",
            ),
            (
                EXERCISES,
                r#"{"week": 0, "day": 1, "exercises": []}"#,
                "null",
                "week: expected a number from 1, found 0",
            ),
            (
                EXERCISES,
                WORKOUT,
                "",
                "line 1, column 1: expected a JSON value, found the end of the input",
            ),
            (EXERCISES, WORKOUT, "{}", "missing key `unit`"),
        ] {
            let [exercises, workout, settings] = [exercises, workout, settings].map(str::to_owned);
            let refused = write_back(String::new(), exercises, workout, settings, false);
            assert_eq!(refused.expect_err(message).to_string(), message);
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
