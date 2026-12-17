//! Assigns each placed exercise instance its description and resolves
//! description reuse directives (`// ...Name`).
//!
//! # Rules
//!
//! - **(observed)** An instance repeated from another week carries the
//!   description of the line it repeats. Writing a line directly in a week
//!   replaces the repeated instance there, including its description. When an
//!   instance's line has no description of its own, it inherits the description
//!   that the same exercise resolved to on the same-numbered day in the nearest
//!   earlier week (including anything that earlier week itself inherited).
//! - **(doc)** A line's current description is the one marked with `!`.
//!   **(observed)** If none is marked, the first description is selected. If
//!   multiple descriptions are marked, the first marked one wins. (Our own
//!   choice.)
//!   **(pending)** Which of several marked descriptions upstream uses.
//! - **(doc)** An empty description counts as the line's own: it clears the
//!   description for that week and propagates forward as none. A description
//!   whose reuse contains a syntax error behaves the same way. In contrast, a
//!   syntactically valid reuse that fails to resolve in one week yields no
//!   description in that week while still propagating the reuse to later weeks.
//!   (Our own choice for the errors.)
//! - **(doc)** A description of the form `// ...Name` reuses the description of
//!   the named line. Inheritance runs first; each instance's reuse (whether
//!   written directly or inherited) is then looked up within that instance's
//!   week using the same target rules as set reuse. Without an explicit
//!   selector bracket, matching multiple days is an error, and finding no match
//!   is an error unless an unplaced line bears that name. Unlike set reuse, the
//!   target line may contain `|` variants or a set reuse. (Our own choice.)
//!   **(pending)** How upstream looks up a reused description.
//! - A reused description resolves to whatever description the target instance
//!   carries (explicit or inherited). If the target has no description, the
//!   reuse resolves to none without error. If the target's description is
//!   itself a reuse, resolution fails with an error; only one level of
//!   indirection is followed. (Our own choice.)
//!   **(pending)** What upstream does with a chain of reused descriptions.
//! - Diagnostics for description reuse are anchored at the `...` token, with
//!   the trimmed reuse text as `found`. Each written description is reported at
//!   most once, recording the first week in which its reuse fails. (Our own
//!   choice.)
//! - Description reuse above a week or day line isn't resolved. (Our own
//!   choice.)
//!   **(pending)** Whether upstream resolves it. Open question 21.

use std::collections::HashMap;

use super::repeats::Grid;
use super::reuse::{Lookup, Targets};
use super::{ResolveExpected, current, error_at, widen};
use crate::diagnostic::Diagnostic;
use crate::model::{Description, Entry};
use crate::{DescriptionContent, DescriptionReuse};

#[derive(Clone, Copy)]
enum Unresolved<'p> {
    Text(&'p str),
    Reuse {
        line_index: usize,
        description: &'p Description,
        reuse: &'p DescriptionReuse,
    },
    Nothing,
}

pub(super) fn descriptions<'p>(
    grid: &Grid<'p>,
    targets: &Targets<'_>,
    errors: &mut Vec<Diagnostic>,
) -> Vec<Option<&'p str>> {
    let own: Vec<_> = (grid.lines.iter().enumerate())
        .map(|(line_index, placed)| own(placed.entry, line_index))
        .collect();
    let mut nearest = HashMap::new();
    let unresolved: Vec<_> = (grid.instances.iter())
        .map(|instance| {
            let key = (grid.lines[instance.line_index].identity, instance.day_index);
            let inherited = || nearest.get(&key).copied();
            let unresolved = own[instance.line_index]
                .or_else(inherited)
                .unwrap_or(Unresolved::Nothing);
            nearest.insert(key, unresolved);
            unresolved
        })
        .collect();
    let mut reported = vec![false; grid.lines.len()];
    let mut resolved = Vec::with_capacity(unresolved.len());
    for (index, instance) in grid.instances.iter().enumerate() {
        let (line_index, description, reuse) = match unresolved[index] {
            Unresolved::Text(text) => {
                resolved.push(Some(text));
                continue;
            }
            Unresolved::Nothing => {
                resolved.push(None);
                continue;
            }
            Unresolved::Reuse {
                line_index,
                description,
                reuse,
            } => (line_index, description, reuse),
        };
        let found = targets.on_one_day(grid, index, reuse.target());
        let found = found.and_then(|instance_index| match unresolved[instance_index] {
            Unresolved::Text(text) => Lookup::Found(Some(text)),
            Unresolved::Nothing => Lookup::Found(None),
            Unresolved::Reuse { .. } => Lookup::Failed(ResolveExpected::DescriptionWithoutReuse),
        });
        resolved.push(match found {
            Lookup::Found(text) => text,
            Lookup::Failed(expected) if !reported[line_index] => {
                reported[line_index] = true;
                let start = description.span().start();
                let column = widen(reuse.column());
                let week_index = Some(instance.week_index);
                errors.push(error_at(start, column, reuse.text(), expected, week_index));
                None
            }
            _ => None,
        });
    }
    resolved
}

