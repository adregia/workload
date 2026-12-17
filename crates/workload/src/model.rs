//! The program as written: weeks, days and exercise entries, built from the
//! lines of a [`Tree`], with the place of each part in the source.
//!
//! # Rules
//!
//! - **(doc)** A week line starts a week, and a day line starts a day in
//!   the current week. An exercise line is an entry of the current day. So
//!   a week line ends the current day.
//! - **(observed, session 11)** An exercise line needs a day line above it
//!   in its week. Without one, upstream reports an error at the start of
//!   the exercise line. This holds for:
//!   - a program with no week or day line at all, where the error is at
//!     line 1, column 0;
//!   - an exercise line before the first heading;
//!   - an exercise line between a week line and that week's first day
//!     line.
//!
//!   The observation overrides the documentation, which calls a program
//!   with no headings valid.
//! - **(observed, session 12)** A day line needs a week line above it.
//!   Without one, upstream reports an error at the start of the day line,
//!   and not at the exercise line under it.
//! - [`Program::structure_errors`] reports both errors, and
//!   [`parse`](crate::parse) reports neither.
//! - The model still holds those lines. An exercise line with no day line
//!   above it in its week goes in a day that was not written, and a day
//!   line with no week line above it goes in a week that was not written.
//!   Their heading is `None`. So a program with no headings is one such
//!   week that holds one such day. (Our own choice.)
//! - A day whose heading is `None` gives one error, at column 0 of the line
//!   where its first entry starts. Its `found` is the first physical line
//!   of that entry as written, indentation included.
//! - A week whose heading is `None` gives one error, at column 0 of its
//!   first day line, if it has one. Its `found` is `##`, a space and the
//!   name of that day, which is how [`Program::from_json`] writes a day
//!   line back. (Our own choice for `found`.)
//! - The errors come in source order. [`Program::structure_errors`] reads
//!   only the program, so it gives the same errors for a program built by
//!   [`Program::from_tree`] and for one read by [`Program::from_json`].
//! - Two details are not tested against upstream yet. The rules above hold
//!   whatever their answers are:
//!   - **(pending)** Whether upstream reports every line of such a run, or
//!     only the first. Workload reports the first exercise line of a day
//!     that was not written, and the first day line of a week that was not
//!     written.
//!   - **(pending)** Which column upstream gives an indented exercise or
//!     day line. Workload gives column 0.
//! - **(observed, session 11)** A week with no day or exercise lines and a
//!   day with no exercise lines are accepted. Such a week has no days, and
//!   such a day has no entries. A program with no week, day or exercise
//!   lines has no weeks. (Our own choice for how they are held.)
//! - **(observed)** The rest of a week or day line after its marker is its
//!   name, and punctuation is allowed. Whitespace may come before the
//!   marker, and no space is needed after it.
//! - **(observed, session 11)** The marker of a week is `#`. The marker of
//!   a day is `##` and any further `#` straight after it, so `###Day B` and
//!   `####Day B` are both named `Day B`. All whitespace after the marker is
//!   trimmed from the start of the name, so `#   Base` is named `Base`. A
//!   `#` that comes after that whitespace is not part of the marker, so
//!   `## #Day B` is named `#Day B`.
//! - Whitespace at the end of a name is kept. (Our own choice.)
//!   **(pending)** Whether upstream trims whitespace at the end of a
//!   heading name.
//! - **(doc)** A description goes with the heading or entry of the week,
//!   day or exercise line below it, and so does a note. (Our own choice for
//!   notes.) The annotation module gives the rules. Descriptions and notes
//!   that attach to nothing are left out. (Our own choice.)
//! - **(observed)** A [`Span`] counts lines from 1 and columns from 0 in
//!   UTF-16 code units, as diagnostics do. Its end is exclusive, and a
//!   line's span leaves out its final line ending. (Our own choice for
//!   these two.)

pub(crate) mod json;

pub use json::JsonError;

use std::fmt;
use std::ops::Range;

use crate::annotation::Annotations;
use crate::diagnostic::Locator;
use crate::{
    DescriptionContent, Diagnostic, ExerciseLine, Header, Line, LineEnding, LineKind, SectionKind,
    Tree,
};

/// What the arrangement of the program's lines needed where it found a
/// problem.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramExpected {
    /// A day line above an exercise line, in the same week.
    DayLine,
    /// A week line above a day line.
    WeekLine,
}

impl fmt::Display for ProgramExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DayLine => "a day line above the exercise line, in the same week",
            Self::WeekLine => "a week line above the day line",
        })
    }
}

/// A place in the source text.
///
/// A line or column above `u32::MAX`, which only a source of more than
/// 4 GiB can hold, is stored as `u32::MAX`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    line: u32,
    column: u32,
}

impl Location {
    pub(crate) fn new(line: u32, column: u32) -> Self {
        Self { line, column }
    }

