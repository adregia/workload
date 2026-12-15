//! Checks the exercise names of a program against the exercises its caller
//! knows.
//!
//! # Rules
//!
//! - **(observed)** An exercise name that is not one of the user's
//!   exercises is an error. A user's exercises are the built-in ones and the
//!   custom ones they defined, so the caller supplies all of them. Workload
//!   ships no list.
//! - **(observed)** Exercise names match whatever their case. Both names are
//!   compared after Rust's Unicode lowercase mapping, [`str::to_lowercase`].
//!   (Our own choice for the mapping.)
//!   **(pending)** How upstream compares the case of letters outside ASCII.
//! - A name in the list is taken as given: whitespace in it is neither
//!   trimmed nor collapsed, so `Yoke  Walk`, with two spaces, does not match
//!   `Yoke Walk`. (Our own choice.)
//!   **(pending)** Whether upstream ignores whitespace differences inside a
//!   name.
//! - Of two exercises in the list whose names differ only in case, lookup
//!   finds the one given first. That holds for a built-in and a custom
//!   exercise of the same name too. (Our own choice.)
//!   **(pending)** Which one upstream uses.
//! - Every variant of a header is checked, current or not. The label and
//!   the equipment are not. (Our own choice.)
//!   **(pending)** Whether upstream checks every variant, and whether it
//!   checks equipment against the exercise.
//! - **(doc)** A line with `used: none` is a template and need not name a
//!   real exercise, so its names are not checked. Only that line is a
//!   template. (Our own choice.)
//!   **(pending)** Whether `used: none` carries over to the same exercise
//!   in later weeks.
//! - A line whose header has a syntax error is not checked, because the
//!   parser has reported that error. (Our own choice.)
//! - Each unknown name is an error at its first character, and the error
//!   holds the name as written. Errors come in source order, one for each
//!   name written. (Our own choice.)
//!   **(pending)** Where upstream reports an unknown name.

use std::collections::HashMap;
use std::fmt;

use crate::diagnostic::Diagnostic;
use crate::model::{Day, Entry, Program, Week};
use crate::{PropertyValue, SectionKind};

/// What the resolver expected where it found a problem.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveExpected {
    /// An exercise in the caller's exercise list.
    KnownExercise,
}

impl fmt::Display for ResolveExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::KnownExercise => "an exercise from the exercise list",
        })
    }
}

/// One exercise the caller knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exercise {
    name: String,
    origin: ExerciseOrigin,
}

impl Exercise {
    /// An exercise with this name and origin.
    pub fn new(name: impl Into<String>, origin: ExerciseOrigin) -> Self {
        Self {
            name: name.into(),
            origin,
        }
    }

    /// The name, as given.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the exercise is built in or custom.
    pub fn origin(&self) -> ExerciseOrigin {
        self.origin
    }
}

/// Where an exercise comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExerciseOrigin {
    /// One that every user has.
    BuiltIn,
    /// One that the user defined.
    Custom,
}

/// The exercises a program may name. The caller supplies all of them;
/// Workload ships no list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExerciseList {
    by_name: HashMap<String, Exercise>,
}

impl ExerciseList {
    /// Builds the list. Of two exercises whose names differ only in case,
    /// the first one given is kept.
    pub fn new(exercises: impl IntoIterator<Item = Exercise>) -> Self {
        let mut by_name = HashMap::new();
        for exercise in exercises {
            by_name.entry(fold(&exercise.name)).or_insert(exercise);
        }
        Self { by_name }
    }

    /// The exercise with this name, whatever its case.
    pub fn lookup(&self, name: &str) -> Option<&Exercise> {
        self.by_name.get(&fold(name))
    }
}

/// What resolving a program found.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// The problems found, in source order.
    pub errors: Vec<Diagnostic>,
}

/// Checks every exercise name of the program against the list, and
/// reports each name that the list does not hold.
pub fn resolve(program: &Program, exercises: &ExerciseList) -> Resolved {
    let mut errors = Vec::new();
    let entries = program.weeks().iter().flat_map(Week::days);
    for entry in entries.flat_map(Day::entries) {
        let Some(header) = entry.header() else {
            continue;
        };
        if is_template(entry) {
            continue;
        }
        for (variant, column) in header.variants().iter().zip(name_columns(entry)) {
            if exercises.lookup(variant.name()).is_none() {
                errors.push(unknown_exercise(entry, column, variant.name()));
            }
        }
    }
    Resolved { errors }
}

fn fold(name: &str) -> String {
    name.to_lowercase()
}

