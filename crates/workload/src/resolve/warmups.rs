//! Assigns each placed instance its resolved warmup.
//!
//! # Rules
//!
//! - **(doc)** An instance uses the `warmup:` its line writes. **(observed)**
//!   Otherwise, when its exercise writes a warmup anywhere in the program, it
//!   inherits from the nearest earlier week where the same exercise writes one
//!   on the same day number. Failing that, it falls back to the exercise's
//!   first written warmup anywhere in the program (ordered by week, day, and
//!   position within the day, even if that's in a later week).
//! - **(observed)** `warmup: none` behaves like any other written warmup: it
//!   carries forward to subsequent weeks and prevents an earlier warmup from
//!   propagating.
//! - **(doc)** Set reuse copies the target's warmup. **(observed)** That only
//!   happens for an exercise that writes no warmup anywhere in the program.
//!   An instance of such an exercise whose set reuse resolved copies the
//!   warmup that the target instance resolved to, an inherited or copied one
//!   included, unless that's the default warmup. Otherwise it has the warmup
//!   that the same exercise resolved to on the same day number in the nearest
//!   earlier week, and failing that the default warmup. A copied warmup
//!   doesn't reach the exercise's other days.
//! - A chain of copies that leads back to itself resolves to the default
//!   warmup. (Our own choice.) A chain of any length is followed without
//!   recursion, so its length isn't limited by the call stack.

use std::collections::HashMap;

use super::Warmup;
use super::properties::Properties;
use super::repeats::{Grid, InstanceIndex, PerInstance, PerLine};
use super::reuse::Reused;

pub(super) fn warmups<'p>(
    grid: &Grid<'p>,
    lines: &PerLine<Properties<'p>>,
    reused: &PerInstance<Reused>,
) -> PerInstance<Warmup<'p>> {
    let written = |index: InstanceIndex| lines[grid.instances[index].line_index].warmup.as_ref();
    // The first warmup that each exercise writes.
    let mut first = HashMap::new();
    for index in grid.instances.indexes() {
        if let Some(warmup) = written(index) {
            first.entry(grid.identity(index)).or_insert(warmup);
        }
    }
    // For an exercise on a day number: its instance in the latest week so
    // far, and the warmup written there in the latest week so far.
    let mut last = HashMap::new();
    let mut last_written = HashMap::new();
    let mut resolved = Vec::with_capacity(grid.instances.len());
    let mut earlier = Vec::with_capacity(grid.instances.len());
    for (index, instance) in grid.instances.indexed() {
        let identity = grid.identity(index);
        let key = (identity, instance.day_index);
        earlier.push(last.insert(key, index));
        let Some(&first) = first.get(&identity) else {
            resolved.push(None);
            continue;
        };
        let own = written(index);
        if let Some(own) = own {
            last_written.insert(key, own);
        }
        let inherited = || last_written.get(&key).copied();
        resolved.push(Some(own.or_else(inherited).unwrap_or(first).clone()));
    }
    let mut copies = Copies {
        reused,
        earlier: earlier.into_iter().collect(),
        resolved: resolved.into_iter().collect(),
    };
    let warmups = grid.instances.indexes().map(|index| copies.of(index));
    warmups.collect()
}

struct Copies<'a, 'p> {
    reused: &'a PerInstance<Reused>,
    /// For each instance, the instance of its exercise on the same day number
    /// in the nearest earlier week.
    earlier: PerInstance<Option<InstanceIndex>>,
    /// The warmup of each instance, where one is settled: before any copying,
    /// that's the warmup its exercise writes.
    resolved: PerInstance<Option<Warmup<'p>>>,
}

