//! Represents a program as written: weeks, days, and exercise entries built
//! from the lines of a [`Tree`], along with source spans for each element.
//!
//! # Rules
//!
//! - **(doc)** A week line starts a week, and a day line starts a day within
//!   the current week. An exercise line becomes an entry in the current day, so
//!   a week line implicitly ends the previous day.
//! - **(observed)** An exercise line requires a preceding day line
//!   in the same week; otherwise, upstream reports an error at the start of the
//!   exercise line. This applies to:
//!   - a program with no week or day lines at all (error at line 1, column 0);
//!   - an exercise line preceding the first heading;
//!   - an exercise line between a week line and that week's first day line.
//!
//!   This observation overrides the documentation, which describes a program
//!   without headings as valid.
//! - **(observed)** A day line requires a preceding week line;
//!   otherwise, upstream reports an error at the start of the day line rather
//!   than on any exercise lines beneath it.
//! - [`Program::structure_errors`] reports both structural errors, whereas
//!   [`parse`](crate::parse) reports neither.
//! - The model still retains those misplaced lines: an exercise line without a
//!   preceding day line in its week is placed in an implicit day, and a day
//!   line without a preceding week line is placed in an implicit week. Both
//!   have `None` as their heading. Consequently, a program with no headings
//!   consists of a single implicit week containing a single implicit day. (Our
//!   own choice.)
//! - **(observed)** An implicit day (whose heading is
//!   `None`) produces one error on the line where its first entry begins, at
//!   the first character after the line's indentation. Its `found` text is
//!   the first physical line of that entry without the indentation. Later
//!   exercise lines of the same implicit day produce no error.
//! - **(observed)** An implicit week (whose heading is
//!   `None`) produces one error at its first explicit day line, if present,
//!   at the first character after the line's indentation. Later day lines of
//!   the same implicit week produce no error. Its `found` text is `##`,
//!   followed by a space and that day's name unless the name is empty,
//!   matching how [`Program::from_json`] reconstructs a day line. (Our own
//!   choice for `found`.)
//! - Structural errors are emitted in source order. Because
//!   [`Program::structure_errors`] inspects only the program model, it produces
//!   identical diagnostics for programs built via [`Program::from_tree`] and
//!   those decoded via [`Program::from_json`].
//! - **(observed)** A week with no day or exercise lines and a day
//!   with no exercise lines are both valid; such a week has no days, and such a
//!   day has no entries. A program without any week, day, or exercise lines has
//!   no weeks. (Our own choice for how they are held.)
//! - **(observed)** The text following a week or day marker forms its name, and
//!   punctuation is permitted. Leading whitespace may precede the marker, and
//!   no space is required after it.
//! - **(observed)** The week marker is `#`. The day marker is `##`
//!   plus any immediately contiguous `#` characters, so `###Day B` and
//!   `####Day B` are both named `Day B`. All whitespace immediately after the
//!   marker is trimmed from the start of the name (so `#   Base` is named
//!   `Base`). Any `#` following that whitespace is part of the name rather than
//!   the marker (so `## #Day B` is named `#Day B`).
//! - **(observed)** Trailing whitespace isn't part of a name.
//! - **(doc)** A description attaches to the heading or entry of the week, day,
//!   or exercise line below it, and notes follow the same rule. (Our own choice
//!   for notes.) See the annotation module for attachment rules. Unattached
//!   descriptions and notes are discarded. (Our own choice.)
//! - **(observed)** A [`Span`] uses 1-based line numbers and 0-based columns in
//!   UTF-16 code units, matching diagnostics. End positions are exclusive, and
//!   a line's span excludes its trailing line ending. (Our own choice for these
//!   two.)
//! - A valid [`LineKind::FrontMatter`] block (accepted in
//!   [`ParseMode::Extended`](crate::ParseMode::Extended)) is stored on
//!   [`Program::front_matter`] as a [`FrontMatter`] carrying its source span
//!   and raw UTF-8 body. Rejected or unclosed front matter leaves
//!   [`Program::front_matter`] as `None`. (Our own choice.)

pub(crate) mod json;

pub use json::JsonError;

use std::fmt;
use std::ops::Range;

