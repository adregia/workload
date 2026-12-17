//! Collects the `progress:`, `update:`, `warmup:`, and `superset:` properties
//! of each placed line and propagates copied properties from set reuse to each
//! placed instance.
//!
//! # Rules
//!
//! - A line may contain at most one section for each of these four keys. Any
//!   duplicate section is reported as an error at its first non-whitespace
//!   character, quoting the section's first line as written and naming the
//!   week in which the line appears; the first section wins. (Our own choice.)
//!   **(pending)** How upstream handles duplicate sections for these keys on a
//!   single line.
//! - **(doc)** Set reuse copies the target line's warmup, progression, and
//!   update script. For each of these three properties that isn't written on
//!   its own line, an instance copies the value (including `none`) from the
//!   line its set reuse resolves to in that week. Only properties explicitly
//!   written on the target line are copied (not inherited ones), and
//!   `superset:` isn't copied. Copying occurs before inheritance. (Our own
//!   choice for these details.)
//!   **(pending)** Whether upstream copies `none`, copies properties inherited
//!   by the target line, or copies its superset.

use super::repeats::Grid;
use super::reuse::Reused;
use super::{ResolveExpected, Warmup, section_error};
use crate::diagnostic::Diagnostic;
use crate::model::Section;
use crate::{CustomCall, Progress, PropertyValue, SectionKind};

#[derive(Clone, Copy, Default)]
pub(super) struct Properties<'p> {
    pub(super) progress: Option<Written<'p, &'p Progress>>,
    pub(super) update: Option<Written<'p, &'p CustomCall>>,
    pub(super) warmup: Option<Warmup<'p>>,
    pub(super) superset: Option<&'p str>,
}

#[derive(Clone, Copy)]
pub(super) struct Written<'p, T> {
    pub(super) value: T,
    pub(super) line_index: usize,
    pub(super) section: &'p Section,
}

pub(super) fn of_lines<'p>(grid: &Grid<'p>, errors: &mut Vec<Diagnostic>) -> Vec<Properties<'p>> {
    let mut lines = Vec::with_capacity(grid.lines.len());
    for (line_index, placed) in grid.lines.iter().enumerate() {
        let mut properties = Properties::default();
        for section in placed.entry.sections() {
            let SectionKind::Property(property) = section.kind() else {
                continue;
            };
            let first = match property.value() {
                PropertyValue::Progress(value) => first(
                    &mut properties.progress,
                    Written {
                        value,
                        line_index,
                        section,
                    },
                ),
                PropertyValue::Update(value) => first(
                    &mut properties.update,
                    Written {
                        value,
                        line_index,
                        section,
                    },
                ),
                PropertyValue::Warmup(sets) => {
                    let warmup = sets.as_ref().map_or(Warmup::None, Warmup::Sets);
                    first(&mut properties.warmup, warmup)
                }
                PropertyValue::Superset(group) => first(&mut properties.superset, group.name()),
                _ => true,
            };
            if !first {
                let expected = ResolveExpected::OnePropertyPerLine;
                errors.push(section_error(section, expected, Some(placed.week_index)));
            }
        }
        lines.push(properties);
    }
    lines
}

fn first<T>(slot: &mut Option<T>, value: T) -> bool {
    if slot.is_some() {
        return false;
    }
    *slot = Some(value);
    true
}

pub(super) fn of_instances<'p>(
    grid: &Grid<'p>,
    lines: &[Properties<'p>],
    reused: &[Reused],
) -> Vec<Properties<'p>> {
    let instances = grid.instances.iter().zip(reused);
    instances
        .map(|(instance, reused)| {
            let own = lines[instance.line_index];
            let Some(target_index) = reused.instance_index else {
                return own;
            };
            let found = lines[grid.instances[target_index].line_index];
            Properties {
                progress: own.progress.or(found.progress),
                update: own.update.or(found.update),
                warmup: own.warmup.or(found.warmup),
                superset: own.superset,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::ResolveExpected::OnePropertyPerLine;
    use crate::resolve::tests::{
        error_in_week, errors_except_unknown_names, exercises, progress, updates, warmups,
    };

    fn supersets(source: &str) -> Vec<Vec<Vec<String>>> {
        exercises(source, |e| e.superset().unwrap_or_default().to_owned())
    }

    #[test]
    fn a_second_section_of_one_key_is_an_error_at_that_section_and_the_first_is_used() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / progress: lp(5lb) / superset: a / progress: lp(5lb) / superset: b\n\
                      Log Press / warmup: 1x5 / update: custom() {~ x ~} / warmup: none / update: custom() {~\n  y\n~}\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_in_week(3, 45, 1, "progress: lp(5lb)", OnePropertyPerLine),
                error_in_week(3, 65, 1, "superset: b", OnePropertyPerLine),
                error_in_week(4, 53, 1, "warmup: none", OnePropertyPerLine),
                error_in_week(4, 68, 1, "update: custom() {~", OnePropertyPerLine),
            ]
        );
        assert_eq!(progress(source), [vec![vec!["lp(5lb)", ""]]]);
        assert_eq!(updates(source), [vec![vec!["", "custom() {~ x ~}"]]]);
        assert_eq!(warmups(source), [vec![vec!["default", "1x5"]]]);
        assert_eq!(supersets(source), [vec![vec!["a", ""]]]);
    }

    #[test]
    fn a_second_section_names_the_week_its_line_is_written_in() {
        let source =
            "# Base\n## Heavy\n# Build\n## Heavy\nKeg Load [1-2] / superset: a / superset: b\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [error_in_week(5, 31, 2, "superset: b", OnePropertyPerLine)]
        );
    }

    #[test]
    fn a_set_reuse_copies_the_progression_update_and_warmup_but_not_the_superset() {
        let source = "# Base\n## Heavy\n\
                      Keg Load / 3x5 / progress: lp(5lb) / update: custom() {~ a ~} / warmup: 1x5 / superset: a\n\
                      Log Press / ...Keg Load\n\
                      Yoke Walk / ...Keg Load / progress: none / warmup: 2x2\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(progress(source), [vec![vec!["lp(5lb)", "lp(5lb)", ""]]]);
        let update = "custom() {~ a ~}";
        assert_eq!(updates(source), [vec![vec![update, update, update]]]);
        assert_eq!(warmups(source), [vec![vec!["1x5", "1x5", "2x2"]]]);
        assert_eq!(supersets(source), [vec![vec!["a", "", ""]]]);
    }

    #[test]
    fn a_set_reuse_copies_none_and_only_what_the_line_found_has_written() {
        let none = "# Base\n## Heavy\n\
                    Keg Load / warmup: none / progress: none\n\
                    Log Press / ...Keg Load\n\
                    # Build\n## Heavy\n\
                    Log Press / warmup: 1x5 / progress: lp(5lb)\n";
        assert_eq!(progress(none), [vec![vec!["", ""]], vec![vec!["lp(5lb)"]]]);
        assert_eq!(
            warmups(none),
            [vec![vec!["none", "none"]], vec![vec!["1x5"]]]
        );
        let inherited = "# Base\n## Heavy\n\
                         Keg Load / progress: lp(5lb) / warmup: 1x5\n\
                         # Build\n## Heavy\n\
                         Keg Load\n\
                         Log Press / ...Keg Load\n";
        assert_eq!(
            progress(inherited),
            [vec![vec!["lp(5lb)"]], vec![vec!["lp(5lb)", ""]]]
        );
        assert_eq!(
            warmups(inherited),
            [vec![vec!["1x5"]], vec![vec!["1x5", "default"]]]
        );
    }
}
