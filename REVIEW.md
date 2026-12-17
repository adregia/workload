# Reviewing changes

This guide outlines what to check during code review and how to classify the
severity of each issue. The core rules live in [AGENTS.md](AGENTS.md) and the
[README](README.md); wherever this document conflicts with them, those files
are authoritative.

CI already enforces formatting, Clippy, missing docs, coverage, core
dependencies, and `cargo deny`. Focus human and agent reviews on what CI
can't verify.

## Severity

- **Blocking:** must be resolved before merge.
- **Should fix:** resolve in this change unless there's an explicit reason to
  defer it.
- **Nit:** optional. Group nits together, and omit them from reviews that
  already contain blocking findings.

Report findings in that order.

## 1. Provenance (blocking)

Workload must remain a clean implementation. No automated tool can enforce
this.

- Every new or modified language rule is marked **(doc)**, **(observed)**,
  **(pending)**, or "(Our own choice.)" in its module's `# Rules` doc
  comment. Any unmarked rule is blocking.
- Every **(observed)** rule has a corresponding dated entry in Liftosaur
  Findings. If no entry covers a rule, ask for one (the code change itself
  doesn't need to cite the entry next to each rule).
- Test inputs, examples, type names, identifiers, and error messages must be
  original. Flag anything that appears copied from Liftoscript's
  documentation, or code that seems to assume upstream behavior not backed by
  a cited source.
- Any question unanswered by the allowed sources is marked **(pending)** and
  added to "Open questions" or "Pending tests".
- If a change, or the conversation that produced it, references Liftosaur
  source code in any form, halt the review and notify the user immediately.

## 2. Rules and code agree (blocking)

- Each module's `# Rules` doc comment accurately reflects what the code does,
  including the order in which cases are evaluated.
- Every rule has at least one test whose name states the rule being verified.
- Each rule carries the same provenance marker in both the code and the
  Parser Design Notes.

## 3. Invariants (blocking)

100% coverage confirms that code executed, not that its behavior was
thoroughly validated. Every parser layer must uphold these invariants:

- **Lossless:** printing the parsed result reproduces the input byte-for-byte.
- **Total:** every input yields a result with no panics (including slicing
  strings on non-character boundaries).
- **Accurate diagnostics:** each diagnostic's line and column point directly
  at the offending text, and a single mistake produces one diagnostic rather
  than a cascade.
- **Linear time:** nothing rescans input from the beginning for each line,
  token, or error.

Also flag tests that exercise code without asserting its output, and any
property or exhaustive tests that a new layer should have but lacks.

## 4. Public API (should fix)

- Every new `pub` item or re-export in `lib.rs` expands the public surface
  area. Confirm that it actually needs to be public and that its name matches
  its scope (for instance, a function that only splits lines shouldn't be
  called `parse`).
- Enums expected to grow are marked `#[non_exhaustive]`.
- Struct fields remain private behind accessors so callers can't construct
  invalid values.
- Error messages are user-facing: they should state the position, what was
  expected, and what was found, consistent with existing diagnostics.

## 5. Domain boundaries (should fix)

- Syntax (lines, tokens, trees) and the training-program model (weeks, days,
  exercises, sets, progressions) stay cleanly separated. Syntax types don't
  leak into the program model, and training concepts aren't decided inside
  syntax code.
- Names come from the training domain rather than from marker characters.
- Each layer owns its own set of expected variants; don't accumulate one
  shared list across layers.

## 6. Scope and documentation (should fix)

- The change sticks to what its Linear issue asks for; unrelated work belongs
  in a separate pull request.
- The README's layout table and status summary stay in sync with the change.
- Prose is clear, natural, and technically precise (favoring parentheses,
  colons, semicolons, and commas over em-dashes, with consistent Oxford
  commas), matching the existing docs.

## Never suggest

- Adding a dependency (asking the user is up to the author).
- Lowering the coverage threshold or excluding code from coverage.
- Editing `.snap` files by hand, or accepting snapshot changes without
  `just review`.
- Guessing what upstream "probably" does; suggest adding an open question
  instead.
