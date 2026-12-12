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
> exercise, week or day line below them. The command-line tool only prints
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

Liftosaur accepts some input that the documentation doesn't explicitly describe. When an
a session testing against Liftosur demonstrates such a case, Workload is modified to behave the same way. The case is
recorded in the [Parser Design Notes](https://linear.app/overload-apps/document/parser-design-notes-3c5a0b80e5b8) as a rule marked **(observed)**, like any other observed behavior.

### Layout

| Path                  | Contents                                                 |
| --------------------- | -------------------------------------------------------- |
| `crates/workload`     | Core library, with no dependencies                       |
| `crates/workload-cli` | The `workload` command-line tool                         |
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
| Coverage             | `just coverage`                           | Any line, region or function the tests don't run. The threshold is 100%                  |
| No core dependencies | `just core-deps`                          | Any dependency added to `crates/workload`                                                |
| Dependencies         | `just deny`                               | Security advisories, disallowed licenses, unknown sources                                |
| Fuzzing              | `just fuzz`                               | Crashes on generated input. Runs each target for 60 seconds; `just fuzz 600` runs longer |
| Minimum Rust version | `cargo +1.85 build --workspace` (CI only) | Code that needs a newer compiler than the crate declares                                 |

When a snapshot test fails because the output changed, `just review` shows
each change and lets you accept or reject it.

Before a release, run the **Release checks** workflow by hand. It uses
`cargo-semver-checks` to compare the public API with the last published
version, so it works only after the first release.

## License

You may use Workload under either of these licenses:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

Unless you say otherwise, any contribution you submit for inclusion is dual
licensed as above, with no additional terms or conditions.
