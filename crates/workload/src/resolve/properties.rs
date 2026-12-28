//! Collects the `progress:`, `update:`, `warmup:`, and `superset:` properties
//! that each placed line writes.
//!
//! # Rules
//!
//! - **(observed)** A line may contain several sections of one key, and none of
//!   them is an error. When a line has several `progress:` sections, the last
//!   is used, and likewise for `superset:`. Several `warmup:` sections supply
//!   the sets of all of them, in order, where a `warmup: none` among them adds
//!   nothing; the warmup is `none` only when every section is `none`.
//! - Of several `update:` sections the last is used. (Our own choice.)
//!   **(pending)** Which of two `update:` sections upstream uses.
//! - What a line's properties mean for the other lines of its exercise, and
//!   for a line that reuses it, is documented in `progressions` and `warmups`.

use super::repeats::{Grid, PerLine};
use super::{LineSets, Warmup, WarmupLists, variations};
use crate::model::{Entry, Section};
use crate::{CustomCall, Progress, PropertyValue, SectionKind};

#[derive(Clone, Default)]
pub(super) struct Properties<'p> {
    pub(super) progress: Option<Written<'p, WrittenProgress<'p>>>,
    pub(super) update: Option<Written<'p, &'p CustomCall>>,
    pub(super) warmup: Option<Warmup<'p>>,
    pub(super) superset: Option<&'p str>,
}

/// A progression and the part of its line that belongs to it.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct WrittenProgress<'p> {
    pub(super) progress: &'p Progress,
    /// Whether it's a `dp` on a line that writes a rep range. See
    /// `progressions`.
    pub(super) is_over_range: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Written<'p, T> {
    /// The value of the line's last section of the kind.
    pub(super) value: T,
    /// The line's first section of the kind, where its errors are reported.
    pub(super) section: &'p Section,
}

pub(super) fn of_lines<'p>(grid: &Grid<'p>) -> PerLine<Properties<'p>> {
    let lines = grid.lines.iter().map(|placed| {
        let mut properties = Properties::default();
        let mut warmup_sets = Vec::new();
        let mut has_warmup = false;
        for section in placed.entry.sections() {
            let SectionKind::Property(property) = section.kind() else {
                continue;
            };
            match property.value() {
                PropertyValue::Progress(progress) => {
                    let value = WrittenProgress {
                        progress,
                        is_over_range: matches!(progress, Progress::Double(_))
                            && writes_a_range(placed.entry),
                    };
                    let section = properties.progress.map_or(section, |first| first.section);
                    properties.progress = Some(Written { value, section });
                }
                PropertyValue::Update(value) => {
                    let section = properties.update.map_or(section, |first| first.section);
                    properties.update = Some(Written { value, section });
                }
                PropertyValue::Warmup(sets) => {
                    has_warmup = true;
                    warmup_sets.extend(sets);
                }
                PropertyValue::Superset(group) => properties.superset = Some(group.name()),
                _ => {}
            }
        }
        properties.warmup = has_warmup.then(|| {
            if warmup_sets.is_empty() {
                Warmup::None
            } else {
                Warmup::Sets(WarmupLists::new(warmup_sets))
            }
        });
        properties
    });
    lines.collect()
}

fn writes_a_range(entry: &Entry) -> bool {
    let sets = LineSets::of(entry.sections().iter().map(Section::kind)).own();
    let mut variations = variations(&sets).into_iter();
    variations.any(|variation| variation.sets().any(|set| set.max_reps().is_some()))
}

#[cfg(test)]
mod tests {
    use crate::testing::{check, resolved};

    #[test]
    fn of_several_sections_of_one_key_the_last_is_used_and_warmups_are_joined() {
        check(
            resolved,
            &[
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: lp(5lb) / progress: dp(5lb, 3, 5)\n",
                    &["1.1 Squat | 1x1 | progress dp(5lb, 3, 5)"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / progress: lp(5lb) / progress: none\n",
                    &["1.1 Squat | 1x1"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / update: custom() {~ a ~} / update: custom() {~ b ~}\n",
                    &["1.1 Squat | 1x1 | update custom() {~ b ~}"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / superset: A / superset: B\n",
                    &["1.1 Squat | 1x1 | superset B"],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / warmup: 1x5 / warmup: none / warmup: 1x3 50%\nLunge / 1x1 / warmup: none / warmup: none\n",
                    &[
                        "1.1 Squat | 1x1 | warmup 1x5, 1x3 50%",
                        "1.1 Lunge | 1x1 | warmup none",
                    ],
                ),
            ],
        );
    }
}