fn own(entry: &Entry, line_index: usize) -> Option<Unresolved<'_>> {
    let descriptions = entry.descriptions();
    let description = &descriptions[current(descriptions, Description::is_current)?];
    Some(match description.content() {
        DescriptionContent::Text(text) => Unresolved::Text(text),
        DescriptionContent::Reuse(reuse) => Unresolved::Reuse {
            line_index,
            description,
            reuse,
        },
        DescriptionContent::Empty | DescriptionContent::Invalid => Unresolved::Nothing,
    })
}

#[cfg(test)]
mod tests {
    use crate::ResolveExpected::{DescriptionWithoutReuse, ReuseTarget, TargetOnOneDay};
    use crate::resolve::tests::{descriptions, error_in_week, errors_except_unknown_names, placed};

    #[test]
    fn a_repeat_keeps_its_lines_description_and_a_written_line_without_one_takes_the_nearest_earlier_week()
     {
        let repeated = "# Base\n## Heavy\n// Brace first\nKeg Load [1-4]\n\
                        # Build\n## Heavy\n// Drive through\nKeg Load\n\
                        # Peak\n## Heavy\n\
                        # Taper\n## Heavy\n";
        assert_eq!(
            descriptions(repeated),
            [
                vec![vec!["Brace first"]],
                vec![vec!["Drive through"]],
                vec![vec!["Brace first"]],
                vec![vec!["Brace first"]],
            ]
        );
        let written = "# Base\n## Heavy\n// Brace first\nKeg Load [1-4]\n\
                       # Build\n## Heavy\n// Drive through\nKeg Load\n\
                       # Peak\n## Heavy\nKeg Load\n";
        assert_eq!(
            descriptions(written),
            [
                vec![vec!["Brace first"]],
                vec![vec!["Drive through"]],
                vec![vec!["Drive through"]],
            ]
        );
    }

    #[test]
    fn a_line_has_its_first_marked_description_or_else_its_first() {
        let source = "# Base\n## Heavy\n\
                      // Slow down\n\n// !Stay tight\n\n// Breathe\nKeg Load\n\
                      // Slow down\n\n// Breathe\nLog Press\n";
        assert_eq!(
            descriptions(source),
            [vec![vec!["Stay tight", "Slow down"]]]
        );
    }

    #[test]
    fn an_empty_description_stops_an_earlier_one_carrying_forward() {
        let source = "# Base\n## Heavy\n// Brace first\nKeg Load\n\
                      # Build\n## Heavy\n//\nKeg Load\n\
                      # Peak\n## Heavy\nKeg Load\n";
        assert_eq!(
            descriptions(source),
            [vec![vec!["Brace first"]], vec![vec![""]], vec![vec![""]]]
        );
    }

    #[test]
    fn a_reuse_with_a_syntax_error_stops_an_earlier_one_but_a_reuse_that_finds_nothing_carries_on()
    {
        let source = "# Base\n## Heavy\n// Brace first\nKeg Load\n\
                      # Build\n## Heavy\n// ...Log [x\nKeg Load\n\
                      # Peak\n## Heavy\nKeg Load\n// Press hard\nLog Press\n";
        assert_eq!(
            descriptions(source),
            [
                vec![vec!["Brace first"]],
                vec![vec![""]],
                vec![vec!["", "Press hard"]],
            ]
        );
        let not_found = source.replace("...Log [x", "...Log Press");
        assert_eq!(
            errors_except_unknown_names(&not_found),
            [error_in_week(7, 3, 2, "...Log Press", ReuseTarget)]
        );
        assert_eq!(
            descriptions(&not_found),
            [
                vec![vec!["Brace first"]],
                vec![vec![""]],
                vec![vec!["Press hard", "Press hard"]],
            ]
        );
    }

