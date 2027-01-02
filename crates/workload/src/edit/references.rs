//! Proposes a place for each line and new numbers for its references, so that
//! the program keeps its meaning. See the parent module for the rules.
//!
//! A proposal can be wrong, because only the resolver determines what a program
//! means. This module therefore reports any problem it finds alongside the
//! proposal, for the caller to use when the proof fails.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

use super::outline::{Outline, Place};
use super::{EditExpected, Original};
use crate::diagnostic::Diagnostic;
use crate::header::SATURATED_NUMBER;
use crate::model::{Entry, Program};
use crate::resolve::{ExerciseKey, reuse_in_effect, widen};
use crate::scan::{Trimmed, is_space_or_continuation};
use crate::write_back::Text;
use crate::write_back::patch::{LineEdit, edit, without_weeks};
use crate::{
    DescriptionContent, Header, Position, Resolved, ResolvedExercise, Section, Source, WeekRange,
};

pub(super) struct Proposal {
    pub(super) places: Places,
    pub(super) edits: BTreeMap<usize, Vec<LineEdit>>,
    pub(super) problems: Vec<Diagnostic>,
}

pub(super) struct Places {
    weeks: Vec<Option<usize>>,
    days: BTreeMap<Place, Option<Place>>,
    before: BTreeMap<Place, Place>,
    count: usize,
}

impl Places {
    pub(super) fn new(resolved: &Resolved<'_>, outline: &Outline<'_>) -> Self {
        let weeks = resolved.weeks().iter().enumerate();
        let days = weeks.flat_map(|(week, was)| (0..was.days().len()).map(move |day| (week, day)));
        let mut places = Self {
            weeks: vec![None; resolved.weeks().len()],
            days: days.map(|place| (place, None)).collect(),
            before: BTreeMap::new(),
            count: outline.weeks.len(),
        };
        for (now, week) in outline.weeks.iter().enumerate() {
            let Some(was) = week.was else {
                continue;
            };
            places.weeks[was] = Some(now);
            for (day_now, day) in week.days.iter().enumerate() {
                if let Some(day_was) = day.was {
                    places.days.insert((was, day_was), Some((now, day_now)));
                    places.before.insert((now, day_now), (was, day_was));
                }
            }
        }
        places
    }

    pub(super) fn week(&self, week: usize) -> Option<usize> {
        self.weeks[week]
    }

    pub(super) fn day(&self, place: Place) -> Option<Place> {
        self.days.get(&place).copied().flatten()
    }

    fn removes(&self, place: Place) -> bool {
        self.days.get(&place) == Some(&None)
    }

    fn number(&self, week: u32) -> Option<usize> {
        let number = widen(week);
        match self.weeks.get(number.wrapping_sub(1)) {
            Some(now) => now.map(|now| now + 1),
            None if week == SATURATED_NUMBER => Some(number),
            // Subtracting first keeps the result within 32 bits.
            None => Some(number - self.weeks.len() + self.count),
        }
    }
}

type WeekNumbers = (usize, usize);

struct Line<'a, 'p> {
    entry: &'a Entry,
    home: Place,
    placed: BTreeMap<usize, &'a ResolvedExercise<'p>>,
    now: Option<Place>,
}

impl Line<'_, '_> {
    fn place(&self, week: usize) -> Place {
        (week, self.home.1)
    }

    fn identity(&self) -> &ExerciseKey {
        self.placed[&self.home.0].identity()
    }

    fn weeks(&self) -> Option<WeekRange> {
        let position = self.entry.header().and_then(Header::position);
        position.and_then(Position::weeks)
    }

    fn was_on(&self, place: Place) -> bool {
        let is_repeated_into = |week| self.weeks().is_some_and(|range| covers(range, week));
        place == self.home || (place.1 == self.home.1 && is_repeated_into(place.0))
    }
}

