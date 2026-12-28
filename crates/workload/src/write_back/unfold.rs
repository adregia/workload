//! Writes repeated lines out once for each week they're in, so that write-back
//! can then give each week its own text. The unfolded program means what the
//! original does. Evaluates no progression: it only decides which line keeps
//! one.
//!
//! # Rules
//!
//! - **(observed)** Each week gets a line of its own with no week range, in the
//!   place the repeated line has in that week's day. An order number, the
//!   descriptions above the line, and every section are repeated, except that
//!   only the original line keeps its `progress:` and `update:`, which apply
//!   to the whole exercise. `progress: none` applies to its own line only, so
//!   each line keeps it. Notes aren't repeated.
//! - **(observed)** A line written into a day moves the lines after it down,
//!   which can reorder them among the lines repeated onto that day from other
//!   weeks. When it would, those repeated lines are written out as well.
//! - The original line stays where it is. A new line goes right after the line
//!   or day heading it follows, before any blank lines, notes, and descriptions
//!   that come next, and uses the line ending found there. (Our own choice.)
//! - **(observed)** A copy repeated into a week before its own line's takes
//!   nothing from the other lines of its exercise, but the line written there
//!   does, such as the progression.
//! - A program whose unfolded text would mean anything else isn't unfolded.
//!   (Our own choice.)

use std::collections::{BTreeMap, BTreeSet};

use super::patch::{self, LineEdit};
use super::target::{Variation, meaning};
use super::{Edit, Text, progress_of};
use crate::model::Program;
use crate::resolve::{ExerciseKey, Supplied, resolve};
use crate::{
    CustomCall, ExerciseLine, Header, LineEnding, LineKind, Position, Progress, PropertyValue,
    Resolved, ResolvedExercise, Section, SectionKind, Variant, Warmup,
};

/// A week and a day, as indexes into the resolved program.
type Place = (usize, usize);

/// The day a line is written on, and how many positions of that day come
/// before it.
struct Written {
    place: Place,
    position: usize,
}

struct Schedule {
    headings: BTreeMap<Place, usize>,
    written: BTreeMap<usize, Written>,
    /// The days each line is shown on, its own included.
    shown: BTreeMap<usize, BTreeSet<Place>>,
}

impl Schedule {
    fn new(text: &Text<'_>, program: &Program, resolved: &Resolved<'_>) -> Self {
        let mut schedule = Self {
            headings: BTreeMap::new(),
            written: BTreeMap::new(),
            shown: BTreeMap::new(),
        };
        // A program without errors has a heading for every week and day.
        for (week, program_week) in program.weeks().iter().enumerate() {
            for (day, program_day) in program_week.days().iter().enumerate() {
                let place = (week, day);
                let heading = program_day
                    .heading()
                    .map(|heading| text.line_at(heading.span()));
                schedule.headings.extend(heading.map(|line| (place, line)));
                let mut position = 0;
                for entry in program_day.entries() {
                    let line = text.line_of(entry);
                    let is_unused = properties(text.exercise(line))
                        .any(|(_, value)| *value == PropertyValue::Unused);
                    schedule.written.insert(line, Written { place, position });
                    position += usize::from(!is_unused);
                }
            }
        }
        for (week, resolved_week) in resolved.weeks().iter().enumerate() {
            for (day, resolved_day) in resolved_week.days().iter().enumerate() {
                for exercise in resolved_day.exercises() {
                    let line = text.line_of(exercise.entry());
                    schedule.shown.entry(line).or_default().insert((week, day));
                }
            }
        }
        schedule
    }

    /// The days that `line` is repeated onto from its own.
    fn copies(&self, line: usize) -> impl Iterator<Item = Place> {
        let own = self.written[&line].place;
        self.shown[&line]
            .iter()
            .copied()
            .filter(move |place| *place != own)
    }

    /// The line that a copy at `position` of the day follows: a copy comes
    /// before a line written at the same position.
    fn line_before(&self, place: Place, position: usize) -> usize {
        let before = self.written.iter();
        let mut before = before
            .filter(|(_, written)| written.place == place && written.position < position)
            .map(|(line, _)| *line);
        before.next_back().unwrap_or(self.headings[&place])
    }

