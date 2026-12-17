<h1 align="center">
  <img src="docs/images/workload-icon.svg" alt="" width="96" height="96">
</h1>

<h1 align="center">
    Workload
</h1>

<h3 align="center">A language specification for encoding training programs.</h3>

<p align="center">Inspired by and compatible with <a href="https://github.com/astashov/liftosaur">Liftoscript</a>. Written in Rust.</p>

<p align="center">
  <a href="#building">Building</a> ·
  <a href="#checks">Checks</a> ·
  <a href="#conformance-cases">Conformance cases</a> ·
  <a href="#model-schema">Model schema</a> ·
  <a href="#clean-implementation-rule">Clean-implementation rule</a> ·
  <a href="#undocumented-input">Undocumented input</a> ·
  <a href="#layout">Layout</a> ·
  <a href="#license">License</a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/status-early-orange" alt="Status: early">
  <a href="#license"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue" alt="License: MIT OR Apache-2.0"></a>
  <img src="https://img.shields.io/badge/rust-1.85%2B-informational" alt="Rust 1.85 or later">
</p>

**An independent implementation of a scripting language designed to encode training programs.**
It's designed to be compatible with Liftoscript, the training program syntax used by Liftosaur, while
being reimplemented from the ground up without leveraging any of Liftosaur's source code.

The v0.1 release will include a specification, JSON schemas, a conformance suite, a Rust crate, a command-line
tool, and a browser package.

> Status: early. The library has these parts:
>
> - `workload::parse` splits program text into lines and parses each
>   exercise line: its header, and every section as a set list,
>   section-wide values, a reuse or a property. It attaches descriptions
>   and notes to the exercise, week or day line below them.
> - `workload::model::Program::from_tree` builds the program model from a
>   parse: its weeks, days and exercise entries, each with its span in the
>   source. `Program::structure_errors` reports exercise lines with no day
>   line above them in their week, and day lines with no week line above
>   them, once for each run of them.
> - `Program::to_json` gives the model as JSON, and `Program::from_json`
>   reads that JSON back and checks it. `schemas/program.schema.json`
>   describes the JSON.
> - `workload::resolve` checks the exercise names of a program against an
>   `ExerciseList` that the caller supplies. Each `Exercise` in the list has
>   a name and an `ExerciseOrigin`, built in or custom. It also places each
>   exercise line in every week of its range and orders each day by the
>   lines' order numbers. It resolves reuse between lines and applies
>   section-wide values, so each `ResolvedExercise` has its set lists. Each
>   also has its progression, update script, `Warmup`, description, and
>   superset group, copied through a reuse or inherited from other weeks,
>   and `ResolvedDay::supersets` groups a day's exercises. Template lines,
>   with `used: none`, are left out of the days but can still be reused.
>   Its errors name the week they are in. A reuse whose week or day the
>   program does not have says so.
> - `workload::resolve` also checks values written in the program: an RPE
>   from 0 to 10, a set label of at most 8 characters, `lp` attempts of 1
>   or more, and at most 1000 sets in one set list or warmup. Each problem
>   is reported once, where it is written.
> - `ResolvedExercise::set_variations` and `Warmup::sets` list the
>   concrete sets, each a `ResolvedSet` with its reps, load, RPE, timer,
>   rest, and label. `Resolved::to_json` gives the resolved program as JSON,
>   and `schemas/resolved.schema.json` describes it, with an address for
>   each week, day, exercise, and set.
> - `workload::json` holds `Value`, the JSON value that the model uses, and
>   `json::parse`, which reads JSON text.
>
> A conformance suite holds at least one case for each observed parsing
> and resolver rule. The command-line tool only prints its version.

## Contribution

### Clean-implementation rule

Workload is an independent implementation. It is not derived from Liftosaur's
source code.

1. **Allowed sources:** the public Liftoscript documentation, behavior observed
   by running an unmodified local Liftosaur build (an "oracle session"), and
   this repository's own notes.
2. **Forbidden sources:** upstream implementation files, grammar files, tests,
   and any other upstream source. Nobody working on this repository opens
   them, and neither do coding agents.
3. **Original work:** spec text, grammar notation, type names, examples, test
   inputs, and error messages are written from scratch for this project.
