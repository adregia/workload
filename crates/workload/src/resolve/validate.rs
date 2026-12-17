//! Validates written values across a program: RPE bounds, set label lengths,
//! linear progression attempts needed, and set list and warmup sizes.
//!
//! # Rules
//!
//! - Valid RPE values fall between 0 and 10 inclusive. Any larger value is
//!   reported as an error at its `@`, quoting from `@` through the end of the
//!   number; negative values are already rejected by the parser. (Our own
//!   choice for the bounds.)
//!   **(pending)** Which RPE values upstream accepts.
//! - **(doc)** A set label may contain at most 8 characters. Longer labels are
//!   reported as errors at their opening `(`, quoting the parenthesized label
//!   as written. Length is measured in Unicode scalar values between the
//!   parentheses as written. (Our own choice for how to count.)
//!   **(pending)** How upstream measures label length.
//! - **(doc)** The attempts count in `lp` must be at least 1; specifying 0 is
//!   reported as an error at the written number.
//! - A set list or warmup may contain at most 1000 sets: the sum of its group
//!   counts can't exceed 1000 (ignoring any second `count x reps`). Exceeding
//!   this limit is reported as an error at the section's first character that
//!   isn't whitespace or a line continuation, quoting the section's first line
//!   as written. (Our own choice, so that counts such as `4294967295x8` remain
//!   bounded when expanded.)
//!   **(pending)** How many sets upstream accepts.
//! - Labels are validated in set lists, section-wide overrides, and warmups,
//!   while RPEs are validated in set lists and section-wide overrides. Invalid
//!   values are reported even when overridden by a section-wide value. (Our
//!   own choice.)
//! - Every exercise line is validated regardless of whether it's placed or
//!   marked as a template. Each diagnostic is reported once at its written
//!   location without a week number, since it reflects a literal value rather
//!   than a week-specific resolution error. A diagnostic's `found` snippet is
//!   truncated at the end of its physical line. (Our own choice.)

use super::sets::MAX_SETS;
use super::{ResolveExpected, first_line, section_error, widen};
use crate::diagnostic::{Diagnostic, Locator};
use crate::model::{Day, Entry, Program, Section, Week};
use crate::scan::{Nesting, is_whitespace_or_continuation};
use crate::{
    LinearProgression, Modifier, Progress, PropertyValue, Rpe, SectionKind, SetGroup, SetList,
};

