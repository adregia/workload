//! Divides a program's text into week and day blocks, which move independently
//! of the line endings and blank lines between them. See the parent module for
//! the rules.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::diagnostic::Diagnostic;
use crate::write_back::Text;
use crate::write_back::patch::{self, LineEdit};
use crate::{Line, LineEnding, LineKind, Tree};

pub(super) type Place = (usize, usize);

pub(super) struct Outline<'t> {
    tree: &'t Tree,
    front_matter: Range<usize>,
    pub(super) weeks: Vec<Week>,
    gaps_around_weeks: Vec<String>,
    tail: String,
    ending: &'static str,
}

pub(super) struct Week {
    pub(super) was: Option<usize>,
    inserted_heading: Option<String>,
    heading_lines: Range<usize>,
    pub(super) days: Vec<Day>,
    gaps_above_days: Vec<String>,
}

pub(super) struct Day {
    pub(super) was: Option<usize>,
    inserted_heading: Option<String>,
    lines: Vec<usize>,
}

impl Week {
    fn original(index: usize, heading_lines: Range<usize>) -> Self {
        Self {
            was: Some(index),
            inserted_heading: None,
            heading_lines,
            days: Vec::new(),
            gaps_above_days: Vec::new(),
        }
    }

    fn inserted(heading: String) -> Self {
        Self {
            was: None,
            inserted_heading: Some(heading),
            heading_lines: 0..0,
            days: Vec::new(),
            gaps_above_days: Vec::new(),
        }
    }

    pub(super) fn heading_line(&self) -> usize {
        self.heading_lines.end - 1
    }

    fn insert_day(&mut self, index: usize, heading: String, gap: String) {
        let at = gap_beside(index, self.days.len());
        self.gaps_above_days.insert(at, gap);
        self.days.insert(index, Day::inserted(heading));
    }

    pub(super) fn remove_day(&mut self, index: usize) {
        self.days.remove(index);
        let at = gap_beside(index, self.days.len());
        self.gaps_above_days.remove(at);
    }

    pub(super) fn move_day(&mut self, index: usize, to: usize) {
        let day = self.days.remove(index);
        self.days.insert(to, day);
    }
}

impl Day {
    fn original(index: usize, lines: Range<usize>) -> Self {
        Self {
            was: Some(index),
            inserted_heading: None,
            lines: lines.collect(),
        }
    }

    fn inserted(heading: String) -> Self {
        Self {
            was: None,
            inserted_heading: Some(heading),
            lines: Vec::new(),
        }
    }
}

impl<'t> Outline<'t> {
    pub(super) fn new(tree: &'t Tree) -> Self {
        let lines = tree.lines();
        let front_matter = lines
            .iter()
            .take_while(|line| line.kind() == LineKind::FrontMatter);
        let front_matter = 0..front_matter.count();
        let mut weeks: Vec<Week> = Vec::new();
        let mut gaps_around_weeks = Vec::new();
        let mut end = front_matter.end;
        let mut annotations = None;
        for (index, line) in lines.iter().enumerate() {
            match line.kind() {
                LineKind::Blank | LineKind::FrontMatter => continue,
                LineKind::Description | LineKind::Note => {
                    annotations.get_or_insert(index);
                    continue;
                }
                LineKind::Exercise => {
                    let day = weeks.last_mut().and_then(|week| week.days.last_mut());
                    let day = day.expect("a program without errors has a day above each exercise");
                    day.lines.extend(end..=index);
                    annotations = None;
                }
                LineKind::Week => {
                    let start = annotations.take().unwrap_or(index);
                    gaps_around_weeks.push(gap(tree, end..start));
                    weeks.push(Week::original(weeks.len(), start..index + 1));
                }
                LineKind::Day => {
                    let start = annotations.take().unwrap_or(index);
                    let week = weeks.last_mut();
                    let week = week.expect("a program without errors has a week above each day");
                    week.gaps_above_days.push(gap(tree, end..start));
                    let day = Day::original(week.days.len(), start..index + 1);
                    week.days.push(day);
                }
            }
            end = index + 1;
        }
        let tail = annotations.unwrap_or(lines.len());
        let ending = match lines.first().map(Line::ending) {
            Some(LineEnding::CrLf) => LineEnding::CrLf.as_str(),
            _ => LineEnding::Lf.as_str(),
        };
        let last_gap = if weeks.is_empty() && front_matter.is_empty() {
            gap_at_top(&lines[..tail], ending)
        } else {
            gap(tree, end..tail)
        };
        gaps_around_weeks.push(last_gap);
        Self {
            tree,
            front_matter,
            weeks,
            gaps_around_weeks,
            tail: text_of(&lines[tail..]),
            ending,
        }
    }

