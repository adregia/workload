//! Applies every edit of weeks and days to every conformance input that
//! resolves without errors, and verifies each edited text with an independent
//! comparison. Numbered notes above the exercise lines allow that comparison to
//! distinguish equal lines.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use workload::json::{Object, Value};
use workload::model::{Entry, Program};
use workload::{
    Exercise, ExerciseList, ExerciseOrigin, ParseMode, Position, Resolved, ResolvedDay,
    StructureEdit, Tree, WeekRange, Weeks, edit_structure,
};

use super::common::expected_id;
use super::{cases, equipment_names, exercise_list, read_json, repo_relative, with_suffix};

#[derive(Clone)]
struct ArrangedWeek {
    original: Option<usize>,
    original_days: Vec<Option<usize>>,
}

struct Input {
    name: String,
    text: String,
    mode: ParseMode,
    exercises: ExerciseList,
}

impl Input {
    fn read(root: &Path, case: &Path) -> Self {
        let expectation = read_json(&with_suffix(case, ".json")).expect("the case can be read");
        let text = fs::read_to_string(with_suffix(case, ".wkl")).expect("the input can be read");
        let mode = match expectation.get("mode") {
            Some(Value::String(name)) if name == "extended" => ParseMode::Extended,
            _ => ParseMode::Strict,
        };
        let exercises = match expectation.get("exercises") {
            Some(exercises) => {
                let exercises = exercise_list(exercises, &mut Vec::new());
                let equipment = expectation.get("equipment");
                let equipment = equipment.map(|names| equipment_names(names, &mut Vec::new()));
                let defaults = exercises.iter().filter_map(Exercise::default_equipment);
                let equipment: Vec<_> = (defaults.map(str::to_owned))
                    .chain(equipment.unwrap_or_default())
                    .collect();
                ExerciseList::new(exercises).with_equipment(equipment)
            }
            None => every_name(&workload::parse_with_mode(&text, mode).tree),
        };
        Self {
            name: repo_relative(root, case),
            text,
            mode,
            exercises,
        }
    }