use crate::annotation::Annotations;
use crate::diagnostic::Locator;
use crate::scan::{Trimmed, utf16_len};
use crate::{
    DescriptionContent, Diagnostic, ExerciseLine, Header, Line, LineEnding, LineKind, ParseMode,
    SectionKind, Tree,
};

/// Structural elements expected by the program model when an error occurs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramExpected {
    /// A day line preceding an exercise line within the same week.
    DayLine,
    /// A week line preceding a day line.
    WeekLine,
}

crate::diagnostic::codes! {
    /// The stable code that [`Expected::code`](crate::Expected::code) returns
    /// for this expectation, such as `program.day-line`.
    ProgramExpected {
        DayLine => "program.day-line",
        WeekLine => "program.week-line",
    }
}

impl fmt::Display for ProgramExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DayLine => "a day line above the exercise line, in the same week",
            Self::WeekLine => "a week line above the day line",
        })
    }
}

/// A position in the source text.
///
/// Any line or column exceeding `u32::MAX` (possible only in sources larger
/// than 4 GiB) saturates at `u32::MAX`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    line: u32,
    column: u32,
}

impl Location {
    pub(crate) fn new(line: u32, column: u32) -> Self {
        Self { line, column }
    }

    /// The 1-based physical line number.
    pub fn line(&self) -> u32 {
        self.line
    }

    /// The 0-based column offset in UTF-16 code units, matching [`Diagnostic`].
    pub fn column(&self) -> u32 {
        self.column
    }
}

/// A half-open range locating a program element in the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    start: Location,
    end: Location,
}

impl Span {
    pub(crate) fn new(start: Location, end: Location) -> Self {
        Self { start, end }
    }

    /// The starting location of the element (inclusive).
    pub fn start(&self) -> Location {
        self.start
    }

    /// The ending location of the element (exclusive, immediately after its
    /// last character).
    pub fn end(&self) -> Location {
        self.end
    }
}

/// Opaque document metadata enclosed between leading `---` fence lines in
/// extended mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMatter {
    span: Span,
    text: String,
}

impl FrontMatter {
    pub(crate) fn new(span: Span, text: String) -> Self {
        Self { span, text }
    }

    /// The span covering the front matter block from its opening `---` to the
    /// end of its closing `---` line, excluding its trailing line ending.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The raw UTF-8 text between the opening and closing `---` fence lines,
    /// preserving line breaks verbatim. Empty when the closing fence
    /// immediately follows the opening fence.
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// A program as written, before repeats and reuse are resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    front_matter: Option<FrontMatter>,
    weeks: Vec<Week>,
}

impl Program {
    pub(crate) fn new(front_matter: Option<FrontMatter>, weeks: Vec<Week>) -> Self {
        Self {
            front_matter,
            weeks,
        }
    }

    /// Parses program text into its model, along with its syntax and structure
    /// errors in source order. The model is returned even when there are errors.
    /// Where a syntax error and a structure error share a position, the syntax
    /// error comes first.
    pub fn parse(source: &str, mode: ParseMode) -> (Self, Vec<Diagnostic>) {
        let parse = crate::parse_with_mode(source, mode);
        let program = Self::from_tree(&parse.tree);
        let mut errors = parse.errors;
        errors.extend(program.structure_errors());
        errors.sort_by_key(|error| (error.line, error.column));
        (program, errors)
    }

