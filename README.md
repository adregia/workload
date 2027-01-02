<h1 align="center">
  <img src="docs/images/workload-icon.svg" alt="" width="96" height="96">
</h1>

<h1 align="center">
    Workload
</h1>

<h3 align="center">A language specification for encoding training programs.</h3>

<p align="center">Inspired by and compatible with <a href="https://github.com/astashov/liftosaur">Liftoscript</a>. Written in Rust.</p>

<p align="center">
  <a href="docs/guide.md">Language guide</a> ·
  <a href="#command-line-tool">Command-line tool</a> ·
  <a href="#react-native-and-web-package">React Native and Web package</a> ·
  <a href="#building">Building</a> ·
  <a href="#checks">Checks</a> ·
  <a href="#releases">Releases</a> ·
  <a href="#conformance-cases">Conformance cases</a> ·
  <a href="#model-schema">Model schema</a> ·
  <a href="#oracle-runs">Oracle runs</a> ·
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

Each release includes a specification, JSON schemas, a conformance suite, a Rust crate, a command-line
tool, and an npm package for React Native and the Web.

> **New to Workload?** Start with the **[Workload Language Guide](docs/guide.md)** for a progressive,
> example-led walkthrough written for coaches and lifters. Looking for formal rules and parser
> internals? See the [Language Specification](docs/spec.md) and [EBNF grammar](docs/grammar.ebnf).

