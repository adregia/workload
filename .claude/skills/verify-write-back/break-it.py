#!/usr/bin/env python3
"""Shows that `just verify-write-back` can fail.

Copies the repository to a temporary folder, runs the check there once as a
baseline, then breaks the copied product code in one way at a time and runs it
again. Each break must add a kind of violation or change a kind's count. The
repository itself is never edited.

To take about a minute, it checks every 29th program of the bound, in a few
copies at once. A break caught there is caught by the full bound too. (29 shares
no factor with the size of any list in the bound, so every option is reached.)

Usage: python3 .claude/skills/verify-write-back/break-it.py [name of one break]
"""

import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SRC = "crates/workload/src/"
COPIES = 4
EVERY = "29"

# name: (file, text that occurs exactly once, its broken replacement)
BREAKS = {
    "lp accepts the lower bound of a range": (
        "evaluate.rs",
        "let needed = set.max_reps().unwrap_or(set.min_reps());",
        "let needed = set.min_reps();",
    ),
    "a recorded RPE equal to the written one fails": (
        "evaluate.rs",
        "rpe.to_f64() <= written.to_f64()",
        "rpe.to_f64() < written.to_f64()",
    ),
    "a raise ignores the weight used": (
        "evaluate.rs",
        "let used = used_weight(written, done, unit)?;\n        let new",
        "let used = written;\n        let new",
    ),
    "a raise keeps the failed counter": (
        "evaluate.rs",
        "change.weights = Some(raise(linear.increase(), performance)?);\n"
        "                change.counters = Some(Counters::RESET);",
        "change.weights = Some(raise(linear.increase(), performance)?);\n"
        "                change.counters = Some(Counters { current: 0, failed });",
    ),
    "dp goes one rep past its maximum": (
        "evaluate.rs",
        "Bound::Upper => max,",
        "Bound::Upper => max + 1,",
    ),
    "lp fails between the bounds of a range": (
        "evaluate.rs",
        "linear.decrease().filter(|_| performance.lp_failed())",
        "linear.decrease()",
    ),
    "dp with a range stops at its maximum": (
        "evaluate.rs",
        "Bound::Lower => set.max_reps().unwrap_or(set.min_reps()),",
        "Bound::Lower => max,",
    ),
    "the performed line decides whether dp has a range": (
        "evaluate.rs",
        "is_over_range: exercise.progresses_over_range(),",
        "is_over_range: variation.sets().any(|set| set.max_reps().is_some()),",
    ),
    "an entered weight of 0 is kept": (
        "evaluate.rs",
        "(!is_zero).then(||",
        "(is_zero || !is_zero).then(||",
    ),
    "a copied progression runs on every line": (
        "evaluate.rs",
        "Supplied::Nothing => continue,",
        "Supplied::Nothing => change(progress, &performance),",
    ),
    "any kg step is in scope": (
        "evaluate.rs",
        "LoadUnit::Kilograms if !amount.is_whole_halves() =>",
        "LoadUnit::Kilograms if false && !amount.is_whole_halves() =>",
    ),
    "an increase of 0 leaves a set with no weight": (
        "write_back/target.rs",
        "Some(by) if !by.is_zero() || load.is_none() =>",
        "Some(by) if !by.is_zero() =>",
    ),
    "an entered weight is dropped": (
        "write_back/target.rs",
        "if let Some(Some((amount, unit))) = change.entered.get(index) {",
        "if let Some(Some((amount, unit))) = change.entered.get(usize::MAX) {",
    ),
    "a plain set doesn't become a range": (
        "write_back/target.rs",
        "max.get_or_insert(self.min);",
        "",
    ),
    "a decrease raises": (
        "write_back/target.rs",
        "shifted(load, unit, |old| old.minus(*by))",
        "shifted(load, unit, |old| old.plus(*by))",
    ),
    "reusing lines aren't rewritten": (
        "write_back.rs",
        "    plan.reused_lists();\n",
        "",
    ),
    "a repeated line's weeks aren't compared": (
        "write_back.rs",
        "if weeks.len() > 1 && !suits_every_week {",
        "if weeks.len() > 9 && !suits_every_week {",
    ),
    "a line written out isn't compared with the original": (
        "write_back/unfold.rs",
        "if means_the_same(",
        "if true || means_the_same(",
    ),
    "a line written out goes below a line at its place": (
        "write_back/unfold.rs",
        "written.position < position",
        "written.position <= position",
    ),
    "a copier follows its source's counters": (
        "write_back.rs",
        "    plan.copied_progressions();\n",
        "",
    ),
    "a replaced weight loses its `+`": (
        "write_back/patch.rs",
        "let load = Load::new(amount.clone(), unit, token.load.asks());",
        "let load = Load::new(amount.clone(), unit, false);",
    ),
    "a section-wide percentage wins over a weight": (
        "write_back/patch.rs",
        "first(false).or_else(|| first(true))",
        "first(true).or_else(|| first(false))",
    ),
    "with settings, a weight isn't rounded to a loadable one": (
        "lift.rs",
        "let value = nearest(weight.to(self.unit).value, step);",
        "let value = weight.to(self.unit).value + 0.0 * step;",
    ),
    "with settings, a converted weight isn't rounded": (
        "lift.rs",
        "let value = nearest(value, 0.5);",
        "",
    ),
    "with settings, a percentage decrease leaves a weight": (
        "write_back/target.rs",
        "if old.is_percentage() && by.is_percentage() =>",
        "if false && old.is_percentage() && by.is_percentage() =>",
    ),
    "with settings, a set left out of sum takes a weight": (
        "evaluate.rs",
        "            None => increase,\n",
        "            None => settled(&lift, increase)?,\n",
    ),
    "with settings, a weight that rounds to 0 counts as written": (
        "evaluate.rs",
        "loaded.is_none_or(|loaded| !loaded.is_zero())",
        "loaded.is_none_or(|_| true)",
    ),
}