    /// The repeated lines shown on any day that `lines` are repeated onto.
    fn neighbors(&self, lines: &BTreeSet<usize>) -> BTreeSet<usize> {
        let places: BTreeSet<_> = lines.iter().flat_map(|&line| self.copies(line)).collect();
        let shown = self.shown.iter();
        let repeated = shown.filter(|(_, on)| on.len() > 1 && !on.is_disjoint(&places));
        repeated.map(|(line, _)| *line).collect()
    }
}

/// Writes each of `lines` out in every week it's in, with as many of the lines
/// around them as that takes to keep every day in order. Returns the new text
/// and its edits, or `None` when the text would mean something else.
pub(super) fn unfold(
    text: &Text<'_>,
    program: &Program,
    resolved: &Resolved<'_>,
    lines: BTreeSet<usize>,
) -> Option<(String, Vec<Edit>)> {
    let schedule = Schedule::new(text, program, resolved);
    let mut lines = lines;
    loop {
        let (unfolded, edits) = written_out(text, &schedule, &lines);
        if means_the_same(&unfolded, text, &schedule, &lines, resolved) {
            return Some((unfolded, edits));
        }
        let known = lines.len();
        lines.extend(schedule.neighbors(&lines));
        if lines.len() == known {
            return None;
        }
    }
}

fn written_out(
    text: &Text<'_>,
    schedule: &Schedule,
    lines: &BTreeSet<usize>,
) -> (String, Vec<Edit>) {
    let mut copies = Vec::new();
    let mut edits = Vec::new();
    for &line in lines {
        let position = schedule.written[&line].position;
        for place in schedule.copies(line) {
            let after = schedule.line_before(place, position);
            copies.push((after, position, line));
        }
        let header = without_weeks(text.text(line), text.exercise(line));
        edits.push((line, header));
    }
    copies.sort_unstable();
    for (after, _, line) in copies {
        let ending = match text.tree.lines()[after].ending() {
            LineEnding::Eof => text.tree.lines()[0].ending().as_str(),
            ending => ending.as_str(),
        };
        let mut inserted = String::new();
        for copied in copied_lines(text, line) {
            inserted.push_str(ending);
            inserted.push_str(&copied);
        }
        let at = text.text(after).len();
        edits.push((after, patch::edit(at..at, inserted)));
    }
    text.written(&edits)
}

/// The descriptions above a line, with the blank lines between them, and then
/// the line as each other week has it.
fn copied_lines(text: &Text<'_>, line: usize) -> Vec<String> {
    let above = text.tree.lines()[..line].iter().rev();
    let above = above.take_while(|above| {
        matches!(
            above.kind(),
            LineKind::Blank | LineKind::Note | LineKind::Description
        )
    });
    let mut copied: Vec<_> = above
        .filter(|above| above.kind() != LineKind::Note)
        .map(|above| above.text().to_owned())
        .collect();
    let first = copied.iter().rposition(|copy| !copy.trim().is_empty());
    copied.truncate(first.map_or(0, |first| first + 1));
    copied.reverse();
    copied.push(copied_line(text.text(line), text.exercise(line)));
    copied
}

fn copied_line(text: &str, line: &ExerciseLine) -> String {
    let progresses = progress_of(line).is_some_and(|progress| *progress != Progress::None);
    let elsewhere = properties(line).filter(|(_, value)| match value {
        PropertyValue::Progress(_) => progresses,
        PropertyValue::Update(_) => true,
        _ => false,
    });
    // Up to the next section's `/`, so that no `\` is left to end the header.
    let removed = elsewhere.map(|(section, _)| section.span().start - 1..section.span().end);
    let mut edits: Vec<_> = removed
        .map(|whole| patch::edit(whole, String::new()))
        .collect();
    edits.push(without_weeks(text, line));
    let copied = patch::apply(text, &edits);
    copied[..patch::line_end(&copied)].to_owned()
}

