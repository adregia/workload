---
name: verify-write-back
description: Exhaustively checks Workload's write-back (lp, dp, and sum evaluation, the edits to program text, and copied progressions) against an independent model of section 10 of docs/spec.md. Use before finishing any change to evaluate.rs, write_back.rs, write_back/, print/sets.rs, meaning.rs, amount.rs, lift.rs, settings.rs, set or reuse or progression resolution, or section 10 of the spec, and when a write-back result looks wrong.
---

# Verify write-back

**Property.** After a workout, the rewritten program resolves to exactly what
section 10 of `docs/spec.md` says for the exercises performed, and to what it
already said for everything else. An exercise reported as an error changes
nothing, and within the bound an exercise is refused only when it's out of
scope, or for the one reason under "With settings" below.

**Harm if it breaks.** An athlete's next session silently has the wrong weight,
reps, or attempt count, for the exercise they did or for one they didn't.

## How it works

`crates/workload/tests/write_back_exhaustive/` runs the real `parse`,
`resolve`, and `write_back` on every program and workout in a bound. There's no
model of the code itself.

- `reference.rs` is the independent model: section 10 on resolved values, with
  amounts in hundredths. It must never call or copy `evaluate.rs`,
  `write_back/target.rs`, `amount.rs`, or `lift.rs`, or it would repeat their mistakes.
- `main.rs` holds the bound (`SETS`, `PROGRESSIONS`, `HEADERS`, `SECOND_LINES`,
  `TAILS`, and `STYLES`) and compares the two (`check_workout`).

**With settings.** `a_session_with_settings_changes_exactly_what_the_spec_says`
runs a smaller bound of programs for three athletes, one of whom can load none
of the written weights. With settings nothing is out of scope, but one kind of
change can't be expressed in text: weights and percentages on one line that reuses a
line with a section-wide weight. `mixes_loads_over_a_wide_weight` finds it from
the resolved values, and a refusal is then allowed for every exercise of that
workout, since exercises that share a line are refused together. A wrong refusal
in such a workout goes unnoticed.

This is bounded exhaustive testing, not a proof. A verifier such as Kani would
have to unwind strings, hash maps, and a parser that runs again on its own
output, which isn't practical here.

## Does my change touch it?

Covered code, all under `crates/workload/src/`:

| File | What's covered |
| --- | --- |
| `evaluate.rs` | `evaluate`, `Performance`, `change` and all it calls |
| `write_back.rs` | `write_back`, `plan`, and every `Plan` step |
| `write_back/target.rs` | `meaning`, `changed` |
| `write_back/patch.rs` | every edit it makes |
| `print/sets.rs` | the set lists that `write_back/patch.rs` writes |
| `write_back/unfold.rs` | writing a repeated line (`[1-3]`) out in each week |
| `meaning.rs` | the meaning that unfolding a repeated line must preserve |
| `amount.rs` | sums, differences, and printing, up to two decimals |
| `lift.rs` | percentages, conversion, loadable weights, and rounding to hundredths |
| `resolve/{sets,reuse,repeats,progressions,properties}.rs` | only as the way both states are read: a mistake that affects the text before and after alike is invisible here |

**Sync commit: `a685383`, plus the uncommitted change that added `lift.rs` and
`settings.rs`.** The check was last confirmed to describe the code in
that state. Once that change is committed, put its commit here. See what changed since, uncommitted changes included:

```sh
git diff --stat a685383 -- crates/workload/src/evaluate.rs crates/workload/src/write_back.rs crates/workload/src/write_back crates/workload/src/print/sets.rs crates/workload/src/meaning.rs crates/workload/src/amount.rs crates/workload/src/lift.rs crates/workload/src/settings.rs crates/workload/src/resolve docs/spec.md
```

If that lists anything, read the diff before you trust a pass: new syntax or a
new rule is unchecked until the bound contains it. Move the sync commit forward
only after you've confirmed that `reference.rs` and the bound describe the code
at the new commit and the check has the result you expect.

