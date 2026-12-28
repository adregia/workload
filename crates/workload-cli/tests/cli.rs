//! End-to-end integration tests exercising the compiled `workload` binary.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use proptest::collection::vec;
use proptest::prelude::*;
use workload::json::{self, Value};
use workload::model::Program;
use workload::{Diagnostic, Exercise, ExerciseList, ExerciseOrigin, ParseMode};

const TIDY: &str = "# Base\n\n## Push\nRing Dip / 3x8\n";

const UNTIDY: &str = "#Base\n\n\n## Push\n  Ring Dip/3x8";

const BROKEN: &str = "# Base\n##   Push\nRing Dip / 3x\n";

const BROKEN_ERROR: &str = "3:14: error: expected a whole number, found the end of the line\n";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("cli")
            .join(name);
        if path.exists() {
            fs::remove_dir_all(&path).expect("the folder of an earlier run can be removed");
        }
        fs::create_dir_all(&path).expect("the folder can be created");
        Self(path)
    }

    fn write(&self, name: impl AsRef<Path>, contents: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), contents).expect("the file can be written");
    }

    fn read(&self, name: impl AsRef<Path>) -> String {
        fs::read_to_string(self.0.join(name)).expect("the file can be read")
    }

    fn command(&self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_workload"));
        command.args(args).current_dir(&self.0);
        command
    }

    fn run(&self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Output {
        let mut command = self.command(args);
        command.output().expect("the workload binary should start")
    }
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_workload"))
        .args(args)
        .output()
        .expect("the workload binary should start")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("output should be UTF-8")
}

fn result(out: &Output) -> (Option<i32>, String, String) {
    (out.status.code(), text(&out.stdout), text(&out.stderr))
}

fn silent(code: i32) -> (Option<i32>, String, String) {
    (Some(code), String::new(), String::new())
}

fn errors(code: i32, stderr: &str) -> (Option<i32>, String, String) {
    (Some(code), String::new(), stderr.to_owned())
}

#[test]
fn version_flags_print_the_crate_version() {
    for flag in ["--version", "-V"] {
        let out = run(&[flag]);
        assert!(out.status.success(), "{flag} should succeed");
        assert_eq!(
            text(&out.stdout),
            format!("workload {}\n", workload::VERSION)
        );
        assert!(out.stderr.is_empty());
    }
}

#[test]
fn help_flags_print_the_help() {
    let out = run(&["--help"]);
    assert_eq!(
        (out.status.code(), text(&out.stderr)),
        (Some(0), String::new())
    );
    insta::assert_snapshot!("help", text(&out.stdout));
    for args in [
        &["-h"][..],
        &["validate", "--help"],
        &["to-json", "a", "b", "-h"],
    ] {
        assert_eq!(result(&run(args)), result(&out), "{args:?}");
    }
}