    pub(super) fn insert_week(&mut self, index: usize, heading: String, days: Vec<String>) {
        let mut week = Week::inserted(heading);
        for (above, day) in days.into_iter().enumerate() {
            let gap = self.gap_like(&[], above, above.min(1));
            week.insert_day(above, day, gap);
        }
        let between_weeks = &self.gaps_around_weeks[..self.weeks.len()];
        let gap = self.gap_like(between_weeks, index, 1);
        let at = self.gap_beside_week(index, self.weeks.len());
        self.gaps_around_weeks.insert(at, gap);
        self.weeks.insert(index, week);
    }

    pub(super) fn remove_week(&mut self, index: usize) {
        self.weeks.remove(index);
        let at = self.gap_beside_week(index, self.weeks.len());
        self.gaps_around_weeks.remove(at);
    }

    pub(super) fn move_week(&mut self, index: usize, to: usize) {
        let week = self.weeks.remove(index);
        self.weeks.insert(to, week);
    }

    pub(super) fn insert_day(&mut self, week: usize, index: usize, heading: String) {
        let gaps = &self.weeks[week].gaps_above_days;
        let gap = self.gap_like(gaps, index, gaps.len().min(1));
        self.weeks[week].insert_day(index, heading, gap);
    }

    fn gap_beside_week(&self, index: usize, other_weeks: usize) -> usize {
        let is_alone_at_top = other_weeks == 0 && self.front_matter.is_empty();
        if is_alone_at_top {
            index + 1
        } else {
            gap_beside(index, other_weeks)
        }
    }

    fn gap_like(&self, gaps: &[String], index: usize, position: usize) -> String {
        let last = gaps.len().saturating_sub(1).max(1);
        let own = gaps.get(index.clamp(1, last));
        let mut weeks = self.weeks.iter();
        let other = || weeks.find_map(|week| week.gaps_above_days.get(position));
        let gap = own.or_else(other);
        gap.cloned().unwrap_or_else(|| self.ending.to_owned())
    }

    fn with_annotations(&self, line: usize) -> Range<usize> {
        let lines = self.tree.lines();
        let above = lines[..line].iter().rposition(|line| {
            !matches!(
                line.kind(),
                LineKind::Blank | LineKind::Description | LineKind::Note
            )
        });
        let mut above = above.map_or(0, |index| index + 1)..line;
        let start = above.find(|&index| lines[index].kind() != LineKind::Blank);
        start.unwrap_or(line)..line + 1
    }

    pub(super) fn rehome(
        &mut self,
        moved: usize,
        from: Option<Place>,
        to: Place,
        before: Option<usize>,
    ) {
        let moved = self.with_annotations(moved);
        if let Some((week, day)) = from {
            let lines = &mut self.weeks[week].days[day].lines;
            lines.retain(|line| !moved.contains(line));
            let is_blank = |line: &usize| self.tree.lines()[*line].kind() == LineKind::Blank;
            while lines.last().is_some_and(is_blank) {
                lines.pop();
            }
        }
        let before = before.map(|before| self.with_annotations(before).start);
        let lines = &mut self.weeks[to.0].days[to.1].lines;
        let at = lines.iter().position(|line| Some(*line) == before);
        let at = at.unwrap_or(lines.len());
        lines.splice(at..at, moved);
    }