    /// Builds a program model from the lines of a parsed syntax tree. Syntax
    /// errors remain in [`Parse::errors`](crate::Parse::errors); any header or
    /// section with a syntax error is retained with its raw text and no parsed
    /// value.
    pub fn from_tree(tree: &Tree) -> Self {
        let source = tree.to_string();
        let mut locator = Locator::new(&source);
        let mut line_spans = Vec::with_capacity(tree.lines().len());
        let mut front_matter = None;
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
                LineKind::FrontMatter => {
                    if let Some(body) = line.front_matter() {
                        front_matter = Some(FrontMatter::new(span, body.to_owned()));
                    }
                }
                LineKind::Week => {
                    let span = heading_span(text, span);
                    let heading = Heading::new(heading_name(text), span, descriptions, notes);
                    weeks.push(Week::new(Some(heading), Vec::new()));
                }
                LineKind::Day => {
                    let span = heading_span(text, span);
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
        Self::new(front_matter, weeks)
    }

    /// The document's front matter block, when parsed in extended mode and
    /// properly closed.
    pub fn front_matter(&self) -> Option<&FrontMatter> {
        self.front_matter.as_ref()
    }

    /// The weeks of the program, in source order.
    pub fn weeks(&self) -> &[Week] {
        &self.weeks
    }

    /// Structural diagnostics for misplaced lines, in source order: one for
    /// each implicit day (reported at its first entry) and one for an implicit
    /// week (reported at its first day line). See the module documentation for
    /// full rules.
    pub fn structure_errors(&self) -> Vec<Diagnostic> {
        let weeks = self.weeks.iter();
        weeks.flat_map(Week::structure_errors).collect()
    }
}

fn structure_error(start: Location, found: String, expected: ProgramExpected) -> Diagnostic {
    Diagnostic {
        line: usize::try_from(start.line).unwrap_or(usize::MAX),
        column: usize::try_from(start.column).unwrap_or(usize::MAX),
        found,
        expected: expected.into(),
        week: None,
    }
}

/// A week within a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Week {
    heading: Option<Heading>,
    days: Vec<Day>,
}

impl Week {
    fn structure_errors(&self) -> impl Iterator<Item = Diagnostic> + '_ {
        let unwritten_days = self.days.iter().filter(|day| day.heading.is_none());
        let first_entries = unwritten_days.filter_map(|day| day.entries.first());
        let no_day_line = first_entries.map(|entry| {
            let line = first_line(entry);
            let found = line.after_spaces();
            let indent = utf16_len(&line[..line.len() - found.len()]);
            let mut start = entry.span.start;
            start.column = start
                .column
                .saturating_add(u32::try_from(indent).unwrap_or(u32::MAX));
            structure_error(start, found.to_owned(), ProgramExpected::DayLine)
        });
        let first_day_line = self.days.iter().find_map(Day::heading);
        let no_week_line = first_day_line
            .filter(|_| self.heading.is_none())
            .map(|day| {
                let found = heading_line("##", &day.name);
                structure_error(day.span.start, found, ProgramExpected::WeekLine)
            });
        no_day_line.chain(no_week_line)
    }

    pub(crate) fn new(heading: Option<Heading>, days: Vec<Day>) -> Self {
        Self { heading, days }
    }

    /// The week's heading, or `None` for an implicit week containing lines that
    /// precede the first week line.
    pub fn heading(&self) -> Option<&Heading> {
        self.heading.as_ref()
    }

    /// The days in this week, in source order.
    pub fn days(&self) -> &[Day] {
        &self.days
    }
}

/// A day within a week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    heading: Option<Heading>,
    entries: Vec<Entry>,
}

impl Day {
    pub(crate) fn new(heading: Option<Heading>, entries: Vec<Entry>) -> Self {
        Self { heading, entries }
    }

    /// The day's heading, or `None` for an implicit day containing exercise
    /// lines that precede the first day line of its week.
    pub fn heading(&self) -> Option<&Heading> {
        self.heading.as_ref()
    }

    /// The exercise entries in this day, in source order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
}

/// A parsed week or day heading line.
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

    /// The heading name: the remainder of the line after its `#` marker,
    /// without the whitespace around it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The span of the line from its `#` marker to its end, which leaves out
    /// leading indentation.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The descriptions attached above this heading, in source order.
    pub fn descriptions(&self) -> &[Description] {
        &self.descriptions
    }

    /// The private notes attached above this heading, in source order.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }
}

/// A parsed exercise line.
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

    /// The span covering the entire logical line. It extends onto subsequent
    /// physical lines when joined by `\` continuations or script blocks.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The parsed header, or `None` if it contains a syntax error.
    pub fn header(&self) -> Option<&Header> {
        self.header.as_ref()
    }

    /// The raw header text as written: everything preceding the first `/` that
    /// begins a section.
    pub fn header_text(&self) -> &str {
        &self.header_text
    }

    /// The span covering the header text.
    pub fn header_span(&self) -> Span {
        self.header_span
    }

    /// The sections following the header, in source order.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The descriptions attached above this entry, in source order.
    pub fn descriptions(&self) -> &[Description] {
        &self.descriptions
    }

    /// The private notes attached above this entry, in source order.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }
}