    /// The physical line, counted from 1.
    pub fn line(&self) -> u32 {
        self.line
    }

    /// The column, counted from 0 in UTF-16 code units, as in a
    /// [`Diagnostic`].
    pub fn column(&self) -> u32 {
        self.column
    }
}

/// Where a part of the program is in the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    start: Location,
    end: Location,
}

impl Span {
    pub(crate) fn new(start: Location, end: Location) -> Self {
        Self { start, end }
    }

    /// Where the part starts.
    pub fn start(&self) -> Location {
        self.start
    }

    /// Where the part ends: the place just after its last character.
    pub fn end(&self) -> Location {
        self.end
    }
}

/// A program as written, with repeats and reuse not yet resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    weeks: Vec<Week>,
}

impl Program {
    pub(crate) fn new(weeks: Vec<Week>) -> Self {
        Self { weeks }
    }

    /// Builds the program from the lines of a parsed source. Syntax errors
    /// stay in [`Parse::errors`](crate::Parse::errors): a header or section
    /// with an error is kept, with its text and no parsed value.
    pub fn from_tree(tree: &Tree) -> Self {
        let source = tree.to_string();
        let mut locator = Locator::new(&source);
        let mut line_spans = Vec::with_capacity(tree.lines().len());
        let mut weeks = Vec::new();
        let mut offset = 0;
        for line in tree.lines() {
            let text = line.text();
            let start = locate(&mut locator, offset);
            let mut from_start = locator.clone();
            let span = Span::new(start, locate(&mut locator, offset + text.len()));
            line_spans.push(span);
            let descriptions = descriptions(line, &line_spans);
            let notes = notes(line, &line_spans);
            match line.kind() {
                LineKind::Week => {
                    let heading = Heading::new(heading_name(text), span, descriptions, notes);
                    weeks.push(Week::new(Some(heading), Vec::new()));
                }
                LineKind::Day => {
                    let heading = Heading::new(heading_name(text), span, descriptions, notes);
                    let week = last_or_push(&mut weeks, Week::new(None, Vec::new()));
                    week.days.push(Day::new(Some(heading), Vec::new()));
                }
                LineKind::Exercise => {
                    let exercise = line.exercise().expect("an exercise line is always parsed");
                    let at = |within: usize| locate(&mut from_start, offset + within);
                    let entry = entry(exercise, text, span, at, descriptions, notes);
                    let week = last_or_push(&mut weeks, Week::new(None, Vec::new()));
                    let day = last_or_push(&mut week.days, Day::new(None, Vec::new()));
                    day.entries.push(entry);
                }
                LineKind::Blank | LineKind::Note | LineKind::Description => {}
            }
            offset += text.len() + ending_len(line.ending());
        }
        Self::new(weeks)
    }

    /// The weeks, in order.
    pub fn weeks(&self) -> &[Week] {
        &self.weeks
    }

    /// The problems in how the program's lines are arranged, in source
    /// order: one for each day that was not written, at its first entry,
    /// and one for a week that was not written, at its first day line. The
    /// module documentation gives the rules.
    pub fn structure_errors(&self) -> Vec<Diagnostic> {
        let weeks = self.weeks.iter();
        weeks.flat_map(Week::structure_errors).collect()
    }
}

fn structure_error(span: Span, found: String, expected: ProgramExpected) -> Diagnostic {
    Diagnostic {
        line: usize::try_from(span.start.line).unwrap_or(usize::MAX),
        column: 0,
        found,
        expected: expected.into(),
        week: None,
    }
}

/// A week of the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Week {
    heading: Option<Heading>,
    days: Vec<Day>,
}

impl Week {
    fn structure_errors(&self) -> impl Iterator<Item = Diagnostic> + '_ {
        let unwritten_days = self.days.iter().filter(|day| day.heading.is_none());
        let first_entries = unwritten_days.filter_map(|day| day.entries.first());
        let no_day_line = first_entries
            .map(|entry| structure_error(entry.span, first_line(entry), ProgramExpected::DayLine));
        let first_day_line = self.days.iter().find_map(Day::heading);
        let no_week_line = first_day_line
            .filter(|_| self.heading.is_none())
            .map(|day| {
                let found = heading_line("##", &day.name);
                structure_error(day.span, found, ProgramExpected::WeekLine)
            });
        no_day_line.chain(no_week_line)
    }

    pub(crate) fn new(heading: Option<Heading>, days: Vec<Day>) -> Self {
        Self { heading, days }
    }

    /// Its week line, or `None` for a week that was not written: the one
    /// that holds the lines before the first week line.
    pub fn heading(&self) -> Option<&Heading> {
        self.heading.as_ref()
    }

    /// The days, in order.
    pub fn days(&self) -> &[Day] {
        &self.days
    }
}