    pub(super) fn written(
        &self,
        text: &Text<'_>,
        edits: &BTreeMap<usize, Vec<LineEdit>>,
    ) -> Written {
        let mut written = Written {
            text: String::new(),
            breaks: 0,
            starts: Vec::new(),
        };
        let edits = |line: usize| edits.get(&line).map_or(&[][..], Vec::as_slice);
        let edited = |line: usize| patch::apply(text.text(line), edits(line));
        self.write_lines(self.front_matter.clone(), &mut written, edited);
        for (above_week, week) in self.gaps_around_weeks.iter().zip(&self.weeks) {
            written.push(above_week);
            written.inserted(week.inserted_heading.as_deref());
            self.write_lines(week.heading_lines.clone(), &mut written, edited);
            for (above_day, day) in week.gaps_above_days.iter().zip(&week.days) {
                written.push(above_day);
                written.inserted(day.inserted_heading.as_deref());
                self.write_lines(day.lines.iter().copied(), &mut written, edited);
            }
        }
        written.push(&self.gaps_around_weeks[self.weeks.len()]);
        written.push(&self.tail);
        written
    }

    fn write_lines(
        &self,
        lines: impl Iterator<Item = usize>,
        written: &mut Written,
        edited: impl Fn(usize) -> String,
    ) {
        let mut above = None;
        for line in lines {
            if let Some(above) = above.replace(line) {
                written.push(self.ending_of(above));
            }
            written.line(Some(line), &edited(line));
        }
    }

    fn ending_of(&self, line: usize) -> &'static str {
        match self.tree.lines()[line].ending() {
            LineEnding::Eof => self.ending,
            ending => ending.as_str(),
        }
    }
}

fn gap_beside(index: usize, others: usize) -> usize {
    let is_last = index == others;
    if is_last { index } else { index + 1 }
}

fn gap(tree: &Tree, blank: Range<usize>) -> String {
    let above = tree.lines()[..blank.start].last();
    let ending = above.map_or("", |line| line.ending().as_str());
    format!("{ending}{}", text_of(&tree.lines()[blank]))
}

fn gap_at_top(blank: &[Line], ending: &str) -> String {
    let mut gap = text_of(blank);
    let has_unended_line = !gap.is_empty() && !gap.ends_with('\n');
    if has_unended_line {
        gap.push_str(ending);
    }
    gap
}

fn text_of(lines: &[Line]) -> String {
    let parts = lines.iter();
    let parts = parts.flat_map(|line| [line.text(), line.ending().as_str()]);
    parts.collect()
}

pub(super) struct Written {
    pub(super) text: String,
    breaks: usize,
    starts: Vec<(usize, Option<usize>)>,
}

impl Written {
    fn push(&mut self, text: &str) {
        self.text.push_str(text);
        self.breaks += text.matches('\n').count();
    }

    fn inserted(&mut self, heading: Option<&str>) {
        if let Some(heading) = heading {
            self.line(None, heading);
        }
    }

    fn line(&mut self, was: Option<usize>, text: &str) {
        self.starts.push((self.breaks + 1, was));
        self.push(text);
    }

    pub(super) fn misread<'d>(
        &self,
        tree: &Tree,
        errors: impl Iterator<Item = &'d Diagnostic>,
    ) -> Vec<usize> {
        let mut numbers: Vec<_> = errors.map(|error| error.line).collect();
        let read = Text::new(tree).index_by_physical_line;
        let starts = self.starts.iter().map(|(start, _)| *start);
        let joined = starts.filter(|start| {
            let number = u32::try_from(*start).unwrap_or(u32::MAX);
            !read.contains_key(&number)
        });
        numbers.extend(joined.map(|start| start - 1));
        let numbers = numbers.into_iter();
        numbers.map(|number| self.line_at(number)).collect()
    }

    pub(super) fn line_at(&self, number: usize) -> usize {
        let above = self.starts.partition_point(|(start, _)| *start <= number);
        let mut above = self.starts[..above].iter().rev();
        above.find_map(|(_, was)| *was).unwrap_or_default()
    }
}