fn properties(line: &ExerciseLine) -> impl Iterator<Item = (&Section, &PropertyValue)> {
    let sections = line.sections().iter();
    sections.filter_map(|section| match section.kind() {
        SectionKind::Property(property) => Some((section, property.value())),
        _ => None,
    })
}

fn without_weeks(text: &str, line: &ExerciseLine) -> LineEdit {
    let header = &text[..line.header_span().end];
    let open = header.find('[').unwrap_or(header.len());
    let end = header.rfind(']').map_or(open, |close| close + 1);
    let position = line.header().and_then(Header::position);
    match position.and_then(Position::order) {
        Some(order) => patch::edit(open..end, format!("[{order}]")),
        None => {
            let name = header[..open].trim_end_matches(crate::scan::is_space);
            patch::edit(name.len()..end, String::new())
        }
    }
}

/// Whether every day of the unfolded text shows what it did. A copy repeated
/// into a week before its own line's takes nothing from the other lines of its
/// exercise, but a line written there does, so those properties may differ.
fn means_the_same(
    unfolded: &str,
    text: &Text<'_>,
    schedule: &Schedule,
    lines: &BTreeSet<usize>,
    resolved: &Resolved<'_>,
) -> bool {
    let parse = crate::parse_with_mode(unfolded, text.tree.mode());
    let program = Program::from_tree(&parse.tree);
    let now = resolve(&program, resolved.exercise_list());
    let has_no_errors = parse.errors.is_empty() && now.errors.is_empty();
    let is_early = |place: Place, exercise: &ResolvedExercise<'_>| {
        let line = text.line_of(exercise.entry());
        lines.contains(&line) && place.0 < schedule.written[&line].place.0
    };
    let (now, before) = (shown(&now), shown(resolved));
    has_no_errors
        && now.len() == before.len()
        && now.iter().zip(&before).all(|(now, before)| {
            now.0 == before.0
                && Own::of(now.1) == Own::of(before.1)
                && (is_early(before.0, before.1) || Shared::of(now.1) == Shared::of(before.1))
        })
}

fn shown<'a, 'p>(resolved: &'a Resolved<'p>) -> Vec<(Place, &'a ResolvedExercise<'p>)> {
    let weeks = resolved.weeks().iter().enumerate();
    let days = weeks.flat_map(|(week, resolved_week)| {
        let days = resolved_week.days().iter().enumerate();
        days.map(move |(day, resolved_day)| ((week, day), resolved_day))
    });
    let exercises = days.flat_map(|(place, day)| {
        let exercises = day.exercises().iter();
        exercises.map(move |exercise| (place, exercise))
    });
    exercises.collect()
}

/// What a day shows of an exercise from its own line and the line it reuses.
#[derive(PartialEq)]
struct Own<'a> {
    identity: &'a ExerciseKey,
    variants: &'a [Variant],
    sets: Vec<Variation>,
    superset: Option<&'a str>,
}

impl<'a> Own<'a> {
    fn of(exercise: &'a ResolvedExercise<'_>) -> Self {
        Self {
            identity: exercise.identity(),
            variants: exercise.entry().header().map_or(&[], Header::variants),
            sets: meaning(exercise.set_lists()),
            superset: exercise.superset(),
        }
    }
}

/// What a day shows of an exercise that its other lines can supply.
#[derive(PartialEq)]
struct Shared<'a> {
    progress: Option<&'a Progress>,
    is_over_range: bool,
    copied: Option<(&'a ExerciseKey, Supplied)>,
    update: Option<&'a CustomCall>,
    warmup: &'a Warmup<'a>,
    description: Option<&'a str>,
}

impl<'a> Shared<'a> {
    fn of(exercise: &'a ResolvedExercise<'_>) -> Self {
        let copied = exercise.copied_progress();
        Self {
            progress: exercise.progress(),
            is_over_range: exercise.progresses_over_range(),
            copied: copied.map(|copied| (&copied.from, copied.here)),
            update: exercise.update(),
            warmup: exercise.warmup(),
            description: exercise.description(),
        }
    }
}