    fn resolved<T>(&self, text: &str, read: impl Fn(&Tree, &Resolved<'_>) -> T) -> Option<T> {
        let parse = workload::parse_with_mode(text, self.mode);
        let program = Program::from_tree(&parse.tree);
        let resolved = workload::resolve(&program, &self.exercises);
        let is_right = parse.errors.is_empty()
            && program.structure_errors().is_empty()
            && resolved.errors.is_empty();
        is_right.then(|| read(&parse.tree, &resolved))
    }

    fn made(&self, text: &str, edit: &StructureEdit) -> Result<String, Vec<String>> {
        let edited = self.resolved(text, |tree, resolved| edit_structure(tree, resolved, edit));
        edited.expect("the text has no errors").map_err(|errors| {
            assert!(!errors.is_empty(), "{}: {edit:?}: no reason", self.name);
            let ids = errors.iter().map(|error| expected_id(error.expected));
            ids.collect()
        })
    }

    fn edited(&self, text: &str, edit: &StructureEdit) -> Result<String, Vec<String>> {
        let edited = self.made(text, edit);
        self.check_lines(&numbered(text, self.mode), edit, &edited);
        let edited = edited?;
        let wanted = arrangement(&self.shape(text), edit);
        let was = self
            .resolved(text, |_, resolved| resolved.to_json())
            .expect("no errors");
        let now = self.resolved(&edited, |_, resolved| resolved.to_json());
        let now = now.unwrap_or_else(|| panic!("{}: {edit:?}: errors in {edited}", self.name));
        assert_eq!(
            shown(&now, None),
            shown(&was, Some(&wanted)),
            "{}: {edit:?}\n{text}\n---\n{edited}",
            self.name
        );
        Ok(edited)
    }

    fn check_lines(&self, was: &str, edit: &StructureEdit, edited: &Result<String, Vec<String>>) {
        let now = self.made(was, edit);
        let without_numbers = now.clone().map(|now| {
            let lines = now.split_inclusive('\n');
            let lines = lines.filter(|line| !line.starts_with(NUMBER));
            lines.collect::<String>()
        });
        assert_eq!(&without_numbers, edited, "{}: {edit:?}\n{was}", self.name);
        let Ok(now) = now else {
            return;
        };
        let (lines_was, lines_now) = (self.lines_of_days(was), self.lines_of_days(&now));
        let shape: Vec<_> = lines_was.iter().map(Vec::len).collect();
        for (week_now, arranged) in arrangement(&shape, edit).iter().enumerate() {
            for (day_now, day) in arranged.original_days.iter().enumerate() {
                if let Some((week, day)) = arranged.original.zip(*day) {
                    let [day_was, day_now] = [&lines_was[week][day], &lines_now[week_now][day_now]];
                    assert_eq!(
                        day_now, day_was,
                        "{}: {edit:?}\n{was}\n---\n{now}",
                        self.name
                    );
                }
            }
        }
    }

    fn lines_of_days(&self, numbered: &str) -> Vec<Vec<Vec<[Option<String>; 3]>>> {
        let lines = |text: &str| self.resolved(text, |_, resolved| lines_shown(resolved));
        let with_templates = lines(&with_templates_shown(numbered));
        let lines = with_templates.or_else(|| lines(numbered));
        lines.expect("the text has no errors")
    }

    fn shape(&self, text: &str) -> Vec<usize> {
        let shape = self.resolved(text, |_, resolved| {
            resolved
                .weeks()
                .iter()
                .map(|week| week.days().len())
                .collect()
        });
        shape.expect("the text has no errors")
    }
}

fn every_name(tree: &Tree) -> ExerciseList {
    let headers = tree
        .lines()
        .iter()
        .filter_map(|line| line.exercise()?.header());
    let variants: Vec<_> = headers.flat_map(|header| header.variants()).collect();
    let names = variants.iter().map(|variant| variant.name());
    let exercises = names.map(|name| Exercise::new(name, ExerciseOrigin::BuiltIn));
    let equipment = variants.iter().filter_map(|variant| variant.equipment());
    ExerciseList::new(exercises).with_equipment(equipment)
}

fn with_templates_shown(text: &str) -> String {
    text.replace(" / used: none", "")
}

const NUMBER: &str = "/// Line ";

fn numbered(text: &str, mode: ParseMode) -> String {
    let program = Program::from_tree(&workload::parse_with_mode(text, mode).tree);
    let days = program.weeks().iter().flat_map(|week| week.days());
    let entries = days.flat_map(|day| day.entries());
    let starts: HashSet<_> = entries.map(|entry| entry.span().start().line()).collect();
    let lines = text.split_inclusive('\n').zip(1..).map(|(line, number)| {
        let is_exercise = starts.contains(&number);
        let note = is_exercise.then(|| format!("{NUMBER}{number}\n"));
        note.unwrap_or_default() + line
    });
    lines.collect()
}

fn lines_shown(resolved: &Resolved<'_>) -> Vec<Vec<Vec<[Option<String>; 3]>>> {
    let number = |entry: &Entry| entry.notes().last().map(|note| note.text().to_owned());
    let of_day = |day: &ResolvedDay<'_>| {
        let exercises = day.exercises().iter();
        let lines = exercises.map(|shown| {
            [
                number(shown.entry()),
                shown.reused().and_then(number),
                shown.description_reused_from().and_then(number),
            ]
        });
        let mut lines: Vec<_> = lines.collect();
        lines.sort();
        lines
    };
    let weeks = resolved.weeks().iter();
    weeks
        .map(|week| week.days().iter().map(of_day).collect())
        .collect()
}

fn week_ranges(text: &str, mode: ParseMode) -> Vec<Option<WeekRange>> {
    let tree = workload::parse_with_mode(text, mode).tree;
    let lines = tree.lines().iter();
    let headers = lines.filter_map(|line| line.exercise()?.header());
    headers
        .map(|header| header.position().and_then(Position::weeks))
        .collect()
}

fn number(index: usize) -> u32 {
    u32::try_from(index + 1).expect("a conformance input is short")
}