fn is_template(entry: &Entry) -> bool {
    entry.sections().iter().any(|section| {
        matches!(
            section.kind(),
            SectionKind::Property(property) if *property.value() == PropertyValue::Unused
        )
    })
}

fn name_columns(entry: &Entry) -> impl Iterator<Item = usize> + '_ {
    let text = entry.header_text();
    let names = text.find(':').map_or(0, |colon| colon + 1);
    let pieces = text[names..].split('|');
    pieces.scan(utf16_len(&text[..names]), |column, piece| {
        let name = piece.find(|c: char| !c.is_whitespace() && c != '!');
        let at = *column + utf16_len(&piece[..name.unwrap_or(0)]);
        *column += utf16_len(piece) + 1;
        Some(at)
    })
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

fn unknown_exercise(entry: &Entry, column: usize, name: &str) -> Diagnostic {
    let start = entry.header_span().start();
    Diagnostic {
        line: widen(start.line()),
        column: widen(start.column()).saturating_add(column),
        found: name.to_owned(),
        expected: ResolveExpected::KnownExercise.into(),
    }
}

fn widen(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Expected, parse};

    use ExerciseOrigin::{BuiltIn, Custom};

    const KNOWN: [&str; 4] = ["Yoke Walk", "Keg Load", "Sandbag Over Bar", "Épée Lunge"];

    fn known() -> ExerciseList {
        ExerciseList::new(KNOWN.map(|name| Exercise::new(name, BuiltIn)))
    }

    fn unknown_names(source: &str, exercises: &ExerciseList) -> Vec<(usize, usize, String)> {
        let program = Program::from_tree(&parse(source).tree);
        let errors = resolve(&program, exercises).errors;
        errors
            .into_iter()
            .map(|error| {
                let expected = Expected::Resolve(ResolveExpected::KnownExercise);
                assert_eq!(error.expected, expected, "{source:?}");
                (error.line, error.column, error.found)
            })
            .collect()
    }

    fn places(places: &[(usize, usize, &str)]) -> Vec<(usize, usize, String)> {
        let owned = places.iter().map(|&(l, c, found)| (l, c, found.to_owned()));
        owned.collect()
    }

    #[test]
    fn every_error_is_at_the_first_character_of_the_name_it_reports() {
        let source = concat!(
            "# Block\n## Day\n",
            "Tyre Flip / 2x3\n",
            "  pull: !Farmer Carry |\tPull 🛷 | Log Lift, bar [2, 1-3] / 1x4\r\n",
            "Keg Toss|!Stone Load, keg [1] / 2x2\n",
        );
        let found = unknown_names(source, &ExerciseList::new([]));
        let names: Vec<&str> = found.iter().map(|(_, _, name)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Tyre Flip",
                "Farmer Carry",
                "Pull 🛷",
                "Log Lift",
                "Keg Toss",
                "Stone Load"
            ]
        );
        let lines: Vec<&str> = source.lines().collect();
        for (line, column, name) in found {
            let units: Vec<u16> = lines[line - 1].encode_utf16().collect();
            let rest =
                String::from_utf16(&units[column..]).expect("the column is between characters");
            assert!(rest.starts_with(&name), "{name:?} at {line}:{column}");
        }
    }

    #[test]
    fn the_default_list_is_empty() {
        assert_eq!(ExerciseList::default(), ExerciseList::new([]));
        assert_ne!(ExerciseList::default(), known());
    }

    #[test]
    fn lookup_finds_a_name_whatever_its_case() {
        let exercises = ExerciseList::new([
            Exercise::new("Yoke Walk", BuiltIn),
            Exercise::new("Épée Lunge", Custom),
        ]);
        for name in ["Yoke Walk", "yoke walk", "YOKE WALK", "yOKE wALK"] {
            let found = exercises.lookup(name).map(Exercise::name);
            assert_eq!(found, Some("Yoke Walk"), "{name}");
        }
        let lunge = exercises.lookup("ÉPÉE LUNGE").unwrap();
        assert_eq!((lunge.name(), lunge.origin()), ("Épée Lunge", Custom));
        assert_eq!(exercises.lookup("Yoke Walks"), None);
        assert_eq!(ExerciseList::new([]).lookup("Yoke Walk"), None);
    }

    #[test]
    fn lookup_finds_the_first_of_two_names_that_differ_only_in_case() {
        let exercises = ExerciseList::new([
            Exercise::new("keg load", Custom),
            Exercise::new("Keg Load", BuiltIn),
            Exercise::new("Yoke Walk", BuiltIn),
            Exercise::new("Yoke Walk", Custom),
        ]);
        let found = |name| exercises.lookup(name).cloned();
        assert_eq!(found("Keg Load"), Some(Exercise::new("keg load", Custom)));
        assert_eq!(
            found("yoke walk"),
            Some(Exercise::new("Yoke Walk", BuiltIn))
        );
    }

    #[test]
    fn whitespace_in_a_name_must_match_exactly() {
        let exercises = ExerciseList::new([
            Exercise::new("Yoke Walk", BuiltIn),
            Exercise::new(" Keg Load", BuiltIn),
        ]);
        for name in ["Yoke  Walk", "Yoke\tWalk", "Keg Load"] {
            assert_eq!(exercises.lookup(name), None, "{name:?}");
        }
        let source = "Yoke  Walk / 3x8\n Keg Load / 2x9";
        assert_eq!(
            unknown_names(source, &exercises),
            places(&[(1, 0, "Yoke  Walk"), (2, 1, "Keg Load")])
        );
    }

    #[test]
    fn each_unknown_name_is_reported_in_source_order_where_it_starts() {
        let source = "Stone Lap / 1x5\n\
                      # Base\n\
                      ## Heavy\n\
                      Yoke Walk / 3x8\n\
                      Keg Lift / 2x9\n\
                      ## Light\n\
                      yoke walk | Sled Shove |  ! KEG LOAD / 3x8\n\
                      # Peak\n\
                      ## Heavy\n\
                      top: Sled Shove | Keg Load |  ! Stone Lap [1, 2-3] / 1x5\n";
        assert_eq!(
            unknown_names(source, &known()),
            places(&[
                (1, 0, "Stone Lap"),
                (5, 0, "Keg Lift"),
                (7, 12, "Sled Shove"),
                (10, 5, "Sled Shove"),
                (10, 32, "Stone Lap"),
            ])
        );
    }

    #[test]
    fn every_name_is_unknown_to_an_empty_list() {
        let empty = ExerciseList::new([]);
        assert_eq!(
            unknown_names("Yoke Walk | Keg Load", &empty),
            places(&[(1, 0, "Yoke Walk"), (1, 12, "Keg Load")])
        );
        assert_eq!(unknown_names("", &empty), []);
    }

    #[test]
    fn the_place_counts_utf16_code_units_after_continuations_and_script_blocks() {
        let source = "Yoke Walk / 3x8 \\\r\n  / 90s\r\n\
                      Keg Load / update: custom() {~\n  laps += 1\n~} / 2x9\r\n\
                      \u{20}\u{20}🛷 sled: Keg Load | 🛷 Shove / 1x5\n\
                      \t!Stone 🪨 Lap | Ghost Lift\n";
        assert_eq!(
            unknown_names(source, &known()),
            places(&[
                (6, 22, "🛷 Shove"),
                (7, 2, "Stone 🪨 Lap"),
                (7, 17, "Ghost Lift"),
            ])
        );
    }

    #[test]
    fn labels_and_equipment_are_not_checked() {
        let source = "Odd Label: Yoke Walk, unheard-of harness / 3x8\nKeg Load, band";
        assert_eq!(unknown_names(source, &known()), []);
    }

    #[test]
    fn a_template_line_is_not_checked_but_the_same_name_elsewhere_is() {
        let source = "# Base\n\
                      Template Row / 3x8 / used: none\n\
                      Placeholder | Stand-in / used: none / 1x5\n\
                      Ghost Lift / superset: a\n\
                      Yoke Walk / ...Template Row\n\
                      # Peak\n\
                      Template Row / 3x8\n";
        assert_eq!(
            unknown_names(source, &known()),
            places(&[(4, 0, "Ghost Lift"), (7, 0, "Template Row")])
        );
    }

    #[test]
    fn a_line_whose_header_did_not_parse_is_not_checked() {
        let source = "Sled Shove | / 3x8\n\
                      Keg Lift [2-] / 3x8\n\
                      Stone Lap \\\n/ 3x8\n\
                      Rogue Lift {~ x ~}\n\
                      Odd Lift / 3X8\n";
        let parse = parse(source);
        let syntax: Vec<_> = parse.errors.iter().map(|error| error.line).collect();
        assert_eq!(syntax, [1, 2, 3, 5, 6]);
        assert_eq!(
            unknown_names(source, &known()),
            places(&[(6, 0, "Odd Lift")])
        );
    }

    #[test]
    fn an_unknown_name_has_its_own_message() {
        let program = Program::from_tree(&parse("Yoke Walk\n  Sled Shove / 3x8").tree);
        let errors = resolve(&program, &known()).errors;
        let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();
        assert_eq!(
            messages,
            ["line 2, column 2: expected an exercise from the exercise list, found `Sled Shove`"]
        );
    }
}
