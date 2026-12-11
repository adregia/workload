# Reviewing changes

This file says what to check when reviewing a change and how serious each
kind of problem is. The main rules are defined in [AGENTS.md](AGENTS.md) and the [README](README.md).
When this file conflicts with them, assume that they are the main source of truth. 

CI already checks formatting, Clippy, missing docs, coverage, core
dependencies and `cargo deny`. Focus the review on what CI can't check.

## Severity

- **Blocking:** must be fixed before merge.
- **Should fix:** fix in this change unless there is a stated reason not to.
- **Nit:** optional. Group nits together, and leave them out of a review
  that has blocking findings.

Report findings in that order.

## 1. Provenance (blocking)

Workload must stay a clean implementation. No tool checks this.

- Every new or changed language rule is marked **(doc)**, **(observed)**,
  **(pending)** or "(Our own choice.)" in its module's `# Rules` doc comment.
  An unmarked rule is blocking.
- Every **(observed)** rule has a dated entry in Liftosaur Findings. If no
  entry covers a rule, ask for it. The change doesn't need to cite the entry
  next to each rule.
- The upstream commit of each session is recorded in Liftosaur Findings
  before the work is merged. When reviewing a pull request that is ready to
  merge, a session with no commit is blocking. When reviewing uncommitted or
  interim work, don't report it.
- Test inputs, examples, type names, identifiers and error messages are
  original. Flag anything that looks like it might've been copied from the Liftoscript
  documentation, or code that seems to know upstream behavior that no cited
  source explains.
- A question the sources don't answer is marked **(pending)** and added to
  "Open questions" or "Pending tests".
- If the change, or the conversation that produced it, refers to Liftosaur
  source code in any form, stop the review and tell the user.

## 2. Rules and code agree (blocking)

- The `# Rules` doc comment describes what the code does, including the order
  in which cases are tested.
- Each rule has at least one test, and the test's name states the rule.
- A rule's mark is the same in the code and in the Parser Design Notes.

## 3. Invariants (blocking)

100% coverage shows that code was touched, not necessarily that its behavior was
properly validated. Every parser layer keeps these:

- **Lossless:** printing the result gives back the input byte for byte.
- **Total:** every input gives a result. No panics, including slicing a
  string off a character boundary.
- **Accurate diagnostics:** a diagnostic's line and column point at the
  offending text. One problem gives one diagnostic, not a cascade.
- **Linear time:** nothing rescans the input from the start for each line,
  token or error.

Also flag tests that run code without checking its result, and property or
exhaustive tests that a new layer should have but doesn't.

## 4. Public API (should fix)

- Each new `pub` item or re-export in `lib.rs` is potentially exposed to users. Check
  that it needs to be public, and that its name matches its scope. For
  example, a function that only splits lines shouldn't be called `parse`.
- Enums that will grow are `#[non_exhaustive]`.
- Fields are private behind accessors, so callers can't build values that
  break the rules.
- Error messages are user-facing. They give the position, what was expected
  and what was found, in the style of the existing ones.

## 5. Domain boundaries (should fix)

- Syntax (lines, tokens, trees) and the training-program model (weeks, days,
  exercises, sets, progressions) stay separate. Syntax types don't appear in
  the program model, and training concepts aren't decided inside syntax code.
- Names come from the training domain, not from marker characters.
- Each layer owns the variants of what it expects. Don't grow one shared list
  for every layer.

## 6. Scope and documentation (should fix)

- The change does what its Linear issue asks. Unrelated changes
  should go in their own pull request.
- The README's layout table and status line match the change.
- Prose uses short, plain sentences, like the existing docs.

## Never suggest

- Adding a dependency. Asking the user is up to the author.
- Lowering the coverage threshold or excluding code from coverage.
- Editing `.snap` files by hand, or accepting snapshots without `just review`.
- What upstream "probably" does. Suggest adding an open question instead.
