//! Gives each placed instance its warmup.
//!
//! # Rules
//!
//! - **(doc)** An instance's warmup is its own `warmup:`, or the one its
//!   set reuse copies. Without one, it is that of the nearest earlier week
//!   where the same exercise has one on the day with the same number.
//!   Without that, it is the first one the exercise has anywhere in the
//!   program. Without any, the default warmup applies. The first one is the
//!   first in the order of weeks, days, and places in a day, and it may be
//!   in a later week. (Our own choice for that order.)
//! - `warmup: none` is a value like any other: it carries forward and
//!   stops an earlier warmup carrying. (Our own choice.)
//!   **(pending)** Whether `warmup: none` carries to later weeks upstream.

use std::collections::HashMap;

use super::Warmup;
use super::properties::Properties;
use super::repeats::Grid;

pub(super) fn warmups<'p>(grid: &Grid<'p>, written: &[Properties<'p>]) -> Vec<Warmup<'p>> {
    let instances = || grid.instances.iter().zip(written);
    let identity = |line_index: usize| grid.lines[line_index].identity;
    let mut first = HashMap::new();
    for (instance, written) in instances() {
        if let Some(warmup) = written.warmup {
            first.entry(identity(instance.line_index)).or_insert(warmup);
        }
    }
    let mut nearest = HashMap::new();
    instances()
        .map(|(instance, written)| {
            let identity = identity(instance.line_index);
            let key = (identity, instance.day_index);
            if let Some(own) = written.warmup {
                nearest.insert(key, own);
                return own;
            }
            let inherited = nearest.get(&key).or_else(|| first.get(&identity));
            inherited.copied().unwrap_or(Warmup::Default)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::resolve::tests::warmups;

    #[test]
    fn a_warmup_comes_from_the_nearest_earlier_week_then_the_first_in_the_program_then_the_default()
    {
        let source = "# Base\n\
                      ## Heavy\nKeg Load / warmup: 1x5\nSled Drag\n\
                      ## Light\nKeg Load\nLog Press\n\
                      # Build\n\
                      ## Heavy\nKeg Load\n\
                      ## Light\nKeg Load / warmup: none\nLog Press\n\
                      # Peak\n\
                      ## Heavy\nKeg Load / warmup: 2x3\nSled Drag / warmup: 1x1\n\
                      ## Light\nKeg Load\n";
        assert_eq!(
            warmups(source),
            [
                vec![vec!["1x5", "1x1"], vec!["1x5", "default"]],
                vec![vec!["1x5"], vec!["none", "default"]],
                vec![vec!["2x3", "1x1"], vec!["none"]],
            ]
        );
    }
}