pub(super) fn propose(
    original: &Original<'_, '_>,
    program: &Program,
    resolved: &Resolved<'_>,
    outline: &mut Outline<'_>,
) -> Proposal {
    let places = Places::new(resolved, outline);
    let mut lines = lines(original.text, program, resolved);
    rehome(original.text, resolved, &places, &mut lines, outline);
    let mut lines_of: HashMap<_, Vec<_>> = HashMap::new();
    for (&index, line) in &lines {
        lines_of.entry(line.identity()).or_default().push(index);
    }
    let written = lines.values();
    let written = written.map(|line| (line.home, line.identity()));
    let mut references = References {
        original,
        places: &places,
        lines: &lines,
        written: written.collect(),
        lines_of,
        ranges: BTreeMap::new(),
        edits: BTreeMap::new(),
        problems: Vec::new(),
    };
    let kept = lines
        .iter()
        .filter_map(|(&index, line)| Some((line.now?, index)));
    for (now, index) in kept.collect::<BTreeSet<_>>() {
        let range = references.repeats(index, &lines[&index], now);
        references.ranges.insert(index, range);
    }
    for (&index, line) in lines.iter().filter(|(_, line)| line.now.is_some()) {
        references.set_reuse(index, line);
        references.description_reuse(index, line);
    }
    let References {
        edits, problems, ..
    } = references;
    Proposal {
        places,
        edits,
        problems,
    }
}

fn lines<'a, 'p>(
    text: &Text<'_>,
    program: &'a Program,
    resolved: &'a Resolved<'p>,
) -> BTreeMap<usize, Line<'a, 'p>> {
    let mut lines = BTreeMap::new();
    for (week, program_week) in program.weeks().iter().enumerate() {
        for (day, program_day) in program_week.days().iter().enumerate() {
            for entry in program_day.entries() {
                let line = Line {
                    entry,
                    home: (week, day),
                    placed: BTreeMap::new(),
                    now: None,
                };
                lines.insert(text.line_of(entry), line);
            }
        }
    }
    for (week, resolved_week) in resolved.weeks().iter().enumerate() {
        let days = resolved_week.days().iter();
        for exercise in days.flat_map(|day| day.exercises().iter().chain(day.templates())) {
            let line = lines.entry(text.line_of(exercise.entry()));
            line.and_modify(|line| {
                line.placed.insert(week, exercise);
            });
        }
    }
    lines
}

fn only(weeks: &[usize], is_kept: impl Fn(&usize) -> bool) -> Vec<usize> {
    weeks.iter().copied().filter(is_kept).collect()
}

fn covers_any_week(range: WeekRange) -> bool {
    range.last() >= range.first().max(1)
}

fn covers(range: WeekRange, week: usize) -> bool {
    (widen(range.first())..=widen(range.last())).contains(&(week + 1))
}

fn rehome(
    text: &Text<'_>,
    resolved: &Resolved<'_>,
    places: &Places,
    lines: &mut BTreeMap<usize, Line<'_, '_>>,
    outline: &mut Outline<'_>,
) {
    let homes: BTreeMap<_, _> = lines
        .iter()
        .map(|(&index, line)| (index, line.home))
        .collect();
    let mut written_on = homes.clone();
    for (&index, line) in lines {
        let kept = line.placed.keys().copied();
        let kept = kept.filter_map(|week| Some((places.day((week, line.home.1))?, week)));
        let home = places.day(line.home);
        let is_overtaken = |home_now: Place| {
            let mut later = kept.clone().filter(|(_, week)| *week > line.home.0);
            later.any(|(now, _)| now.0 < home_now.0)
        };
        line.now = home.filter(|home| !is_overtaken(*home));
        if line.now.is_some() {
            continue;
        }
        let inherits = inherits_values(line.placed[&line.home.0]);
        let Some((to, week)) = kept.min_by_key(|&(now, week)| {
            let lacks_inherited_values = inherits && week < line.home.0;
            (lacks_inherited_values, now)
        }) else {
            continue;
        };
        let place = line.place(week);
        let shown = resolved.weeks()[place.0].days()[place.1].exercises().iter();
        let shown = shown.map(|exercise| text.line_of(exercise.entry()));
        let mut after = shown.skip_while(|other| *other != index).skip(1);
        let before = after.find(|other| written_on[other] == place && homes[other] != line.home);
        outline.rehome(index, home, to, before);
        written_on.insert(index, place);
        line.now = Some(to);
    }
}

fn inherits_values(exercise: &ResolvedExercise<'_>) -> bool {
    let sources = exercise.sources();
    let values = [
        sources.progression(),
        sources.warmup(),
        sources.description(),
    ];
    let mut values = values.into_iter().flatten();
    values.any(|source| matches!(source, Source::Exercise(_)))
}

