//! Validates written values across a program: set label lengths, and set
//! list and warmup sizes.
//!
//! # Rules
//!
//! - **(observed)** An RPE has no upper bound: `@11` is accepted. A negative
//!   one is already rejected by the parser.
//! - **(doc)** A set label may contain at most 8 characters. Longer labels are
//!   reported as errors at their opening `(`, quoting the parenthesized label
//!   as written.
//!   **(observed)** Length is measured in UTF-16 code units, after the
//!   whitespace just inside the parentheses is dropped, so four emoji fit and
//!   five don't.
//! - **(observed)** `lp` accepts 0 for its attempts needed, although the
//!   documentation asks for 1 or more.
//! - A set list or warmup may contain at most 1000 sets: the sum of its group
//!   counts can't exceed 1000 (ignoring any second `count x reps`). Exceeding
//!   this limit is reported as an error at the section's first character that
//!   isn't whitespace or a line continuation, quoting the section's first line
//!   as written. (Our own choice, so that counts such as `4294967295x8` remain
//!   bounded when expanded.)
//!   **(observed)** Upstream has no limit: it accepts `1001x1`, and a count
//!   such as `4294967296x8` makes it run out of memory.
//! - **(observed)** Labels are validated in set lists, section-wide
//!   sections, and warmups. Only the first label of each comma-separated part
//!   is checked, so a second label in a set group may be any length. A label
//!   that is too long is an error even where it has no effect, as on a
//!   template.
//! - Every exercise line is validated regardless of whether it's placed or
//!   marked as a template. Each diagnostic is reported once at its written
//!   location without a week number, since it reflects a literal value rather
//!   than a week-specific resolution error. A diagnostic's `found` snippet is
//!   truncated at the end of its physical line. (Our own choice.)

use std::mem;

use super::sets::MAX_SETS;
use super::{ResolveExpected, error_at, section_error};
use crate::diagnostic::Diagnostic;
use crate::model::{Day, Entry, Program, Section, Week};
use crate::scan::{Trimmed, utf16_len};
use crate::{PropertyValue, SectionKind, SetList};

const MAX_LABEL_UTF16_UNITS: usize = 8;