/// A day of a week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    heading: Option<Heading>,
    entries: Vec<Entry>,
}

impl Day {
    pub(crate) fn new(heading: Option<Heading>, entries: Vec<Entry>) -> Self {
        Self { heading, entries }
    }

    /// Its day line, or `None` for a day that was not written: the one that
    /// holds the exercise lines before the first day line of its week.
    pub fn heading(&self) -> Option<&Heading> {
        self.heading.as_ref()
    }

    /// The exercise entries, in order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
}

/// A week or day line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    name: String,
    span: Span,
    descriptions: Vec<Description>,
    notes: Vec<Note>,
}

impl Heading {
    pub(crate) fn new(
        name: String,
        span: Span,
        descriptions: Vec<Description>,
        notes: Vec<Note>,
    ) -> Self {
        Self {
            name,
            span,
            descriptions,
            notes,
        }
    }

    /// The rest of the line after its `#` marks and the whitespace after
    /// them, with any whitespace at its end kept.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Where the whole line is, from its indent to its end.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The descriptions written above it, in order.
    pub fn descriptions(&self) -> &[Description] {
        &self.descriptions
    }

    /// The notes written above it, in order.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }
}

/// An exercise line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    span: Span,
    header: Option<Header>,
    header_text: String,
    header_span: Span,
    sections: Vec<Section>,
    descriptions: Vec<Description>,
    notes: Vec<Note>,
}

impl Entry {
    pub(crate) fn new(
        span: Span,
        header: Option<Header>,
        header_text: String,
        header_span: Span,
        sections: Vec<Section>,
        descriptions: Vec<Description>,
        notes: Vec<Note>,
    ) -> Self {
        Self {
            span,
            header,
            header_text,
            header_span,
            sections,
            descriptions,
            notes,
        }
    }

    /// Where the whole logical line is. It ends on a later physical line
    /// than it starts when a `\` continuation or a script block joins
    /// physical lines.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The parsed header, or `None` if it has an error.
    pub fn header(&self) -> Option<&Header> {
        self.header.as_ref()
    }

    /// The header as written: everything before the first `/` that starts
    /// a section.
    pub fn header_text(&self) -> &str {
        &self.header_text
    }

    /// Where the header is.
    pub fn header_span(&self) -> Span {
        self.header_span
    }

    /// The sections after the header, in order.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The descriptions written above it, in order.
    pub fn descriptions(&self) -> &[Description] {
        &self.descriptions
    }

    /// The notes written above it, in order.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }
}

/// The text between one `/` of an exercise line and the next, or the end
/// of the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    span: Span,
    text: String,
    kind: SectionKind,
}

impl Section {
    pub(crate) fn new(span: Span, text: String, kind: SectionKind) -> Self {
        Self { span, text, kind }
    }

    /// Where the section is. The `/` before it is not included.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The section as written, without the `/` before it.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// What the section holds. [`SectionKind::Invalid`] if it has an error.
    pub fn kind(&self) -> &SectionKind {
        &self.kind
    }
}

/// A description written above a week, day or exercise line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    span: Span,
    current: bool,
    content: DescriptionContent,
}

impl Description {
    pub(crate) fn new(span: Span, current: bool, content: DescriptionContent) -> Self {
        Self {
            span,
            current,
            content,
        }
    }

    /// Where the description is: from the start of its first `//` line to
    /// the end of its last one.
    pub fn span(&self) -> Span {
        self.span
    }

    /// Whether `!` marks it as the current description.
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// What it holds.
    pub fn content(&self) -> &DescriptionContent {
        &self.content
    }
}

/// A `///` line: a private note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    span: Span,
    text: String,
}

impl Note {
    pub(crate) fn new(span: Span, text: String) -> Self {
        Self { span, text }
    }

    /// Where the whole line is.
    pub fn span(&self) -> Span {
        self.span
    }

    /// Its text, without the indent, the `///`, and one space or tab after
    /// it.
    pub fn text(&self) -> &str {
        &self.text
    }
}

fn entry(
    exercise: &ExerciseLine,
    text: &str,
    span: Span,
    mut at: impl FnMut(usize) -> Location,
    descriptions: Vec<Description>,
    notes: Vec<Note>,
) -> Entry {
    let mut span_of = |range: Range<usize>| Span::new(at(range.start), at(range.end));
    let header = exercise.header_span();
    let header_span = span_of(header.clone());
    let sections = exercise
        .sections()
        .iter()
        .map(|section| {
            let range = section.span();
            Section::new(
                span_of(range.clone()),
                text[range].to_owned(),
                section.kind().clone(),
            )
        })
        .collect();
    Entry::new(
        span,
        exercise.header().cloned(),
        text[header].to_owned(),
        header_span,
        sections,
        descriptions,
        notes,
    )
}