/// A single `/`-delimited section of an exercise line.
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

    /// The span covering the section text, excluding its leading `/`.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The raw section text as written, excluding its leading `/`.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The parsed section kind, or [`SectionKind::Invalid`] on a syntax error.
    pub fn kind(&self) -> &SectionKind {
        &self.kind
    }
}

/// A description attached above a week, day, or exercise line.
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

    /// The span covering the description, from the start of its first `//` line
    /// to the end of its last one.
    pub fn span(&self) -> Span {
        self.span
    }

    /// Whether a leading `!` marks this as the current description.
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// The parsed content of the description.
    pub fn content(&self) -> &DescriptionContent {
        &self.content
    }
}

/// A private `///` note line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    span: Span,
    text: String,
}

impl Note {
    pub(crate) fn new(span: Span, text: String) -> Self {
        Self { span, text }
    }

    /// The span covering the entire note line.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The note text, excluding leading indentation, the `///` marker, and a
    /// single following space or tab.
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
    if name.is_empty() {
        return marker.to_owned();
    }
    format!("{marker} {name}")
}

pub(crate) fn heading_name(text: &str) -> String {
    let marked = text.after_spaces();
    marked.trim_start_matches('#').unpadded().to_owned()
}

fn heading_span(text: &str, line: Span) -> Span {
    let indent = utf16_len(&text[..text.len() - text.after_spaces().len()]);
    let mut start = line.start;
    start.column = start
        .column
        .saturating_add(u32::try_from(indent).unwrap_or(u32::MAX));
    Span::new(start, line.end)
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
    fn a_heading_name_is_the_rest_of_its_line_after_the_marker_without_the_whitespace_around_it() {
        let source = "  #Base 1: (deload?) | v2! \\ {~ \n\t##  Day A, push/pull \r\n###Day B\n####\t Day C # \n## #Day D\n#   \tPeak \n# \n#";
        assert_eq!(
            outline(&program(source)),
            [
                (
                    Some("Base 1: (deload?) | v2! \\ {~"),
                    vec![
                        (Some("Day A, push/pull"), vec![]),
                        (Some("Day B"), vec![]),
                        (Some("Day C #"), vec![]),
                        (Some("#Day D"), vec![]),
                    ]
                ),
                (Some("Peak"), vec![]),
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
            (place(description.span()), description.content()),
            (((4, 0), (4, 10)), &text("! Heavy."))
        );
        assert_eq!(day.notes(), []);
    }

    #[test]
    fn a_description_spans_every_line_it_joins() {
        let source = "// Deload.\n/// Ask first.\n\n// Go easy.\n# Base\n// Drive.\n//   Stay low.\nSled Push";
        let program = program(source);
        let week = &program.weeks()[0];
        let heading = week.heading().unwrap();
        let above_heading = &heading.descriptions()[0];
        assert_eq!(place(above_heading.span()), ((1, 0), (4, 11)));
        assert_eq!(above_heading.content(), &text("Deload.\nGo easy."));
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
            (
                header.variants()[0].name(),
                header.variants()[0].equipment()
            ),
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
        assert_eq!(found, [" ", "X8"]);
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
        start + crate::testing::byte_at_column(physical, column)
    }

    fn structure_errors(source: &str) -> Vec<Diagnostic> {
        let parse = parse(source);
        assert_eq!(parse.errors, [], "{source:?}");
        Program::from_tree(&parse.tree).structure_errors()
    }

    fn no_day_line(line: usize, column: usize, found: &str) -> Diagnostic {
        Diagnostic {
            line,
            column,
            found: found.to_owned(),
            expected: ProgramExpected::DayLine.into(),
            week: None,
        }
    }

    #[test]
    fn program_text_parses_into_its_model_with_syntax_errors_before_structure_errors() {
        let source = "/ 3x8\n# Base\nSled Pull / 2x\n";
        let (program, errors) = Program::parse(source, ParseMode::Strict);
        assert_eq!(program, self::program(source));
        let errors = errors.iter().map(ToString::to_string);
        assert_eq!(
            errors.collect::<Vec<_>>(),
            [
                "line 1, column 0: expected an exercise name, found `/`",
                "line 1, column 0: expected a day line above the exercise line, in the same week, found `/ 3x8`",
                "line 3, column 0: expected a day line above the exercise line, in the same week, found `Sled Pull / 2x`",
                "line 3, column 14: expected a whole number, found the end of the line",
            ]
        );
    }

    #[test]
    fn a_program_without_headings_needs_a_day_line_above_its_first_exercise_line() {
        assert_eq!(
            structure_errors(
                "Sled Push / 3x8
"
            ),
            [no_day_line(1, 0, "Sled Push / 3x8")]
        );
        assert_eq!(
            structure_errors(
                "/// Easy week.

Bear Crawl / 2x20
// Low hips.
Sled Pull
"
            ),
            [no_day_line(3, 0, "Bear Crawl / 2x20")]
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
        assert_eq!(structure_errors(source), [no_day_line(2, 0, "Jump Squat")]);
        assert_eq!(
            structure_errors(
                "Jump Squat
## Mon
Box Jump"
            ),
            [
                no_day_line(1, 0, "Jump Squat"),
                no_week_line(2, 0, "## Mon")
            ]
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
                no_day_line(1, 0, "Skip"),
                no_day_line(3, 0, "Hop"),
                no_day_line(12, 0, "Crawl")
            ]
        );
    }

    fn no_week_line(line: usize, column: usize, found: &str) -> Diagnostic {
        Diagnostic {
            line,
            column,
            found: found.to_owned(),
            expected: ProgramExpected::WeekLine.into(),
            week: None,
        }
    }

    #[test]
    fn a_day_line_needs_a_week_line_above_it() {
        assert_eq!(
            structure_errors("## Mon\nRow"),
            [no_week_line(1, 0, "## Mon")]
        );
        let source = "\n## Mon\nRow\n## Tue\n# Block A\n## Tue\nDip";
        assert_eq!(structure_errors(source), [no_week_line(2, 0, "## Mon")]);
    }

    #[test]
    fn exercise_and_day_lines_before_the_first_week_line_each_get_their_error() {
        let source = "Plank\n  ###Mon \nRow\n# Block A\nCurl";
        let program = program(source);
        let errors = program.structure_errors();
        assert_eq!(
            errors,
            [
                no_day_line(1, 0, "Plank"),
                no_week_line(2, 2, "## Mon"),
                no_day_line(5, 0, "Curl")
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
    fn the_missing_day_line_is_at_the_first_character_of_the_first_physical_line_of_the_entry() {
        let source = "# Block A\r\n  Curl / 3x8 \\\r\n  / 60s\r\n## Mon\r\nRow";
        assert_eq!(
            structure_errors(source),
            [no_day_line(2, 2, "Curl / 3x8 \\")]
        );
    }

    #[test]
    fn a_program_read_back_from_json_has_the_same_structure_errors() {
        let source = "Plank\n# Block A\r\n\t Curl / 3x8 \\\r\n  / 60s\r\n## Mon\nRow\n# Block B\n## Tue\nDip";
        let program = program(source);
        let errors = program.structure_errors();
        assert_eq!(
            errors,
            [
                no_day_line(1, 0, "Plank"),
                no_day_line(3, 2, "Curl / 3x8 \\")
            ]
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

    #[test]
    fn front_matter_is_recorded_only_when_valid_in_extended_mode() {
        let source = "---\ntitle: Winter Block\n---\n# Base\n## Mon\nRow\n";
        let extended = crate::parse_with_mode(source, crate::ParseMode::Extended);
        assert_eq!(extended.errors, []);
        let program = Program::from_tree(&extended.tree);
        let front_matter = program.front_matter().expect("extended front matter");
        assert_eq!(front_matter.text(), "title: Winter Block\n");
        assert_eq!(
            front_matter.span(),
            Span::new(Location::new(1, 0), Location::new(3, 3))
        );
        assert_eq!(program.weeks().len(), 1);
        assert_eq!(
            program.weeks()[0].heading().unwrap().span().start().line(),
            4
        );

        let strict = crate::parse(source);
        assert_eq!(strict.errors.len(), 1);
        let strict_program = Program::from_tree(&strict.tree);
        assert_eq!(strict_program.front_matter(), None);
        assert_eq!(strict_program.weeks().len(), 1);
    }
}