## Run it

```sh
just verify-write-back
```

It takes about 100 seconds on 16 cores. `just check` and CI don't run it. It
prints how many programs, workouts, and effects it reached, then a
`VIOLATED n times: <kind>` line for each kind of violation, with the shortest
program and workout for each. It also fails if an effect or an option of the
bound is never reached, so a pass can't be empty.

## Expected result

It passes. There are no open findings.

## Read a failure

Each case shows the program, the workout, what the program became, and the
problem. Decide whose mistake it is:

1. Work out by hand what section 10 says for that program and workout. Don't
   start from either implementation.
2. If the rewritten text is wrong, it's a bug in the code. Report the case. Fix
   it only if the task includes that, and add it as a unit test in
   `write_back/tests.rs`.
3. If the text is right, `reference.rs` misreads section 10. Fix it there and
   cite the sentence.
4. If section 10 doesn't answer, don't guess what upstream does. Follow "When
   the documentation does not answer a question" in `AGENTS.md`.

Never make a failure pass by removing an option, a style, or a comparison.

## When a change is intended

1. Change section 10 of `docs/spec.md` first, then `reference.rs` from the spec
   text, and only then compare with the code.
2. For new syntax, add an option to the bound that uses it. Keep test inputs
   original (see `AGENTS.md`).
3. Show that the check can still fail:

   ```sh
   python3 .claude/skills/verify-write-back/break-it.py
   ```

   It breaks a temporary copy of the code in 27 ways, one at a time, and says
   whether each was caught (about 90 seconds). Pass a break's name to run only
   that one. It checks a 29th of the programs, so it shows only that breaks are
   caught; it never replaces the full run. For a new rule, add a break to
   `BREAKS`. If it reports that a file no longer has a text, update that entry
   to the new code.
4. Move the sync commit forward.

## What it doesn't cover

- Programs outside the bound: more than three exercises, two days, or three
  weeks; three or more reuses of one line; exercises with several variants or
  with equipment; order numbers; front matter; and CRLF line endings.
- Amounts with more than two decimals, and amounts too large to compute.
- Sessions in a row beyond three, and those only for a smaller set of programs.
- `custom` progressions and `update:` scripts, which write-back ignores.
- Settings with a `null` one-rep max or rounding increment, a one-rep max in the
  other unit, or different settings for each exercise, and a written weight
  exactly halfway between two hundredths. Unit tests cover these.
- Invalid addresses in a workout, which the unit tests cover.
- How the text looks: only what it means, that templates keep their lines, and
  that a workout that changes nothing leaves the text as it was. The fuzz target
  `write_back` checks that bytes outside the edits are kept.
- `Plan::check`, the last check before write-back returns: nothing in the bound
  fails it, so a break there goes unnoticed here. Unit tests cover it.
- Whether section 10 matches upstream. See the next section.

## Whether section 10 matches upstream

This check trusts section 10, and `reference.rs` repeats its reading. Only the
oracle can tell whether section 10 is right, and it has been wrong before: a
rule for `dp` fit over 1,000 hand-written probes and still failed on a random
sample of this bound. After changing a rule of section 10:

1. Take a random sample of the bound (thousands of programs and workouts, with
   built-in exercise names), and run it with `just oracle ../liftosaur <folder>`.
2. Expect differences that come from upstream's reprinting. To tell them from
   real ones, run the sample again on programs that upstream has already
   reprinted: write out what it returns after a workout with no exercises, and
   use that text as the input.
3. Explain every difference that's left. In the last sample (8,000 workouts,
   upstream commit `e473a6cd`), 106 were: 88 weights that upstream moves or drops
   on lines that reuse another, 11 `kg` increases on sets with no weight, which
   upstream converts to the user's unit, and 7 raises of `0lb` that turned a
   percentage into a weight (section 12 of the spec, items 5 and 8).