pub(crate) fn entry_text<'a>(
    header_text: &str,
    section_texts: impl IntoIterator<Item = &'a str>,
) -> String {
    let mut text = header_text.to_owned();
    for section_text in section_texts {
        text.push('/');
        text.push_str(section_text);
    }
    text
}

fn first_line(entry: &Entry) -> String {
    let section_texts = entry.sections.iter().map(|section| section.text.as_str());
    let mut text = entry_text(&entry.header_text, section_texts);
    if let Some(end) = text.find('\n') {
        let first = &text[..end];
        text = first.strip_suffix('\r').unwrap_or(first).to_owned();
    }
    text
}

fn descriptions(line: &Line, line_spans: &[Span]) -> Vec<Description> {
    line.annotations()
        .into_iter()
        .flat_map(Annotations::descriptions)
        .map(|description| {
            let lines = description.lines();
            let span = Span::new(line_spans[lines.start].start, line_spans[lines.end - 1].end);
            let content = description.content().clone();
            Description::new(span, description.is_current(), content)
        })
        .collect()
}

fn notes(line: &Line, line_spans: &[Span]) -> Vec<Note> {
    line.annotations()
        .into_iter()
        .flat_map(Annotations::notes)
        .map(|note| Note::new(line_spans[note.line()], note.text().to_owned()))
        .collect()
}

pub(crate) fn heading_line(marker: &str, name: &str) -> String {
    format!("{marker} {name}")
}

pub(crate) fn heading_name(text: &str) -> String {
    let marked = text.trim_start();
    marked.trim_start_matches('#').trim_start().to_owned()
}

fn last_or_push<T>(items: &mut Vec<T>, implicit: T) -> &mut T {
    if items.is_empty() {
        items.push(implicit);
    }
    let last = items.len() - 1;
    &mut items[last]
}

fn locate(locator: &mut Locator<'_>, offset: usize) -> Location {
    let (line, column) = locator.position(offset);
    let fit = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    Location::new(fit(line), fit(column))
}