pub(super) fn written_values(program: &Program, errors: &mut Vec<Diagnostic>) {
    let entries = program
        .weeks()
        .iter()
        .flat_map(Week::days)
        .flat_map(Day::entries);
    for section in entries.flat_map(Entry::sections) {
        match section.kind() {
            SectionKind::Sets(list) => set_list(section, list, errors),
            SectionKind::Overrides(_) => labels(section, errors),
            SectionKind::Property(property) => {
                if let PropertyValue::Warmup(Some(list)) = property.value() {
                    set_list(section, list, errors);
                }
            }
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
    labels(section, errors);
}

/// Checks the first label of each comma-separated part of a parsed section.
/// Parentheses contain only labels there, and a label contains no
/// parenthesis.
fn labels(section: &Section, errors: &mut Vec<Diagnostic>) {
    // A section's content is on its first physical line: only whitespace may
    // follow a line continuation.
    let text = section.text();
    let start = section.span().start();
    let mut part_has_label = false;
    let mut from = 0;
    while let Some(found) = text[from..].find(['(', ',']) {
        let open = from + found;
        if text[open..].starts_with(',') {
            part_has_label = false;
            from = open + 1;
            continue;
        }
        let written = text[open..].split_inclusive(')').next().unwrap_or_default();
        from = open + written.len();
        let label = written.trim_matches(['(', ')']).between_spaces();
        let counts = !mem::replace(&mut part_has_label, true);
        if !counts || label.encode_utf16().count() <= MAX_LABEL_UTF16_UNITS {
            continue;
        }
        let column = utf16_len(&text[..open]);
        let expected = ResolveExpected::ShorterSetLabel;
        errors.push(error_at(start, column, written, expected, None));
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{check, resolved};

    #[test]
    fn an_rpe_has_no_upper_bound() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 3x5 @10 / 2x2 @10.5+ / 1x1 @11, 1x2 @0 / 1x1 @99\n",
                &["1.1 Squat | *3x5 @10 / 2x2 @10.5+ / 1x1 @11, 1x2 @0 / 1x1 @99"],
            )],
        );
    }

    #[test]
    fn a_set_label_longer_than_8_utf16_code_units_is_an_error_at_its_parenthesis() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 3x5 (12345678) / 1x1 (123456789)\n",
                    &[
                        "1.1 Squat | *3x5 (12345678) / 1x1 (123456789)",
                        "3:29 \"(123456789)\" => Resolve(ShorterSetLabel)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 (ÉÉÉÉÉÉÉÉ) / 1x1 (  123456789  )\n",
                    &[
                        "1.1 Squat | *3x5 (ÉÉÉÉÉÉÉÉ) / 1x1 (123456789)",
                        "3:29 \"(  123456789  )\" => Resolve(ShorterSetLabel)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 (🛷🛷🛷🛷) / 1x1 (🛷🛷🛷🛷🛷)\n",
                    &[
                        "1.1 Squat | *3x5 (🛷🛷🛷🛷) / 1x1 (🛷🛷🛷🛷🛷)",
                        "3:29 \"(🛷🛷🛷🛷🛷)\" => Resolve(ShorterSetLabel)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 / (far too long)\n",
                    &[
                        "1.1 Squat | 3x5",
                        "3:14 \"(far too long)\" => Resolve(ShorterSetLabel)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / used: none / 3x5 (far too long)\nLunge / 1x1\n",
                    &[
                        "1.1 Lunge | 1x1",
                        "3:25 \"(far too long)\" => Resolve(ShorterSetLabel)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_long_label_is_found_on_its_own_physical_line() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 3x5 \\\n  / 1x1 (123456789) \\\n / 60s\n",
                &[
                    "1.1 Squat | *3x5 60s / 1x1 60s (123456789)",
                    "4:8 \"(123456789)\" => Resolve(ShorterSetLabel)",
                ],
            )],
        );
    }

    #[test]
    fn a_value_is_checked_even_where_a_section_wide_value_overrides_it() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 3x5 (overridden) / 60s (top)\n",
                &[
                    "1.1 Squat | 3x5 60s (overridden)",
                    "3:12 \"(overridden)\" => Resolve(ShorterSetLabel)",
                ],
            )],
        );
    }

    #[test]
    fn attempts_needed_of_0_are_accepted() {
        check(
            resolved,
            &[(
                "# Base\n## Heavy\nSquat / 3x5 / progress: lp(5lb, 0, 0, 5lb, 0, 0)\n",
                &["1.1 Squat | 3x5 | progress lp(5lb, 0, 0, 5lb, 0, 0)"],
            )],
        );
    }

    #[test]
    fn a_set_list_or_warmup_of_more_than_1000_sets_is_an_error_at_its_section() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1000x1 /  999x1, 2x1\n",
                    &[
                        "1.1 Squat | *1000x1 / 999x1, 2x1",
                        "3:18 \"999x1, 2x1\" => Resolve(FewerSets)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / warmup: 600x1, 401x1\n",
                    &[
                        "1.1 Squat | 1x1 | warmup 600x1, 401x1",
                        "3:14 \"warmup: 600x1, 401x1\" => Resolve(FewerSets)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 \\\n  / 4294967295x8, 4294967295x8\n",
                    &[
                        "1.1 Squat | *1x1 / 4294967295x8, 4294967295x8",
                        "4:4 \"4294967295x8, 4294967295x8\" => Resolve(FewerSets)",
                    ],
                ),
                (
                    "Squat / 1001x1\n",
                    &[
                        "1:0 \"Squat / 1001x1\" => Program(DayLine)",
                        "1:8 \"1001x1\" => Resolve(FewerSets)",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn only_the_first_label_of_each_comma_part_is_checked() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 3x5, (123456789)\n",
                    &[
                        "1.1 Squat | 3x5, (123456789)",
                        "3:13 \"(123456789)\" => Resolve(ShorterSetLabel)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / (ok), 3x5 (123456789)\n",
                    &[
                        "1.1 Squat | 3x5 (123456789), (ok)",
                        "3:18 \"(123456789)\" => Resolve(ShorterSetLabel)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / (123456789), 3x5\n",
                    &[
                        "1.1 Squat | 3x5, (123456789)",
                        "3:8 \"(123456789)\" => Resolve(ShorterSetLabel)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 (ok) (123456789)\n",
                    &["1.1 Squat | 3x5 (ok)"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 / 60s (ok) (123456789)\n",
                    &["1.1 Squat | 3x5 60s"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 (a,b) (123456789)\n",
                    &["1.1 Squat | 3x5 (a,b)"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 (123456789, b)\n",
                    &[
                        "1.1 Squat | 3x5 (123456789, b)",
                        "3:12 \"(123456789, b)\" => Resolve(ShorterSetLabel)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 / (ok) 60s, (ok) (123456789), 80kg (1234567890)\n",
                    &[
                        "1.1 Squat | 3x5 80kg 60s",
                        "3:47 \"(1234567890)\" => Resolve(ShorterSetLabel)",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 3x5 / warmup: 1x5 (ok), 1x3 (123456789)\n",
                    &["1.1 Squat | 3x5", "3:26 \"(\" => Sets(WarmupItem)"],
                ),
            ],
        );
    }
}