fn edits(shape: &[usize]) -> Vec<StructureEdit> {
    let count = shape.len();
    let most = shape.iter().copied().max().unwrap_or_default();
    let mut edits = Vec::new();
    for at in (0..=count).map(number) {
        for days in [0, most] {
            edits.push(StructureEdit::InsertWeek {
                at,
                name: "Added week".to_owned(),
                days: (0..days).map(|day| format!("Added day {day}")).collect(),
            });
        }
    }
    for week in (0..count).map(number) {
        edits.push(StructureEdit::RemoveWeek { week });
        let moves = (0..count).map(number);
        edits.extend(moves.map(|to| StructureEdit::MoveWeek { week, to }));
    }
    let one = shape.iter().enumerate();
    let one = one.map(|(week, days)| (Weeks::One(number(week)), *days));
    let every = (count > 0).then_some((Weeks::Every, most));
    for (weeks, days) in one.chain(every) {
        edits.extend((0..=days).map(number).map(|at| StructureEdit::InsertDay {
            weeks,
            at,
            name: "Added day".to_owned(),
        }));
        for day in (0..days).map(number) {
            edits.push(StructureEdit::RemoveDay { weeks, day });
            let moves = (0..days).map(number);
            edits.extend(moves.map(|to| StructureEdit::MoveDay { weeks, day, to }));
        }
    }
    edits
}

fn unedited(shape: &[usize]) -> Vec<ArrangedWeek> {
    let weeks = shape.iter().enumerate();
    let weeks = weeks.map(|(week, days)| ArrangedWeek {
        original: Some(week),
        original_days: (0..*days).map(Some).collect(),
    });
    weeks.collect()
}

fn arrangement(shape: &[usize], edit: &StructureEdit) -> Vec<ArrangedWeek> {
    let mut weeks = unedited(shape);
    let index = |number: u32| usize::try_from(number).expect("a small number") - 1;
    let chosen =
        |chosen: Weeks, week: usize| chosen == Weeks::Every || chosen == Weeks::One(number(week));
    match edit {
        StructureEdit::InsertWeek { at, days, .. } => {
            let inserted = ArrangedWeek {
                original: None,
                original_days: vec![None; days.len()],
            };
            weeks.insert(index(*at), inserted);
        }
        StructureEdit::RemoveWeek { week } => {
            weeks.remove(index(*week));
        }
        StructureEdit::MoveWeek { week, to } => {
            let moved = weeks.remove(index(*week));
            weeks.insert(index(*to), moved);
        }
        StructureEdit::InsertDay {
            weeks: which, at, ..
        } => {
            for (week, arranged) in weeks.iter_mut().enumerate() {
                let days = &mut arranged.original_days;
                if chosen(*which, week) && index(*at) <= days.len() {
                    days.insert(index(*at), None);
                }
            }
        }
        StructureEdit::RemoveDay { weeks: which, day } => {
            for (week, arranged) in weeks.iter_mut().enumerate() {
                let days = &mut arranged.original_days;
                if chosen(*which, week) && index(*day) < days.len() {
                    days.remove(index(*day));
                }
            }
        }
        StructureEdit::MoveDay {
            weeks: which,
            day,
            to,
        } => {
            for (week, arranged) in weeks.iter_mut().enumerate() {
                let days = &mut arranged.original_days;
                if chosen(*which, week) && index(*day) < days.len() {
                    let moved = days.remove(index(*day));
                    days.insert(index(*to), moved);
                }
            }
        }
        other => panic!("no arrangement for {other:?}"),
    }
    weeks
}

