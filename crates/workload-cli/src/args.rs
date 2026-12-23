//! Parses the command line.

use std::ffi::OsString;
use std::path::PathBuf;

use workload::ParseMode;

pub(crate) const USAGE: &str = "\
usage: workload validate [--exercises LIST.json] [--extended] FILE...
       workload format [--check] [--extended] FILE...
       workload to-json [--extended] FILE
       workload --help | --version
";

const DETAILS: &str = "
Commands:
  validate  Report the errors in each program
  format    Rewrite each program in place with a consistent layout
  to-json   Print the program model as one line of JSON

Options:
  --exercises LIST.json  Report exercises and equipment that aren't in this list
  --check                Print the files that need formatting, and write nothing
  --extended             Accept front matter at the start of a program
  --                     Treat every later argument as a file
  -h, --help             Print this help
  -V, --version          Print the version

Exit codes:
  0  Success
  1  A program has errors, or `format --check` found a file to format
  2  The arguments, a file, the exercise list, or the output couldn't be used
";

pub(crate) fn help() -> String {
    format!("Check, format, and convert Workload programs.\n\n{USAGE}{DETAILS}")
}

pub(crate) enum Command {
    Help,
    Version,
    Validate {
        files: Vec<PathBuf>,
        exercises: Option<PathBuf>,
        mode: ParseMode,
    },
    Format {
        files: Vec<PathBuf>,
        check: bool,
        mode: ParseMode,
    },
    ToJson {
        file: PathBuf,
        mode: ParseMode,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Name {
    Validate,
    Format,
    ToJson,
}

pub(crate) fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let Some(first) = args.next() else {
        return Err("expected a command".to_owned());
    };
    let name = match first.to_str() {
        Some("--help" | "-h") => return Ok(Command::Help),
        Some("--version" | "-V") => return Ok(Command::Version),
        Some("validate") => Name::Validate,
        Some("format") => Name::Format,
        Some("to-json") => Name::ToJson,
        _ => return Err(format!("unknown command `{}`", first.to_string_lossy())),
    };
    let mut files = Vec::new();
    let mut exercises = None;
    let mut check = false;
    let mut mode = ParseMode::Strict;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => return Ok(Command::Help),
            Some("--extended") => mode = ParseMode::Extended,
            Some("--check") if name == Name::Format => check = true,
            Some("--exercises") if name == Name::Validate => {
                let list = args.next().ok_or("`--exercises` needs a file")?;
                if exercises.replace(PathBuf::from(list)).is_some() {
                    return Err("`--exercises` may be given only once".to_owned());
                }
            }
            Some("--") => files.extend(args.by_ref().map(PathBuf::from)),
            _ if arg.as_encoded_bytes().starts_with(b"-") => {
                let (command, option) = (first.to_string_lossy(), arg.to_string_lossy());
                return Err(format!("`{command}` has no option `{option}`"));
            }
            _ => files.push(PathBuf::from(arg)),
        }
    }
    if files.is_empty() {
        return Err(format!("`{}` needs a file", first.to_string_lossy()));
    }
    match name {
        Name::Validate => Ok(Command::Validate {
            files,
            exercises,
            mode,
        }),
        Name::Format => Ok(Command::Format { files, check, mode }),
        Name::ToJson => match <[PathBuf; 1]>::try_from(files) {
            Ok([file]) => Ok(Command::ToJson { file, mode }),
            Err(_) => Err("`to-json` takes only one file".to_owned()),
        },
    }
}
