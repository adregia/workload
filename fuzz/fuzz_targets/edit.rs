#![no_main]

use libfuzzer_sys::fuzz_target;
use workload::StructureEdit::{InsertDay, InsertWeek, MoveDay, MoveWeek, RemoveDay, RemoveWeek};
use workload::model::Program;
use workload::{
    Exercise, ExerciseList, ExerciseOrigin, ParseMode, Position, Resolved, StructureEdit, Tree,
    WeekRange, Weeks,
};

const EDITED_NUMBERS: u32 = 3;
const LARGEST_STORED_NUMBER: &str = "4294967295";
const NUMBER_THAT_SHIFTS_TO_LARGEST: &str = "4294967294";

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for mode in [ParseMode::Strict, ParseMode::Extended] {
        read(text, mode, |tree, resolved| {
            let edited = |edit| edited(tree, resolved, &edit);
            let name = || "New".to_owned();
            for number in 1..=EDITED_NUMBERS {
                let next = number + 1;
                let days = vec![name(), name()];
                let inserted = edited(InsertWeek {
                    at: number,
                    name: name(),
                    days,
                });
                check_removed(text, mode, inserted, &RemoveWeek { week: number });
                edited(RemoveWeek { week: number });
                edited(MoveWeek {
                    week: number,
                    to: next,
                });
                edited(MoveWeek { week: next, to: 1 });
                for weeks in [Weeks::Every, Weeks::One(1)] {
                    let inserted = edited(InsertDay {
                        weeks,
                        at: number,
                        name: name(),
                    });
                    check_removed(text, mode, inserted, &RemoveDay { weeks, day: number });
                    edited(RemoveDay { weeks, day: number });
                    edited(MoveDay {
                        weeks,
                        day: number,
                        to: next,
                    });
                }
            }
        });
    }
});

fn check_removed(text: &str, mode: ParseMode, inserted: Option<String>, remove: &StructureEdit) {
    if let Some(inserted) = inserted {
        let back = read(&inserted, mode, |tree, resolved| {
            edited(tree, resolved, remove)
        });
        let back = back.expect("an edited text has no errors");
        let back = back.unwrap_or_else(|| panic!("{remove:?} fails in {inserted:?}"));
        let ranges = week_ranges(text, mode);
        let is_undone_exactly = match remove {
            RemoveDay { .. } => week_ranges(&inserted, mode) == ranges,
            _ => ranges.iter().flatten().all(|range| range.first() > 0),
        };
        if !is_undone_exactly {
            return;
        }
        let [back, text] = [&back, text].map(|text| {
            let mut text =
                with_numbers_as_rewritten(text.trim_end_matches([' ', '\t', '\r', '\n']));
            while text.contains("\r\r\n") {
                text = text.replace("\r\r\n", "\r\n");
            }
            text
        });
        assert_eq!(back, text, "{remove:?} in {inserted:?}");
    }
}

fn week_ranges(text: &str, mode: ParseMode) -> Vec<Option<WeekRange>> {
    let tree = workload::parse_with_mode(text, mode).tree;
    let lines = tree.lines().iter();
    let headers = lines.filter_map(|line| line.exercise()?.header());
    headers
        .map(|header| header.position().and_then(Position::weeks))
        .collect()
}

fn with_numbers_as_rewritten(text: &str) -> String {
    let mut read = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let (before, number) = rest.split_at(start);
        let end = number.find(|c: char| !c.is_ascii_digit());
        let (digits, after) = number.split_at(end.unwrap_or(number.len()));
        let written = match digits.trim_start_matches('0') {
            NUMBER_THAT_SHIFTS_TO_LARGEST => LARGEST_STORED_NUMBER,
            digits => digits,
        };
        read.push_str(before);
        read.push_str(written);
        rest = after;
    }
    read + rest
}

fn edited(tree: &Tree, resolved: &Resolved<'_>, edit: &StructureEdit) -> Option<String> {
    let text = workload::edit_structure(tree, resolved, edit)
        .map_err(|errors| assert!(!errors.is_empty(), "{edit:?} in {tree:?}"))
        .ok()?;
    let read = read(&text, tree.mode(), |_, _| ());
    assert!(read.is_some(), "{edit:?} gives errors in {text:?}");
    Some(text)
}

fn read<T>(text: &str, mode: ParseMode, read: impl Fn(&Tree, &Resolved<'_>) -> T) -> Option<T> {
    let parse = workload::parse_with_mode(text, mode);
    let program = Program::from_tree(&parse.tree);
    let lines = parse.tree.lines().iter();
    let headers = lines.filter_map(|line| line.exercise()?.header());
    let variants: Vec<_> = headers.flat_map(|header| header.variants()).collect();
    let names = variants.iter().map(|variant| variant.name());
    let exercises = names.map(|name| Exercise::new(name, ExerciseOrigin::BuiltIn));
    let equipment = variants.iter().filter_map(|variant| variant.equipment());
    let exercises = ExerciseList::new(exercises).with_equipment(equipment);
    let resolved = workload::resolve(&program, &exercises);
    let is_right = parse.errors.is_empty()
        && program.structure_errors().is_empty()
        && resolved.errors.is_empty();
    is_right.then(|| read(&parse.tree, &resolved))
}