    #[test]
    fn a_reused_description_is_looked_up_in_the_week_of_each_instance_unless_pinned() {
        let source = "# Base\n## Heavy\n// ...Log Press\nKeg Load [1-2]\n// Slow eccentric\nLog Press\n\
                      # Build\n## Heavy\n// Explode up\nLog Press\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(
            descriptions(source),
            [
                vec![vec!["Slow eccentric", "Slow eccentric"]],
                vec![vec!["Explode up", "Explode up"]],
            ]
        );
        let pinned = source.replace("...Log Press", "...Log Press[1:1]");
        assert_eq!(
            descriptions(&pinned),
            [
                vec![vec!["Slow eccentric", "Slow eccentric"]],
                vec![vec!["Slow eccentric", "Explode up"]],
            ]
        );
        let inherited = source.replace("Keg Load [1-2]", "Keg Load");
        let inherited = inherited.replace("## Heavy\n// Explode", "## Heavy\nKeg Load\n// Explode");
        assert_eq!(
            descriptions(&inherited),
            [
                vec![vec!["Slow eccentric", "Slow eccentric"]],
                vec![vec!["Explode up", "Explode up"]],
            ]
        );
    }

    #[test]
    fn a_reused_description_is_the_one_the_line_found_has_inherited() {
        let source = "# Base\n## Heavy\n// Hold the top\nLog Press\n\
                      # Build\n## Heavy\nLog Press\n// ...Log Press\nKeg Load\n";
        assert_eq!(
            descriptions(source),
            [
                vec![vec!["Hold the top"]],
                vec![vec!["Hold the top", "Hold the top"]]
            ]
        );
    }

    #[test]
    fn a_template_description_can_be_reused() {
        let source = "# Base\n## Heavy\n// Brace hard\nBase Pattern / used: none\n// ...Base Pattern\nKeg Load\n";
        assert_eq!(placed(source), [vec![vec!["Keg Load"]]]);
        assert_eq!(descriptions(source), [vec![vec!["Brace hard"]]]);
    }

    #[test]
    fn a_reused_description_must_be_found_on_one_day_without_a_reuse_of_its_own() {
        let source = "Sled Drag\n# Base\n## Heavy\n\
                      \u{20} // ! ...Tyre Flip[ 1 ] \nKeg Load [1-2]\n\
                      // ...Log Press\nYoke Walk\n\
                      Log Press\n\
                      // ...Yoke Walk\nAtlas Stone\n\
                      // ...Sled Drag\nFarmer Hold\n\
                      // ...Bike Sprint\nStone Lap\n\
                      // ...Log Press\nRope Pull\n\
                      // Light grip\nBike Sprint | Sled Push / ...Log Press[1]\n\
                      ## Light\nLog Press\n\
                      # Build\n## Heavy\n";
        assert_eq!(
            errors_except_unknown_names(source),
            [
                error_in_week(4, 7, 1, "...Tyre Flip[ 1 ]", ReuseTarget),
                error_in_week(6, 3, 1, "...Log Press", TargetOnOneDay),
                error_in_week(9, 3, 1, "...Yoke Walk", DescriptionWithoutReuse),
                error_in_week(15, 3, 1, "...Log Press", TargetOnOneDay),
            ]
        );
        assert_eq!(
            descriptions(source),
            [
                vec![
                    vec!["", "", "", "", "", "Light grip", "", "Light grip"],
                    vec![""]
                ],
                vec![vec![""]],
            ]
        );
    }

    #[test]
    fn a_line_found_without_a_description_gives_none_and_no_error() {
        let source = "# Base\n## Heavy\n// ...Log Press\nKeg Load\nLog Press\n";
        assert_eq!(errors_except_unknown_names(source), []);
        assert_eq!(descriptions(source), [vec![vec!["", ""]]]);
    }
}