def run(copy):
    command = "cargo test --release -p workload --test write_back_exhaustive --locked"
    done = subprocess.run(
        [*command.split(), "--", "--ignored", "--nocapture", "--test-threads=1"],
        cwd=copy,
        env={**os.environ, "WRITE_BACK_EVERY": EVERY},
        capture_output=True,
        text=True,
    )
    output = done.stdout + done.stderr
    if "test result:" not in output:
        raise SystemExit(f"the check didn't run:\n{output[-3000:]}")
    # A failed floor (an effect or option never reached) panics with no kind.
    kinds = set(re.findall(r"VIOLATED \d+ times: .*", output))
    kinds |= set(re.findall(r".*(?:no workout reaches|has errors$).*", output, re.M))
    return kinds


def try_breaks(copy, breaks, baseline):
    results = []
    for name, (file, text, broken) in breaks:
        path = copy / SRC / file
        original = path.read_text()
        path.write_text(original.replace(text, broken))
        results.append((name, run(copy) - baseline))
        path.write_text(original)
    return results


def main():
    chosen = {name: BREAKS[name] for name in sys.argv[1:]} or BREAKS
    for name, (file, text, _) in chosen.items():
        if (ROOT / SRC / file).read_text().count(text) != 1:
            sys.exit(f"{name}: {file} no longer has this text exactly once:\n{text}")
    with tempfile.TemporaryDirectory() as folder:
        first = Path(folder) / "0"
        ignored = shutil.ignore_patterns("target", ".git", "corpus")
        shutil.copytree(ROOT, first, ignore=ignored)
        baseline = run(first)
        print(f"baseline: {sorted(baseline) or 'passes'}", flush=True)
        copies = [first] + [Path(folder) / str(n) for n in range(1, COPIES)]
        for copy in copies[1:]:
            shutil.copytree(first, copy)
        breaks = list(chosen.items())
        with ThreadPoolExecutor(COPIES) as pool:
            shares = [breaks[n::COPIES] for n in range(COPIES)]
            done = pool.map(try_breaks, copies, shares, [baseline] * COPIES)
            results = [result for share in done for result in share]
    for name, new in results:
        print(f"{'caught' if new else 'MISSED'}: {name}")
        for kind in sorted(new):
            print(f"    {kind}")
    missed = sum(not new for _, new in results)
    if missed:
        sys.exit(f"the check missed {missed} breaks")


main()