fn ending_len(ending: LineEnding) -> usize {
    match ending {
        LineEnding::Eof => 0,
        LineEnding::Lf => 1,
        LineEnding::CrLf => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn program(source: &str) -> Program {
        Program::from_tree(&parse(source).tree)
    }

    type Outline<'a> = Vec<(Option<&'a str>, Vec<(Option<&'a str>, Vec<&'a str>)>)>;

    fn outline(program: &Program) -> Outline<'_> {
        program
            .weeks()
            .iter()
            .map(|week| {
                let days = week.days().iter().map(|day| {
                    let entries = day.entries().iter().map(Entry::header_text).collect();
                    (day.heading().map(Heading::name), entries)
                });
                (week.heading().map(Heading::name), days.collect())
            })
            .collect()
    }

    type Place = ((u32, u32), (u32, u32));

    fn place(span: Span) -> Place {
        let at = |location: Location| (location.line(), location.column());
        (at(span.start()), at(span.end()))
    }

    fn only_entry(program: &Program) -> &Entry {
        assert_eq!(program.weeks().len(), 1, "{program:?}");
        let days = program.weeks()[0].days();
        assert_eq!(days.len(), 1, "{program:?}");
        let entries = days[0].entries();
        assert_eq!(entries.len(), 1, "{program:?}");
        &entries[0]
    }

    fn sections(entry: &Entry) -> Vec<(Place, &str)> {
        let sections = entry.sections().iter();
        sections.map(|s| (place(s.span()), s.text())).collect()
    }

    fn text(text: &str) -> DescriptionContent {
        DescriptionContent::Text(text.to_owned())
    }

    #[test]
    fn a_program_without_headings_has_one_week_and_one_day_that_were_not_written() {
        let program = program("Hip Thrust\n\nNordic Curl\n");
        assert_eq!(
            outline(&program),
            [(None, vec![(None, vec!["Hip Thrust", "Nordic Curl"])])]
        );
    }

    #[test]
    fn a_program_without_week_day_or_exercise_lines_has_no_weeks() {
        for source in ["", "\n \n", "// Spare.\n\n/// Late."] {
            assert_eq!(program(source).weeks(), [], "{source:?}");
        }
    }

    #[test]
    fn week_and_day_lines_structure_the_program() {
        let source = "# Base\n## Push\nRing Dip\nPike Push-up\n## Pull\nChin-up\n# Peak\n## Push\nRing Dip\n";
        assert_eq!(
            outline(&program(source)),
            [
                (
                    Some("Base"),
                    vec![
                        (Some("Push"), vec!["Ring Dip", "Pike Push-up"]),
                        (Some("Pull"), vec!["Chin-up"]),
                    ]
                ),
                (Some("Peak"), vec![(Some("Push"), vec!["Ring Dip"])]),
            ]
        );
    }

    #[test]
    fn exercise_lines_before_the_first_day_line_of_a_week_get_a_day_of_their_own() {
        let source = "# Base\nRing Dip\n## Pull\nChin-up\n# Peak\nMuscle-up";
        assert_eq!(
            outline(&program(source)),
            [
                (
                    Some("Base"),
                    vec![(None, vec!["Ring Dip"]), (Some("Pull"), vec!["Chin-up"])]
                ),
                (Some("Peak"), vec![(None, vec!["Muscle-up"])]),
            ]
        );
    }

    #[test]
    fn lines_before_the_first_week_line_get_a_week_of_their_own() {
        let source = "Ring Dip\n## Pull\nChin-up\n# Peak\n## Push\nMuscle-up";
        assert_eq!(
            outline(&program(source)),
            [
                (
                    None,
                    vec![(None, vec!["Ring Dip"]), (Some("Pull"), vec!["Chin-up"])]
                ),
                (Some("Peak"), vec![(Some("Push"), vec!["Muscle-up"])]),
            ]
        );
        assert_eq!(
            outline(&program("## Pull\nChin-up")),
            [(None, vec![(Some("Pull"), vec!["Chin-up"])])]
        );
    }

    #[test]
    fn a_week_or_day_may_be_empty() {
        let source = "# Base\n# Peak\n## Push\n## Pull\nChin-up";
        assert_eq!(
            outline(&program(source)),
            [
                (Some("Base"), vec![]),
                (
                    Some("Peak"),
                    vec![(Some("Push"), vec![]), (Some("Pull"), vec!["Chin-up"])]
                ),
            ]
        );
    }

    #[test]
    fn a_heading_name_is_the_rest_of_its_line_after_the_marker_and_the_whitespace_after_it() {
        let source = "  #Base 1: (deload?) | v2! \\ {~ \n\t##  Day A, push/pull \r\n###Day B\n####\t Day C # \n## #Day D\n#   \tPeak \n# \n#";
        assert_eq!(
            outline(&program(source)),
            [
                (
                    Some("Base 1: (deload?) | v2! \\ {~ "),
                    vec![
                        (Some("Day A, push/pull "), vec![]),
                        (Some("Day B"), vec![]),
                        (Some("Day C # "), vec![]),
                        (Some("#Day D"), vec![]),
                    ]
                ),
                (Some("Peak "), vec![]),
                (Some(""), vec![]),
                (Some(""), vec![]),
            ]
        );
    }

    #[test]
    fn a_heading_keeps_its_place_descriptions_and_notes() {
        let source =
            "// Build slowly.\n/// From the coach.\n# Base\r\n//! Heavy.\n## Pull\nChin-up";
        let program = program(source);
        let week = &program.weeks()[0];
        let heading = week.heading().unwrap();
        assert_eq!(place(heading.span()), ((3, 0), (3, 6)));
        let descriptions: Vec<_> = heading
            .descriptions()
            .iter()
            .map(|d| (place(d.span()), d.is_current(), d.content()))
            .collect();
        assert_eq!(
            descriptions,
            [(((1, 0), (1, 16)), false, &text("Build slowly."))]
        );
        let notes: Vec<_> = heading
            .notes()
            .iter()
            .map(|note| (place(note.span()), note.text()))
            .collect();
        assert_eq!(notes, [(((2, 0), (2, 19)), "From the coach.")]);

        let day = week.days()[0].heading().unwrap();
        assert_eq!(place(day.span()), ((5, 0), (5, 7)));
        let description = &day.descriptions()[0];
        assert_eq!(
            (place(description.span()), description.is_current()),
            (((4, 0), (4, 10)), true)
        );
        assert_eq!(day.notes(), []);
    }

    #[test]
    fn a_description_spans_every_line_it_joins() {
        let source = "// Deload.\n/// Ask first.\n\n// Go easy.\n# Base\n// Drive.\n//   Stay low.\nSled Push";
        let program = program(source);
        let week = &program.weeks()[0];
        let heading = week.heading().unwrap();
        let description = &heading.descriptions()[0];
        assert_eq!(place(description.span()), ((1, 0), (4, 11)));
        assert_eq!(description.content(), &text("Deload. Go easy."));
        assert_eq!(place(heading.notes()[0].span()), ((2, 0), (2, 14)));
        let entry = &week.days()[0].entries()[0];
        let description = &entry.descriptions()[0];
        assert_eq!(place(description.span()), ((6, 0), (7, 14)));
        assert_eq!(description.content(), &text("Drive.\n  Stay low."));
    }

    #[test]
    fn an_entry_keeps_its_header_sections_descriptions_and_notes() {
        let source = "// Push hard.\n/// Felt easy.\nSled Push, harness / 3x8 / 90s / ...Prowler";
        let parse = parse(source);
        assert_eq!(parse.errors, []);
        let program = Program::from_tree(&parse.tree);
        let entry = only_entry(&program);
        assert_eq!(place(entry.span()), ((3, 0), (3, 43)));
        let header = entry.header().unwrap();
        assert_eq!(
            (header.variants()[0].name(), header.equipment()),
            ("Sled Push", Some("harness"))
        );
        assert_eq!(entry.header_text(), "Sled Push, harness ");
        assert_eq!(place(entry.header_span()), ((3, 0), (3, 19)));
        assert_eq!(
            sections(entry),
            [
                (((3, 20), (3, 25)), " 3x8 "),
                (((3, 26), (3, 31)), " 90s "),
                (((3, 32), (3, 43)), " ...Prowler"),
            ]
        );
        let kinds: Vec<_> = entry.sections().iter().map(Section::kind).collect();
        assert!(matches!(kinds[0], SectionKind::Sets(_)));
        assert!(matches!(kinds[1], SectionKind::Overrides(_)));
        assert!(matches!(kinds[2], SectionKind::Reuse(_)));
        let description = &entry.descriptions()[0];
        assert_eq!(
            (place(description.span()), description.content()),
            (((1, 0), (1, 13)), &text("Push hard."))
        );
        let note = &entry.notes()[0];
        assert_eq!(
            (place(note.span()), note.text()),
            (((2, 0), (2, 14)), "Felt easy.")
        );
    }

    #[test]
    fn an_entry_with_errors_keeps_its_text_and_the_errors_stay_in_the_parse() {
        let source = "Sled | / 3x8 / 3X8";
        let parse = parse(source);
        let found: Vec<_> = parse.errors.iter().map(|e| e.found.as_str()).collect();
        assert_eq!(found, ["/", "X8"]);
        let program = Program::from_tree(&parse.tree);
        let entry = only_entry(&program);
        assert_eq!(entry.header(), None);
        assert_eq!(entry.header_text(), "Sled | ");
        assert_eq!(
            sections(entry),
            [(((1, 8), (1, 13)), " 3x8 "), (((1, 14), (1, 18)), " 3X8")]
        );
        assert!(matches!(entry.sections()[0].kind(), SectionKind::Sets(_)));
        assert_eq!(entry.sections()[1].kind(), &SectionKind::Invalid);
    }

    #[test]
    fn an_entry_over_several_physical_lines_ends_on_its_last_one() {
        let source = "# Base\r\nSled Push / 3x8 \\\r\n  / 90s\nFarmer Walk / update: custom() {~\n  laps += 1\n~} / 2x9\n";
        let parse = parse(source);
        assert_eq!(parse.errors, []);
        let program = Program::from_tree(&parse.tree);
        let week = &program.weeks()[0];
        assert_eq!(place(week.heading().unwrap().span()), ((1, 0), (1, 6)));
        let entries = week.days()[0].entries();
        assert_eq!(entries.len(), 2);
        let (sled, farmer) = (&entries[0], &entries[1]);
        assert_eq!(place(sled.span()), ((2, 0), (3, 7)));
        assert_eq!(place(sled.header_span()), ((2, 0), (2, 10)));
        assert_eq!(
            sections(sled),
            [
                (((2, 11), (3, 2)), " 3x8 \\\r\n  "),
                (((3, 3), (3, 7)), " 90s")
            ]
        );
        assert_eq!(place(farmer.span()), ((4, 0), (6, 8)));
        assert_eq!(place(farmer.header_span()), ((4, 0), (4, 12)));
        assert_eq!(
            sections(farmer),
            [
                (((4, 13), (6, 3)), " update: custom() {~\n  laps += 1\n~} "),
                (((6, 4), (6, 8)), " 2x9"),
            ]
        );
    }

    #[test]
    fn a_continuation_onto_a_blank_line_ends_the_entry_at_the_start_of_the_next_line() {
        let source = "Row / 2x9 \\\n\n# Base";
        let program = program(source);
        assert_eq!(
            outline(&program),
            [(None, vec![(None, vec!["Row "])]), (Some("Base"), vec![])]
        );
        let row = &program.weeks()[0].days()[0].entries()[0];
        assert_eq!(place(row.span()), ((1, 0), (2, 0)));
        assert_eq!(sections(row), [(((1, 5), (2, 0)), " 2x9 \\\n")]);
        assert_eq!(
            place(program.weeks()[1].heading().unwrap().span()),
            ((3, 0), (3, 6))
        );
    }

    #[test]
    fn an_unclosed_script_block_runs_the_entry_to_the_end_of_the_source() {
        let source = "Drag / 2x9 / tempo: {~ x\nmore\n";
        let parse = parse(source);
        assert_eq!(parse.errors.len(), 1);
        let program = Program::from_tree(&parse.tree);
        let entry = only_entry(&program);
        assert_eq!(place(entry.span()), ((1, 0), (2, 4)));
        assert_eq!(
            sections(entry),
            [
                (((1, 6), (1, 11)), " 2x9 "),
                (((1, 12), (2, 4)), " tempo: {~ x\nmore")
            ]
        );
        assert_eq!(entry.sections()[1].kind(), &SectionKind::Invalid);
    }

    #[test]
    fn columns_count_utf16_code_units_as_diagnostics_do() {
        let source = "// Pull the 🛷.\n# Wëek 🛷 1\nDrag 🛷 / 2x9 / ;";
        let parse = parse(source);
        assert_eq!(parse.errors.len(), 1, "{:?}", parse.errors);
        let error = &parse.errors[0];
        assert_eq!(
            (error.line, error.column, error.found.as_str()),
            (3, 16, ";")
        );
        let program = Program::from_tree(&parse.tree);
        let week = &program.weeks()[0];
        let heading = week.heading().unwrap();
        assert_eq!(heading.name(), "Wëek 🛷 1");
        assert_eq!(place(heading.span()), ((2, 0), (2, 11)));
        assert_eq!(place(heading.descriptions()[0].span()), ((1, 0), (1, 15)));
        let entry = &week.days()[0].entries()[0];
        assert_eq!(place(entry.span()), ((3, 0), (3, 17)));
        assert_eq!(place(entry.header_span()), ((3, 0), (3, 8)));
        assert_eq!(
            sections(entry),
            [(((3, 9), (3, 14)), " 2x9 "), (((3, 15), (3, 17)), " ;")]
        );
    }

    #[test]
    fn every_span_of_every_short_program_reads_back_its_text() {
        let pieces = [
            "# Wëek 🛷",
            "## Day\r",
            "/// n",
            "// d",
            "",
            "Sled 🛷 / 3x8 \\",
            "Farmer / update: custom() {~\n~}",
            "Plank",
        ];
        let mut source = String::new();
        for len in 0..=4 {
            for mut n in 0..pieces.len().pow(len) {
                source.clear();
                for _ in 0..len {
                    source.push_str(pieces[n % pieces.len()]);
                    source.push('\n');
                    n /= pieces.len();
                }
                check_program(&source);
            }
        }
    }

    fn check_program(source: &str) {
        let parse = parse(source);
        let program = Program::from_tree(&parse.tree);
        let lines = parse.tree.lines();
        let kinds =
            |wanted: &[LineKind]| lines.iter().filter(|l| wanted.contains(&l.kind())).count();
        let weeks = program.weeks();
        let days: Vec<_> = weeks.iter().flat_map(Week::days).collect();
        let entries: Vec<_> = days.iter().flat_map(|day| day.entries()).collect();
        let week_headings = weeks.iter().filter_map(Week::heading);
        let headings: Vec<_> = week_headings
            .chain(days.iter().filter_map(|day| day.heading()))
            .collect();
        assert_eq!(entries.len(), kinds(&[LineKind::Exercise]), "{source:?}");
        assert_eq!(
            headings.len(),
            kinds(&[LineKind::Week, LineKind::Day]),
            "{source:?}"
        );
        for heading in headings {
            let written = text_at(source, heading.span());
            assert!(written.trim_start().starts_with('#'), "{source:?}");
            assert!(written.ends_with(heading.name()), "{source:?}");
            check_annotations(source, heading.descriptions(), heading.notes());
        }
        for entry in entries {
            let mut joined = entry.header_text().to_owned();
            assert_eq!(text_at(source, entry.header_span()), joined, "{source:?}");
            for section in entry.sections() {
                assert_eq!(
                    text_at(source, section.span()),
                    section.text(),
                    "{source:?}"
                );
                joined = format!("{joined}/{}", section.text());
            }
            assert_eq!(text_at(source, entry.span()), joined, "{source:?}");
            check_annotations(source, entry.descriptions(), entry.notes());
        }
    }

    fn check_annotations(source: &str, descriptions: &[Description], notes: &[Note]) {
        for description in descriptions {
            let written = text_at(source, description.span());
            assert!(written.trim_start().starts_with("//"), "{source:?}");
        }
        for note in notes {
            let written = text_at(source, note.span());
            assert!(written.trim_start().starts_with("///"), "{source:?}");
            assert!(written.ends_with(note.text()), "{source:?}");
        }
    }

    fn text_at(source: &str, span: Span) -> &str {
        &source[offset_of(source, span.start())..offset_of(source, span.end())]
    }

    fn offset_of(source: &str, location: Location) -> usize {
        let line = usize::try_from(location.line()).unwrap() - 1;
        let start: usize = source.split_inclusive('\n').take(line).map(str::len).sum();
        let physical = source[start..].split('\n').next().unwrap();
        let column = usize::try_from(location.column()).unwrap();
        start + crate::exercise::tests::byte_at_column(physical, column)
    }

    fn structure_errors(source: &str) -> Vec<Diagnostic> {
        let parse = parse(source);
        assert_eq!(parse.errors, [], "{source:?}");
        Program::from_tree(&parse.tree).structure_errors()
    }

    fn no_day_line(line: usize, found: &str) -> Diagnostic {
        Diagnostic {
            line,
            column: 0,
            found: found.to_owned(),
            expected: ProgramExpected::DayLine.into(),
            week: None,
        }
    }

    #[test]
    fn a_program_without_headings_needs_a_day_line_above_its_first_exercise_line() {
        assert_eq!(
            structure_errors(
                "Sled Push / 3x8
"
            ),
            [no_day_line(1, "Sled Push / 3x8")]
        );
        assert_eq!(
            structure_errors(
                "/// Easy week.

Bear Crawl / 2x20
// Low hips.
Sled Pull
"
            ),
            [no_day_line(3, "Bear Crawl / 2x20")]
        );
    }

    #[test]
    fn exercise_lines_before_the_first_heading_need_a_day_line() {
        let source = "// Warm up.
Jump Squat
Broad Jump

# Block A
## Mon
Box Jump";
        assert_eq!(structure_errors(source), [no_day_line(2, "Jump Squat")]);
        assert_eq!(
            structure_errors(
                "Jump Squat
## Mon
Box Jump"
            ),
            [no_day_line(1, "Jump Squat"), no_week_line(2, "## Mon")]
        );
    }

    #[test]
    fn exercise_lines_before_the_first_day_line_of_each_week_need_one() {
        let source = "Skip
# Block A
Hop
Bound
## Mon
Sprint
# Block B
## Tue
Jog
# Block C

Crawl
## Wed
Walk";
        assert_eq!(
            structure_errors(source),
            [
                no_day_line(1, "Skip"),
                no_day_line(3, "Hop"),
                no_day_line(12, "Crawl")
            ]
        );
    }

    fn no_week_line(line: usize, found: &str) -> Diagnostic {
        Diagnostic {
            line,
            column: 0,
            found: found.to_owned(),
            expected: ProgramExpected::WeekLine.into(),
            week: None,
        }
    }

    #[test]
    fn a_day_line_needs_a_week_line_above_it() {
        assert_eq!(structure_errors("## Mon\nRow"), [no_week_line(1, "## Mon")]);
        let source = "\n## Mon\nRow\n## Tue\n# Block A\n## Tue\nDip";
        assert_eq!(structure_errors(source), [no_week_line(2, "## Mon")]);
    }

    #[test]
    fn exercise_and_day_lines_before_the_first_week_line_each_get_their_error() {
        let source = "Plank\n  ###Mon \nRow\n# Block A\nCurl";
        let program = program(source);
        let errors = program.structure_errors();
        assert_eq!(
            errors,
            [
                no_day_line(1, "Plank"),
                no_week_line(2, "## Mon "),
                no_day_line(5, "Curl")
            ]
        );
        let read = Program::from_json(&program.to_json()).unwrap();
        assert_eq!(read.structure_errors(), errors);
    }

    #[test]
    fn a_program_with_a_day_line_above_every_exercise_line_has_no_structure_errors() {
        let source = "# Block A
## Mon
Row
## Tue

Dip
# Block B
## Mon
// Slow.
Row
# Block C
";
        assert_eq!(structure_errors(source), []);
        assert_eq!(structure_errors(""), []);
    }

    #[test]
    fn the_missing_day_line_is_at_column_0_with_the_first_physical_line_of_the_entry() {
        let source = "# Block A\r\n  Curl / 3x8 \\\r\n  / 60s\r\n## Mon\r\nRow";
        assert_eq!(
            structure_errors(source),
            [no_day_line(2, "  Curl / 3x8 \\")]
        );
    }

    #[test]
    fn a_program_read_back_from_json_has_the_same_structure_errors() {
        let source = "Plank\n# Block A\r\n\t Curl / 3x8 \\\r\n  / 60s\r\n## Mon\nRow\n# Block B\n## Tue\nDip";
        let program = program(source);
        let errors = program.structure_errors();
        assert_eq!(
            errors,
            [no_day_line(1, "Plank"), no_day_line(3, "\t Curl / 3x8 \\")]
        );
        let read = Program::from_json(&program.to_json()).unwrap();
        assert_eq!(read.structure_errors(), errors);
    }

    #[test]
    fn descriptions_and_notes_that_attach_to_nothing_are_left_out() {
        let program = program("Ring Dip\n// Spare.\n/// Late.\n");
        let entry = only_entry(&program);
        assert_eq!((entry.descriptions(), entry.notes()), (&[][..], &[][..]));
    }
}