4. **Traceability:** every language rule is marked **(doc)** or
   **(observed)**. Observations are to be recorded against a locally running build of Liftosaur to ensure compliance with licensing and Liftosaur's own terms of use.
5. **Record:** the documentation pages consulted are listed, with their dates,
   in the project's [Parser Design Notes](https://linear.app/overload-apps/document/parser-design-notes-3c5a0b80e5b8). Each oracle session is logged, with its date,
   in [Liftosaur Findings](https://linear.app/overload-apps/document/liftosaur-findings-c1c4081901e2) before work that depends on it is merged.

If you have read an upstream source, please disclose this. Unless you have written consent from the maintainers of Liftosaur, avoid modifying any part of this project which you have intimate awareness of so that this project remains in compliance with Liftosaur's AGPL-3.0 licensing.

### Undocumented input

Liftosaur accepts some input that the documentation doesn't explicitly describe. When a session testing against Liftosaur demonstrates such a case, Workload is modified to behave the same way. The case is
recorded in the [Parser Design Notes](https://linear.app/overload-apps/document/parser-design-notes-3c5a0b80e5b8) as a rule marked **(observed)**, like any other observed behavior.

### Layout

| Path                  | Contents                                                 |
| --------------------- | -------------------------------------------------------- |
| `crates/workload`     | Core library, with no dependencies                       |
| `crates/workload-cli` | The `workload` command-line tool                         |
| `conformance`         | Conformance cases, described below                       |
| `schemas`             | The JSON Schemas for the model and the resolved program  |
| `justfile`            | Setup and check recipes                                  |
| `rust-toolchain.toml` | The Rust toolchain and components that `rustup` installs |
| `AGENTS.md`           | Rules for coding agents                                  |
| `REVIEW.md`           | What to check when reviewing a change                    |

### Building

You need [rustup](https://rustup.rs). The first `cargo` command in this
repository installs the right Rust toolchain, as listed in
`rust-toolchain.toml`.

```sh
cargo build --workspace
cargo test --workspace
cargo run -p workload-cli -- --version
```

Building and testing need nothing else. To run every check locally, install
[just](https://just.systems) with `cargo install just` or `brew install just`,
then install the extra tools once:

```sh
just setup
```

This installs `cargo-llvm-cov`, `cargo-deny`, `cargo-insta` and `cargo-fuzz`
for your user account, plus a nightly toolchain that only the fuzzer uses.

### Checks

CI runs all of these on every push and pull request, using the same recipes
from the `justfile`. Run `just` to list them.

```sh
just check   # every check below except the minimum Rust version and fuzzing
```

| Check                | Command                                   | Catches                                                                                                      |
| -------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Format               | `just fmt-check` (`just fmt` fixes it)    | Formatting differences                                                                                       |
| Lint                 | `just lint`                               | Clippy and compiler warnings, including missing docs and needlessly public items                             |
| Tests                | `just test`                               | Unit, integration, snapshot (`insta`) and property (`proptest`) tests                                        |
| Coverage             | `just coverage`                           | Any line, region or function the unit and CLI tests don't run. The threshold is 100%                         |
| Conformance          | `just conformance`                        | A case in `conformance/` that fails, or a rule that no case cites                                            |
| Schema               | `just schema`                             | Model or resolved JSON that does not match its schema, a `kind` no output shows, or a bad address            |
| No core dependencies | `just core-deps`                          | Any dependency added to `crates/workload`                                                                    |
| Dependencies         | `just deny`                               | Security advisories, disallowed licenses, unknown sources                                                    |
| Fuzzing              | `just fuzz`                               | Crashes on generated input. Runs each target for 60 seconds; `just fuzz 600` runs longer                     |
| Minimum Rust version | `cargo +1.85 build --workspace` (CI only) | Code that needs a newer compiler than the crate declares                                                     |

When a snapshot test fails because the output changed, `just review` shows
each change and lets you accept or reject it.

Before a release, run the **Release checks** workflow by hand. It uses
`cargo-semver-checks` to compare the public API with the last published
version, so it works only after the first release.

### Conformance cases

Each case is represented by a Workload program and the result that the parser, and the resolver when a case asks for it, must produce from it. Any implementation can run the same cases. The Rust runner is located at
`crates/workload/tests/conformance/main.rs`. Run it with `just conformance`.

#### Layout

- `conformance/rules.json` lists conformance rules. Each rule has an `id`, the
  `rule` text, and its `source`, and no other key. The `source` names the
  oracle sessions that showed the rule.
- `conformance/<area>/<name>.wkl` is the input of a case. The area is the
  part of a rule id before the `.`, such as `header` or `sets`.
- `conformance/<area>/<name>.json` is the expectation for that input.

Every `.wkl` file needs a `.json` file with the same name.
Any other file is an error. Hidden files are skipped.

#### Input

The `.wkl` file is UTF-8. It is parsed byte for byte, including its line
endings, trailing whitespace, and a missing final line break. The
`.gitattributes` file stops Git from changing its line endings. To write a
file with `\r\n` endings or no final line break, use `printf`.

#### Expectation

The `.json` file holds one object with these keys:

- `rules` is required. It is a non-empty array of ids from `rules.json`
  that the case shows.
- `diagnostics` is required. It is the array of errors that the parser
  reports, in source order. `[]` means that the input has no syntax errors.
- `structure` is optional. It is the array of errors in how the program's
  lines are arranged, from `Program::structure_errors` on the model that
  the runner builds from the tree, in source order. Each error has the
  shape of a diagnostic. A case without it does not check these errors.
- `tree` is optional. It is the expected tree.
- `model` is optional. It is the expected program as written: the weeks,
  days and exercise entries that the runner builds from the tree, with the
  headings, descriptions and notes that attach to them.
- `exercises` is optional. It is an array of exercise names, the exercise
  list that the resolver gets. Each name is a built-in exercise. Give it to
  check the resolver.
- `resolution` is required when `exercises` is given, and an error
  without it. It is the array of the resolver's errors, in source order.
  `[]` means that the resolver reports none.
- `resolved` is optional, and an error without `exercises`. It is the
  expected resolved program, from `Resolved::to_json`.
- `note` is optional. It is a sentence for the reader, and the runner does
  not match it. Use it to say which part of the expectation is Workload's
  own choice.

Any other key is an error.

#### Matching

The runner turns the parse, the structure errors, the model, the
resolver's errors, and the resolved program into JSON, in the shapes
outlined below, and matches the expectation against them:

- An object matches when every key in the expectation is in the output and
  its value matches. Keys that the expectation leaves out are ignored. A
  key that the output does not have is an error.
- An array matches when it has the same length and each item matches.
- Any other value matches when it is equal.

So an expectation holds only what its rules are about. To assert that a
value is absent, write `null`.

Each case also checks that the tree prints back to the input byte for
byte.

A rule records what upstream does. Upstream reports an error as a position
only, so the `expected` id and the `found` text of a diagnostic are
Workload's own. Where the rule's source records no position, the position
is Workload's own too.

The suite fails when a case cites an id that is not in `rules.json`, or
when a rule in `rules.json` is not cited by any case. It reports every
failure together, each with its file, the path of the value (such as
`tree.lines[2].header.weeks.last`) and the expected and actual values.

#### Output shape

Keys are camel case. Every key is always present, with `null`
used for absent values. A `kind` key distinguishes variants of a given entity.

The diagnostics, the structure errors and the tree. A structure error
has the shape of a diagnostic:

```text
Tree         { lines: [Line] }
Line         { kind: "blank" | "week" | "day" | "note" | "description" | "exercise",
               text, ending: "eof" | "lf" | "crlf" }
               An exercise line adds  header: Header | null, sections: [Section]
               An exercise, week or day line adds  descriptions: [Description], notes: [Note]
Header       { label, variants: [{ name, current }], equipment, order, weeks: { first, last } | null }
Section      { kind, text } and, by kind:
               "sets"       current, groups: [SetGroup]
               "overrides"  modifiers: [Modifier]
               "reuse"      label, name, week, day
               "property"   key, value: Value
               "invalid"    nothing more
SetGroup     { count, reps: Reps, second: { count, reps: Reps } | null, modifiers: [Modifier] }
Reps         { min, max, amrap }
Modifier     { kind } and, by kind:
               "load"       amount, unit: "lb" | "kg" | "%", asks
               "ask-load"   nothing more
               "rpe"        value, logs
               "rest"       seconds
               "timer"      seconds, countsUp, rest
               "auto"       nothing more
               "label"      text
Value        { kind } and, by kind:
               "progress"   progression: Progression
               "update"     variables: [Variable], script: Script | null
               "warmup"     sets: { current, groups: [SetGroup] } | null
               "superset"   name
               "unused"     nothing more
               "tags"       numbers
               "unknown"    text
Progression  { kind } and, by kind:
               "none"       nothing more
               "lp"         increase: Amount, attemptsNeeded, currentAttempt, decrease: Amount | null,
                            failedAttemptsNeeded, currentFailedAttempt
               "dp"         increase: Amount, minReps, maxReps
               "sum"        repsThreshold, increase: Amount
               "custom"     variables: [Variable], script: Script | null
Amount       { amount, unit }
Variable     { name, prompts, value: { amount, unit: "lb" | "kg" | "%" | null } }
Script       { kind } and, by kind:
               "block"      text
               "reuse"      label, name, week, day
Description  { lines: { start, end }, current, content: Content }
Content      { kind } and, by kind:
               "text"       text
               "reuse"      column, text, label, name, week, day
               "empty"      nothing more
               "invalid"    nothing more
Note         { line, text }
Diagnostic   { line, column, found, expected, week }
```

The model, which `Program::to_json` gives. A header, set group, modifier,
value, progression, script and content have the same shape as in the
tree:

```text
Program      { weeks: [Week] }
Week         { heading: Heading | null, days: [Day] }
Day          { heading: Heading | null, entries: [Entry] }
Heading      { name, span: Span, descriptions: [Description], notes: [Note] }
Entry        { span: Span, header: Header | null, headerText, headerSpan: Span,
               sections: [Section], descriptions: [Description], notes: [Note] }
Section      { kind, span: Span, text } and the fields of its kind, as in the tree
Description  { span: Span, current, content: Content }
Note         { span: Span, text }
Span         { start: Location, end: Location }
Location     { line, column }
```

Some values need more detail:

- A line's `text` is the whole logical line without its final line break.
- A section's `text` is the text between its `/` and the next `/` or the
  end of the line, whitespace included.
- `amount` and the `value` of an RPE are strings, written as in the input,
  such as `"72.5"` or `"-2.5"`. A `unit` is `null` when the input has none.
- A description's `lines` are indexes into `tree.lines`. `end` is not part
  of the range. A note's `line` is an index into `tree.lines` too.
- A diagnostic's `line` counts from 1. Its `column` counts from 0, in UTF-16
  code units. `found` is the text at that place, or `""` at the end of a
  line.
- A diagnostic's `expected` is an id of the form `<group>.<variant>`, such
  as `sets.count-and-reps`. The runner composes it from the name of the Rust
  `Expected` variant in kebab case. The groups of `diagnostics` are `line`,
  `exercise`, `header`, `sets`, `reuse`, `property`, `description`, and
  `number`. The group of `structure` is `program`, and the group of
  `resolution` is `resolve`.
- A diagnostic's `week` is the number of the week the error is in,
  counted from 1, or `null` when the error is not about one week. Only the
  resolver names a week, for an error about a line in one week, such as a
  reuse that finds no line there.
- A `heading` is `null` when the program has no week or day line at that
  place. Every exercise line still needs a week and a day to exist under, so
  the model makes one with no heading:
  - Lines before the first week line go under a week with a `null` heading.
  - Exercise lines before the first day line of their week go in a day
    with a `null` heading.
  - A program with no headings is one such week that holds one such day.

  An exercise line in a day with a `null` heading is considered an error. `Program::structure_errors` reports it as
  `program.day-line`, once for each such day, at the day's first exercise
  line.

  A day line in a week with a `null` heading is an error too.
  `Program::structure_errors` reports it as `program.week-line`, once for
  such a week, at the week's first day line. Its `found` is `##`, a space
  and the day's name.

- A heading's `name` is the rest of its line after its `#` marks and the
  whitespace after them.
- A location's `line` counts from 1 and its `column` from 0, in UTF-16 code
  units. A span's `end` is the place just after its
  last character, and a line's span leaves out its line break. An entry
  joined over several physical lines spans all of them, and so does a
  description of several `//` lines.
- An entry's `headerText` is the text before the first `/` that starts a
  section, whitespace included. Its `header` is `null` when the header has
  an error.

`Program::from_json` converts the model back from JSON into a program. The JSON comes from outside the program, so it is checked as strictly as the parser checks text. A
program it returns encodes back to the same JSON, with the keys of each
object in the order that `Program::to_json` provides.

- Every object has exactly the keys of its shape, and every value has the
  type of its shape. As is customary with JSON, the keys may be arbitrarily ordered, but the order of an array's items matters. A whole number fits in 32 bits, a location's `line` is at least 1, and a span does not start after it ends.
- An entry holds its content twice: as text (`headerText` and the `text`
  of each section) and as parsed values (`header`, the fields of each
  section, and the spans). The text is the one that counts.
  `Program::from_json` joins the text with `/`, parses it as an exercise
  line, and rejects the entry unless its parsed values match what the
  parser gives. The next rule covers `descriptions` and `notes`.
  - Spans are counted from the entry's `span.start`. So an entry may move
    to another place in the program when all of its spans move with it,
    if the lines stay in source order.
  - To change an entry, change its text and send the values that the new
    text parses to. A change to a parsed value alone, such as a name in
    `header`, is rejected. This limit goes away once Workload can print
    an entry's text from its values.
- A heading's `name`, a note's `text`, and a description's `current` and
  `content` must be ones that the parser can give. A heading holds at most
  one description.
- Only the first week, and the first day of a week, may have a `null`
  heading, and such a week or day is never empty.
- The week, day, and exercise lines are in source order: each starts on a
  later line than the one before it ends on.

An error names the path of the first value that breaks a rule, such as
`weeks[0].days[1].entries[0].header.variants[0].name`.

### Model schema

`schemas/program.schema.json` is a strict JSON Schema (draft 2020-12) for
the value that `Program::to_json` returns. Every object lists all of its
keys as required and allows no other key. A whole number fits a `u32`. A
decimal, such as an `amount`, is a string.

`schemas/resolved.schema.json` is the same kind of schema for the value
that `Resolved::to_json` returns. A definition that both schemas have,
such as `Span` or `Decimal`, is the same in both. Its shape is documented
on `Resolved::to_json`:

```text
Resolved      { weeks: [Week], progressions: [{ exercise: Identity, progression }] }
Week          { week, name, description, days: [Day] }
Day           { day, name, description, exercises: [Exercise] }
Exercise      { exercise: Identity, span: Span, variants: [{ name, current }], equipment,
                description, superset, warmup: Warmup, setVariations: [SetVariation],
                progression, update: { variables, script } | null }
Identity      { label, names }
SetVariation  { variation, current, sets: [Set] }
Warmup        { kind: "default" | "none" | "sets" }, and "sets" adds sets: [Set]
Set           { set, reps: { min, max, amrap }, load: { amount, unit } | null, asksLoad,
                rpe: { value, logs } | null, timer: { seconds, countsUp } | null,
                rest, auto, label }
```

An address points at a week, a day, an exercise, or a set of a resolved
program. It holds the keys of the same name on the path down to it:

```text
WeekAddress      { week }
DayAddress       { week, day }
ExerciseAddress  { week, day, exercise: Identity }
SetAddress       { week, day, exercise: Identity, variation, set }
```

`variation` is `null` for a warmup set. An address is unique in a program,
and the same program text always gives the same addresses. An edit can
move them: a week inserted above renumbers the later ones. So data kept
outside the program should store an address with a hash of the program
text. Equipment, order numbers, the place in the day, and the `!` marks are
not part of an address. The schema defines the four shapes, and `Address`
as any of them.

`just schema` runs `crates/workload/tests/schema.rs`. For each schema, it
validates the output of every `.wkl` file in `conformance/` and of the
fixtures `every-construct.wkl` and `every-resolved-kind.wkl` in
`crates/workload/tests/schema/`. It fails when a schema declares a `kind`
that no output shows. It also fails when a schema accepts an output with a
key removed, a key added, or a value of the wrong form. It checks that
every address built from a resolved output is valid and unique, and that
the two schemas define a shared name the same way.

When the model's or the resolved program's shape changes, change its
schema in the same commit. A new kind needs a line in a fixture, so that
the schema test sees it.

## License

You may use Workload under either of these licenses:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

Unless you say otherwise, any contribution you submit for inclusion is dual
licensed as above, with no additional terms or conditions.
