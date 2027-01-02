//! The `workload` command-line tool.

mod args;

use std::fmt::Display;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

use args::Command;
use workload::model::Program;
use workload::{Diagnostic, ExerciseList, Expected, ParseMode, ResolveExpected, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Failure {
    InvalidOrUnformatted = 1,
    Unusable = 2,
}

fn main() -> ExitCode {
    let command = args::parse(env::args_os().skip(1)).map_err(|message| {
        report(&format!("workload: {message}"));
        let _ = io::stderr().write_all(args::USAGE.as_bytes());
        Failure::Unusable
    });
    match command.and_then(run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => ExitCode::from(failure as u8),
    }
}

fn run(command: Command) -> Result<(), Failure> {
    match command {
        Command::Help => print(args::help().as_bytes()),
        Command::Version => print(format!("workload {}\n", workload::VERSION).as_bytes()),
        Command::Validate {
            files,
            exercises,
            mode,
        } => {
            let exercises = exercises.map(|path| exercise_list(&path)).transpose()?;
            for_each(&files, |file| validate(file, exercises.as_ref(), mode))
        }
        Command::Format { files, check, mode } => {
            for_each(&files, |file| format_file(file, check, mode))
        }
        Command::ToJson { file, mode } => {
            let program = read_valid_program(&file, mode)?;
            print(format!("{}\n", program.to_json()).as_bytes())
        }
    }
}

fn for_each(
    files: &[PathBuf],
    command: impl Fn(&Path) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let failures = files.iter().filter_map(|file| command(file).err());
    failures.max().map_or(Ok(()), Err)
}

fn validate(file: &Path, exercises: Option<&ExerciseList>, mode: ParseMode) -> Result<(), Failure> {
    let program = read_valid_program(file, mode)?;
    let errors = match exercises {
        Some(exercises) => workload::resolve(&program, exercises).errors,
        None => {
            let mut errors = workload::resolve(&program, &ExerciseList::default()).errors;
            errors.retain(|error| !is_unknown_name(error));
            errors
        }
    };
    if errors.is_empty() {
        Ok(())
    } else {
        Err(report_errors(file, &errors))
    }
}

fn format_file(file: &Path, check: bool, mode: ParseMode) -> Result<(), Failure> {
    let source = read(file)?;
    let tree = workload::parse_with_mode(&source, mode).tree;
    let formatted = workload::format(&tree).map_err(|errors| report_errors(file, &errors))?;
    if formatted == source {
        Ok(())
    } else if check {
        print(&[file.as_os_str().as_encoded_bytes(), b"\n"].concat())?;
        Err(Failure::InvalidOrUnformatted)
    } else {
        fs::write(file, formatted).map_err(|error| report_unusable(file.display(), error))
    }
}

fn read_valid_program(file: &Path, mode: ParseMode) -> Result<Program, Failure> {
    let (program, errors) = Program::parse(&read(file)?, mode);
    if errors.is_empty() {
        Ok(program)
    } else {
        Err(report_errors(file, &errors))
    }
}

fn exercise_list(file: &Path) -> Result<ExerciseList, Failure> {
    let list = json::parse(&read(file)?).map_err(|error| report_unusable(file.display(), error))?;
    ExerciseList::from_json(&list).map_err(|error| report_unusable(file.display(), error))
}

fn read(file: &Path) -> Result<String, Failure> {
    fs::read_to_string(file).map_err(|error| report_unusable(file.display(), error))
}

fn print(output: &[u8]) -> Result<(), Failure> {
    let mut stdout = io::stdout();
    let written = stdout.write_all(output).and_then(|()| stdout.flush());
    written.map_err(|error| report_unusable("standard output", error))
}

fn report_unusable(what: impl Display, reason: impl Display) -> Failure {
    report(&format!("workload: {what}: {reason}"));
    Failure::Unusable
}

fn report_errors(file: &Path, errors: &[Diagnostic]) -> Failure {
    for error in errors {
        let found = if error.found.is_empty() && is_unknown_name(error) {
            "an empty name".to_owned()
        } else if error.found.is_empty() {
            "the end of the line".to_owned()
        } else {
            format!("`{}`", error.found)
        };
        let week = error.week.map(|week| format!(", in week {week}"));
        report(&format!(
            "{}:{}:{}: error: expected {}, found {found}{}",
            file.display(),
            error.line,
            error.column + 1,
            error.expected,
            week.unwrap_or_default(),
        ));
    }
    Failure::InvalidOrUnformatted
}

fn is_unknown_name(error: &Diagnostic) -> bool {
    matches!(
        error.expected,
        Expected::Resolve(ResolveExpected::KnownExercise | ResolveExpected::KnownEquipment)
    )
}

fn report(message: &str) {
    let line = escape_controls(message) + "\n";
    let _ = io::stderr().write_all(line.as_bytes());
}

fn escape_controls(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            escaped.extend(c.escape_default());
        } else {
            escaped.push(c);
        }
    }
    escaped
}