impl<'p> Copies<'_, 'p> {
    /// The warmup of an instance: its reuse target's warmup, or otherwise the
    /// warmup of the same exercise and day in the nearest earlier week. An
    /// instance whose own warmup is still unresolved is treated as having the
    /// default warmup, which terminates a chain that leads back to itself.
    /// The chain is walked with an explicit stack, so its length is bounded
    /// by memory rather than by the call stack.
    fn of(&mut self, index: InstanceIndex) -> Warmup<'p> {
        let mut pending = Vec::new();
        self.start(index, &mut pending);
        while let Some(&top) = pending.last() {
            let target = self.reused[top].target;
            if self.start_any(target, &mut pending) {
                continue;
            }
            let copied = target.and_then(|target| self.resolved[target].clone());
            let copied = copied.filter(|warmup| *warmup != Warmup::Default);
            let earlier = self.earlier[top];
            if copied.is_none() && self.start_any(earlier, &mut pending) {
                continue;
            }
            let inherited = || earlier.and_then(|earlier| self.resolved[earlier].clone());
            let warmup = copied.or_else(inherited).unwrap_or(Warmup::Default);
            self.resolved[top] = Some(warmup);
            pending.pop();
        }
        self.resolved[index].clone().unwrap_or(Warmup::Default)
    }

    /// Pushes an instance whose warmup is unresolved onto the stack, and
    /// returns whether it pushed one.
    fn start_any(
        &mut self,
        index: Option<InstanceIndex>,
        pending: &mut Vec<InstanceIndex>,
    ) -> bool {
        index.is_some_and(|index| self.start(index, pending))
    }

    fn start(&mut self, index: InstanceIndex, pending: &mut Vec<InstanceIndex>) -> bool {
        let starts = self.resolved[index].is_none();
        if starts {
            self.resolved[index] = Some(Warmup::Default);
            pending.push(index);
        }
        starts
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use crate::testing::{check, resolved};

    #[test]
    fn an_instance_uses_the_warmup_of_its_line_or_inherits_one() {
        check(
            resolved,
            &[(
                "# One\n## A\nSquat / 1x1\n## B\nSquat / 1x1\n# Two\n## A\nSquat / 1x1 / warmup: 1x5\n## B\nSquat / 1x1 / warmup: none\n# Three\n## A\nSquat / 1x1\n## B\nSquat / 1x1\n## C\nSquat / 1x1\n",
                &[
                    "1.1 Squat | 1x1 | warmup 1x5",
                    "1.2 Squat | 1x1 | warmup 1x5",
                    "2.1 Squat | 1x1 | warmup 1x5",
                    "2.2 Squat | 1x1 | warmup none",
                    "3.1 Squat | 1x1 | warmup 1x5",
                    "3.2 Squat | 1x1 | warmup none",
                    "3.3 Squat | 1x1 | warmup 1x5",
                ],
            )],
        );
    }

    #[test]
    fn set_reuse_copies_the_warmup_of_the_target_for_an_exercise_that_writes_none() {
        check(
            resolved,
            &[
                (
                    "# One\n## A\nSquat / 1x1 / warmup: 1x5\nLunge / ...Squat\n## B\nLunge / 1x1\n# Two\n## A\nLunge / 1x1\nSquat / 1x1\nPlank / ...Lunge\nDeadlift / ...Chin Up\nChin Up / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | warmup 1x5",
                        "1.1 Lunge | 1x1 | from Squat | warmup 1x5",
                        "1.2 Lunge | 1x1",
                        "2.1 Lunge | 1x1 | warmup 1x5",
                        "2.1 Squat | 1x1 | warmup 1x5",
                        "2.1 Plank | 1x1 | from Lunge | warmup 1x5",
                        "2.1 Deadlift | 1x1 | from Chin Up",
                        "2.1 Chin Up | 1x1",
                    ],
                ),
                (
                    "# Base\n## Heavy\nSquat / 1x1 / warmup: 1x5\nLunge / ...Squat\n## Light\nLunge / ...Squat[1] / warmup: none\n",
                    &[
                        "1.1 Squat | 1x1 | warmup 1x5",
                        "1.1 Lunge | 1x1 | from Squat | warmup none",
                        "1.2 Lunge | 1x1 | from Squat | warmup none",
                    ],
                ),
                (
                    "# One\n## A\nSquat / ...Lunge[2:1]\nLunge / ...Squat[2:1]\n# Two\n## A\nSquat / 1x1\nLunge / 1x1\n",
                    &[
                        "1.1 Squat | 1x1 | from Lunge",
                        "1.1 Lunge | 1x1 | from Squat",
                        "2.1 Squat | 1x1",
                        "2.1 Lunge | 1x1",
                    ],
                ),
            ],
        );
    }

    #[test]
    fn a_long_chain_of_inherited_warmups_needs_no_deep_call_stack() {
        let run = || {
            let mut text = String::from("# One\n## A\nSquat / ...Lunge[5000:1]\nLunge / 1x1\n");
            for _ in 1..5_000 {
                text.push_str("# Next\n## A\nLunge / 1x1\n");
            }
            let lines = resolved(&text);
            assert_eq!(lines.len(), 5_001);
            assert_eq!(lines[0], "1.1 Squat | 1x1 | from Lunge");
        };
        let small = thread::Builder::new().stack_size(256 * 1024);
        small
            .spawn(run)
            .expect("a thread")
            .join()
            .expect("no panic");
    }
}