pub(super) fn written_values(program: &Program, errors: &mut Vec<Diagnostic>) {
    let entries = program
        .weeks()
        .iter()
        .flat_map(Week::days)
        .flat_map(Day::entries);
    for section in entries.flat_map(Entry::sections) {
        match section.kind() {
            SectionKind::Sets(list) => set_list(section, list, errors),
            SectionKind::Overrides(values) => modifiers(section, values.modifiers().iter(), errors),
            SectionKind::Property(property) => match property.value() {
                PropertyValue::Warmup(Some(list)) => set_list(section, list, errors),
                PropertyValue::Progress(Progress::Linear(lp)) => {
                    attempts_needed(section, lp, errors);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

fn set_list(section: &Section, list: &SetList, errors: &mut Vec<Diagnostic>) {
    let groups = list.groups().iter();
    let count: u64 = groups.map(|group| u64::from(group.count())).sum();
    if count > u64::from(MAX_SETS) {
        errors.push(section_error(section, ResolveExpected::FewerSets, None));
    }
    modifiers(
        section,
        list.groups().iter().flat_map(SetGroup::modifiers),
        errors,
    );
}

fn modifiers<'a>(
    section: &Section,
    modifiers: impl Iterator<Item = &'a Modifier> + Clone,
    errors: &mut Vec<Diagnostic>,
) {
    let mut rpes = modifiers.clone().filter_map(|modifier| match modifier {
        Modifier::Rpe(rpe) => Some(rpe),
        _ => None,
    });
    let mut labels = modifiers.filter_map(|modifier| match modifier {
        Modifier::Label(label) => Some(label),
        _ => None,
    });
    let text = section.text();
    let mut locator = Locator::new(text);
    let outside = Nesting::new(text, 0, text.len()).filter(|nested| nested.depth_before == 0);
    for nested in outside {
        let at = nested.at;
        let (end, expected) = match nested.byte {
            b'@' => match rpes.next() {
                Some(rpe) if !is_in_range(rpe) => {
                    (rpe_end(text, at, rpe), ResolveExpected::RpeInRange)
                }
                _ => continue,
            },
            b'(' => match labels.next() {
                Some(label) if label.chars().count() > 8 => {
                    (at + label.len() + 2, ResolveExpected::ShorterSetLabel)
                }
                _ => continue,
            },
            _ => continue,
        };
        errors.push(error(section, &mut locator, at, &text[at..end], expected));
    }
}

fn is_in_range(rpe: &Rpe) -> bool {
    let value = rpe.value().as_str();
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let whole = whole.trim_start_matches('0');
    whole.len() < 2 || whole == "10" && fraction.bytes().all(|digit| digit == b'0')
}

fn rpe_end(text: &str, at: usize, rpe: &Rpe) -> usize {
    let number = text[at + 1..].trim_start_matches(is_whitespace_or_continuation);
    text.len() - number.len() + rpe.value().as_str().len()
}

fn attempts_needed(section: &Section, lp: &LinearProgression, errors: &mut Vec<Diagnostic>) {
    if lp.attempts_needed() != Some(0) {
        return;
    }
    let text = section.text();
    let after_comma = text.find(',').map_or(text.len(), |comma| comma + 1);
    let number = text[after_comma..].trim_start_matches(is_whitespace_or_continuation);
    let digits = number
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(number.len());
    let at = text.len() - number.len();
    let expected = ResolveExpected::AttemptsNeeded;
    let mut locator = Locator::new(text);
    errors.push(error(
        section,
        &mut locator,
        at,
        &number[..digits],
        expected,
    ));
}

fn error(
    section: &Section,
    locator: &mut Locator<'_>,
    at: usize,
    found: &str,
    expected: ResolveExpected,
) -> Diagnostic {
    let (line, column) = locator.position(at);
    let start = section.span().start();
    let column = if line == 1 {
        widen(start.column()).saturating_add(column)
    } else {
        column
    };
    Diagnostic {
        line: widen(start.line()).saturating_add(line - 1),
        column,
        found: first_line(found).to_owned(),
        expected: expected.into(),
        week: None,
    }
}

#[cfg(test)]
mod tests {
    use crate::ResolveExpected::{AttemptsNeeded, FewerSets, RpeInRange, ShorterSetLabel};
    use crate::resolve::tests::{error_as_written, errors_except_unknown_names};

    #[test]
    fn an_rpe_above_10_is_an_error_at_its_at_sign_with_the_text_to_the_end_of_its_number() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / 3x5 @10 / 2x2 @ 10.5+ / 1x1@11, 1x2 @0 / @00010.000\n\
                      Log Press / 1x1 @9.99 / @010.01 / 1x1 @ 7 @99\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_as_written(3, 25, "@ 10.5", RpeInRange),
                error_as_written(3, 38, "@11", RpeInRange),
                error_as_written(4, 24, "@010.01", RpeInRange),
                error_as_written(4, 42, "@99", RpeInRange),
            ]
        );
    }

    #[test]
    fn a_set_label_longer_than_8_characters_is_an_error_at_its_parenthesis() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / 3x5 (12345678) / 1x1 (123456789) / (ÉÉÉÉÉÉÉÉ)\n\
                      Log Press / 1x1 (🛷🛷🛷🛷🛷🛷🛷🛷🛷) (ab(cd)efgh) / warmup: 1x5 (warmup set)\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_as_written(3, 32, "(123456789)", ShorterSetLabel),
                error_as_written(4, 16, "(🛷🛷🛷🛷🛷🛷🛷🛷🛷)", ShorterSetLabel),
                error_as_written(4, 37, "(ab(cd)efgh)", ShorterSetLabel),
                error_as_written(4, 64, "(warmup set)", ShorterSetLabel),
            ]
        );
    }

    #[test]
    fn a_label_across_physical_lines_is_found_on_its_own_line_and_cut_there() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / 3x5 (long label{~\n~}) (a{~\n~}) (123456789)\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_as_written(3, 15, "(long label{~", ShorterSetLabel),
                error_as_written(5, 4, "(123456789)", ShorterSetLabel),
            ]
        );
    }

    #[test]
    fn a_value_is_checked_even_where_a_section_wide_value_overrides_it() {
        let source = "# Base\n## Heavy\nKeg Load / 3x5 @12 (overridden) / @8 (top set)\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_as_written(3, 15, "@12", RpeInRange),
                error_as_written(3, 19, "(overridden)", ShorterSetLabel),
            ]
        );
    }

    #[test]
    fn attempts_needed_of_0_are_an_error_at_the_number() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / progress: lp(5lb, 0)\n\
                      Log Press / progress: lp( 2.5kg ,  00 , 1)\n\
                      Yoke Walk / progress: lp(5lb, 1)\n\
                      Sled Drag / progress: lp(5lb)\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_as_written(3, 29, "0", AttemptsNeeded),
                error_as_written(4, 35, "00", AttemptsNeeded),
            ]
        );
    }

    #[test]
    fn a_set_list_or_warmup_of_more_than_1000_sets_is_an_error_at_the_section() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / 1000x5 / !999x1, 2x3 4x4 / warmup: 1x5, 4294967295x1\n\
                      Log Press /  600x1 (a{~\n~}), 600x1\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_as_written(3, 20, "!999x1, 2x3 4x4", FewerSets),
                error_as_written(3, 38, "warmup: 1x5, 4294967295x1", FewerSets),
                error_as_written(4, 13, "600x1 (a{~", FewerSets),
            ]
        );
    }

    #[test]
    fn every_line_is_checked_once_where_it_is_written_whatever_its_week() {
        let source = "Atlas Stone / 3x3 @11\n\
                      # Base\n## Heavy\n\
                      Keg Load [1-3] / 3x5 (123456789)\n\
                      Base Pattern / used: none / progress: lp(5lb, 0)\n\
                      Log Press / ...Keg Load\n\
                      # Build\n## Heavy\n# Peak\n## Heavy\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_as_written(1, 18, "@11", RpeInRange),
                error_as_written(4, 21, "(123456789)", ShorterSetLabel),
                error_as_written(5, 46, "0", AttemptsNeeded),
            ]
        );
    }
}
