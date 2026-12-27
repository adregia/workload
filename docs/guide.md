# Workload Language Guide

Workload is a plain-text language for writing strength and conditioning
programs. A program lives in a UTF-8 file with the `.wkl` extension, so you can
write, review, share, and version-control training blocks in any text editor.
Workload is designed to be compatible with Liftoscript while providing a clean,
independent specification and toolchain.

This guide introduces the language step by step for coaches and lifters. If
you're building a parser, editor, or integration and need the formal rules,
edge cases, or EBNF grammar, see the
[Workload Language Specification](spec.md) and [grammar.ebnf](grammar.ebnf).

## Contents

- [Your First Program](#your-first-program)
- [Weeks, Days, and Ordering](#weeks-days-and-ordering)
- [Exercises, Equipment, Labels, and Variants](#exercises-equipment-labels-and-variants)
- [Sets, Reps, and Set Variations](#sets-reps-and-set-variations)
- [Loads, RPE, Rest, and Timed Sets](#loads-rpe-rest-and-timed-sets)
- [Section-Wide Overrides and Line Continuations](#section-wide-overrides-and-line-continuations)
- [Descriptions and Private Notes](#descriptions-and-private-notes)
- [Warmups, Supersets, and Tags](#warmups-supersets-and-tags)
- [Reusing Sets and Properties](#reusing-sets-and-properties)
- [Templates](#templates)
- [Built-In Progressions (`lp`, `dp`, and `sum`)](#built-in-progressions-lp-dp-and-sum)
- [Strict Mode, Extended Mode, and Front Matter](#strict-mode-extended-mode-and-front-matter)
- [Known Limitations in v0.1](#known-limitations-in-v01)
- [Putting It All Together](#putting-it-all-together)
- [Validating and Formatting with the CLI](#validating-and-formatting-with-the-cli)

---

## Your First Program

Every Workload program is organized into **weeks** (`#`), **days** (`##`), and
**exercise lines**. Sections on an exercise line are separated by `/`.

```wkl
# Week 1

## Lower Body
Front Squat / 3x5 80kg / 180s
Romanian Deadlift / 3x8 70kg / 120s
Calf Raise / 3x15 40kg / 60s

## Upper Body
Overhead Press / 3x5 45kg / 180s
Pull-Up / 3x8 / 120s
```

Here's what each line means:

- `# Week 1` starts the first week.
- `## Lower Body` and `## Upper Body` start two training days inside that week.
- `Front Squat / 3x5 80kg / 180s` prescribes three sets of five reps at 80 kg
  with 180 seconds of rest between sets.
- `Pull-Up / 3x8 / 120s` omits a load, which works naturally for bodyweight
  movements.

Every exercise line must sit beneath a day heading (`##`), and every day
heading must sit beneath a week heading (`#`), even in a one-day program.

---

## Weeks, Days, and Ordering

A multi-week block uses one `#` heading per week and `##` headings for each
training day within that week. Empty weeks and empty days are allowed, which
is handy while sketching out a block.

### Repeating Exercises Across Weeks

If an exercise stays the same across several weeks, you don't have to rewrite
it in every week. Add a week range `[first-last]` to its header, and Workload
repeats the line onto the same day number in every week in that range:

```wkl
# Week 1
## Day 1
Back Squat[1-4] / 3x5 100kg / 180s
Walking Lunge[1-4] / 3x10 20kg / 90s

# Week 2
## Day 1

# Week 3
## Day 1
Back Squat / 3x3 110kg / 180s

# Week 4
## Day 1
```

In this four-week block:

- `Back Squat` and `Walking Lunge` repeat onto Day 1 of weeks 1 through 4.
- In Week 3, the explicit `Back Squat / 3x3 110kg / 180s` line replaces the
  repeated copy for that week only; Week 4 returns to the repeated `3x5 100kg`
  prescription.
- If a week range extends past the last week in the file (for example, `[1-8]`
  in a four-week program), it simply stops at the last week.

### Controlling Exercise Order

Repeated lines keep their position from the day where they were written. When
you add a new exercise in a later week and want it in a specific slot, place a
1-based **order number** inside the brackets, either alone (`[1]`) or alongside
a week range (`[2, 1-3]`):

```wkl
# Week 1
## Lower
Front Squat[1-2] / 4x5 90kg / 180s
Leg Curl[1-2] / 3x12 35kg / 90s

# Week 2
## Lower
Box Jump[1] / 3x3 / 90s
```

In Week 2, `Box Jump[1]` moves ahead of `Front Squat` and `Leg Curl`, giving
the order: Box Jump, Front Squat, Leg Curl.

---

## Exercises, Equipment, Labels, and Variants

The part of an exercise line before the first `/` is its **header**. Beyond a
simple name, a header can specify equipment, a label, and alternative exercise
variants.

### Equipment

Write a comma and the equipment name after the exercise name:

```wkl
# Week 1
## Upper
Row, barbell / 4x6 70kg / 120s
Row, dumbbell / 3x10 24kg / 90s
```

Equipment names are matched case-insensitively (`Barbell` and `barbell` match
the same equipment).

Workload doesn't ship a built-in exercise catalog; your app or CLI supplies the
exercise list and each exercise's optional default equipment. When `Row` has
default equipment `barbell`, writing `Row` and writing `Row, barbell` identify
the **same** exercise, while `Row, dumbbell` is a **different** exercise.

### Labels

The same exercise can appear at most once on a given day. If you want two
separate entries for the same lift on one day (or you want them to track
independent progressions across the week), prefix the name with `label:`:

```wkl
# Week 1
## Squat Day
heavy: Back Squat, barbell / 3x3 125kg / 180s
volume: Back Squat, barbell / 3x8 95kg / 120s
```

`heavy: Back Squat, barbell` and `volume: Back Squat, barbell` have distinct
identities, so both can appear on the same day and progress independently.

### Exercise Variants

Separate alternative movements with `|` to let a lifter swap between options on
a single slot. Prefix one variant with `!` to mark it as the currently active
choice (if none has `!`, the first variant is active):

```wkl
# Week 1
## Pull
!Barbell Row, barbell | Chest-Supported Row, machine / 3x8 65kg / 120s
Lat Pulldown, cable | !Pull-Up / 3x10 / 90s
```

Each variant can carry its own equipment. A multi-variant line has its own
distinct identity, separate from any of its individual lifts written alone.

---

## Sets, Reps, and Set Variations

A **set list** contains one or more comma-separated set groups written as
`sets x reps` (using lowercase `x`).

### Multiple Groups, Rep Ranges, and AMRAP

Combine different set groups with commas, express rep targets as ranges
(`min-max`), and add `+` after the reps for an AMRAP (as many reps as possible)
set:

```wkl
# Week 1
## Push
Incline Press / 1x5 75kg, 3x5 67.5kg / 150s
Dip / 3x8-12 / 90s
Overhead Press / 2x5 50kg, 1x5+ 50kg / 150s
```

- `Incline Press` prescribes one top set of 5 at 75 kg followed by three
  back-off sets of 5 at 67.5 kg.
- `Dip` targets 8 to 12 reps per set.
- `Overhead Press` prescribes two standard sets of 5 and a final AMRAP set of
  at least 5 reps.

### Set Labels

Add a short parenthesized label to any set group to clarify its role (such as
`(top)`, `(backoff)`, or `(drop)`). Labels can be up to 8 characters (UTF-16
code units) after trimming spaces inside the parentheses:

```wkl
# Week 1
## Deadlift Day
Deadlift / (top) 1x3 160kg, (backoff) 3x5 135kg / 180s
```

### Set Variations

Write multiple set-list sections separated by `/` to define alternate set
schemes on the same exercise (for example, rotating rep schemes across a block
or switching between strength and volume options). Mark the active variation
with a leading `!`; without `!`, the first variation is active:

```wkl
# Week 1
## Bench Day
Bench Press / 3x8 70kg / !4x5 80kg / 5x3 87.5kg / 180s
```

Modifiers can appear before or after `sets x reps` in any order, and you can
omit sets altogether on a header-only line (for instance, `Mobility Work`) when
you want a placeholder entry with no concrete sets.

---

## Loads, RPE, Rest, and Timed Sets

Workload supports several modifiers on set groups and override sections. Note
that syntax units and keywords (`x`, `lb`, `kg`, `s`, `auto`) are
case-sensitive.

### Weights, Percentages, and Prompting for Load

- **Absolute weights:** write a number directly followed by `kg` or `lb` with
  no space in between (`80kg`, `135lb`, `72.5kg`). Decimals are allowed (even
  `.5kg`), and negative weights (`-15kg`) work for assisted movements.
- **Percentages of 1RM:** write a number followed by `%` (`75%`, `82.5%`).
- **Prompting for load:** append `+` to a load (`60kg+`, `70%+`) to prescribe a
  starting target while prompting the athlete to log the weight actually used,
  or write `?+` to ask for the weight without prescribing one.

```wkl
# Week 1
## Full Body
Back Squat / 3x5 80% / 180s
Assisted Pull-Up / 3x8 -15kg / 90s
Dumbbell Curl / 3x12 ?+ / 60s
Lateral Raise / 3x15 10kg+ / 60s
```

### RPE (Rate of Perceived Exertion)

Prefix a target RPE with `@` (`@8`, `@7.5`). Add `+` (`@8+`) to prescribe a
target and prompt the athlete to record their actual RPE, or write `@+` alone to
log RPE without a target:

```wkl
# Week 1
## Heavy Lower
Front Squat / 1x3 @8+, 3x5 @7 / 180s
Split Squat / 3x10 20kg @+ / 90s
```

RPE values must be zero or positive (`@0`, `@7.5`, `@9.5`).

> **Heads up when using `lp` or `dp`:** if an athlete records an RPE on a set
> that doesn't have a numeric written RPE (including a set marked `@+` or a set
> with no `@` at all), `lp` and `dp` treat that set as failing the RPE check.
> If you want to log RPE alongside `lp` or `dp`, prescribe a numeric target
> like `@8+` rather than `@+`.

### Rest Timers and Timed Sets

- **Rest timer:** write a whole number of seconds followed by `s` (`60s`,
  `180s`).
- **Timed set:** write `work|rest` with no spaces around `|`. For example,
  `45s|60s` prescribes a 45-second set followed by 60 seconds of rest.
- **Count-up timer:** add `+` after the work time (`30s+|60s`) to run the timer
  for at least 30 seconds and keep counting until stopped.
- **Default rest on a timed set:** write `?` after `|` (`40s|?`) to keep the
  app's default rest timer.

```wkl
# Week 1
## Core and Conditioning
Plank / 3x1 45s|60s
Dead Hang / 3x1 30s+|90s
Farmer Walk / 4x1 40s|? 32kg
```

### Automatic Progression Hint (`auto`)

Include the keyword `auto` on a set group or override section to flag sets for
automatic weight estimation or adjustment in hosts that support it:

```wkl
# Week 1
## Accessories
Cable Fly / 3x12 15kg @8 auto / 60s
```

---

## Section-Wide Overrides and Line Continuations

### Section-Wide Overrides

When every set group (and every set variation) on a line shares the same load,
RPE, rest, or timer, put those modifiers in their own `/` section instead of
repeating them on every group:

```wkl
# Week 1
## Upper
Overhead Press / 3x5 / 4x3 / 50kg @8 150s
```

Here, `50kg`, `@8`, and `150s` apply to both `3x5` and `4x3`. If a specific set
group also writes its own modifier of the same kind, the section-wide override
still wins across the line (with absolute weights taking precedence over
percentages).

### Splitting Long Lines with `\`

Complex exercise lines with descriptions, warmups, overrides, and progressions
are easier to read across multiple lines. End a physical line with `\` and
start the next line with `/` for the following section:

```wkl
# Week 1
## Main Lift
Back Squat / 3x5 105kg @8 \
  / 180s \
  / warmup: 1x5 40%, 1x3 60%, 1x1 80% \
  / progress: lp(2.5kg)
```

Keep two rules in mind when using `\`:

- Only exercise lines support `\`. Week headings, day headings, descriptions,
  and private notes are always single lines.
- After a trailing `\`, the next line must begin a new `/` section (or be the
  end of the line). Don't break inside a property's parentheses or between a
  set count and its load.

---

## Descriptions and Private Notes

Workload has two comment-like line markers:

- `//` writes a **Markdown description** attached to the week, day, or exercise
  immediately below it. Athletes see descriptions in their workout view.
- `///` writes a **private note** for the program author. Notes aren't shown as
  descriptions and don't affect how the program resolves.

```wkl
/// Program draft: adjust Week 2 volume after testing.

// Focus on crisp bar speed and consistent rest periods.
# Week 1

// Keep warmups brisk; aim to finish under 55 minutes.
## Lower A

// Brace before every rep and pause briefly at the bottom.
// Keep knees tracking over toes.
/// Coach reminder: check ankle mobility on next check-in.
Front Squat / 3x5 85kg / 180s
```

### Multiple Exercise Descriptions and Inheritance

Above an exercise line, consecutive `//` lines form one description block, while
blank lines and `///` notes separate adjacent blocks:

- When an exercise line has multiple description blocks, mark the active one
  with `!` right after `//` (`// !Active cue`). Without `!`, the first block is
  selected.
- If the same exercise appears on the same day in a later week with no
  description of its own, it inherits the description from the nearest earlier
  week.
- A lone empty `//` line clears an inherited description for that week.
- A single-line `// ...Exercise Name` block reuses another exercise's
  description (optionally targeting `[day]` or `[week:day]`, where `day` counts
  the days in that week where the target exercise appears).

Above a `#` week heading or `##` day heading, all `//` lines merge into a
single plain-text description; `!` and `...` are treated as ordinary text
there.

```wkl
# Week 1
## Push
// Drive elbows slightly forward on the press.
Overhead Press / 3x5 45kg / 150s

// !Keep scapulae retracted throughout the movement.

// Alternate cue: pause one second on the chest.
Bench Press / 3x8 70kg / 120s

# Week 2
## Push
Overhead Press / 3x5 47.5kg / 150s

//
Bench Press / 3x8 72.5kg / 120s

// ...Overhead Press [1:1]
Push Press / 3x5 50kg / 150s
```

In Week 2:

- `Overhead Press` inherits its cue from Week 1.
- `Bench Press` clears the inherited cue with a lone `//`.
- `Push Press` copies the description from Week 1's `Overhead Press`.

---

## Warmups, Supersets, and Tags

Properties use the form `key: value` inside their own `/` section. Property
keys are case-sensitive.

### Warmups (`warmup:`)

By default, an exercise uses the host app's default warmup. Write `warmup: none`
to disable warmups, or list specific warmup sets separated by commas:

```wkl
# Week 1
## Lower
Back Squat / 3x5 120kg / warmup: 1x5 40%, 1x3 60%, 1x2 75%, 1x1 90%
Romanian Deadlift / 3x8 80kg / warmup: 8 40kg 60s, 5 60kg 60s
Calf Raise / 3x15 45kg / warmup: none
```

In a warmup list:

- Percentages are relative to the **first working set's weight**.
- A bare number (like `8 40kg`) is shorthand for `1x8 40kg`, and a load alone
  (like `60%`) is shorthand for `1x1 60%`.
- Warmups accept counts, loads, and rests, but not rep ranges, `+`, `?+`, RPE,
  set labels, or set timers.
- Warmups inherit across the program for the same exercise unless overridden
  (including with `warmup: none`): a line takes the warmup from the nearest
  earlier week on the same day, or falls back to the first written warmup for
  that exercise anywhere in the program (so a warmup written on Day 1 also
  applies to Day 2 or to an earlier week).

### Supersets (`superset:`)

Give exercises on the same day the same `superset:` name to pair them into a
superset:

```wkl
# Week 1
## Upper Accessories
Face Pull, cable / 3x15 20kg / superset: Arms
Triceps Pushdown, cable / 3x12 25kg / superset: Arms
Hammer Curl, dumbbell / 3x12 14kg / superset: Arms
```

Superset names are case-sensitive (`Arms` and `arms` are separate groups) and
can't contain `!`, `(`, `)`, `[`, `]`, `{`, `|`, or `}`.

### Tags (`id: tags(...)`)

You can attach one or more numeric tags to an exercise with `id: tags(...)` for
custom grouping or external tooling:

```wkl
# Week 1
## Strength
Deadlift / 3x3 150kg / id: tags(1, 10)
```

---

## Reusing Sets and Properties

Instead of duplicating the same set scheme across days or exercises, use a
**reuse section** starting with `...` to copy sets from another line:

```wkl
# Week 1
## Day 1
Bench Press / 3x8 70kg / 120s / progress: lp(2.5kg)

## Day 2
Incline Press / ...Bench Press / 60kg
```

Here, `Incline Press` copies `3x8` and `120s` from `Bench Press`, overrides the
load to `60kg`, and copies `Bench Press`'s `lp(2.5kg)` progression because
`Incline Press` doesn't define one of its own.

### Pinning a Day or Week

When the target exercise appears on more than one day in the same week, or
lives in a different week, add a bracket selector:

- `[day]` targets that 1-based day in the current week (for example,
  `...Back Squat [1]`).
- `[week:day]` pins an exact week and day (for example,
  `...Back Squat [1:2]`).
- `_` acts as a wildcard for the current week or any day (`[_:1]` matches Day 1
  of the current week; `[1:_]` searches all days of Week 1).
- Include labels and explicit equipment when targeting labeled or
  non-default-equipment lines (`...heavy: Back Squat, barbell [1:1]`).

```wkl
# Week 1
## Day 1
heavy: Back Squat, barbell / 3x3 120kg / 180s
light: Back Squat, barbell / 3x8 85kg / 120s

## Day 2
Front Squat / ...heavy: Back Squat, barbell [1] / 95kg

# Week 2
## Day 1
Pause Squat / ...light: Back Squat, barbell [1:1] / 80kg
```

### What Reuse Copies and Doesn't Copy

- **Sets and overrides:** if the reusing line writes no set lists of its own,
  it copies the target's sets. Any section-wide overrides on the reusing line
  replace the target's values (for example, changing `70kg` to `60kg` or `120s`
  to `90s`).
- **Progressions and warmups:** if the reusing exercise doesn't declare its own
  `progress:` (or `warmup:`), it copies the target's. Write `progress: none` or
  `warmup: none` on the reusing line to opt out.
- **Supersets:** `superset:` is never copied by reuse.
- **No chains or self-reuse:** a line can't reuse itself, and it can't reuse a
  line that is itself a set reuse. An unpinned reuse (`...Name` or
  `...Name [day]`) searches the reusing line's own week, so its target must
  exist in every week where that line appears; a pinned `[week:day]` reuse
  always resolves to that fixed week and day, even from later weeks where the
  target isn't present.

---

## Templates

Often you want to define a reusable rep scheme, warmup, or progression once
without having that blueprint show up as an actual exercise in the workout.
Add `used: none` to turn an exercise line into a **template**:

```wkl
# Week 1
## Templates
Main Lift / 4x5 @8 / 180s / warmup: 1x5 40%, 1x3 60% / progress: lp(2.5kg) / used: none
Hypertrophy / 3x10-12 @8 / 90s / warmup: none / progress: dp(2.5kg, 10, 12) / used: none

## Lower
Back Squat / ...Main Lift / 110kg
Leg Press / ...Hypertrophy / 140kg

## Upper
Bench Press / ...Main Lift / 80kg
Cable Row / ...Hypertrophy / 55kg
```

Templates have three useful properties:

- **Hidden from workouts:** any exercise marked with `used: none` is omitted
  from resolved training days across the entire program.
- **Descriptive names allowed:** template names aren't checked against your
  exercise catalog, so you can give them clear conceptual names like
  `Main Lift` or `Hypertrophy`.
- **Unchanged by write-back:** when `Back Squat` progresses from `110kg` to
  `112.5kg`, the `Main Lift` template stays untouched, and `Bench Press` keeps
  its own independent weight and progression counters.

---

## Built-In Progressions (`lp`, `dp`, and `sum`)

Workload includes three built-in progression models. Write `progress:` on an
exercise once and it applies to **every appearance of that exercise** across
the entire program (write `progress: none` on a specific line to exempt it).
Don't write two different progressions for the same exercise.

When an athlete completes a workout, Workload evaluates the progression and
applies minimal edits to the affected exercise lines (updating weights, reps,
or counters in place, and adding a `progress:` section or expanding a repeated
line when needed to record diverged state), while preserving untouched lines,
spacing, descriptions, and formatting verbatim.

### Linear Progression (`lp`)

Linear progression raises the weight after successful sessions and can
optionally deload after consecutive failures. Raises start from the **weight
actually lifted** on each set, not the weight written (for example, lifting
`75kg` on a set written as `70kg` with `lp(2.5kg)` advances that set to
`77.5kg`). Deloads subtract `decrease` from each set's written weight.

- **Short form:** `progress: lp(increase)` raises the weight by `increase`
  every time the lifter hits every prescribed set and rep target.
- **Full form:**
  `progress: lp(increase, attemptsNeeded, currentAttempt, decrease, failedAttemptsNeeded, currentFailedAttempt)`
  - `increase`: weight or percentage increment (`2.5kg`, `5lb`, `2.5%`).
  - `attemptsNeeded`: successful sessions needed before raising weight
    (default `1`).
  - `currentAttempt`: successful sessions completed so far (default `0`).
  - `decrease`: optional deload amount on failure (`5kg`, `10%`).
  - `failedAttemptsNeeded`: failed sessions needed before deloading (default
    `1`).
  - `currentFailedAttempt`: failed sessions recorded so far (default `0`).

```wkl
# Week 1
## Strength
Back Squat / 3x5 100kg / 180s / progress: lp(2.5kg)
Overhead Press / 3x5 45kg / 180s / progress: lp(2.5kg, 2, 0, 5kg, 2, 0)
```

How `lp` evaluates a session:

- **RPE check:** if no RPE is recorded for a set, written RPE is ignored. If an
  RPE is recorded, the set passes only when it has a **numeric** written RPE
  (such as `@8` or `@8+`) and the recorded RPE is at or below that number.
  Recording an RPE on a set with no numeric target (including `@+` or no `@` at
  all) fails the RPE check and counts as a failure, which triggers a deload if
  `decrease` is configured.
- **Success:** every set is completed with at least its target reps (the upper
  bound for a rep range, or the number before `+` for AMRAP), and every set
  passes the RPE check.
- **Failure:** any set is skipped, falls below its target reps (the lower bound
  for a rep range), or fails the RPE check. If a set lands strictly between the
  bounds of a rep range (with RPE passing), the session neither succeeds nor
  fails and nothing changes.

After completing `3x5` at the written weights on both lifts in the example
above, Workload updates the program to:

```wkl
# Week 1
## Strength
Back Squat / 3x5 102.5kg / 180s / progress: lp(2.5kg)
Overhead Press / 3x5 45kg / 180s / progress: lp(2.5kg, 2, 1, 5kg, 2, 0)
```

`Back Squat` raised immediately to `102.5kg`, while `Overhead Press` advanced
its `currentAttempt` counter from `0` to `1` and will raise to `47.5kg` after
one more successful session.

Watch out for `@+` paired with a deload:

```wkl
# Week 1
## Strength
Bench Press / 3x5 70kg @+ / 180s / progress: lp(2.5kg, 1, 0, 5kg, 1, 0)
```

If an athlete completes all `3x5` reps at `70kg` and logs RPE `7`, the set has
no numeric RPE ceiling, so it fails the RPE check and deloads immediately:

```wkl
# Week 1
## Strength
Bench Press / 3x5 65kg @+ / 180s / progress: lp(2.5kg, 1, 0, 5kg, 1, 0)
```

Use a numeric target like `@8+` whenever you want to log RPE on a line using
`lp` or `dp`.

### Double Progression (`dp`)

Double progression adjusts reps first, then increases weight (starting from the
weight actually lifted) and resets reps back to `minReps`:

```text
progress: dp(increase, minReps, maxReps)
```

`dp` uses the same RPE check as `lp` (logging an RPE on a set without a numeric
RPE target fails the check) and behaves in one of two ways depending on whether
the line writing `dp` uses a single rep target or a rep range:

```wkl
# Week 1
## Upper Hypertrophy
Bench Press / 3x8 70kg 120s / progress: dp(2.5kg, 8, 12)
Incline Dumbbell Press / 3x8-12 22kg 90s / progress: dp(2kg, 8, 12)
```

- **With a single rep count (`3x8`):** once every set hits at least its current
  target reps and passes the RPE check, each set becomes its **recorded reps
  plus one**, capped at `maxReps` (so completing `10, 10, 10` on `3x8` moves
  straight to `3x11`, not `3x9`). Once every set hits at least `maxReps`
  (`12`), weight increases by `2.5kg` and all sets reset to `8`.
- **With a rep range (`3x8-12`):** the written upper bound (`12`) is the goal
  (`maxReps` is ignored). Once every set hits `12` and passes the RPE check,
  weight increases by `2kg` and the lower bound resets to `8` (`3x8-12 24kg`).
  Otherwise, `dp` still updates every set: each set's lower bound moves to
  `recorded + 1` (capped at `12`). That can move a lower bound **down** as well
  as up (for example, completing `5, 5, 5` on `3x8-12` gives `3x6-12`, and a
  skipped set counts as `0` reps and becomes `1x1-12`).

For example, if the athlete completes `10, 10, 10` on `Bench Press` and
`10, 10, 6` on `Incline Dumbbell Press`, Workload updates the program to:

```wkl
# Week 1
## Upper Hypertrophy
Bench Press / 3x11 70kg 120s / progress: dp(2.5kg, 8, 12)
Incline Dumbbell Press / 2x11-12 22kg 90s, 1x7-12 22kg 90s / progress: dp(2kg, 8, 12)
```

### Rep-Sum Progression (`sum`)

Rep-sum progression checks the **total** reps completed across all working sets
of the exercise:

```text
progress: sum(repsThreshold, increase)
```

When the sum of completed reps reaches or exceeds `repsThreshold`, each
completed set's weight becomes the **weight lifted plus `increase`** (recorded
RPE is ignored). If a set was skipped while the remaining sets still met the
threshold, that skipped set's weight becomes `increase` alone (for example,
`2.5kg`).

```wkl
# Week 1
## Pull
Chin-Up / 3x8+ 10kg / 120s / progress: sum(30, 2.5kg)
```

If the lifter records `11, 10, 10` at `10kg` (31 total reps, meeting the
threshold of 30), Workload updates the line to:

```wkl
# Week 1
## Pull
Chin-Up / 3x8+ 12.5kg / 120s / progress: sum(30, 2.5kg)
```

### A Note on Athlete Settings

Simple same-unit weight progressions (such as adding `2.5kg` to `100kg` or
`5lb` to `225lb`) run with no extra configuration. Progressions that depend on
an individual athlete's numbers (percentage increments like `lp(2.5%)`, raising
a percentage-based set like `3x5 80%`, mixing `kg` and `lb`, or non-half-kg
kilogram rounding) require the host app to pass **athlete settings** (preferred
unit, exercise one-rep maxes, and rounding increments). Workload never invents
default 1RMs or rounding steps on its own.

---

## Strict Mode, Extended Mode, and Front Matter

Workload supports two parsing modes:

- **Strict mode (default):** enforces strict Liftoscript compatibility. A
  program that parses cleanly in strict mode uses only standard Liftoscript
  syntax and contains no Workload-specific extensions.
- **Extended mode (opt-in):** enables Workload extensions beyond strict
  Liftoscript. In v0.1, the sole extension is an optional **front matter**
  block at the very start of the file.

### Front Matter Syntax

In extended mode, a program may begin at line 1, column 0 (with no leading
blank lines or spaces) with a block fenced by `---`:

```wkl extended
---
title: Four-Day Upper/Lower Block
author: Coach Rivera
block_length: 4 weeks
goal: Strength and hypertrophy
---
# Week 1

## Lower A
Front Squat / 3x5 90kg / 180s / progress: lp(2.5kg)
Romanian Deadlift / 3x8 75kg / 120s / progress: dp(2.5kg, 8, 10)
```

Workload treats the body between the `---` fences as opaque UTF-8 text: it
doesn't enforce YAML, TOML, or any particular schema, and it preserves the block
byte-for-byte during formatting and progression write-back. In strict mode, a
leading `--- ... ---` block is rejected with a single error at line 1, column 1
so it's never confused with strict Liftoscript.

### What Belongs (and Doesn't Belong) in Front Matter

Front matter is meant for **static program metadata** that travels with the
program text itself: a title, author, summary, target experience level, or
version tag.

Don't store operational training data in front matter:

- **Workout logs and history:** completed sessions belong in a separate log,
  not inside a file that gets rewritten after every workout.
- **Coach-athlete conversations:** use `//` for static coaching cues and `///`
  for author notes; discussion threads and check-ins live outside `.wkl`.
- **Media:** form-check videos, photos, and attachments don't belong in program
  text.
- **Calendar dates and schedules:** Workload defines ordered weeks and days
  ("Week 2, Day 1"), not calendar dates, so one template can serve athletes on
  different weekly schedules.

---

## Known Limitations in v0.1

Workload v0.1 covers program syntax, resolution, formatting, JSON schemas, and
write-back for the three built-in progressions (`lp`, `dp`, and `sum`). Keep
these v0.1 boundaries in mind:

- **Custom scripts (`{~ ... ~}` and `update:`) are opaque:** you can write
  `progress: custom(...) {~ ... ~}`, `update: custom() {~ ... ~}`, and script
  reuses (`{ ...Exercise }`). Workload parses them, validates state variable
  declarations, and resolves script-reuse targets, but it doesn't syntax-check
  or execute the code inside `{~ ... ~}` yet. In v0.1, `progress: custom(...)`
  makes no changes during write-back, and `update:` scripts aren't run (if an
  exercise pairs a built-in progression such as `lp(2.5kg)` with an `update:`
  script, the built-in progression still runs normally while the `update:`
  script is ignored and preserved verbatim). Script evaluation is planned for a
  future version.
- **No built-in exercise list:** Workload doesn't bundle exercise or equipment
  names. To check for typos in exercise or equipment names, pass your catalog
  to the CLI (`--exercises`) or library.
- **Athlete settings come from the host:** percentage-based progressions,
  percentage-set weight changes, and cross-unit conversions (`kg` and `lb`)
  require athlete settings supplied by the caller rather than built-in
  defaults.
- **Safety bounds:** a single set list or warmup can expand to at most 1,000
  sets, and a set label can be at most 8 UTF-16 code units long.
- **Explicit headings required:** every exercise must appear under a `##` day
  heading inside a `#` week heading.

Here's an example showing how a `custom` progression, script reuse, and an
`update:` script alongside a built-in progression are written and preserved in
v0.1:

```wkl
# Week 1
## Templates
Wave Progression / 3x5 / progress: custom(step: 2.5kg) {~
  // custom progression script
~} / used: none

## Strength
Back Squat / 3x5 100kg / progress: custom(step: 5kg) { ...Wave Progression }
Bench Press / 3x5 70kg / progress: lp(2.5kg) / update: custom() {~
  // custom update script
~}
```

After completing `3x5` on both lifts, `Back Squat` stays at `100kg` (its
`custom` script isn't executed), while `Bench Press` still runs its `lp(2.5kg)`
progression and advances to `72.5kg` with its `update:` script untouched:

```wkl
# Week 1
## Templates
Wave Progression / 3x5 / progress: custom(step: 2.5kg) {~
  // custom progression script
~} / used: none

## Strength
Back Squat / 3x5 100kg / progress: custom(step: 5kg) { ...Wave Progression }
Bench Press / 3x5 72.5kg / progress: lp(2.5kg) / update: custom() {~
  // custom update script
~}
```

---

## Putting It All Together

Below is a complete two-week Upper/Lower program combining extended-mode front
matter, templates, weekly repeats, order numbers, reuse, warmups, supersets,
descriptions, private notes, and all three built-in progressions:

```wkl extended
---
title: Two-Week Strength and Hypertrophy Intro
author: Coach Alvarez
---
/// Coach notes: after Week 2, repeat the block or add a deload week.

// Build consistent technique on the main lifts while pushing accessory reps.
# Week 1

// Focus on controlled eccentrics on all lower-body accessories.
## Lower
// Brace hard before descending; keep chest tall out of the hole.
Back Squat, barbell[1-2] / ...Main Compound [1:3] / 100kg

// Hinge at the hips and keep the bar close to the shins.
Romanian Deadlift, barbell[1-2] / ...Hypertrophy Set [1:3] / 75kg

Split Squat, dumbbell[1-2] / 3x10 16kg @8 / 90s / superset: Finisher
Plank[1-2] / 3x1 45s|60s / superset: Finisher

## Upper
// Drive the bar straight overhead and lock out with ribs stacked.
Overhead Press, barbell[1-2] / ...Main Compound [1:3] / 45kg

// Full stretch at the bottom; pause briefly at the top.
Chin-Up[1-2] / 3x8+ 5kg / 120s / progress: sum(28, 2.5kg)

Incline Dumbbell Press, dumbbell[1-2] / ...Hypertrophy Set [1:3] / 22kg
Face Pull, cable[1-2] / 3x15 18kg / 60s / superset: Upper Finisher
Hammer Curl, dumbbell[1-2] / 3x12 12kg / 60s / superset: Upper Finisher

## Templates
Main Compound / 3x5 @8 / 180s \
  / warmup: 1x5 40%, 1x3 60%, 1x1 80% \
  / progress: lp(2.5kg, 1, 0, 5kg, 2, 0) \
  / used: none

Hypertrophy Set / 3x8-12 @8 / 90s \
  / warmup: none \
  / progress: dp(2.5kg, 8, 12) \
  / used: none

# Week 2

## Lower
// Add an explosive primer before squatting in Week 2.
Box Jump[1] / 3x3 / 90s / warmup: none

## Upper
// ...Overhead Press, barbell [1:1]
Push Press, barbell / 3x3 52.5kg / 150s
```

Notice how placing `## Templates` as Day 3 of Week 1 keeps Day 1 (`Lower`) and
Day 2 (`Upper`) aligned across both weeks, while `[1:3]` pins every template
reuse back to Week 1's Templates day so repeated lines resolve cleanly in
Week 2.

---

## Validating and Formatting with the CLI

You can check and format any `.wkl` file from the command line with the
`workload` CLI:

```sh
# Validate a strict Liftoscript-compatible program
workload validate program.wkl

# Validate with an exercise catalog and extended-mode front matter
workload validate --extended --exercises exercises.json program.wkl

# Format a program in place without changing its meaning
workload format --extended program.wkl

# Convert a program to its JSON model
workload to-json --extended program.wkl
```

For full CLI options, exit codes, and JSON schemas, see the [README](../README.md).
For formal syntax, resolution, addressing, and write-back semantics, see the
[Workload Language Specification](spec.md) and [grammar.ebnf](grammar.ebnf).