struct References<'a, 'p> {
    original: &'a Original<'a, 'a>,
    places: &'a Places,
    lines: &'a BTreeMap<usize, Line<'a, 'p>>,
    written: HashSet<(Place, &'a ExerciseKey)>,
    lines_of: HashMap<&'a ExerciseKey, Vec<usize>>,
    ranges: BTreeMap<usize, Option<WeekNumbers>>,
    edits: BTreeMap<usize, Vec<LineEdit>>,
    problems: Vec<Diagnostic>,
}

impl References<'_, '_> {
    fn edit(&mut self, line: usize, edits: impl IntoIterator<Item = LineEdit>) {
        self.edits.entry(line).or_default().extend(edits);
    }

    fn repeats(&mut self, index: usize, line: &Line<'_, '_>, now: Place) -> Option<WeekNumbers> {
        let range = line.weeks().filter(|range| covers_any_week(*range));
        let as_written = range.map(|range| (widen(range.first()).max(1), widen(range.last())));
        let placed = line.placed.keys();
        let mut placed = placed.map(|&week| (week, self.places.day(line.place(week))));
        let moved = placed.find(|(_, place)| place.is_some_and(|place| place.1 != now.1));
        if let Some((week, _)) = moved {
            let expected = EditExpected::RepeatKept;
            let problem = self.original.line(index, expected, Some(week));
            self.problems.push(problem);
            return as_written;
        }
        let range = range?;
        let candidates = self.weeks_to_cover(line, range, now).into_iter();
        let mut candidates = candidates.flat_map(|weeks| self.ranges(range, &weeks));
        let is_valid = |(first, last): WeekNumbers| {
            let mut numbers = first..=last.min(self.places.count);
            numbers.all(|number| self.may_land_on(line, (number - 1, now.1)))
        };
        let Some(range_now) = candidates.find(|candidate| candidate.is_none_or(is_valid)) else {
            let expected = EditExpected::WeeksInOneRange;
            let problem = self.original.line(index, expected, None);
            self.problems.push(problem);
            return as_written;
        };
        let own_week = |place: Place| Some((place.0 + 1, place.0 + 1));
        let covered_others = as_written != own_week(line.home);
        let is_reduced_to_own_week = covered_others && range_now == own_week(now);
        let range_now = range_now.filter(|_| !is_reduced_to_own_week);
        self.week_range(index, range_now);
        range_now
    }

    fn weeks_to_cover(&self, line: &Line<'_, '_>, range: WeekRange, now: Place) -> [Vec<usize>; 3] {
        let keeps_day = |week: &usize| !self.places.removes(line.place(*week));
        let is_placed = |week: &usize| line.placed.contains_key(week);
        let stays_on_its_day = self.places.day(line.home) == Some(now);
        let weeks = 0..self.places.weeks.len();
        let covered: Vec<_> = if stays_on_its_day {
            weeks.filter(|week| covers(range, *week)).collect()
        } else {
            weeks.filter(is_placed).filter(keeps_day).collect()
        };
        let with_day = only(&covered, keeps_day);
        let placed = only(&with_day, is_placed);
        [covered, with_day, placed]
    }

    fn may_land_on(&self, line: &Line<'_, '_>, place: Place) -> bool {
        let was = self.places.before.get(&place);
        was.is_none_or(|&was| {
            let has_own_line = || self.written.contains(&(was, line.identity()));
            let has_earlier_line = || {
                let same_exercise = self.lines_of[line.identity()].iter();
                let mut earlier = same_exercise.filter(|other| self.ranges.contains_key(other));
                earlier.any(|other| self.day_in_week(*other, place.0 + 1) == Some(place.1))
            };
            line.was_on(was) || has_own_line() || has_earlier_line()
        })
    }

    fn week_range(&mut self, index: usize, range: Option<WeekNumbers>) {
        let text = self.original.text.text(index);
        let exercise = self.original.text.exercise(index);
        let Some((first, last)) = range else {
            self.edit(index, [without_weeks(text, exercise)]);
            return;
        };
        let header = &text[..exercise.header_span().end];
        let bracket = bracket(header, 0).expect("a week range is in a bracket");
        let before = text[bracket.clone()].split('-').next().unwrap_or_default();
        let before = before.matches(',').count();
        let numbers = numbers(text, bracket).into_iter().skip(before);
        let edits = numbers.zip([first, last]);
        let edits = edits.filter_map(|(at, number)| renumber(text, at, number));
        self.edit(index, edits);
    }