#[test]
fn no_arguments_prints_usage() {
    let out = run(&[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    insta::assert_snapshot!("usage", text(&out.stderr));
}

fn usage() -> String {
    let stderr = text(&run(&[]).stderr);
    let (_, usage) = stderr.split_once('\n').expect("a message comes first");
    usage.to_owned()
}

#[test]
fn arguments_that_do_not_fit_a_command_are_explained_above_the_usage() {
    let usage = usage();
    for (args, message) in [
        (&["check"][..], "unknown command `check`"),
        (&["--extended", "format"], "unknown command `--extended`"),
        (&["validate"], "`validate` needs a file"),
        (&["format", "--check"], "`format` needs a file"),
        (&["to-json", "--"], "`to-json` needs a file"),
        (
            &["to-json", "a.wkl", "b.wkl"],
            "`to-json` takes only one file",
        ),
        (
            &["validate", "a.wkl", "--exercises"],
            "`--exercises` needs a file",
        ),
        (
            &["validate", "--exercises", "a", "--exercises", "b", "c"],
            "`--exercises` may be given only once",
        ),
        (
            &["validate", "--check", "a.wkl"],
            "`validate` has no option `--check`",
        ),
        (
            &["format", "--exercises", "a"],
            "`format` has no option `--exercises`",
        ),
        (&["to-json", "a.wkl", "-x"], "`to-json` has no option `-x`"),
        (&["format", "-"], "`format` has no option `-`"),
        (&["a\nb"], "unknown command `a\\nb`"),
    ] {
        let expected = errors(2, &format!("workload: {message}\n{usage}"));
        assert_eq!(result(&run(args)), expected, "{args:?}");
    }
}

#[test]
fn options_may_come_before_or_after_files_and_end_at_two_dashes() {
    let folder = Folder::new("option-order");
    folder.write("a.wkl", UNTIDY);
    folder.write("--check", UNTIDY);
    let one = (Some(1), "a.wkl\n".to_owned(), String::new());
    assert_eq!(result(&folder.run(["format", "--check", "a.wkl"])), one);
    assert_eq!(result(&folder.run(["format", "a.wkl", "--check"])), one);
    let both = (Some(1), "a.wkl\n--check\n".to_owned(), String::new());
    let args = ["format", "--check", "a.wkl", "--", "--check"];
    assert_eq!(result(&folder.run(args)), both);
}

#[test]
fn a_file_that_cannot_be_used_is_reported_with_its_path() {
    let folder = Folder::new("unusable-files");
    folder.write("latin-1.wkl", b"# Entra\xEEnement\n");
    folder.write("broken\nname.txt", b"\xFF");
    fs::create_dir(folder.0.join("folder.wkl")).expect("the folder can be created");
    for command in ["validate", "format", "to-json"] {
        for (file, shown) in [
            ("missing.wkl", "missing.wkl"),
            ("latin-1.wkl", "latin-1.wkl"),
            ("folder.wkl", "folder.wkl"),
            ("broken\nname.txt", "broken\\nname.txt"),
        ] {
            let (code, stdout, stderr) = result(&folder.run([command, file]));
            assert_eq!((code, stdout.as_str()), (Some(2), ""), "{command} {file}");
            let reason = stderr.strip_prefix(&format!("workload: {shown}: "));
            let reason = reason.and_then(|reason| reason.strip_suffix('\n'));
            let is_one_line = |message: &str| !message.is_empty() && !message.contains('\n');
            assert!(reason.is_some_and(is_one_line), "{command}: {stderr:?}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_path_that_is_not_utf_8_works() {
    use std::os::unix::ffi::OsStrExt;
    let folder = Folder::new("path-not-utf-8");
    let file = OsStr::from_bytes(b"\xFF.wkl");
    folder.write(file, UNTIDY);
    let checked = folder.run([OsStr::new("format"), OsStr::new("--check"), file]);
    assert_eq!(checked.status.code(), Some(1));
    assert_eq!(checked.stdout, b"\xFF.wkl\n");
    let out = folder.run([OsStr::new("format"), file]);
    assert_eq!(result(&out), silent(0));
    assert_eq!(folder.read(file), TIDY);
}

#[test]
fn every_file_is_processed_and_the_highest_exit_code_is_returned() {
    let folder = Folder::new("several-files");
    folder.write("broken.wkl", BROKEN);
    folder.write("untidy.wkl", UNTIDY);
    let broken = format!("broken.wkl:{BROKEN_ERROR}");
    let args = ["format", "broken.wkl", "untidy.wkl"];
    assert_eq!(result(&folder.run(args)), errors(1, &broken));
    assert_eq!(folder.read("untidy.wkl"), TIDY);

    folder.write("untidy.wkl", UNTIDY);
    let with_missing = ["format", "missing.wkl", "broken.wkl", "untidy.wkl"];
    let (code, stdout, stderr) = result(&folder.run(with_missing));
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    assert!(stderr.starts_with("workload: missing.wkl: "), "{stderr:?}");
    assert!(stderr.ends_with(&broken), "{stderr:?}");
    assert_eq!(folder.read("untidy.wkl"), TIDY);
}

#[test]
fn every_command_refuses_a_program_with_syntax_or_structure_errors() {
    let folder = Folder::new("refused");
    let no_day = "Ring Dip/3x8\n";
    let no_day_error = "1:1: error: expected a day line above the exercise line, in the same week, found `Ring Dip/3x8`\n";
    for (program, error) in [(BROKEN, BROKEN_ERROR), (no_day, no_day_error)] {
        folder.write("a.wkl", program);
        let expected = errors(1, &format!("a.wkl:{error}"));
        for args in [
            &["validate", "a.wkl"][..],
            &["format", "a.wkl"],
            &["format", "--check", "a.wkl"],
            &["to-json", "a.wkl"],
        ] {
            assert_eq!(result(&folder.run(args)), expected, "{args:?}");
            assert_eq!(folder.read("a.wkl"), program, "{args:?}");
        }
    }
}

#[test]
fn errors_come_in_source_order_with_1_based_utf_16_columns_one_on_each_line() {
    let folder = Folder::new("diagnostics");
    folder.write(
        "a.wkl",
        "\t🏋 Row / 3x\n# Base\nDip\n## Push\nLunge / 3x8 \\\n\r x\nPlank / (🏋) 3y\n",
    );
    let expected = "\
a.wkl:1:2: error: expected a day line above the exercise line, in the same week, found `🏋 Row / 3x`
a.wkl:1:13: error: expected a whole number, found the end of the line
a.wkl:3:1: error: expected a day line above the exercise line, in the same week, found `Dip`
a.wkl:6:1: error: expected `/` at the start of the continued line, found `\\r`
a.wkl:7:15: error: expected `lb`, `kg`, `%`, or `s` after the number, found `y`
";
    assert_eq!(
        result(&folder.run(["validate", "a.wkl"])),
        errors(1, expected)
    );
}

#[test]
fn front_matter_needs_the_extended_option() {
    let folder = Folder::new("extended");
    let program = format!("---\n  sport :  rowing \n--- \n{TIDY}");
    folder.write("a.wkl", &program);
    let rejected = "a.wkl:1:1: error: expected a program without front matter (front matter requires extended mode), found `---`\n";
    for command in ["validate", "format", "to-json"] {
        let strict = folder.run([command, "a.wkl"]);
        assert_eq!(result(&strict), errors(1, rejected), "{command}");
        let extended = folder.run([command, "--extended", "a.wkl"]);
        assert_eq!(extended.status.code(), Some(0), "{command}");
        assert!(extended.stderr.is_empty(), "{command}");
    }
    assert_eq!(folder.read("a.wkl"), program);
}

#[test]
fn validate_reports_what_the_resolver_finds_and_the_week_it_is_in() {
    let folder = Folder::new("validate");
    folder.write("good.wkl", TIDY);
    folder.write(
        "bad.wkl",
        "# Base\n## Push\nRing Dip / 3x8\n# Peak\n## Push\nRow / ...Lunge\nRow / 2x5\n",
    );
    let expected = "\
bad.wkl:6:7: error: expected an exercise line that the reuse names, found `...Lunge`, in week 2
bad.wkl:7:1: error: expected an exercise that is not already on this day, found `Row`, in week 2
";
    let args = ["validate", "good.wkl", "bad.wkl"];
    assert_eq!(result(&folder.run(args)), errors(1, expected));
    assert_eq!(result(&folder.run(["validate", "good.wkl"])), silent(0));
}

#[test]
fn validate_does_not_resolve_a_program_with_syntax_errors() {
    let folder = Folder::new("no-cascade");
    let program = "# Base\n## Push\nDip / 3x8 / progress: custom() {~ x ~} y\nRow / 3x8 / progress: custom() { ...Dip }\n";
    folder.write("a.wkl", program);
    let expected =
        "a.wkl:3:40: error: expected `none`, `lp`, `dp`, `sum`, or `custom`, found `y`\n";
    assert_eq!(
        result(&folder.run(["validate", "a.wkl"])),
        errors(1, expected)
    );

    let exercises = ["Dip", "Row"].map(|name| Exercise::new(name, ExerciseOrigin::BuiltIn));
    let program = Program::from_tree(&workload::parse(program).tree);
    let resolved = workload::resolve(&program, &ExerciseList::new(exercises));
    let misleading: Vec<_> = resolved.errors.iter().map(|error| error.line).collect();
    assert_eq!(misleading, [4]);
}

#[test]
fn validate_checks_names_only_against_a_given_exercise_list() {
    let folder = Folder::new("exercise-list");
    folder.write(
        "a.wkl",
        "# Base\n## Pull\nRow / 3x8\nLunge, sandbag / ...Row, barbell\nRing Dip / 2x5\n",
    );
    folder.write(
        "all.json",
        r#"{"exercises": [{"name": "Row", "equipment": "barbell"}, {"equipment": null, "name": "Lunge"}, "Ring Dip"], "equipment": ["sandbag"]}"#,
    );
    folder.write(
        "some.json",
        r#"{"exercises": [{"name": "row", "equipment": "barbell"}, "Lunge"]}"#,
    );
    let with = |list: &str| result(&folder.run(["validate", "a.wkl", "--exercises", list]));
    assert_eq!(with("all.json"), silent(0));
    let unknown = "\
a.wkl:4:1: error: expected an exercise and equipment from the exercise list, found `Lunge, sandbag`
a.wkl:5:1: error: expected an exercise and equipment from the exercise list, found `Ring Dip`
";
    assert_eq!(with("some.json"), errors(1, unknown));
}

#[test]
fn validate_does_not_know_default_equipment_without_an_exercise_list() {
    let folder = Folder::new("default-equipment");
    folder.write(
        "a.wkl",
        "# Base\n## Pull\nRow / 3x8\nLunge / ...Row, barbell\n",
    );
    folder.write(
        "list.json",
        r#"{"exercises": [{"name": "Row", "equipment": "barbell"}, "Lunge"]}"#,
    );
    let with_list = folder.run(["validate", "a.wkl", "--exercises", "list.json"]);
    assert_eq!(result(&with_list), silent(0));

    let missing = "a.wkl:4:9: error: expected an exercise line that the reuse names, found `...Row, barbell`, in week 1\n";
    assert_eq!(
        result(&folder.run(["validate", "a.wkl"])),
        errors(1, missing)
    );
}

#[test]
fn a_bad_exercise_list_is_reported_with_the_place_of_the_problem() {
    let folder = Folder::new("bad-exercise-list");
    folder.write("a.wkl", TIDY);
    for (list, message) in [
        (
            "{\n  \"exercises\": [}",
            "line 2, column 17: expected a JSON value, found `}`",
        ),
        ("[]", "expected an object, found an array"),
        ("{}", "missing key `exercises`"),
        (
            r#"{"exercises": [], "tools": []}"#,
            "tools: unknown key; expected only `exercises`, `equipment`",
        ),
        (
            r#"{"exercises": "Row"}"#,
            "exercises: expected an array, found a string",
        ),
        (
            r#"{"exercises": ["Row", 5]}"#,
            "exercises[1]: expected an exercise name or an object, found a number",
        ),
        (
            r#"{"exercises": [{"name": "Row", "equipment": null, "kind": 1}]}"#,
            "exercises[0].kind: unknown key; expected only `name`, `equipment`",
        ),
        (
            r#"{"exercises": [{"equipment": null}]}"#,
            "exercises[0]: missing key `name`",
        ),
        (
            r#"{"exercises": [{"name": "Row"}]}"#,
            "exercises[0]: missing key `equipment`",
        ),
        (
            r#"{"exercises": [{"name": 5, "equipment": null}]}"#,
            "exercises[0].name: expected a string, found a number",
        ),
        (
            r#"{"exercises": [{"name": "Row", "equipment": 5}]}"#,
            "exercises[0].equipment: expected a string, found a number",
        ),
        (
            r#"{"exercises": [], "equipment": {}}"#,
            "equipment: expected an array, found an object",
        ),
        (
            r#"{"exercises": [], "equipment": ["sled", null]}"#,
            "equipment[1]: expected a string, found null",
        ),
    ] {
        folder.write("list.json", list);
        let out = folder.run(["validate", "--exercises", "list.json", "a.wkl"]);
        let expected = errors(2, &format!("workload: list.json: {message}\n"));
        assert_eq!(result(&out), expected, "{list}");
    }
    let out = folder.run(["validate", "--exercises", "none.json", "a.wkl"]);
    let (code, stdout, stderr) = result(&out);
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    assert!(stderr.starts_with("workload: none.json: "), "{stderr:?}");
}

#[test]
fn to_json_prints_the_model_as_written_on_one_line() {
    let folder = Folder::new("to-json");
    let program = "---\nsport: rowing\n---\n# Base\n## Push\n// Slow.\n  Ring Dip/3x8\n";
    folder.write("a.wkl", program);
    let out = folder.run(["to-json", "a.wkl", "--extended"]);
    assert_eq!(
        (out.status.code(), text(&out.stderr)),
        (Some(0), String::new())
    );
    let stdout = text(&out.stdout);
    assert_eq!(stdout.find('\n'), Some(stdout.len() - 1));
    let printed = json::parse(&stdout).expect("the output is JSON");
    let printed = Program::from_json(&printed).expect("the output is a program");
    let tree = workload::parse_with_mode(program, ParseMode::Extended).tree;
    assert_eq!(printed, Program::from_tree(&tree));
}

#[test]
fn format_changes_only_the_layout() {
    let folder = Folder::new("format");
    let days = |lines: &str| format!("# Base\n## Push\n{lines}");
    for (rule, program, expected) in [
        ("an empty program stays empty", String::new(), String::new()),
        (
            "an all-blank program becomes empty",
            " \n\r\n\t".to_owned(),
            String::new(),
        ),
        (
            "a heading is its marker, a space, and its name",
            " #Base  \n##\tPush \n###Pull\n## #Legs\n####  Core / Hips\n".to_owned(),
            "# Base\n## Push\n## Pull\n## #Legs\n## Core / Hips\n".to_owned(),
        ),
        (
            "a heading without a name is only its marker",
            "# \n##  \n###\n".to_owned(),
            "#\n##\n##\n".to_owned(),
        ),
        (
            "descriptions and notes lose only what surrounds them",
            days("  //Slow  down. \t\n//\n\t///  Ask,  then / go. \nDip / 3x8\n"),
            days("//Slow  down.\n//\n///  Ask,  then / go.\nDip / 3x8\n"),
        ),
        (
            "sections are separated by a slash between spaces",
            days("Dip/3x8/60s\n\tRow  ,  cable [ 1 ]\t/  2x5 ,1x5+ //  / @8 \nPlank/\n"),
            days("Dip / 3x8 / 60s\nRow  ,  cable [ 1 ] / 2x5 ,1x5+ / / / @8\nPlank /\n"),
        ),
        (
            "a slash inside a script is left alone",
            days("Dip/3x8/update: custom() {~ x = 1/2 ~}/ 60s\n"),
            days("Dip / 3x8 / update: custom() {~ x = 1/2 ~} / 60s\n"),
        ),
        (
            "a script block is verbatim",
            days("  Dip/3x8/update: custom() {~  \n\n\n   x = 1/2  \r\n\t~}  \n"),
            days("Dip / 3x8 / update: custom() {~  \n\n\n   x = 1/2  \r\n\t~}\n"),
        ),
        (
            "a continuation and the separator next to it are verbatim",
            days("  Dip/3x8  \\ \n\t /60s/@8 \\\r\n/  auto \n"),
            days("Dip / 3x8  \\ \n\t /60s / @8 \\\r\n/  auto\n"),
        ),
        (
            "a carriage return next to a continuation is verbatim",
            days("Dip / 3x8 \\\n\r/60s\nRow / 3x8 \\\n \r /60s\n"),
            days("Dip / 3x8 \\\n\r/60s\nRow / 3x8 \\\n \r /60s\n"),
        ),
        (
            "an empty line that a continuation joins isn't a blank line",
            days("Dip / 3x8 \\\n  \n\n\nRow / 3x8 \\\n\n\n"),
            days("Dip / 3x8 \\\n\n\nRow / 3x8 \\\n\n"),
        ),
        (
            "a backslash at the end of a name is part of it",
            days("Dip\\/3x8\nRow\\ \n"),
            days("Dip\\ / 3x8\nRow\\\n"),
        ),
        (
            "blank lines collapse, and none start or end a program",
            "\n \n# Base\n\n\t\n\n## Push\n\nDip\n\n\n".to_owned(),
            "# Base\n\n## Push\n\nDip\n".to_owned(),
        ),
        (
            "every line keeps its ending",
            "# Base \r\n\r\n\n## Push\n\n\r\nDip\r \nRow".to_owned(),
            "# Base\r\n\r\n## Push\n\nDip\nRow\n".to_owned(),
        ),
        (
            "a last line without an ending gets the one above it",
            "# Base\n## Push\r\n Dip / 3x8".to_owned(),
            "# Base\n## Push\r\nDip / 3x8\r\n".to_owned(),
        ),
        (
            "a last line with none above it ends with a line feed",
            "#Base".to_owned(),
            "# Base\n".to_owned(),
        ),
    ] {
        folder.write("a.wkl", &program);
        assert_eq!(
            result(&folder.run(["format", "a.wkl"])),
            silent(0),
            "{rule}"
        );
        assert_eq!(folder.read("a.wkl"), expected, "{rule}");
        assert_eq!(
            result(&folder.run(["format", "--check", "a.wkl"])),
            silent(0),
            "{rule}"
        );
    }
}

#[test]
fn format_keeps_front_matter_as_written() {
    let folder = Folder::new("format-front-matter");
    for (program, expected) in [
        (
            "--- \n\n\n  a:  1 \n---\t\n\n\n #Base\n\n",
            "--- \n\n\n  a:  1 \n---\t\n\n# Base\n",
        ),
        ("---\r\n a \r\n---", "---\r\n a \r\n---\r\n"),
    ] {
        folder.write("a.wkl", program);
        assert_eq!(
            result(&folder.run(["format", "--extended", "a.wkl"])),
            silent(0)
        );
        assert_eq!(folder.read("a.wkl"), expected);
    }
}

#[test]
fn format_check_prints_the_files_to_format_and_writes_nothing() {
    let folder = Folder::new("format-check");
    folder.write("one.wkl", UNTIDY);
    folder.write("two.wkl", TIDY);
    folder.write("three.wkl", UNTIDY);
    let args = ["format", "--check", "one.wkl", "two.wkl", "three.wkl"];
    let expected = (Some(1), "one.wkl\nthree.wkl\n".to_owned(), String::new());
    assert_eq!(result(&folder.run(args)), expected);
    assert_eq!(folder.read("one.wkl"), UNTIDY);
    assert_eq!(folder.read("three.wkl"), UNTIDY);
}

#[test]
fn format_writes_a_file_only_when_its_text_changes() {
    let folder = Folder::new("read-only");
    for (name, program) in [("tidy.wkl", TIDY), ("untidy.wkl", UNTIDY)] {
        folder.write(name, program);
        let path = folder.0.join(name);
        let mut permissions = fs::metadata(&path).expect("the file exists").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).expect("the file can be made read-only");
    }
    assert_eq!(result(&folder.run(["format", "tidy.wkl"])), silent(0));
    let (code, stdout, stderr) = result(&folder.run(["format", "untidy.wkl"]));
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    assert!(stderr.starts_with("workload: untidy.wkl: "), "{stderr:?}");
    assert_eq!(folder.read("untidy.wkl"), UNTIDY);
}

#[test]
fn output_that_nothing_reads_is_reported() {
    let folder = Folder::new("closed-output");
    // More than a pipe holds, so writing can't finish before the pipe closes.
    let lines = "Ring Dip / 3x8\n".repeat(10_000);
    folder.write("a.wkl", format!("# Base\n## Push\n{lines}"));
    let mut command = folder.command(["to-json", "a.wkl"]);
    let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().expect("the workload binary should start");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("the binary should finish");
    let (code, _, stderr) = result(&out);
    assert_eq!(code, Some(2));
    assert!(
        stderr.starts_with("workload: standard output: "),
        "{stderr:?}"
    );
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn output_to_a_full_disk_is_reported() {
    let folder = Folder::new("full-disk");
    folder.write("a.wkl", UNTIDY);
    for args in [
        &["--help"][..],
        &["--version"],
        &["format", "--check", "a.wkl"],
        &["to-json", "a.wkl"],
    ] {
        let full = fs::File::options().write(true).open("/dev/full");
        let mut command = folder.command(args);
        command.stdout(full.expect("Linux has /dev/full"));
        let out = command.output().expect("the workload binary should start");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let stderr = text(&out.stderr);
        assert!(
            stderr.starts_with("workload: standard output: "),
            "{stderr:?}"
        );
    }
}

struct Case {
    name: String,
    input: String,
    mode: ParseMode,
    exercises: ExerciseList,
}

fn conformance_cases_and_untidied_copies() -> Vec<Case> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let entries = |folder: &Path| {
        let entries = fs::read_dir(folder).expect("the conformance folder can be read");
        let paths = entries.map(|entry| entry.expect("the entry can be read").path());
        paths.collect::<Vec<_>>()
    };
    let areas = entries(&root).into_iter().filter(|path| path.is_dir());
    let files = areas.flat_map(|area| entries(&area));
    let programs = files.filter(|path| path.extension().is_some_and(|kind| kind == "wkl"));
    let read = |path: &Path| fs::read_to_string(path).expect("the file can be read");
    let case = |path: PathBuf| {
        let name = path.strip_prefix(&root).expect("the file is in the folder");
        let name = name.to_string_lossy().replace(['/', '\\'], "-");
        let expectation = json::parse(&read(&path.with_extension("json"))).expect("a case is JSON");
        let mode = match expectation.get("mode") {
            Some(mode) if *mode == Value::from("extended") => ParseMode::Extended,
            _ => ParseMode::Strict,
        };
        let items = |key: &str| match expectation.get(key) {
            Some(Value::Array(items)) => items.clone(),
            _ => Vec::new(),
        };
        let exercises = ExerciseList::new(items("exercises").into_iter().map(exercise))
            .with_equipment(items("equipment").into_iter().map(string));
        let input = read(&path);
        let untidy = untidied(&input);
        [(name.clone(), input), (format!("untidy-{name}"), untidy)].map(|(name, input)| Case {
            name,
            input,
            mode,
            exercises: exercises.clone(),
        })
    };
    programs.flat_map(case).collect()
}

fn untidied(input: &str) -> String {
    let separators = input.replace(" / ", "/  ");
    separators.replace('\n', " \n\t\n\n  ")
}

fn exercise(item: Value) -> Exercise {
    let new = |name| Exercise::new(name, ExerciseOrigin::BuiltIn);
    match (item.get("name"), item.get("equipment")) {
        (Some(name), Some(Value::Null)) => new(string(name.clone())),
        (Some(name), Some(equipment)) => {
            new(string(name.clone())).with_default_equipment(string(equipment.clone()))
        }
        _ => new(string(item)),
    }
}

fn string(value: Value) -> String {
    match value {
        Value::String(text) => text,
        _ => panic!("expected a string, found {value}"),
    }
}

#[derive(Debug, PartialEq)]
struct Meaning {
    model: Value,
    resolved: Value,
    errors: Vec<Diagnostic>,
}

fn meaning(text: &str, case: &Case) -> Option<Meaning> {
    let parse = workload::parse_with_mode(text, case.mode);
    let program = Program::from_tree(&parse.tree);
    if !parse.errors.is_empty() || !program.structure_errors().is_empty() {
        return None;
    }
    let resolved = workload::resolve(&program, &case.exercises);
    let mut meaning = Meaning {
        model: program.to_json(),
        resolved: resolved.to_json(),
        errors: resolved.errors,
    };
    forget_layout(&mut meaning.model);
    forget_layout(&mut meaning.resolved);
    for error in &mut meaning.errors {
        (error.line, error.column) = (0, 0);
    }
    Some(meaning)
}

fn forget_layout(value: &mut Value) {
    fn trim(value: &mut Value) {
        *value = Value::from(string(value.clone()).trim_matches([' ', '\t', '\r']));
    }
    match value {
        Value::Array(items) => items.iter_mut().for_each(forget_layout),
        Value::Object(object) => {
            for (key, field) in object.iter_mut() {
                match (key, &mut *field) {
                    ("span" | "headerSpan" | "column", _) => *field = Value::Null,
                    ("headerText", _) => trim(field),
                    ("sections" | "notes", Value::Array(items)) => {
                        for item in items {
                            forget_layout(item);
                            let Value::Object(item) = item else {
                                panic!("expected an object, found {item}");
                            };
                            let mut fields = item.iter_mut();
                            let text = fields.find(|(name, _)| *name == "text");
                            trim(text.expect("a section and a note have a text").1);
                        }
                    }
                    _ => forget_layout(field),
                }
            }
        }
        _ => {}
    }
}

const ENOUGH_CASES: usize = 500;

#[test]
fn formatting_a_conformance_case_never_changes_its_meaning() {
    let folder = Folder::new("format-conformance");
    let cases = conformance_cases_and_untidied_copies();
    for case in &cases {
        folder.write(&case.name, &case.input);
    }
    let format = |mode: ParseMode, options: &[&'static str]| {
        let cases = cases.iter().filter(|case| case.mode == mode);
        let extended = (mode == ParseMode::Extended).then_some("--extended");
        let args = ["format"].into_iter().chain(extended);
        let args = args.chain(options.iter().copied());
        folder.run(args.chain(cases.map(|case| case.name.as_str())))
    };
    let modes = [ParseMode::Strict, ParseMode::Extended];
    let listed = modes
        .map(|mode| text(&format(mode, &["--check"]).stdout))
        .concat();
    let mut listed: Vec<_> = listed.lines().collect();
    for mode in modes {
        let code = format(mode, &[]).status.code();
        assert_eq!(code, Some(1), "each mode has invalid cases");
    }
    let formatted_cases: Vec<_> = cases.iter().map(|case| folder.read(&case.name)).collect();
    let (mut changed, mut refused) = (Vec::new(), 0);
    for (case, formatted) in cases.iter().zip(&formatted_cases) {
        let before = meaning(&case.input, case);
        if before.is_none() {
            assert_eq!(*formatted, case.input, "{}", case.name);
            refused += 1;
        }
        assert_eq!(meaning(formatted, case), before, "{}", case.name);
        if *formatted != case.input {
            changed.push(case.name.as_str());
        }
    }
    listed.sort_unstable();
    changed.sort_unstable();
    assert_eq!(listed, changed);
    let changed = changed.len();
    assert!(changed >= ENOUGH_CASES, "only {changed} cases changed");
    assert!(refused >= ENOUGH_CASES, "only {refused} cases were refused");

    for mode in modes {
        format(mode, &[]);
    }
    for (case, formatted) in cases.iter().zip(&formatted_cases) {
        assert_eq!(folder.read(&case.name), *formatted, "{}", case.name);
    }
}

proptest! {
    // Each case spawns a child process, so keep the case count modest.
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn unknown_first_argument_prints_usage(arg in "[ -~]{1,16}") {
        let known = ["--version", "-V", "--help", "-h", "validate", "format", "to-json"];
        prop_assume!(!known.contains(&arg.as_str()));
        let out = run(&[&arg]);
        prop_assert_eq!(out.status.code(), Some(2));
        prop_assert!(out.stdout.is_empty());
        let expected = format!("workload: unknown command `{arg}`\n{}", usage());
        prop_assert_eq!(text(&out.stderr), expected);
    }

    #[test]
    fn whitespace_between_the_parts_of_a_program_does_not_change_how_it_is_formatted(
        spaces in vec("[ \t]{0,3}", 41),
        blanks in vec(1..4_usize, 5),
        crlf: bool,
    ) {
        const PROGRAM: &str = "\
# Base

// Slow on the way down.
## Push

Ring Dip / 3x8 / 60s
/// Ask about straps.
Row, cable[1-2] / 2x5 40kg, 1x5+ / progress: lp(5lb)

# Peak
## Push
Sled Push / 2x9 / update: custom() {~  x = 1 / 2 ~} / @8
";
        let ending = if crlf { "\r\n" } else { "\n" };
        let mut spaces = spaces.iter().map(String::as_str).cycle();
        let mut blanks = blanks.iter().copied().cycle();
        let mut space = || spaces.next().expect("a cycle never ends");
        let mut written = String::new();
        for line in format!("\n{PROGRAM}\n").lines() {
            if line.is_empty() {
                for _ in 0..blanks.next().expect("a cycle never ends") {
                    written += &[space(), ending].concat();
                }
                continue;
            }
            let (line, script) = match line.split_once("{~") {
                Some((line, script)) => (line, script),
                None => (line, ""),
            };
            let line = match line.split_once("# ") {
                Some((marker, name)) => format!("{marker}#{}{name}", space()),
                None if line.starts_with("//") => line.to_owned(),
                None => line.split(" / ").fold(String::new(), |line, part| {
                    let slash = if line.is_empty() { "" } else { "/" };
                    [&line, space(), slash, space(), part].concat()
                }),
            };
            let block = if script.is_empty() { "" } else { "{~" };
            written += &[space(), &line, block, script, space(), ending].concat();
        }
        let folder = Folder::new("format-whitespace");
        folder.write("a.wkl", written);
        prop_assert_eq!(result(&folder.run(["format", "a.wkl"])), silent(0));
        prop_assert_eq!(folder.read("a.wkl"), PROGRAM.replace('\n', ending));
    }
}