> **Status: early.** The library currently provides the following components:
>
> - `workload::parse` (strict Liftoscript compatibility, the default) and
>   `workload::parse_with_mode` (`ParseMode::Strict` or `ParseMode::Extended`)
>   split program text into lines and parse each exercise line, extracting its
>   header and classifying every section as a set list, section-wide overrides,
>   a reuse, or a property. They also attach descriptions and notes to the
>   exercise, week, or day line immediately beneath them. Extended mode
>   accepts a leading opaque `---` front matter block; strict mode rejects it.
> - `workload::model::Program::from_tree` constructs the program model from
>   a parse tree: any leading front matter, weeks, days, and exercise entries,
>   each retaining its source span. `Program::structure_errors` reports
>   structural violations (exercise lines without a preceding day line in their
>   week, and day lines without a preceding week line) once for each run of
>   them. `Program::parse` builds the model directly from program text, and
>   returns the syntax and structure errors together in source order.
> - `Program::to_json` serializes the model to JSON, and `Program::from_json`
>   deserializes and strictly validates it. The format is defined in
>   `schemas/program.schema.json`.
> - `workload::resolve` validates exercise names and equipment against a
>   caller-supplied `ExerciseList`, reporting each unknown name as an error of
>   its own. Each `Exercise` pairs a name with an `ExerciseOrigin` (built-in or
>   custom) and, optionally, its default equipment. The list also names the
>   equipment that exists, and `ExerciseList::from_json` reads the whole list
>   from JSON. The resolver expands each exercise line
>   across every week in its range, orders each day by its lines' order
>   numbers, resolves reuse between lines, and applies section-wide overrides
>   so that every `ResolvedExercise` carries its concrete set lists. Each
>   resolved exercise also carries its progression, update script, `Warmup`,
>   and description (whether written directly, copied via reuse, or inherited
>   from other weeks), along with its own superset group, while
>   `ResolvedDay::supersets` groups a day's exercises into supersets.
>   `ResolvedExercise::sources` identifies the line that writes the exercise's
>   sets, warmup, progression, and description, and whether each value comes
>   from its own line, another line of the same exercise, or a reuse. Template
>   lines (`used: none`) are omitted from resolved days, though they remain
>   available as reuse targets. Week-scoped diagnostics identify the week in
>   which they occur, and any reuse targeting a nonexistent week or day is
>   reported explicitly.
> - `workload::resolve` also validates written value bounds: set labels of at
>   most 8 UTF-16 code units (in set lists, section-wide sections, and
>   warmups) and at most 1000 sets per set list or warmup. Each violation is
>   reported once at the site where it's written.
> - `ResolvedExercise::set_variations` and `Warmup::sets` expose concrete
>   `ResolvedSet` entries, each with its reps, load, RPE, timer, rest, and
>   label. `Warmup::Sets` carries a `WarmupLists`, the set list of each
>   `warmup:` section as written. `Resolved::to_json` serializes the resolved
>   program to JSON conforming to `schemas/resolved.schema.json`, which also
>   defines address schemas for identifying any week, day, exercise, or set.
> - `workload::CompletedWorkout` records what an athlete did in one session,
>   set by set: the reps, weight, and RPE of each set, named by the resolved
>   program's addresses. `CompletedWorkout::from_json` and `to_json` read and
>   write the format defined in `schemas/completed-workout.schema.json`, so
>   that workout logs can store the same record.
> - `workload::AthleteSettings` specifies the athlete settings that write-back
>   requires for percentages, unit conversion, and rounding: the athlete's
>   unit, and a one-rep max and rounding increment for each exercise.
>   `AthleteSettings::to_json` serializes them to JSON conforming to
>   `schemas/athlete-settings.schema.json`, and `AthleteSettings::from_json`
>   deserializes and strictly validates them. Workload supplies no defaults.
> - `workload::write_back` writes a completed workout back into program text.
>   It evaluates the built-in progressions (`lp`, `dp`, and `sum`) and returns
>   the rewritten text, the byte-range edits applied to produce it, and an
>   error for each nonexistent address or skipped exercise. The rewritten text
>   resolves to the same program as upstream's rewritten text, while untouched
>   bytes stay verbatim. Changes that depend on the athlete (percentage
>   increments, percentage-based sets whose weight changes, or cross-unit
>   weights) need `workload::AthleteSettings`, an optional input; without it
>   they leave the exercise unchanged, as does a workout performed on a
>   reusing line whose target supplies a different kind of progression from the
>   one its exercise copies.
> - `workload::print` prints one piece of program text from the values in an
>   editor's form: a header, a section, an entire exercise line, a week or day
>   heading, a description, a note, or the set variations of a resolved
>   exercise. It parses the text before returning it, and reports an error for a
>   piece whose text would parse back to different values. The pieces are
>   defined in `schemas/builder.schema.json`.
> - `workload::edit_structure` inserts, removes, and moves the weeks and days of
>   a program, updating repeated lines, week ranges, and reuses to match. It
>   resolves the edited text and compares it with the original before returning
>   it. If the meaning of anything that the edit keeps would change, it reports
>   the reasons instead.
> - `workload::format` lays out a program's text consistently without changing
>   what it means (see [Format rules](#format-rules)). A program with syntax or
>   structure errors isn't formatted; its errors are returned instead.
> - `Expected::code` and `EvaluateExpected::code` return the stable code of a
>   diagnostic or a write-back error (such as `resolve.known-exercise`), so that
>   an app can act on one kind of error without matching its words.
>   [docs/diagnostic-codes.md](docs/diagnostic-codes.md) lists every code.
> - `workload::json` provides `Value`, the model's JSON representation,
>   along with `json::parse` for parsing JSON text.
> - [docs/guide.md](docs/guide.md) provides an example-led, user-facing guide to
>   the Workload language for coaches and lifters, with every example verified
>   against the parser, resolver, and write-back engine in CI.
> - [docs/spec.md](docs/spec.md) and [docs/grammar.ebnf](docs/grammar.ebnf)
>   publish the language-neutral specification and ISO/IEC 14977 EBNF
>   grammar, citing the conformance cases for every rule, documenting the
>   address scheme and training-record boundary, and listing every deliberate
>   difference from upstream.
>
> The conformance suite includes at least one test case for every observed
> parsing, resolution, and write-back rule, and Workload agrees with upstream
> on every one of its cases. The few places where Workload differs on purpose
> are the recorded decisions under `oracle/decisions` (see
> ["Oracle" runs](#oracle-runs)). The [command-line tool](#command-line-tool)
> validates program files, formats them, and converts them to JSON. The
> [React Native and Web package](#react-native-and-web-package) runs the
> parser, the resolver, the printer, the structure editor, the formatter, and
> write-back on iOS, Android, and the Web.

## Command-line tool

Install the `workload` tool from a checkout of this repository:

```sh
cargo install --path crates/workload-cli
```

It has three commands:

```sh
workload validate [--exercises LIST.json] [--extended] FILE...
workload format [--check] [--extended] FILE...
workload to-json [--extended] FILE
```

- `validate` reports the errors in each program.
- `format` rewrites each program in place with a consistent
  [layout](#format-rules).
- `to-json` prints the program model as written, in the format of
  `schemas/program.schema.json`, on one line.

Options may come before or after the files, and every argument after `--` is a
file. `--extended` accepts front matter at the start of a program.
`workload --help` lists the options, and `workload --version` prints the
version.

### Output and exit codes

| Exit code | Meaning                                                                     |
| --------- | --------------------------------------------------------------------------- |
| 0         | Success                                                                     |
| 1         | A program has errors, or `format --check` found a file to format            |
| 2         | The arguments, a file, the exercise list, or the output couldn't be used    |

With several files, each one is processed even when another fails, and the
highest code is returned.

Standard output carries only what a command was asked for: the JSON from
`to-json`, the paths of the files to format from `format --check`, the help, or
the version. Errors go to standard error. Each error in a program is one line,
like this:

```text
plan.wkl:7:12: error: expected an exercise line that the reuse names, found `...Lunge`, in week 2
```

The line and the column are both 1-based, as editors and CI log matchers read
them, and the column counts UTF-16 code units. (In the library's diagnostics,
columns are 0-based.) The week is present only when the error is scoped to a
single week.

Other problems start with `workload:`:

- A file or an exercise list that can't be used: `workload: <path>: <reason>`.
- Output that can't be written: `workload: standard output: <reason>`.
- Arguments that can't be used: `workload: <reason>`, followed by the usage.

Control characters in any error are escaped, so a line break in a path is shown
as `\n`.

Every command refuses a program that has a syntax error or a structural error
(such as an exercise line with no day line above it): the command reports the
errors, writes nothing to standard output for that program, and leaves the file
unchanged.

### Validating against an exercise list

`validate` also resolves the program, which finds errors such as a reuse with
no target. It does so only once the program has no syntax or structural errors,
because one of those can cause misleading errors on other lines.

Workload ships no exercise list, so by default `validate` doesn't check
whether exercises and equipment exist. To check them, pass the list as a JSON
file:

```json
{
  "exercises": ["Ring Dip", { "name": "Row", "equipment": "barbell" }],
  "equipment": ["cable", "dumbbell"]
}
```

- `exercises` (required): the exercises. Each is a name, or an object with a
  `name` and its default `equipment` (which may be `null`). An object needs both
  keys.
- `equipment` (optional): the other equipment that a line may name. The default
  equipment of an exercise is always known.

Any other key, or a value of another type, is an error.

Without a list, the default equipment of an exercise isn't known either, so
`Row` and `Row, barbell` count as different exercises. For example, a reuse
written `...Row, barbell` is reported as missing its target when the line it
names is written `Row`. Pass a list to avoid this.

### Format rules

`format` changes only the layout of a program, never what the program means:

- Spaces, tabs, and carriage returns are removed from the start and the end of
  each line, apart from the exceptions below.
- A heading has one space after its marker. The marker is `#` for a week and
  `##` for a day, so `###Pull` becomes `## Pull`. A heading without a name is
  only its marker.
- The header and the sections of an exercise line are separated by ` / `.
- Consecutive blank lines become one empty line, and blank lines at the start
  and the end of a file are removed.
- Every line keeps its own line ending (`\n` or `\r\n`). When the last line has
  none, it gets the same one as the line above it, or `\n` if it's the only
  line.

Everything else stays as written, including front matter, the inside of a
script block, the line breaks and indentation of lines continued with `\`
(including a `/` that starts a continued line), and the text inside headers,
sections, descriptions, and notes. `format` isn't Liftosaur's own printer: it
doesn't reorder or rewrite sections, join continued lines, or drop default
equipment.

`format --check` changes no files. It prints the path of each file that `format`
would change, one per line.

`workload::format` applies the same rules in the library, as does `format` in the
[React Native and Web package](#react-native-and-web-package).

## React Native and Web package

`crates/workload-uniffi` builds the npm package `workload-uniffi`: the parser,
the resolver, the printer, the structure editor, the formatter, and write-back
for apps that run on iOS, Android, and the Web, with TypeScript types generated
from `schemas/`. iOS and Android run native code, and browsers and Node.js run
WebAssembly.
[UniFFI](https://mozilla.github.io/uniffi-rs/) and
[uniffi-bindgen-react-native](https://github.com/jhugman/uniffi-bindgen-react-native)
generate its bindings. It isn't on npm yet, and `"private": true` in its
`package.json` prevents publishing it by accident.

The release workflow attaches the package to each GitHub release, so another
repository can install it by version. For version `X.Y.Z`, run:

```sh
npm install https://github.com/adregia/workload/releases/download/vX.Y.Z/workload-uniffi-X.Y.Z.tgz
```

An Expo app also needs
[a few more steps](crates/workload-uniffi/README.md#in-an-expo-app). To build
the package for the Web and Node.js from this repository, first set up the tools
as [Building](#building) describes, and then run:

```sh
just uniffi
```

`just uniffi-android` and `just uniffi-ios` each build it with the native library
for one platform. `just uniffi-pack` builds it with both, and packs it into a
tarball in `target/uniffi-pack`. It fails if a library is missing, and only a Mac
can build the one for iOS. On Linux, `just uniffi-pack android` packs the
package without iOS. An [example app](crates/workload-uniffi/example/README.md) gets
the same results on an Android emulator, on an iPhone simulator, and in Chromium
as in Node.js.

The package's [README](crates/workload-uniffi/README.md) has a usage example,
describes each function, explains how to add the package to an Expo app, and
lists the generated files.

## Contribution

### Clean-implementation rule

Workload is an independent implementation and is not derived from Liftosaur's
source code.

1. **Allowed sources:** the public Liftoscript documentation, behavior observed
   by running an unmodified local Liftosaur build (an "oracle session"), and
   this repository's own notes.
2. **Forbidden sources:** upstream implementation files, grammar files, tests,
   and any other upstream source material. Neither contributors nor coding
   agents may open or consult them.
3. **Original work:** specification prose, grammar notation, type names,
   examples, test inputs, and error messages are written from scratch for this
   project.
4. **Traceability:** every language rule is marked **(doc)** or
   **(observed)**. Observations are to be recorded against a locally running
   build of Liftosaur to ensure compliance with licensing and Liftosaur's own
   terms of use.
5. **Record:** the documentation pages consulted are listed, with their dates,
   in the project's [Parser Design Notes](https://linear.app/overload-apps/document/parser-design-notes-3c5a0b80e5b8).
   Each oracle session is logged, with its date, in
   [Liftosaur Findings](https://linear.app/overload-apps/document/liftosaur-findings-c1c4081901e2)
   before any work that depends on it is merged.

If you have read an upstream source, please disclose this. Unless you have written consent from the maintainers of Liftosaur, avoid modifying any part of this project which you have intimate awareness of so that this project remains in compliance with Liftosaur's AGPL-3.0 licensing.

### Undocumented input

Liftosaur accepts some input that the documentation doesn't explicitly
describe. Whenever an oracle session against Liftosaur demonstrates such a
case, Workload is updated to match that behavior, and the rule is recorded in
the [Parser Design Notes](https://linear.app/overload-apps/document/parser-design-notes-3c5a0b80e5b8)
as **(observed)**, just like any other observed behavior.

### Layout

| Path                  | Contents                                                         |
| --------------------- | ---------------------------------------------------------------- |
| `crates/workload`     | Core library (zero dependencies)                                 |
| `crates/workload-cli` | The `workload` command-line tool                                 |
| `crates/workload-uniffi` | The `workload-uniffi` npm package for React Native and the Web |
| `crates/workload-uniffi-web` | The WebAssembly build of `workload-uniffi`                 |
| `docs`                | [Language guide](docs/guide.md) (`guide.md`), [specification](docs/spec.md) (`spec.md`), [EBNF grammar](docs/grammar.ebnf) (`grammar.ebnf`), and [diagnostic codes](docs/diagnostic-codes.md) (`diagnostic-codes.md`) |
| `conformance`         | Conformance test suite, detailed below                           |
| `oracle`              | Oracle runs against a local Liftosaur checkout, detailed below   |
| `schemas`             | JSON Schemas for all JSON formats                                |
| `justfile`            | Setup and verification recipes                                   |
| `release-please-config.json` | Release settings, and the files whose version each release updates |
| `rust-toolchain.toml` | Rust toolchain, components, and targets, managed by `rustup`     |
| `AGENTS.md`           | Rules for coding agents                                          |
| `REVIEW.md`           | Code review checklist and severity criteria                      |

### Building

Workload requires [rustup](https://rustup.rs). Running your first `cargo`
command in this repository automatically installs the toolchain specified in
`rust-toolchain.toml`.

```sh
cargo build --workspace
cargo test --workspace
cargo run -p workload-cli -- --version
```

Building and running tests require nothing beyond that. To build the
[React Native and Web package](#react-native-and-web-package), or to run the
full local check suite, install [just](https://just.systems) (`cargo install just` or
`brew install just`) and [Node.js](https://nodejs.org) 22.19 or later, then
install the auxiliary tooling once:

```sh
just setup
```

This installs `cargo-llvm-cov`, `cargo-deny`, `cargo-insta`, and `cargo-fuzz`
for your user account, along with a nightly toolchain used exclusively by the
fuzzer. It also installs the `wasm-bindgen` CLI in `target/wasm-bindgen`, at the
version that `Cargo.lock` gives for the crate, because the two must match.

### Checks

CI runs all of these checks, except the write-back model, on every push and
pull request using the same recipes defined in the `justfile`. Run `just` to
list the available targets.

```sh
just check   # runs every check below except MSRV, fuzzing, and the write-back model
```

| Check                | Command                                   | Catches                                                                                                            |
| -------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Format               | `just fmt-check` (`just fmt` fixes it)    | Formatting drift                                                                                                   |
| Lint                 | `just lint`                               | Clippy and compiler warnings, including missing docs and overly broad visibility                                   |
| Tests                | `just test`                               | Unit, integration, snapshot (`insta`), and property (`proptest`) tests                                             |
| Coverage             | `just coverage`                           | Any line, region, or function unexercised by the unit and CLI tests (enforced at 100%)                             |
| Conformance          | `just conformance`                        | Failing cases in `conformance/`, or declared rules that no case cites                                              |
| Schema               | `just schema`                             | JSON violating its schema, unexercised `kind` variants, or invalid addresses                                       |
| Guide examples       | `just guide`                              | Guide examples in `docs/guide.md` drifting from the parser, resolver, or write-back engine                         |
| Oracle comparer      | `just oracle-selftest`                    | Regressions in the oracle comparer or in the test helpers it shares with the conformance runner                    |
| npm package          | `just uniffi-test`                        | A package that fails to generate or build for the Web, or has wrong results, types, or files                       |
| Upstream names       | `just upstream-names`                     | An upstream identifier used anywhere but `oracle/upstream.js`, the one file flagged for legal review               |
| No core dependencies | `just core-deps`                          | Any dependency introduced into `crates/workload`                                                                   |
| Versions             | `just versions`                           | A crate, npm package, specification, grammar, or lockfile whose version differs from the others                    |
| Dependencies         | `just deny`                               | Security advisories, disallowed licenses, and unknown package sources                                              |
| Fuzzing              | `just fuzz`                               | Crashes on generated input (60 seconds per target by default; pass a duration like `just fuzz 600` for longer runs) |
| Write-back model     | `just verify-write-back`                  | Write-back departing from section 10 of the spec, on every program and workout in a bound (run by hand)            |
| Minimum Rust version | `cargo +1.85 build --workspace` (CI only) | Code relying on a newer compiler than the crate's declared MSRV                                                    |

When a snapshot test fails due to changed output, `just review` walks through
each diff interactively so you can accept or reject it.

On release pull requests, the **Release checks** workflow also runs
`cargo-semver-checks` against the last release. It fails if the public API of
`workload` has a breaking change but the release only increments the patch
version. It has nothing to compare until the first release is out.

On pull requests that change the npm package or the `justfile`, the
**Mobile** workflow runs `just uniffi-example` on an Android emulator and an
iPhone simulator. It also runs `just uniffi-pack` on a Mac, and keeps the tarball
as the artifact `workload-uniffi`. `just check` doesn't include these, because
they need the Android SDK and a Mac.

### Releases

The crates, the npm package, the specification, the grammar, and the JSON
Schemas share one version, which follows
[section 1.4 of the specification](docs/spec.md#14-versioning-and-change-numbering).
A release is a `vX.Y.Z` tag and a GitHub release, which has the
[React Native and Web package](#react-native-and-web-package) as
`workload-uniffi-X.Y.Z.tgz`.
Publishing to crates.io and npm isn't automated yet.

[release-please](https://github.com/googleapis/release-please) works out the
next version and the changelog from the
[Conventional Commits](https://www.conventionalcommits.org) on `main`. Before
`1.0.0`, each commit type has this effect:

| Commit type                                                          | Release            |
| -------------------------------------------------------------------- | ------------------ |
| `fix` (including a clarification to the specification) or `perf`     | Patch              |
| `feat`                                                               | Minor              |
| Any type with `!` (such as `fix!`) or a `BREAKING CHANGE:` footer    | Minor              |
| `docs` (not `doc`), `test`, `chore`, `ci`, `refactor`, and the like  | None on its own    |

To choose the version yourself, add a commit with a `Release-As: x.y.z` footer.
Use it to correct a wrong version, and to release `1.0.0`, which no commit type
does on its own. From `1.0.0` on, breaking changes increment the major version.

Squash pull requests, or clear the merge commit's description when you merge.
GitHub puts the pull request's title in the merge commit, and release-please
counts it as a second commit, so the changelog would list the change twice.

To release:

1. Open the `chore(main): release X.Y.Z` pull request, which release-please
   updates on every push to `main`. Review its version and changelog.
2. Select **Approve workflows to run**. GitHub holds CI on pull requests that a
   workflow opens with `GITHUB_TOKEN`.
3. Once CI passes, merge the pull request. The **Release please** workflow then
   creates the tag and the GitHub release.
4. Wait for the workflow's `upload-package` job, which builds the npm package
   on a Mac and uploads it to the release. If the job fails, the release
   has no package. Select **Re-run failed jobs** to try again.

New crates with `version.workspace = true` need no setup. If other crates
depend on a new crate, its version in `[workspace.dependencies]` needs an entry
under `extra-files` in `release-please-config.json` and a line in
`just versions`. So does any other file that states the version.

The workflow needs one repository setting: under **Settings > Actions >
General**, select **Allow GitHub Actions to create and approve pull requests**.

### Conformance cases

Each conformance case pairs a Workload program with the output the parser
(and, when applicable, the resolver and write-back) must produce for it.
Because the suite is format-driven, any independent implementation can run the
same cases. The Rust test runner lives in
`crates/workload/tests/conformance/main.rs` and runs via `just conformance`.

#### Layout

- `conformance/rules.json` catalogs the conformance rules. Each entry has
  exactly three keys: `id`, `rule` (the rule's prose description), and
  `source` (citing the oracle sessions that demonstrated it, or marking a
  Workload extension).
- `conformance/<area>/<name>.wkl` is a case's input program, where `<area>`
  is the prefix of the rule id before the `.` (such as `header` or `sets`).
- `conformance/<area>/<name>.json` is the expected result for that input.
- `conformance/<area>/<name>.workout.json` (optional) is a completed workout
  (see [Completed workout schema](#completed-workout-schema)) to write back
  into the case's input program.
- `conformance/<area>/<name>.settings.json` (optional) is the athlete's
  settings (see [Athlete settings schema](#athlete-settings-schema)) that
  write-back gets with that workout.

Every `.wkl` file must have a matching `.json` file with the same basename,
a `.workout.json` file requires both, and a `.settings.json` file requires all
three; any stray file causes a failure.
Hidden files are ignored.

#### Input

Input `.wkl` files are UTF-8 and are parsed byte-for-byte, preserving line
endings, trailing whitespace, and any missing trailing newline. The
`.gitattributes` file prevents Git from normalizing line endings. When
creating a fixture with `\r\n` endings or without a final newline, use
`printf`.

#### Expectation

Each `.json` file contains a single object with the following keys:

- `rules` (required): a non-empty array of ids from `rules.json` exercised by
  the case.
- `mode` (optional): `"strict"` (the default) or `"extended"`, selecting
  whether the parser accepts leading `---` front matter.
- `diagnostics` (required): the parser's reported errors in source order (`[]`
  asserts that the input has no syntax errors).
- `structure` (optional): structural layout errors returned by
  `Program::structure_errors` on the model built from the parse tree, in
  source order. Each entry shares the shape of a diagnostic. Omitting this key
  skips checking structure errors.
- `tree` (optional): the expected parse tree.
- `model` (optional): the expected program model as written: weeks, days, and
  exercise entries built from the tree, along with their attached headings,
  descriptions, and notes.
- `exercises` (optional): the built-in exercises supplied as the resolver's
  exercise list. Each item is a name, or an object with a `name` and the
  exercise's default `equipment` (which may be `null`). Include this key to
  exercise the resolver.
- `equipment` (optional; disallowed without `exercises`): an array of the
  equipment names that the exercise list knows.
- `resolution` (required when `exercises` is present; disallowed otherwise):
  the resolver's reported errors in source order (`[]` asserts that resolution
  produces no errors).
- `resolved` (optional; disallowed without `exercises`): the expected resolved
  program produced by `Resolved::to_json`.
- `written` (required with a `.workout.json` workout, and disallowed without
  one or without `exercises`): the exact rewritten text produced by
  `workload::write_back`.
- `print` (optional): a list of pieces of program text (see
  [Builder schema](#builder-schema)) to print with `workload::print`. Each item
  is `{ "piece", "text" }`, where `text` must also appear in the input, or
  `{ "piece", "error": { "path" } }` for a piece that can't be printed.
- `edits` (optional, and disallowed without `exercises`): a list of edits (see
  [Builder schema](#builder-schema)) to apply with `workload::edit_structure`,
  each to the original input. Each item is `{ "edit", "text", "errors" }`, where
  `text` is the entire edited program, or `null` when there are `errors`.
- `note` (optional): human-readable context ignored by the runner, typically
  used to clarify which aspects of an expectation are Workload's own design
  choices.

Unrecognized keys are rejected.

#### Matching

The runner serializes the parse tree, structure errors, model, resolution
errors, resolved program, printed pieces, and edits into JSON matching the
shapes below, then compares the expectation against them:

- Objects use subset matching: every key specified in the expectation must
  exist in the actual output with a matching value, while omitted keys are
  ignored. Specifying a key that doesn't exist in the actual output is an
  error.
- Arrays must have the exact same length and match element by element.
- Primitive values match by equality.

This keeps expectations focused strictly on the rules they test. To assert that
a nullable value is absent, explicitly write `null`.

Every case also verifies round-trip losslessness: printing the parse tree must
reproduce the input byte-for-byte.

A write-back case must produce `written` exactly, with no errors. Its reported
edits are verified as well: they must be in source order and non-overlapping,
and every unchanged slice between edits must match the input byte-for-byte.

Rules capture observed upstream behavior. Because upstream diagnostics report
only a position, the `expected` code and `found` text are Workload's own
choices; wherever a rule's source doesn't record an exact position, the
reported position is Workload's choice as well.

The suite fails if a case references an id absent from `rules.json`, or if any
rule in `rules.json` isn't cited by at least one case. Failures are aggregated
and reported together, each showing the file, the JSON path (such as
`tree.lines[2].header.weeks.last`), and the expected versus actual values.

#### Output shape

All keys use camelCase and are always present, with `null` representing absent
values. Tagged variants are discriminated by a `kind` key.

Diagnostics, structure errors (which share the `Diagnostic` shape), and the
parse tree:

```text
Tree         { lines: [Line] }
Line         { kind: "front-matter" | "blank" | "week" | "day" | "note" | "description" | "exercise",
               text, ending: "eof" | "lf" | "crlf" }
               A front matter line adds  frontMatter: string | null
               An exercise line adds  header: Header | null, sections: [Section]
               An exercise, week, or day line adds  descriptions: [Description], notes: [Note]
Header       { label, variants: [{ name, equipment, current }], order, weeks: { first, last } | null }
Section      { kind, text } and, by kind:
               "sets"       current, groups: [SetGroup], wide: [[Modifier]]
               "overrides"  groups: [[Modifier]]
               "reuse"      label, name, equipment, week, day
               "property"   key, value: Value
               "empty"      nothing more
               "invalid"    nothing more
SetGroup     { count, reps: Reps, second: { count, marked, reps: Reps } | null,
               modifiers: [Modifier] }
Reps         { min, max, amrap }
Modifier     { kind } and, by kind:
               "load"       amount, unit: "lb" | "kg" | "%", asks
               "ask-load"   nothing more
               "rpe"        value: Decimal | null, logs
               "rest"       seconds
               "timer"      seconds, countsUp, rest
               "auto"       nothing more
               "label"      text
Value        { kind } and, by kind:
               "progress"   progression: Progression
               "update"     variables: [Variable], script: Script
               "warmup"     sets: { current, groups: [SetGroup], wide: [[Modifier]] } | null
               "superset"   name
               "unused"     nothing more
               "tags"       numbers
Progression  { kind } and, by kind:
               "none"       nothing more
               "lp"         increase: Amount, attemptsNeeded, currentAttempt, decrease: Amount | null,
                            failedAttemptsNeeded, currentFailedAttempt
               "dp"         increase: Amount, minReps, maxReps
               "sum"        repsThreshold, increase: Amount
               "custom"     variables: [Variable], script: Script
Amount       { amount, unit }
Variable     { name, prompts, value: { amount, unit: "lb" | "kg" | "%" | null } }
Script       { kind } and, by kind:
               "block"      text
               "reuse"      label, name, equipment, week, day
Description  { lines: { start, end }, current, content: Content }
Content      { kind } and, by kind:
               "text"       text
               "reuse"      column, text, label, name, equipment, week, day
               "empty"      nothing more
Note         { line, text }
Diagnostic   { line, column, found, expected, week }
```

The program model produced by `Program::to_json` (headers, set groups,
modifiers, values, progressions, scripts, and description content share the
same shapes as in the parse tree):

```text
Program      { frontMatter: FrontMatter | null, weeks: [Week] }
FrontMatter  { span: Span, text }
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

A few field details worth calling out explicitly:

- A line's `text` is the entire logical line excluding its trailing line
  ending.
- A section's `text` is everything between its opening `/` and the next `/`
  (or the end of the line), whitespace included and excluding the `/` itself.
- `amount` and RPE `value` fields are preserved as raw strings exactly as
  written in the input (for example, `"72.5"` or `"-2.5"`). `unit` is `null`
  when omitted.
- A set list's `wide` lists the modifiers of its groups that have no count
  and reps (as in `3x8, 60s`), one inner list for each such group. They act
  as section-wide values. An `overrides` section's `groups` likewise has one
  inner list for each part between its commas.
- An RPE's `value` is `null` for `@+`, which logs the RPE reached without
  setting a target.
- A second item's `marked` indicates a `+` immediately before its `x` (as in
  `3x8 5+x8`), which makes the group's sets AMRAP.
- A reuse's `week` is `null` for the current week, and its `day` is `null`
  for any day. `[2:_]` produces a week with no day.
- A description's `lines` range indexes into `tree.lines` with an exclusive
  `end`; a note's `line` is likewise an index into `tree.lines`.
- A diagnostic's `line` is 1-based, and its `column` is 0-based in UTF-16 code
  units. `found` is the offending text at that position, or `""` at the end
  of a line. For an unknown exercise name or unknown equipment, `found` is that
  name alone, which may come later in the line or be empty.
- A diagnostic's `expected` field is the code that `Expected::code` returns, in
  the form `<group>.<variant>` (such as `sets.count-and-reps`).
  [docs/diagnostic-codes.md](docs/diagnostic-codes.md) lists every code. Parser
  `diagnostics` use the groups `line`, `exercise`, `header`, `sets`, `reuse`,
  `property`, and `number`; `structure` uses `program`; `resolution` uses
  `resolve`; and the `errors` of `edits` use `edit`.
- A diagnostic's `week` is the 1-based week number where the error occurs, or
  `null` if the error isn't scoped to a single week. Only the resolver
  populates `week` (for example, when a reuse fails to locate a target in a
  particular week).
- A `heading` is `null` whenever no explicit week or day heading exists at
  that position. Because every exercise line still requires a parent week and
  day in the model, Workload synthesizes implicit containers where needed:
  - Lines appearing before the first week heading belong to a week with a
    `null` heading.
  - Exercise lines appearing before the first day heading of their week belong
    to a day with a `null` heading.
  - A program with no headings at all is modeled as one such week containing
    one such day.

  An exercise line inside an implicit day is a structural error:
  `Program::structure_errors` reports `program.day-line` once per such day,
  anchored at the first character of its first exercise line that isn't
  indentation.

  Likewise, a day line inside an implicit week is a structural error:
  `Program::structure_errors` reports `program.week-line` once for that week,
  anchored at its first day line, with `found` formatted as `##`, a space, and
  the day's name.

- A heading's `name` is the remainder of its line following the `#` markers,
  with the whitespace at both ends trimmed. A heading's span starts at its
  first `#`, after any indentation.
- A `Location` uses a 1-based `line` and a 0-based `column` measured in UTF-16
  code units. A `Span`'s `end` is exclusive (pointing immediately past its
  last character), and a line's span excludes its line ending. Multi-line
  constructs (such as continued exercise entries and multi-line `//`
  descriptions) span across all of their constituent physical lines.
- An entry's `headerText` is the raw text preceding the first section-starting
  `/`, whitespace included. Its `header` is `null` whenever header parsing
  fails.

`Program::from_json` deserializes a JSON payload back into a `Program`.
Because the JSON originates outside the parser, it is validated just as
strictly as raw program text. Any `Program` returned by `Program::from_json`
round-trips back to identical JSON, with object keys emitted in
`Program::to_json`'s canonical order:

- Every object must contain the exact keys of its shape, and every value must
  match its expected type. As is customary with JSON, object keys may appear
  in arbitrary order, whereas array element order is significant. Line,
  column, week, and day numbers must fit in 32 bits (`u32`),
  `Location::line` must be at least 1, and no span may start after it ends.
  Numbers inside an entry's parsed values (such as the counts and tags of a
  call, which may be negative) are checked against the reparsed entry.
- Entries carry both their raw text (`headerText` and each section's `text`)
  and their parsed representation (`header`, per-section fields, and spans),
  with the raw text treated as authoritative. `Program::from_json` rejoins the
  text with `/`, re-parses it as an exercise line, and rejects the entry if
  the resulting values don't match what was supplied. (The next rule covers
  `descriptions` and `notes`.)
  - Internal spans are checked relative to the entry's `span.start`, so an
    entry can be relocated within a program provided all of its spans shift
    together and source order is preserved.
  - Modifying an entry requires updating its raw text alongside the
    corresponding parsed values; mutating a parsed field alone (such as a
    variant name in `header`) is rejected. This limitation will go away once
    Workload supports formatting an entry back to source text from its parsed
    representation.
- Heading names, note text, and description `current` flags and `content` must
  all be values the parser itself can produce. A heading may carry at most one
  description.
- Only the first week, and the first day within a week, may have a `null`
  heading, and any such implicit week or day must be non-empty.
- Week, day, and exercise lines must appear in strict source order: each must
  begin on a later line than the one on which the previous item ended.

Validation failures report the JSON path of the first offending value, such as
`weeks[0].days[1].entries[0].header.variants[0].name`.

### Model schema

`schemas/program.schema.json` is a strict JSON Schema (draft 2020-12) for the
output of `Program::to_json`. Every object marks all of its keys as required
and disallows additional properties; whole numbers are bounded to `u32` (or
to `i32` for tags and a progression's counts, which may be negative), and
decimals (such as `amount`) are represented as strings.

`schemas/resolved.schema.json` provides an equivalent schema for
`Resolved::to_json`, keeping shared definitions (such as `Span` and `Decimal`)
identical across both files. Its structure is documented on
`Resolved::to_json`:

```text
Resolved      { weeks: [Week], progressions: [{ exercise: Identity, progression }] }
Week          { week, name, description, days: [Day] }
Day           { day, name, description, exercises: [Exercise] }
Exercise      { exercise: Identity, span: Span, variants: [{ name, equipment, current }],
                description, superset, warmup: Warmup, setVariations: [SetVariation],
                progression, update: { variables, script } | null, sources: Sources }
Identity      { label, names, equipment }
Sources       { sets, warmup, progression, description }, each a Source | null
Source        { kind: "own" | "exercise" | "reuse", span: Span }
SetVariation  { variation, current, sets: [Set] }
Warmup        { kind: "default" | "none" | "sets" }, and "sets" adds sets: [Set]
Set           { set, reps: { min, max, amrap }, load: { amount, unit } | null, asksLoad,
                rpe: { value: Decimal | null, logs } | null,
                timer: { seconds, countsUp } | null, rest, auto, label }
```

An address uniquely identifies a week, day, exercise, or set within a resolved
program by collecting the identifying keys along the path down to it:

```text
WeekAddress      { week }
DayAddress       { week, day }
ExerciseAddress  { week, day, exercise: Identity }
SetAddress       { week, day, exercise: Identity, variation, set }
```

For warmup sets, `variation` is `null`. Addresses are unique within a program
and deterministic for identical source text. Because edits can shift them (for
instance, inserting a week renumbers subsequent weeks), any external state
keyed by addresses should pair them with a hash of the program text.
An identity includes the equipment of each variant (the one written, or else the
exercise's default), since two lines that differ only in equipment are
different exercises. Order numbers, relative position within a day, and `!`
markers are excluded from addresses. The schema defines all four address shapes along with
a union `Address` type covering them.

`just schema` runs `crates/workload/tests/schema.rs`. For each schema, it
validates the output generated from every `.wkl` file in `conformance/` as
well as the `every-construct.wkl` and `every-resolved-kind.wkl` fixtures in
`crates/workload/tests/schema/`. The suite fails if a schema declares a `kind`
variant that never appears in any output, or if it mistakenly accepts an
output with a missing key, an extraneous key, or a mistyped value. It also
verifies that every address derived from resolved output is valid and unique,
and that shared definitions stay identical between these two schemas and
`builder.schema.json`.

Whenever the model or resolved program shape changes, update the corresponding
schema in the same commit, and add a line to the relevant fixture for any new
`kind` variant so the schema suite exercises it.

### Builder schema

`schemas/builder.schema.json` is the JSON Schema for a `Piece` (the input to
`workload::print`) and a `StructureEdit` (the input to
`workload::edit_structure`). A piece has the same shape that `Program::to_json`
gives the corresponding value, omitting the keys that record source text (`span`,
`text`, `headerText`, `headerSpan`, and the `column` of a description's reuse):

```text
Piece  { kind } and, by kind:
         "header"          label, variants, order, weeks
         "sets"            current, groups, wide
         "overrides"       groups
         "reuse"           label, name, equipment, week, day
         "property"        key, value
         "line"            header (without a kind), sections: [a piece of the four kinds above]
         "week", "day"     name
         "description"     above: "exercise" | "heading", current, content
         "note"            text
         "set-variations"  variations: a resolved exercise's setVariations
```

An edit identifies weeks and days by their numbers in the resolved program. `at`
and `to` are the numbers after the edit, and `week` can be `"every"` in an edit to
a day:

```text
StructureEdit  { kind } and, by kind:
                 "insert-week"  at, name, days: [name]
                 "remove-week"  week
                 "move-week"    week, to
                 "insert-day"   week, at, name
                 "remove-day"   week, day
                 "move-day"     week, day, to
```

The schema can't express everything that these functions reject, such as a name
containing a disallowed character, or a week that doesn't exist in the program.
`just schema` verifies that every `kind` appears in a conformance piece or edit,
and that the schema and the functions reject the same missing keys, extraneous
keys, and mistyped values.

### Completed workout schema

`schemas/completed-workout.schema.json` is the JSON Schema for a completed
workout: what an athlete did in one session, set by set. It's the input to
`workload::write_back`, and it's published so that workout logs can store the
same record. `CompletedWorkout::from_json` reads it and
`CompletedWorkout::to_json` writes it:

```text
CompletedWorkout   { week, day, exercises: [CompletedExercise] }
CompletedExercise  { exercise: Identity, sets: [CompletedSet] }
CompletedSet       { variation, set, reps, weight: { amount, unit: "lb" | "kg" } | null, rpe }
```

A completed workout names everything by the resolved program's addresses. Read
along the path from the root, the `week`, `day`, `exercise`, `variation`, and
`set` keys of a set are its `SetAddress`, with `variation` set to `null` for a
warmup set. `Identity`, `Ordinal`, and `WholeNumber` are identical to the
definitions in `resolved.schema.json`.

- `reps` is the number of reps done. A set that was attempted with no rep finished
  has 0, and a set that was left out isn't listed.
- `weight` is the weight used (a decimal string with no sign, in `lb` or
  `kg`), or `null` when the set had no load. `rpe` is a decimal string from
  0 to 10, or `null` when none was recorded.
- An exercise is listed at most once, and so is a set within its exercise.
  The schema can't express that, so only `CompletedWorkout::from_json` rejects
  a second listing.
- A completed workout doesn't record which program text it was done against.
  Because an edit can move addresses, store it with a hash of that text.

`just schema` validates the `completed-workout.json` fixture in
`crates/workload/tests/schema/`, along with every conformance workout, against
the schema. It also verifies that the schema and `CompletedWorkout::from_json`
accept and reject the same mutated shapes, and that every set in the fixture
corresponds to an address in the resolved program of `completed-workout.wkl`.

### Athlete settings schema

`schemas/athlete-settings.schema.json` is the JSON Schema for the athlete
settings that write-back requires for percentages, unit conversion, and
rounding. `AthleteSettings::to_json` serializes settings to this format, and
`AthleteSettings::from_json` deserializes and strictly validates them:

```text
AthleteSettings   { unit: "lb" | "kg", exercises: [ExerciseSettings] }
ExerciseSettings  { name, equipment, oneRepMax: { amount, unit: "lb" | "kg" } | null, rounding }
```

- `name` and `equipment` are lowercased, as in an `Identity`, and `equipment`
  may be `null`. A label isn't part of them, and each pair is listed at most
  once.
- `oneRepMax` is `null` when it isn't known. A change that takes a percentage
  of it is then an error.
- `rounding` is the rounding increment for loadable weights: a decimal string
  greater than 0 in the athlete's `unit`, or `null` when every weight can be
  loaded.

`just schema` validates every conformance `.settings.json` file against the
schema. It also verifies that the schema and `AthleteSettings::from_json`
accept and reject the same mutated shapes, except for a second listing of an
exercise, which only `AthleteSettings::from_json` rejects.

### Write-back

`workload::write_back` takes a parse tree, its resolved program, a completed
workout, and optionally the athlete's settings. It validates the workout's
addresses against the resolved program, returning an `EvaluateError` for each
nonexistent address with the JSON path of the offending value (such as
`exercises[0].sets[2].set`). For each exercise with an `lp`, `dp`, or `sum`
progression and at least one recorded working set, write-back runs in three
stages:

1. **Evaluation:** computes what the progression changes (weights, reps, and
   `lp` counters).
2. **Target state:** determines the resolved sets and progression each line of
   the exercise must represent afterward.
3. **Text patching:** computes minimal edits to express that target state,
   replacing weights, `count x reps` items, and `lp` arguments in place where
   possible, splitting and reprinting set groups only when their sets diverge,
   and inserting overrides immediately after a reusing line's reuse section.
   When a repeated line (such as `Squat[1-3]`) needs different text in
   different weeks, it's first written out as one line in each of its weeks.

`WriteBack::edits` reports each edit as a pair of byte ranges (replaced bytes
in the original text and replacement bytes in the rewritten text); outside
these ranges, the two texts are byte-for-byte identical. An exercise whose
change is out of scope, or can't be expressed without altering another line's
resolved state, leaves the program unchanged and reports an `EvaluateError` at
`exercises[i]`. Programs with errors aren't written back. The `evaluate`,
`lift`, `settings`, and `write_back` module docs list the full rules, each
marked **(observed)** or as Workload's own choice.

### "Oracle" runs

An oracle run (in this case, oracle refers to Liftosaur's upstream parsing behavior) 
checks Workload against an unmodified local Liftosaur checkout.
`oracle/upstream.js` runs program texts through the checkout and records, in
Workload's vocabulary, whether upstream accepts each program, where it rejects
one, and how it resolves one. The comparer in `crates/workload/tests/oracle/`
then resolves the same texts with Workload and reports every case where the
two differ.

A case may also include a sibling completed workout (`<name>.workout.json`).
The harness then runs that workout through upstream's simulation and records
upstream's rewritten program text (or why the harness couldn't run it). With the
athlete's settings beside it (`<name>.settings.json`), they replace upstream's
defaults, except that a `null` one-rep max or rounding increment leaves
upstream's own estimate or equipment in place. The
comparer runs `workload::write_back` on the same workout, resolves both
rewritten texts with Workload's resolver, and compares the two resolved
programs using upstream's output as the expectation. Because upstream reprints
every exercise line, parity is checked semantically rather than byte-for-byte:
each line's span, sources, and raw variant spelling are ignored (while
exercise-variation `!` markers are still compared), and `lp` progressions are compared by
effective behavior (omitted arguments take their defaults, `attemptsNeeded`
below 1 acts as 1, and a non-positive decrease or non-positive
`failedAttemptsNeeded` disables decreases so failed attempt counters are
ignored). The summary tallies workouts that match, differ, are unsupported by
the harness, crashed upstream, or are out of scope for Workload; any mismatch
fails the run. The `just` recipes pass the inputs directory to the comparer via
`WORKLOAD_ORACLE_INPUTS`.

```sh
just oracle ../liftosaur                  # the conformance cases, then the recorded decisions
just oracle ../liftosaur path/to/inputs   # the inputs under one other folder
just oracle-builtin ../liftosaur          # upstream's built-in programs
```

Each recipe writes its results and its report to `target/oracle/`, and fails
when any case differs. Neither recipe is part of `just check`, since CI has no
checkout.

The conformance suite is the oracle's input: every `.wkl` case under
`conformance/` runs through the checkout, so each case is checked against
upstream as well as against its own expectation. A new question starts as a
`.wkl` file in a scratch folder, run with `just oracle ../liftosaur
path/to/inputs`. Once Workload agrees with upstream on it, it becomes a
conformance case under the rule it demonstrates, or it's deleted when an
existing case already demonstrates that rule.

A case where Workload differs from upstream on purpose is a recorded decision.
Its input is under `oracle/decisions/`, and `RECORDED_DECISIONS` in
`crates/workload/tests/oracle/main.rs` names the case and states the reason.
Such a case is still compared, shown in the report, and counted separately in
the summary line. It fails the comparison once it stops differing, so a
decision that no longer applies is removed.

Each run is an oracle session under the
[clean-implementation rule](#clean-implementation-rule): log it in
[Liftosaur Findings](https://linear.app/overload-apps/document/liftosaur-findings-c1c4081901e2),
with the commit recorded in the results file, before any work that depends on
it is merged.

#### Setup

The checkout needs a one-time setup:

1. Clone Liftosaur outside this repository, and don't modify the clone.
2. In the clone, run `npm ci --ignore-scripts`, then `npm run build:markdown`.

#### Boundary

- `oracle/upstream.js` is the only file in this repository that names upstream
  identifiers (module paths, function names, and field names); `just
  upstream-names` fails if any other file uses one of the names it lists. 
- The harness reads only the fields its projection names. It never copies
  whole upstream objects into the results, and it never reads a progression's
  script.
- Upstream's built-in programs are read from the checkout at run time and are
  never stored in this repository. Their text lands only in
  `target/oracle/builtin.json`, and values quoted from them land only in
  `target/oracle/builtin.report.txt` (both files are git-ignored). Coding
  agents must not read that text (see `AGENTS.md`), which is why `just
  oracle-builtin` prints only the summary line.

#### Reading the results

- Upstream's full evaluator decides whether a program is accepted and where
  it's rejected. The resolved program comes from the app's
  stored form of the program, and the result of evaluating that form. The full
  evaluator folds week and day descriptions into the next exercise's
  description, while the stored form keeps them apart, so the second path is
  the one whose output lines up with Workload's. This choice is inferred from
  the two outputs; it hasn't been checked against the running app.
- An exercise's `variants`, and each set variation's `current`, are compared
  only when upstream marks one of them current. When nothing is marked with
  `!`, upstream reports every one as not current, so the harness omits the key.
  **(observed)**
- An exercise's `description` is the one marked current or, when none is
  marked, the first. **(observed)**
- When both sides reject a program, the case is identical when any of
  Workload's errors is at the line and column where upstream rejects it.
  Upstream stops at its first error and reports only a position.
- Of several variants, set variations, or descriptions marked with `!`,
  only the first mark is compared. **(observed)** Which of two marked items the
  app uses is a pending test.
- Upstream keeps each line's order number without placing the line by it, so
  the comparer places upstream's lines by their order numbers the way
  Workload's resolver does before it compares a day.
- The harness reads upstream's exercise list and equipment list at run time,
  each exercise with its default equipment, and the comparer resolves with
  those lists.

## License

Workload is dual-licensed under either of the following, at your option:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

Unless you explicitly state otherwise, any contribution you intentionally
submit for inclusion is dual-licensed as above, with no additional terms or
conditions.