    fn ranges(&self, was: WeekRange, weeks: &[usize]) -> [Option<WeekNumbers>; 2] {
        let now = weeks
            .iter()
            .filter_map(|&week| Some(self.places.week(week)? + 1));
        let (least, greatest) = (now.clone().min(), now.max());
        let end = |written: u32, inside: Option<usize>| {
            if widen(written) <= self.places.weeks.len() {
                inside
            } else {
                self.places.number(written)
            }
        };
        let first = end(was.first(), least.or(Some(self.places.count + 1)));
        let last = end(was.last(), greatest);
        [first.zip(last), least.zip(greatest)]
    }

    fn set_reuse(&mut self, index: usize, line: &Line<'_, '_>) {
        let text = self.original.text;
        let sections = text.exercise(index).sections();
        let Some((position, reuse)) = reuse_in_effect(sections.iter().map(Section::kind)) else {
            return;
        };
        let span = sections[position].span();
        let copies = line.placed.iter().filter_map(|(&week, placed)| {
            let here = self.places.day(line.place(week))?.0;
            let target = (placed.reused()).expect("a program without errors has every reused line");
            let target = text.line_of(target);
            let target_week = reuse.week().map_or(week, |week| widen(week) - 1);
            let place = self.places.day((target_week, self.lines[&target].home.1));
            Some(Copy {
                week,
                target,
                place: place.filter(|place| reuse.week().is_some() || place.0 == here),
            })
        });
        let copies: Vec<_> = copies.collect();
        let first = copies.first();
        let has_day = reuse.day().is_some();
        let is_named = |(_, day): &Place| {
            let mut places = copies.iter().map(|copy| copy.place);
            places.all(|place| place.is_some_and(|place| !has_day || place.1 == *day))
        };
        let line_text = text.text(index);
        let end = line_text[..span.end]
            .trim_end_matches(is_space_or_continuation)
            .len();
        let bracket = bracket(&line_text[..end], span.start);
        let named = first.and_then(|copy| copy.place).filter(is_named);
        if let Some((week, day)) = named {
            let numbers = bracket.map_or(Vec::new(), |bracket| numbers(line_text, bracket));
            let (week_at, day_at) = match &numbers[..] {
                [week_at, day_at] => (Some(week_at), Some(day_at)),
                day_alone => (None, day_alone.first()),
            };
            let edits = [(week_at, week + 1), (day_at, day + 1)];
            let edits = edits.into_iter().filter_map(|(written_at, number)| {
                let written_at = written_at.filter(|at| line_text[(*at).clone()] != *"_")?;
                renumber(line_text, written_at.clone(), number)
            });
            self.edit(index, edits);
            return;
        }
        let now = |copy: &Copy| self.lines[&copy.target].now;
        let targets: BTreeSet<_> = copies.iter().map(|copy| copy.target).collect();
        let only = first.and_then(now).filter(|_| targets.len() == 1);
        if let Some((week, day)) = only {
            let at = bracket.map_or(end, |bracket| bracket.start - 1)..end;
            self.edit(index, [edit(at, format!("[{}:{}]", week + 1, day + 1))]);
        } else if let Some(lost) = copies.iter().find(|copy| now(copy).is_none()) {
            let expected = EditExpected::ReuseTargetKept;
            let problem = (self.original).within(index, span.start..end, expected, Some(lost.week));
            self.problems.push(problem);
        }
    }

