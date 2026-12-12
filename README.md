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

> Status: early. The library splits program text into lines and parses each
> exercise line: its header, and every section as a set list, section-wide
> values, a reuse or a property. It attaches descriptions and notes to the
> exercise, week or day line below them. A conformance suite holds at least
> one case for each observed parsing rule. The command-line tool only prints
> its version.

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

| Check                | Command                                   | Catches                                                                                  |
| -------------------- | ----------------------------------------- | ---------------------------------------------------------------------------------------- |
| Format               | `just fmt-check` (`just fmt` fixes it)    | Formatting differences                                                                   |
| Lint                 | `just lint`                               | Clippy and compiler warnings, including missing docs and needlessly public items         |
| Tests                | `just test`                               | Unit, integration, snapshot (`insta`) and property (`proptest`) tests                    |
| Coverage             | `just coverage`                           | Any line, region or function the unit and CLI tests don't run. The threshold is 100%     |
| Conformance          | `just conformance`                        | A case in `conformance/` that fails, or a rule that no case cites                        |
| No core dependencies | `just core-deps`                          | Any dependency added to `crates/workload`                                                |
| Dependencies         | `just deny`                               | Security advisories, disallowed licenses, unknown sources                                |
| Fuzzing              | `just fuzz`                               | Crashes on generated input. Runs each target for 60 seconds; `just fuzz 600` runs longer |
| Minimum Rust version | `cargo +1.85 build --workspace` (CI only) | Code that needs a newer compiler than the crate declares                                 |

When a snapshot test fails because the output changed, `just review` shows
each change and lets you accept or reject it.

Before a release, run the **Release checks** workflow by hand. It uses
`cargo-semver-checks` to compare the public API with the last published
version, so it works only after the first release.

### Conformance cases

Each case is represented by a Workload program and the result that the parser must produce from it. Any implementation can run the same cases. The Rust runner is located at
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
- `diagnostics` is required. It is the array of errors in source order.
  `[]` means that the input has no errors.
- `tree` is optional. It is the expected tree.
- `note` is optional. It is a sentence for the reader, and the runner does
  not match it. Use it to say which part of the expectation is Workload's
  own choice.

Any other key is an error. `model` and `resolved` are reserved for later
stages and are rejected for now.

#### Matching

The runner turns the parse into JSON, in the shape outlined below, and
matches the expectation against it:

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
Variable     { name, prompts, value: Amount }
Script       { kind } and, by kind:
               "block"      text
               "reuse"      label, name, week, day
Description  { lines: { start, end }, current, content: Content }
Content      { kind } and, by kind:
               "text"       text
               "reuse"      label, name, week, day
               "empty"      nothing more
               "invalid"    nothing more
Note         { line, text }
Diagnostic   { line, column, found, expected }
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
  `Expected` variant in kebab case. The groups are `line`, `exercise`,
  `header`, `sets`, `reuse`, `property`, `description`, and `number`.

## License

You may use Workload under either of these licenses:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

Unless you say otherwise, any contribution you submit for inclusion is dual
licensed as above, with no additional terms or conditions.