fn shown(resolved: &Value, arrangement: Option<&[ArrangedWeek]>) -> Vec<String> {
    let list = |value: &Value, key: &str| match value.get(key) {
        Some(Value::Array(items)) => items.clone(),
        _ => panic!("no list `{key}` in {value}"),
    };
    let text = |value: &Value, key: &str| value.get(key).expect("the key is there").to_string();
    let progressions = list(resolved, "progressions");
    let exercise = |exercise: &Value| {
        let Value::Object(exercise) = exercise else {
            panic!("not an exercise: {exercise}");
        };
        let fields = exercise.fields().iter();
        let fields = fields.filter(|(key, _)| key != "span" && key != "sources");
        let fields = fields.map(|(key, value)| match value {
            Value::Number(index) if key == "progression" => {
                let index = index.as_u64().and_then(|index| usize::try_from(index).ok());
                let progression = &progressions[index.expect("an index")];
                (key.clone(), progression.clone())
            }
            value => (key.clone(), value.clone()),
        });
        Value::Object(Object::new(fields.collect()).expect("no key twice")).to_string()
    };
    let weeks = list(resolved, "weeks");
    let as_is = || {
        let shape = weeks.iter().map(|week| list(week, "days").len());
        unedited(&shape.collect::<Vec<_>>())
    };
    let arrangement = arrangement.map_or_else(as_is, <[_]>::to_vec);
    let is_added = |value: &Value| text(value, "name").contains("Added ");
    let mut lines = Vec::new();
    for arranged in arrangement {
        let week = arranged
            .original
            .map(|week| &weeks[week])
            .filter(|week| !is_added(week));
        let heading =
            |value: &Value| format!("{} {}", text(value, "name"), text(value, "description"));
        lines.push(week.map_or("week".to_owned(), |week| format!("week {}", heading(week))));
        for day in arranged.original_days {
            let day = week
                .zip(day)
                .map(|(week, day)| list(week, "days").swap_remove(day));
            let day = day.filter(|day| !is_added(day));
            lines.push(
                day.as_ref()
                    .map_or("day".to_owned(), |day| format!("day {}", heading(day))),
            );
            let exercises = day.iter().flat_map(|day| list(day, "exercises"));
            lines.extend(exercises.map(|value| exercise(&value)));
        }
    }
    lines
}

fn reverse(edit: &StructureEdit) -> Option<StructureEdit> {
    match *edit {
        StructureEdit::InsertWeek { at, .. } => Some(StructureEdit::RemoveWeek { week: at }),
        StructureEdit::MoveWeek { week, to } => {
            Some(StructureEdit::MoveWeek { week: to, to: week })
        }
        StructureEdit::InsertDay { weeks, at, .. } => {
            Some(StructureEdit::RemoveDay { weeks, day: at })
        }
        StructureEdit::MoveDay { weeks, day, to } => Some(StructureEdit::MoveDay {
            weeks,
            day: to,
            to: day,
        }),
        _ => None,
    }
}

#[test]
fn every_edit_of_every_input_keeps_the_rest_or_fails() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let mut counts: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for case in cases(&root, &mut Vec::new()) {
        let input = Input::read(&root, &case);
        if input.resolved(&input.text, |_, _| ()).is_none() {
            continue;
        }
        for edit in edits(&input.shape(&input.text)) {
            let kind = format!("{edit:?}");
            let kind = kind.split(' ').next().unwrap_or_default().to_owned();
            let edited = input.edited(&input.text, &edit);
            let id = edited
                .as_ref()
                .map_or_else(|errors| errors[0].clone(), |_| "made".to_owned());
            *counts.entry(kind).or_default().entry(id).or_default() += 1;
            let Some((edited, reverse)) = edited.ok().zip(reverse(&edit)) else {
                continue;
            };
            let back = input.edited(&edited, &reverse);
            let ranges = week_ranges(&input.text, input.mode);
            let starts_at_0 = ranges.iter().flatten().any(|range| range.first() == 0);
            let is_undone_exactly = match edit {
                StructureEdit::InsertWeek { .. } => !starts_at_0,
                StructureEdit::InsertDay { .. } => week_ranges(&edited, input.mode) == ranges,
                _ => false,
            };
            if is_undone_exactly {
                assert_eq!(back.as_ref(), Ok(&input.text), "{}: {edit:?}", input.name);
            }
            if let Ok(back) = back {
                let json = |text: &str| input.resolved(text, |_, resolved| resolved.to_json());
                let [was, now] = [&input.text, &back].map(|text| json(text).expect("no errors"));
                assert_eq!(shown(&now, None), shown(&was, None), "{}", input.name);
            }
        }
    }
    println!("{counts:#?}");
    assert_eq!(counts.len(), 6, "{counts:?}");
    for (kind, outcomes) in &counts {
        let all: usize = outcomes.values().sum();
        assert!(
            outcomes["made"] * 2 > all,
            "{kind} mostly fails: {outcomes:?}"
        );
    }
}