    fn description_reuse(&mut self, index: usize, line: &Line<'_, '_>) {
        let annotations = self.original.text.tree.lines()[index].annotations();
        let descriptions = annotations
            .into_iter()
            .flat_map(|above| above.descriptions());
        let counted = descriptions.filter(|above| *above.content() != DescriptionContent::Empty);
        let counted: Vec<_> = counted.collect();
        let [only] = counted[..] else {
            return;
        };
        let DescriptionContent::Reuse(reuse) = only.content() else {
            return;
        };
        let text = self.original.text;
        let named_week = reuse.target().week();
        let copies = line.placed.iter().filter_map(|(&week, placed)| {
            let (here, _) = self.places.day(line.place(week))?;
            let target = text.line_of(placed.description_reused_from()?);
            let named = named_week.map_or(Some(here + 1), |named| self.places.number(named));
            let appearance = named.and_then(|named| self.appearance(target, named));
            Some((week, target, appearance))
        });
        let copies: Vec<_> = copies.collect();
        let at = only.lines().start;
        let line_text = text.text(at);
        let now = |target: usize| self.lines[&target].now;
        if let Some((week, ..)) = copies.iter().find(|(_, target, _)| now(*target).is_none()) {
            let written = line_text.find("...").unwrap_or_default()..line_text.len();
            let expected = EditExpected::ReuseTargetKept;
            let week = named_week.is_none().then_some(*week);
            let problem = self.original.within(at, written, expected, week);
            self.problems.push(problem);
            return;
        }
        let named_appearance = common(copies.iter().map(|(.., appearance)| *appearance)).flatten();
        let target = common(copies.iter().map(|(_, target, _)| *target));
        let selector = if let Some(appearance) = named_appearance {
            let week = named_week.and_then(|named| self.places.number(named));
            Some((week, appearance))
        } else {
            target.and_then(|target| {
                let week = now(target).map(|(week, _)| week + 1);
                let appearance = week.and_then(|week| self.appearance(target, week));
                appearance.map(|appearance| (week, appearance))
            })
        };
        if let Some((week, appearance)) = selector {
            self.edit(at, description_selector(line_text, week, appearance));
        }
    }

    fn appearance(&self, target: usize, week: usize) -> Option<usize> {
        let day = self.day_in_week(target, week)?;
        let same_exercise = self.lines_of[self.lines[&target].identity()].iter();
        let days = same_exercise.filter_map(|line| self.day_in_week(*line, week));
        let above: BTreeSet<_> = days.filter(|other| *other < day).collect();
        Some(above.len() + 1)
    }

    fn day_in_week(&self, line: usize, week: usize) -> Option<usize> {
        let (home, day) = self.lines[&line].now?;
        let is_repeated =
            self.ranges[&line].is_some_and(|(first, last)| (first..=last).contains(&week));
        (home + 1 == week || is_repeated).then_some(day)
    }
}

struct Copy {
    week: usize,
    target: usize,
    place: Option<Place>,
}

fn common<T: PartialEq>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

fn description_selector(text: &str, week: Option<usize>, appearance: usize) -> Vec<LineEdit> {
    let numbers = bracket(text, 0).map(|bracket| numbers(text, bracket));
    let (week_at, appearance_at) = match numbers.as_deref() {
        Some([week_at, appearance_at]) => (Some(week_at), appearance_at),
        Some([appearance_at]) => (None, appearance_at),
        _ => {
            let end = text.before_padding().len();
            let selector = match week {
                Some(week) => format!("[{week}:{appearance}]"),
                None if appearance > 1 => format!("[{appearance}]"),
                None => return Vec::new(),
            };
            return vec![edit(end..end, selector)];
        }
    };
    let week = week.and_then(|week| match week_at {
        Some(week_at) => renumber(text, week_at.clone(), week),
        None => Some(edit(
            appearance_at.start..appearance_at.start,
            format!("{week}:"),
        )),
    });
    let appearance = renumber(text, appearance_at.clone(), appearance);
    week.into_iter().chain(appearance).collect()
}

fn bracket(text: &str, start: usize) -> Option<Range<usize>> {
    let brackets = text[start..].find('[').zip(text.rfind(']'));
    brackets.map(|(open, close)| start + open + 1..close)
}

fn numbers(text: &str, bracket: Range<usize>) -> Vec<Range<usize>> {
    let mut start = bracket.start;
    let parts = text[bracket].split([',', '-', ':']).map(|part| {
        let number = part.trim_start_matches(is_space_or_continuation);
        let at = start + (part.len() - number.len());
        start += part.len() + 1;
        at..at + number.trim_end_matches(is_space_or_continuation).len()
    });
    parts.collect()
}

fn renumber(text: &str, at: Range<usize>, number: usize) -> Option<LineEdit> {
    let written = text[at.clone()].parse().unwrap_or(SATURATED_NUMBER);
    (widen(written).max(1) != number).then(|| edit(at, number.to_string()))
}
