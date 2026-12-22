# Workload Language Specification

- **Version:** `0.1.0`
- **Status:** Draft (syntax, program model, resolution, addressing, built-in progressions, and write-back; custom script expression semantics are deferred to a future version)
- **Pinned upstream Liftosaur commit:** `e473a6cd08db2979e7a4150acd46ab9f30af9723`
- **Formal grammar:** [grammar.ebnf](grammar.ebnf)
- **JSON Schemas:** [program.schema.json](../schemas/program.schema.json), [resolved.schema.json](../schemas/resolved.schema.json), [completed-workout.schema.json](../schemas/completed-workout.schema.json)
- **Conformance suite:** [conformance/rules.json](../conformance/rules.json)

---

## 1. Introduction, Scope, and Versioning

Workload is a plain-text language for encoding strength and conditioning training programs. It is a clean, independent specification designed to be compatible with Liftoscript (the training-program language used by Liftosaur) while remaining neutral with respect to any programming language, editor, or application host. A conforming implementation may be written in any language as long as it agrees with this specification, its JSON Schemas, and its conformance suite.

### 1.1 File Format and Encoding

A Workload program resides in a UTF-8 file using the `.wkl` extension **(Workload)**. Each `.wkl` file encodes a single program. Whether a file represents a coach's template or an athlete's active running copy isn't encoded in the file itself; both share the same format, and external tooling tracks the relationship between them.

Because program text in Workload also carries state (weights, rep counts, and progression counters change as an athlete completes sessions), a conforming parser must support lossless round-tripping: reconstructing source text from the syntax tree must reproduce the input byte-for-byte, including invalid input, comments, whitespace, and line endings **(Workload)**.

### 1.2 Scope of Version 0.1.0

Version `0.1.0` specifies:

- Lexical structure, logical-line assembly, and lossless parsing (including optional front matter in extended mode).
- Program structure (weeks, days, headings, descriptions, and private notes) and its JSON model.
- Resolution of exercise identities, weekly repeats, cross-line reuse, section-wide overrides, inheritance of progressions, update scripts, warmups, and descriptions, supersets, templates, and written value validation.
- Concrete set expansion, stable addressing, and the resolved program JSON model.
- Completed-workout JSON representation, evaluation of the three built-in progressions (`lp`, `dp`, and `sum`), and surgical write-back to program text.

Inline script bodies between `{~` and `~}` are captured verbatim as opaque text in `0.1.0`. The custom script expression language, its runtime state model, and evaluation of `custom` progressions and `update:` scripts are deferred to a future version by Workload's own project roadmap (upstream Liftoscript already implements script evaluation).

### 1.3 Provenance and Conformance Citations

Workload is a clean, independent implementation whose language rules derive strictly from public Liftoscript documentation and behavior observed by running an unmodified local Liftosaur build (recorded in dated oracle sessions). The complete provenance record, including the exact documentation pages consulted, every dated oracle session, and the two owner-permitted reads of upstream implementation files performed solely to build the oracle test harness (from which no language rule was derived), is maintained in the project's **Parser Design Notes** ("Sources and scope") and **Liftosaur Findings** in Linear.

Every normative rule in this specification carries a provenance tag:

- **(doc):** derived from public Liftoscript documentation.
- **(observed):** confirmed against an unmodified local Liftosaur build at the pinned upstream commit (`e473a6cd08db2979e7a4150acd46ab9f30af9723`). Where documentation and observed behavior disagree, observed behavior decides.
- **(Workload):** a Workload design choice or extension (such as lossless round-tripping, JSON Schemas, addressing, front matter, or deliberate divergences from upstream).
- **(pending):** an edge case whose upstream behavior hasn't yet been observed and remains open.

Rules exercised by the conformance suite cite their rule identifier from `conformance/rules.json` alongside representative `.wkl` cases under `conformance/` (for example, `lines.continuation`: `conformance/lines/continuation.wkl`). All prose and examples in this document are original to Workload.

### 1.4 Versioning and Change Numbering

This specification uses Semantic Versioning 2.0.0 (`MAJOR.MINOR.PATCH`) **(Workload)**:

- **`MAJOR`** increments when a change breaks backward compatibility for conforming programs, parsers, resolvers, or JSON Schemas (for example, changing the meaning of valid syntax, removing a JSON field, or altering address computation in a way that invalidates stored references). Before `1.0.0`, breaking changes increment `MINOR` instead, and `MAJOR` remains `0`.
- **`MINOR`** increments for backward-compatible additions (for example, specifying custom script semantics, introducing a new built-in property or progression, or re-pinning upstream compatibility to a newer commit that adds language features).
- **`PATCH`** increments for clarifications, editorial corrections, and bug fixes that don't change the set of accepted programs or their resolved meaning (for example, tightening an ambiguous sentence or adding conformance cases for an already-specified rule).

Each specification release records the exact upstream Liftosaur commit hash against which compatibility is measured. Re-pinning to a newer upstream commit that changes observed behavior follows the rules above (incrementing `MINOR` before `1.0.0`, or `MAJOR` after `1.0.0` if previously valid programs change meaning).

---

## 2. Parsing Modes and Front Matter

Workload defines two parsing modes **(Workload)**:

- **Strict mode (default):** enforces strict Liftoscript compatibility. Front matter is rejected, and every accepted program conforms to the strict Liftoscript subset pinned at `e473a6cd08db2979e7a4150acd46ab9f30af9723`.
- **Extended mode:** accepts Workload extensions beyond strict Liftoscript. In version `0.1.0`, the sole extension is a leading front matter block for document-level metadata.

### 2.1 Front Matter Syntax and Mode Rules

A front matter block may appear only at byte offset `0` (line `1`, column `0`), with no preceding blank lines or leading whitespace **(Workload)**:

1. **Opening fence:** the first physical line consists of `---` followed by zero or more spaces (`U+0020`) or tabs (`U+0009`), terminated by a line break (`\n` or `\r\n`) or end of input. A line with leading whitespace (` ---`), additional dashes (`----`), or trailing non-whitespace text (`--- title`) isn't a fence and parses as an ordinary line (`front-matter.extended-accepted`: `conformance/front-matter/extended-lookalikes.wkl`).
2. **Body:** zero or more physical lines of opaque UTF-8 text whose contents don't match the fence pattern. Workload imposes no internal format (such as YAML or TOML) on the body; consumers that interpret front matter parse the raw text themselves.
3. **Closing fence:** the first subsequent physical line consisting of `---` followed only by spaces or tabs, terminated by a line break or end of input (`front-matter.extended-accepted`: `conformance/front-matter/extended-crlf-eof.wkl`).

Behavior depends on the active parsing mode:

- **Extended mode, closed block** **(Workload)** (`front-matter.extended-accepted`: `conformance/front-matter/extended-accepted.wkl`, `conformance/front-matter/extended-empty.wkl`, `conformance/front-matter/extended-crlf-eof.wkl`): accepted as a single logical line (`front-matter`). Its raw body (every byte strictly between the opening fence's line break and the start of the closing fence) is stored verbatim on the program model, together with the span from line `1`, column `0` through the end of the closing fence line. An empty block (`---\n---`) has an empty body `""`. Program parsing resumes on the physical line immediately following the closing fence, with line numbers continuing accurately.
- **Extended mode, unclosed block** **(Workload)** (`front-matter.unclosed`: `conformance/front-matter/extended-unclosed.wkl`): if the input starts with an opening `---` fence and reaches end of input without a closing fence, the entire input is consumed as a single `front-matter` logical line (preserving lossless round-tripping), the program model's front matter is `null`, and a single diagnostic (`line.front-matter-close`) is emitted at line `1`, column `0` with `found: "---"`.
- **Strict mode, closed block** **(Workload)** (`front-matter.strict-rejected`: `conformance/front-matter/strict-rejected.wkl`): a closed `--- ... ---` block at the start of the file is rejected with a single diagnostic (`line.no-front-matter`) at line `1`, column `0` with `found: "---"`. The block is still consumed as a `front-matter` logical line (with `frontMatter: null` in the program model) so that lossless round-tripping holds and the program body parses without cascading errors.
- **Strict mode, unclosed leading `---`** **(Workload)** (`front-matter.strict-rejected`: `conformance/front-matter/strict-unclosed.wkl`): when a document begins with `---` and contains no closing `---` fence, strict mode doesn't classify it as front matter; it falls through to ordinary strict line classification.

Front matter has no effect on resolution, week or day numbering, or addresses. Surgical write-back preserves front matter bytes verbatim **(Workload)** (`front-matter.extended-accepted`: `conformance/front-matter/extended-write-back.wkl`).

```text
---
title: Four-Day Strength Block
author: Coach Rivera
---
# Week 1
## Lower A
Front Squat / 3x5 100kg / progress: lp(2.5kg)
```

### 2.2 What Does Not Belong in Front Matter

Workload separates program logic from training history and operational metadata **(Workload)**. The following data are strictly outside the Workload language and **must not** be placed in front matter:

- **Workout logs and history:** what an athlete performed in past sessions.
- **Comments and conversation:** coach-athlete discussion threads, check-ins, and review notes. (Static coaching cues that belong to the program itself already have `//` descriptions and `///` private notes.)
- **Media:** videos, images, form-check clips, and attachments.
- **Calendar schedules and dates:** training dates, rescheduled sessions, and athlete run state. A Workload program defines ordered weeks and ordered days ("week 2, day 3" is a structural position, not a calendar date); a single template may be assigned to athletes training on completely different schedules.

Anything written in a `.wkl` file travels with every copy of the program and is rewritten after every completed workout. Storing mutable logs, conversation, media, or schedules inside front matter couples immutable historical records to a file that changes on every session. Those concerns belong in a separate training record layer that references a specific program version by content hash and identifies weeks, days, exercises, and sets using the address scheme defined in Section 11.

---

## 3. Lexical Structure and Logical Lines

### 3.1 Physical Lines and Line Endings

Source text is a sequence of UTF-8 scalar values. A physical line terminates at LF (`U+000A`, `\n`), CRLF (`U+000D U+000A`, `\r\n`), or end of input **(Workload)**. A bare CR (`U+000D`, `\r`) not followed by LF is treated as ordinary text **(Workload)** **(pending)** (probes suggest upstream treats a bare CR as a line break).

### 3.2 Whitespace and Padding

Workload distinguishes two whitespace classes **(observed)**:

1. **Syntactic separators** (`lines.only-space-and-tab`: `conformance/lines/vt-after-slash.wkl`, `conformance/lines/nbsp-in-bracket.wkl`, `conformance/lines/feff-in-bracket.wkl`): only space (`U+0020`) and horizontal tab (`U+0009`) separate syntactic tokens within a line (along with line breaks and carriage returns inside joined logical lines). Other Unicode whitespace characters, including no-break space (`U+00A0`), vertical tab (`U+000B`), form feed (`U+000C`), next line (`U+0085`), ideographic space (`U+3000`), and byte-order mark (`U+FEFF`), are ordinary text characters.
2. **Name padding** (`lines.names-trimmed`: `conformance/lines/feff-after-name.wkl`, `conformance/lines/nbsp-before-label.wkl`, `conformance/lines/nbsp-description-start.wkl`): labels, exercise names, equipment names, reuse names, heading names, and description text are trimmed of all Unicode `White_Space` characters except `U+0085`, plus `U+FEFF` (matching ECMAScript `String.prototype.trim`, minus `U+0085`). By contrast, set labels and superset group names are trimmed of spaces and tabs only (`lines.names-trimmed`, `lines.only-space-and-tab`: `conformance/lines/nbsp-set-label-only.wkl`, `conformance/lines/vt-in-set-label.wkl`).

### 3.3 Line Classification

After any leading front matter block, the parser classifies each logical line by inspecting its first physical line after skipping leading spaces (`U+0020`), tabs (`U+0009`), and carriage returns (`U+000D`), in this exact order **(doc)** **(observed)**:

1. **Blank:** nothing remains on the physical line (`lines.whitespace-only-blank`: `conformance/lines/whitespace-only-blank.wkl`). A line containing only spaces, tabs, and carriage returns is blank; a line containing another whitespace character such as `U+00A0` isn't blank and classifies as an exercise line.
2. **Note:** starts with `///` (`lines.marker-indent`, `lines.marker-no-space`: `conformance/lines/indented-markers.wkl`, `conformance/lines/markers-without-space.wkl`).
3. **Description:** starts with `//` (`lines.marker-indent`, `lines.marker-no-space`: `conformance/lines/indented-markers.wkl`, `conformance/lines/markers-without-space.wkl`).
4. **Day heading:** starts with `##`, consuming every immediately contiguous `#` as part of the marker (`lines.day-marker-extra-hashes`, `lines.marker-no-space`: `conformance/lines/day-marker-extra-hashes.wkl`, `conformance/lines/markers-without-space.wkl`).
5. **Week heading:** starts with `#` (`lines.marker-indent`, `lines.marker-no-space`: `conformance/lines/indented-markers.wkl`, `conformance/lines/markers-without-space.wkl`).
6. **Exercise:** any other line.

No space is required after `#`, `##`, `//`, or `///`, and leading spaces or tabs may precede any marker **(observed)** (`lines.marker-indent`, `lines.marker-no-space`).

### 3.4 Single-Line vs. Multi-Line Constructs

Week headings, day headings, description lines, and note lines always span exactly one physical line **(observed)** (`lines.heading-one-physical-line`: `conformance/lines/heading-one-physical-line.wkl`; `lines.comment-one-physical-line`: `conformance/lines/comment-one-physical-line.wkl`). Within those lines, `\` is an ordinary character and `{~` doesn't open a script block.

Only exercise lines can span multiple physical lines, through two mechanisms:

1. **Line continuations (`\`):** **(doc)** **(observed)** (`lines.continuation`: `conformance/lines/continuation.wkl`) an exercise line whose final non-space character before its line break is `\` joins with the next physical line, retaining both the `\` and the line break in the logical line's text. Spaces and tabs may follow the `\` before the line break. The continued physical line is always joined, even if it looks like a heading (`lines.continuation-joins-heading`: `conformance/lines/continuation-joins-heading.wkl`), or if it's empty. A `\` immediately after non-space header text (before the line's first `/`) is literal name or equipment text and never joins lines (`header.backslash-in-name`: `conformance/header/equipment-backslash-ends-line.wkl`, `conformance/header/header-then-break-squat-backslash-nl-slash-2x9.wkl`). A `\` that ends the entire document with no trailing line break is an error immediately after the `\` (`lines.continuation`, `lines.continuation-misplaced`: `conformance/lines/backslash-no-space-at-end-of-text.wkl`, `conformance/lines/backslash-spaces-at-end-of-text.wkl`).
2. **Script blocks (`{~ ... ~}`):** **(doc)** **(observed)** (`lines.script-block-bounds`: `conformance/lines/script-block-bounds.wkl`) within an exercise line, `{~` opens a script block and the first subsequent `~}` closes it. `{~}` is unclosed (the `~` can't serve as both opener and closer), whereas `{~~}` is a closed empty script block. Every line break inside an open script block belongs to the same logical line, and a trailing `\` inside a script block has no continuation meaning. A `~}` inside a `//` script comment still closes the block, leaving any later `~}` as stray text reported at its `}` (`lines.script-comment-close`: `conformance/lines/script-comment-close.wkl`, `conformance/lines/script-comment-stray-close.wkl`). Once a block closes, normal continuation and script-block rules resume for the remainder of the physical line.

   When a `{~` is left unclosed **(observed)** (`lines.script-block-unclosed`: `conformance/lines/script-block-unclosed.wkl`, `conformance/lines/unclosed-block-after-call-and-backslash.wkl`, `conformance/lines/unclosed-block-after-call-and-text.wkl`, `conformance/lines/unclosed-block-in-name.wkl`), it runs to the end of input and emits one diagnostic (`line.script-block-close`). The diagnostic points to the `~` of `{~` when a property's function call immediately precedes it (for any key other than `warmup` and `superset`, with only spaces/tabs between), and to the `{` otherwise (including when a `\` separates the call from the block, or when the block appears in a header). Any syntax error occurring in the text before the unclosed block (such as stray text between a call and `{~`, or a header error before `{~`) is reported as well (`lines.script-block-unclosed`: `conformance/lines/unclosed-block-after-header-backslash.wkl`, `conformance/lines/unclosed-script-after-bracket-and-paren.wkl`).

### 3.5 Diagnostic Positions

Every diagnostic reports a 1-based physical `line` number and a 0-based `column` offset **(observed)** (`diagnostics.position`: `conformance/diagnostics/position.wkl`). Columns are counted in UTF-16 code units, so characters outside the Basic Multilingual Plane (such as emoji) occupy two columns **(observed)** (`diagnostics.utf16-columns`: `conformance/diagnostics/utf16-columns.wkl`). Parsers recover at logical-line boundaries and, within an exercise line, at the next top-level `/` **(Workload)**.

---

## 4. Program Structure, Headings, Descriptions, and Notes

### 4.1 Weeks and Days

A week line (`#`) begins a new week, and a day line (`##` or more contiguous `#`) begins a new day within the current week **(doc)**. Subsequent exercise lines belong to the current day; a new week line implicitly closes the previous day.

- **Empty containers:** weeks with no days and days with no exercise lines are valid **(observed)** (`program.empty-week-and-day`: `conformance/program/empty-week-and-day.wkl`).
- **Required hierarchy:** a day line must be preceded by a week line, and an exercise line must be preceded by a day line within its week **(observed)**. This applies to programs with no headings at all, exercise lines before the first heading, and exercise lines between a week heading and that week's first day heading (`program.exercise-needs-day`: `conformance/program/no-headings.wkl`, `conformance/program/exercise-before-first-heading.wkl`, `conformance/program/exercise-before-first-day.wkl`, `conformance/program/indented-exercise-without-headings.wkl`). A day line without a preceding week line produces an error at the day line's first non-whitespace character, and exercise lines beneath that day line don't produce separate structural errors (`program.day-needs-week`: `conformance/program/day-before-first-week.wkl`, `conformance/program/indented-day-without-week.wkl`, `conformance/program/two-days-without-week.wkl`). Although public Liftoscript documentation describes heading-less programs as valid, observed upstream behavior rejects them, so observed behavior governs.
- **Implicit containers in the model:** **(Workload)** to preserve all parsed entries even when structure is invalid, the as-written program model places misplaced days into an implicit week (`heading: null`) and misplaced exercises into an implicit day (`heading: null`). Structural validation reports `program.day-line` once per implicit day (at the first non-whitespace character of its first entry) and `program.week-line` once per implicit week (at its first explicit day heading). Unheaded weeks and days are omitted from the resolved program.

### 4.2 Heading Names

The text following a week marker (`#`) or day marker (`##` plus any immediately contiguous `#` characters) forms the heading's name:

- Punctuation is preserved verbatim **(observed)** (`lines.heading-name-verbatim`: `conformance/lines/heading-name-verbatim.wkl`).
- All leading whitespace between the marker and the first non-whitespace character is stripped **(observed)** (`lines.heading-name-leading-whitespace`: `conformance/lines/heading-name-leading-whitespace.wkl`). A `#` appearing after whitespace stays part of the name (for example, `## #Pull` is named `#Pull`, whereas `###Pull` is named `Pull`) (`lines.day-marker-extra-hashes`: `conformance/lines/day-marker-extra-hashes.wkl`).
- Trailing whitespace at the end of a heading line is trimmed **(observed)** (`program.heading-name-trimmed`: `conformance/program/heading-trailing-whitespace.wkl`, `conformance/program/day-name-trailing-tab.wkl`).

### 4.3 Descriptions (`//`) and Private Notes (`///`)

`//` lines provide Markdown descriptions for the week, day, or exercise line immediately beneath them, while `///` lines are private notes that are never treated as descriptions **(doc)**. Descriptions and notes attach across intervening blank lines and notes; trailing descriptions and notes after the final week, day, or exercise line attach to nothing **(Workload)**. No description is ever a syntax error **(observed)**.

#### Above an Exercise Line

- Consecutive `//` lines form one description block; blank lines, whitespace-only lines, and `///` notes separate adjacent blocks **(doc)** **(observed)** (`descriptions.whitespace-line-separates`: `conformance/descriptions/whitespace-line-separates.wkl`).
- Each line drops its leading indentation, its `//` marker, at most one immediately following space or tab, and all trailing whitespace **(observed)** (`descriptions.line-text`: `conformance/descriptions/leading-tab.wkl`, `conformance/descriptions/single-line-two-spaces.wkl`). The lines of a multi-line description then drop the indentation common to all non-blank lines in that block and join with `\n` (`conformance/descriptions/indent-slash-slash-2sp-a-nl-slash-slash-4sp-b-nl-slash-slash.wkl`, `conformance/descriptions/indent-slash-slash-3sp-a-nl-slash-slash-3sp.wkl`). Two consecutive whitespace-only `//` lines form a description containing a single `\n`.
- A leading `!` as the first non-whitespace character after `//` on a block's first line marks that description as current and is stripped along with at most one space or tab **(doc)** **(observed)** (`descriptions.line-text`: `conformance/descriptions/indent-slash-slash-bang-a-nl-slash-slash-3sp-b.wkl`). A `!` on a later line of the block is ordinary text.
- A single `//` line with nothing but whitespace after `//` (or after `// !`) forms an empty description (`empty`), which can clear inherited descriptions **(doc)** **(observed)** (`descriptions.line-text`: `conformance/descriptions/empty-block-then-text.wkl`, `conformance/descriptions/mark-alone.wkl`).
- A single-line description beginning with `...` (after optional `!` and whitespace) that parses cleanly as a reuse reference without `_` wildcards, without a `\`, and with no trailing text parses as a description reuse **(doc)** **(observed)** (`descriptions.reuse-is-whole-description`: `conformance/descriptions/reuse-is-whole-description.wkl`; `descriptions.unresolved-reuse-is-text`: `conformance/descriptions/reuse-then-text.wkl`, `conformance/descriptions/reuse-malformed-bracket.wkl`, `conformance/descriptions/reuse-on-second-line.wkl`). Any trailing text, extra line, `\` character, `_` wildcard, or malformed bracket turns the entire block into plain text without reporting a syntax error.

#### Above a Week or Day Heading

- All `//` lines above a week or day heading merge into a single description regardless of intervening blank lines or notes **(observed)** (`descriptions.heading-blocks-joined`: `conformance/descriptions/heading-blocks-joined.wkl`; `descriptions.heading-text`: `conformance/descriptions/heading-note-between.wkl`).
- Each line's text is trimmed of surrounding whitespace, lines are joined with `\n`, and the result is trimmed again (`descriptions.heading-text`: `conformance/descriptions/heading-trailing-spaces-break.wkl`, `conformance/descriptions/heading-inner-whitespace.wkl`).
- Above a heading, `!` and `...` have no special meaning and remain plain text (`descriptions.heading-text`: `conformance/descriptions/heading-reuse-and-block.wkl`).

---

## 5. Exercise Lines

### 5.1 Structure and Section Splitting

An exercise line consists of a header followed by zero or more sections separated by `/` **(doc)**. A header-only line with no sections is valid and resolves with no sets **(observed)** (`header.name-only`: `conformance/header/name-only.wkl`, `conformance/header/name-only-resolved.wkl`).

Top-level `/` splitting occurs only at bracket depth `0`, outside parentheses `( ... )`, braces `{ ... }`, and script blocks `{~ ... ~}` **(Workload)**. This allows property calls and script bodies to contain `/`, and keeps an invalid `/` inside a parenthesized set label within its section so the set-label parser itself reports it.

### 5.2 Line Continuation Validation

Outside script blocks and set labels, every `\` must act as a line continuation **(observed)** (`lines.continuation-misplaced`):

- In a header, a `\` immediately following non-space text belongs to that text and doesn't continue onto the next physical line (`header.backslash-in-name`: `conformance/header/backslash-sq-backslash-uat-slash-2x9.wkl`, `conformance/header/header-then-break-squat-backslash-nl-slash-2x9.wkl`). A `\` at the start of a header or immediately after whitespace is an error at the `\`, even when an earlier `\` in the header was literal text (`header.backslash-in-name`: `conformance/header/backslash-after-space-follows-backslash-in-name.wkl`; `lines.continuation-misplaced`: `conformance/lines/continuation-after-name.wkl`).
- A `\` immediately after `/` (with only whitespace between) is an error at the `\` (`lines.continuation-misplaced`: `conformance/lines/continuation-after-slash.wkl`).
- Inside the parentheses or braces of a property, any `\` is an error (at the `\` if text or `)` follows, or where the text before `\` ends otherwise) (`lines.continuation-misplaced`: `conformance/lines/continuation-mid-line.wkl`, `conformance/lines/then-break-progress-colon-2sp-accented-lp.wkl`).
- Outside headers and property brackets, a `\` that doesn't end its physical line is an error: at a second `\` that follows it, at the `\` when non-space text touches it on both sides, at the following text when that line's break ends the input (unless the text starts with `#`), and immediately after the `\` otherwise (`lines.continuation-misplaced`: `conformance/lines/at-end-2x9-backslash-2sp-x.wkl`, `conformance/lines/at-end-2x9-backslash-hash.wkl`, `conformance/lines/then-break-2x9-at-backslash.wkl`).
- After a valid `\` continuation at the end of a physical line, the next non-whitespace token on the following line must be `/` or end of line; otherwise an error is reported at column `0` of the continued line, unless the section before `\` already carries an error of its own (`lines.continuation-misplaced`: `conformance/lines/continuation-before-non-section.wkl`, `conformance/lines/then-line-2x9-backslash-nl-at-8.wkl`).

### 5.3 Section Classification

After skipping leading whitespace and continuations, each section is classified in this order **(observed)** **(Workload)**:

1. **Empty:** contains only whitespace and continuations; accepted and skipped (`lines.empty-section`: `conformance/lines/empty-section-mid.wkl`, `conformance/lines/empty-section-end.wkl`).
2. **Reuse:** starts with `...`.
3. **Property:** starts with an ASCII identifier (`[A-Za-z_][A-Za-z0-9_]*`), optional spaces/tabs, and `:`.
4. **Word without colon (error):** starts with an identifier other than `auto` or `none` with no `:` following it (`lines.section-word`: `conformance/lines/word-section-then-colon.wkl`, `conformance/lines/word-section-then-open-brace.wkl`; `properties.word-then-ask-weight`: `conformance/properties/pair-wide-kg-alone-then-ask-spaced.wkl`). The error points immediately after the word, or at a following standalone syntax character (`!`, `(`, `)`, `[`, `]`, `{`, `|`, `}`) or `?+`. `none` alone as a section fails at its start (`lines.section-word`).
5. **Set list:** contains a number followed by optional whitespace/continuations, optional `+`, optional whitespace/continuations, and lowercase `x` anywhere at top level outside parentheses, braces, and script blocks.
6. **Section-wide overrides:** any remaining section.

### 5.4 Exercise Header

A header specifies one or more exercise variants separated by `|`, followed by an optional position bracket `[ ... ]` **(doc)**:

```text
!primary: Front Squat, barbell | Safety Bar Squat, safety bar [1, 1-4]
```

- **Variants and labels:** each variant has an optional leading `!` (marking the current variant), an optional `label:`, an exercise name, and optional `, equipment` **(doc)** **(observed)** (`header.variation-equipment`: `conformance/header/variant-equipment-each.wkl`, `conformance/header/equipment-then-position.wkl`).
- **Label ownership:** the first variant's label is the line's label. A `|` always splits variants, so a `|` before a `:` creates an unlabeled first variant followed by a labeled second variant; labels on second and subsequent variants are accepted and discarded **(observed)** (`header.bar-in-label`: `conformance/header/bar-in-label.wkl`, `conformance/header/label-on-later-variant.wkl`, `conformance/header/two-labels.wkl`).
- **Empty labels and names:** an empty label (`: Front Squat`) or a label containing only name-padding characters (such as `U+00A0`) counts as no label. A labeled variant with nothing after its `:` has an empty name (valid syntactically, rejected as an unknown exercise during resolution). A missing name after `|` or `!`, or an empty header, is a syntax error **(observed)** (`header.empty-label-and-name`: `conformance/header/colon-squat.wkl`, `conformance/header/a-colon.wkl`, `conformance/header/label-of-no-break-space.wkl`, `conformance/header/squat-bar-slash-1x1.wkl`, `conformance/header/bang.wkl`).
- **Allowed characters:** labels, names, and equipment can't contain `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `|`, or `!` (other than the leading `!` before the label). Labels can't contain `:`, whereas a `:` after the label's colon is name text. Digits, `-`, `'`, and non-ASCII letters are allowed **(observed)** (`header.name-characters`: `conformance/header/name-characters-accepted.wkl`, `conformance/header/name-characters-rejected.wkl`).
- **Equipment commas:** everything after the first `,` in a variant up to `|`, `[`, or `/` is taken verbatim as equipment (trimmed of name padding). Trailing commas and additional commas aren't syntax errors; they produce equipment text that won't match any equipment list **(observed)** (`header.name-taken-whole`: `conformance/header/squat-comma.wkl`, `conformance/header/squat-comma-a-comma-b-slash-1x1.wkl`).
- **Position bracket:** `[ ... ]` contains one or more comma-separated items, each either a whole-number order (`n`) or an inclusive week range (`first-last`) **(doc)** **(observed)**. Both bounds of a week range are required (`header.week-range-both-ends`: `conformance/header/week-range-both-ends.wkl`), numbers must be whole numbers (`header.bracket-whole-numbers`: `conformance/header/bracket-whole-numbers.wkl`), and whitespace inside the bracket is ignored (`header.bracket-whitespace`: `conformance/header/bracket-whitespace.wkl`). The first order number and the first week range anywhere in the bracket are kept; any additional orders or ranges are accepted and ignored (`header.second-week-range-ignored`: `conformance/header/second-week-range.wkl`, `conformance/header/position-two-ranges-then-order.wkl`, `conformance/header/position-later-range-first.wkl`). Values above `4294967295` saturate to `4294967295` **(Workload)** **(pending)** (upstream's handling of values above 32 bits in position brackets isn't fully settled; open question 85).
- **Text after `]`:** only whitespace may follow the closing `]`. Any trailing text is an error: at that text if it begins with `!`, `(`, `)`, `[`, `]`, `{`, `|`, `}`, or `\`, and immediately after `]` otherwise **(observed)** (`header.text-after-bracket`: `conformance/header/text-after-bracket.wkl`, `conformance/header/after-bracket-bang.wkl`, `conformance/header/after-bracket-colon.wkl`).

---

## 6. Set Lists, Modifiers, and Section-Wide Overrides

### 6.1 Set Lists and Set Groups

A set-list section consists of an optional leading `!` (marking the current set variation) followed by one or more comma-separated items **(doc)**. Multiple set-list sections on a line define multiple set variations.

- **Set groups:** a set group contains a `count x reps` item with zero or more modifiers on either side in any order **(observed)** (`sets.modifiers-either-side`: `conformance/sets/modifiers-either-side.wkl`). Whitespace is optional around `/`, `x`, `+`, and `-`, after `@`, and between modifiers (`sets.optional-whitespace`: `conformance/sets/optional-whitespace.wkl`). Syntax keywords and units (`x`, `s`, `lb`, `kg`, `auto`) are case-sensitive (`sets.syntax-case-sensitive`: `conformance/sets/syntax-case-sensitive.wkl`).
- **Empty groups:** an empty item before, between, or after commas is a syntax error at the leading comma or immediately after the preceding comma **(observed)** (`sets.empty-group`: `conformance/sets/comma-3x8.wkl`, `conformance/sets/3x8-comma-comma-2x5.wkl`, `conformance/sets/item-2x9-comma-comma.wkl`).
- **Modifier-only groups:** a comma-separated item inside a set list that has modifiers but no `count x reps` is accepted; its modifiers apply as section-wide values as if written in a separate override section, and any set label in it is dropped **(observed)** (`sets.modifier-only-group`: `conformance/sets/3x8-comma-60kg.wkl`, `conformance/sets/60kg-comma-3x8-comma-2x5.wkl`, `conformance/sets/open-top-close-comma-3x8.wkl`).
- **Counts, reps, ranges, and AMRAP:** counts and reps must be whole numbers (`u32`) (`sets.decimals`: `conformance/sets/decimals.wkl`). Reps may be a single count (`8`) or a range (`6-8`), with an optional trailing `+` marking every set in the group as AMRAP (as many reps as possible) **(doc)** **(observed)** (`sets.amrap-on-group`: `conformance/sets/amrap-on-group.wkl`, `conformance/sets/amrap-then-plain-group.wkl`). A `count x` with no reps is an error immediately after `x` (`sets.count-needs-reps`: `conformance/sets/count-without-reps.wkl`, `conformance/sets/count-space-x.wkl`).
- **Plus after count:** a `+` may appear between a set count and its `x` (with optional whitespace on either side, as in `4+x8`). After a group's first count it has no effect; immediately before the `x` of a second `count x reps` item it marks the group's sets as AMRAP **(observed)** (`sets.count-plus`: `conformance/sets/plus-5-plus-x8-comma-2x3.wkl`, `conformance/sets/plus-3x8-5-plus-x8-60s.wkl`).
- **Additional `count x reps` items without a comma:** a second (or further) `count x reps` item in the same group with no intervening `,` is accepted. During resolution, the second item's count digits are appended to the first item's reps (or to the upper bound of a rep range), its remaining parts and any third item are discarded, any `+` on the first item's reps is dropped, and a `+` directly before the second item's `x` marks the group AMRAP **(observed)** (`sets.second-count-and-reps`: `conformance/sets/second-count-and-reps.wkl`, `conformance/sets/second-item-with-range.wkl`, `conformance/sets/second-item-after-amrap.wkl`, `conformance/sets/plus-3x8-5-plus-x8.wkl`, `conformance/sets/third-item.wkl`).

### 6.2 Modifiers

Every set group and section-wide override accepts these modifiers:

- **Load (`lb`, `kg`, `%`):** a weight in pounds or kilograms, or a percentage (of 1RM in working sets, or of the first working set's weight in warmups) **(doc)**. Loads accept decimals, including a leading decimal point (`.5kg`), but not a trailing decimal point (`5.kg`) **(observed)** (`sets.decimals`: `conformance/sets/decimals.wkl`; `sets.ask-weight-and-point`: `conformance/sets/leading-point.wkl`, `conformance/sets/trailing-point.wkl`). The number and its unit form one token with no whitespace between them (`sets.number-and-unit-one-token`: `conformance/sets/number-and-unit-one-token.wkl`, `conformance/sets/weight-spaced-unit.wkl`, `conformance/sets/percentage-spaced-unit.wkl`). A leading `-` negates the load; a leading `+` or trailing `+` prompts the athlete for the weight used (`sets.signed-weight`: `conformance/sets/signed-2x9-minus-5kg-60s.wkl`, `conformance/sets/signed-2x9-slash-plus-5-percent.wkl`).
- **Ask load (`?+`):** prompts the athlete for the weight used without prescribing a load **(doc)**. `?+` is one token; `? +` is an error at `?` **(observed)** (`sets.ask-weight-and-point`: `conformance/sets/ask-weight-with-space.wkl`).
- **RPE (`@`):** `@` followed by a non-negative decimal (with optional `+` to log actual RPE), or `@+` to log RPE without prescribing a target **(doc)** **(observed)** (`sets.rpe-plus-alone`: `conformance/sets/plus-3x8-at-plus.wkl`, `conformance/sets/plus-3x8-at-plus-at-8.wkl`). An `@` with neither a number nor `+` is an error immediately after `@` (or at a following standalone syntax character) (`sets.rpe-needs-number`: `conformance/sets/3x8-at.wkl`, `conformance/sets/3x8-at-slash-60s.wkl`). A negative RPE (`@-8`) is a syntax error (`validation.rpe`: `conformance/validation/rpe-negative.wkl`).
- **Rest (`s`):** a whole number of seconds followed by `s` **(doc)**. Whitespace may appear before `s` when written alone as a rest (`60 s`) **(observed)** (`sets.number-and-unit-one-token`: `conformance/sets/rest-spaced-unit.wkl`).
- **Set timer (`seconds|rest`):** turns a set into a timed set, optionally with `+` after the left duration to count up until stopped, and either a rest duration in seconds or `?` (keeping default rest) after `|` **(doc)** (`sets.timed-set`: `conformance/sets/timed-set.wkl`). A set timer permits no internal whitespace **(observed)** (`sets.timer-no-whitespace`: `conformance/sets/timer-space-before-bar.wkl`, `conformance/sets/timer-spaces-around-bar.wkl`, `conformance/sets/timer-space-after-count-up.wkl`).
- **Auto (`auto`):** enables automatic progression hints; `auto` must be a whole word, so `auto1` is an error at `auto1` **(doc)** **(observed)** (`sets.auto-whole-word`: `conformance/sets/3x8-auto1.wkl`, `conformance/sets/3x8-auto-comma-2x5.wkl`).
- **Set label (`(text)`):** parenthesized text **(doc)**. When a set label opens a set-list or section-wide section, the section's leading `!` mark may immediately precede `(` (as in `!(top) 3x5` or `/ !(top) 60s`), though `!` isn't accepted before a label later in a group **(observed)** (`sets.mark-before-label`: `conformance/sets/mark-before-label.wkl`, `conformance/sets/mark-before-label-section-wide.wkl`). Spaces and tabs just inside the parentheses are trimmed, and an empty label `()` is an error at `)` (`sets.ask-weight-and-point`: `conformance/sets/empty-label.wkl`). A label can't contain `(`, `)`, `/`, `{`, `}`, `[`, `]`, `!`, `|`, or `#` (`sets.label-text`: `conformance/sets/label-bar.wkl`, `conformance/sets/label-comma.wkl`, `conformance/sets/label-open-only.wkl`). A `\` immediately after another label character is literal label text unless it ends its physical line; a `\` at the start of a label or after whitespace is an error (`sets.label-backslash`: `conformance/sets/1x1-open-a-backslash-b-close-2.wkl`, `conformance/sets/1x1-open-backslash-a-close.wkl`).
- **Bare numbers and token boundaries:** a whole number with neither a unit nor `x` is a syntax error (`sets.bare-number`: `conformance/sets/3x8-99-5.wkl`, `conformance/sets/3x8-99-5-percent.wkl`, `conformance/sets/3x8-99-3x5.wkl`). A weight, percentage, or set timer directly after `@`, `x`, or `-` is rejected immediately after that operator (and a decimal after `x` or `-` is likewise rejected), while a standalone character there fails at itself (`sets.one-token-measures`: `conformance/sets/pair-group-at-then-kg-tight.wkl`, `conformance/sets/pair-group-count-x-then-percent-tight.wkl`, `conformance/sets/pair-group-dash-then-decimal-spaced.wkl`). Unreadable text after a comma is reported at that token when it's a standalone character or when the rest of the list parses without it, and immediately after the comma otherwise (`sets.unreadable-after-comma`: `conformance/sets/item-2x9-comma-question-comma-1x1.wkl`, `conformance/sets/item-2x9-comma-x5.wkl`).

### 6.3 Precedence Within a Set Group and Across Section-Wide Overrides

- **First of a kind within a group:** when a set group contains multiple modifiers of the same kind (weights, percentages, RPEs, labels, set timers, or rests), the first one wins **(observed)** (`sets.first-of-a-kind`: `conformance/sets/two-weights-first-asks.wkl`, `conformance/sets/two-rpes.wkl`, `conformance/sets/two-rests.wkl`, `conformance/sets/two-labels.wkl`, `conformance/sets/two-set-timers.wkl`).
- **Weight over percentage:** a set group may contain both a weight and a percentage; both are preserved by the parser, and the weight wins during resolution regardless of written order **(observed)** (`sets.two-loads`: `conformance/sets/two-loads.wkl`; `sets.weight-over-percentage`: `conformance/sets/weight-over-percentage.wkl`). The set prompts for load if either the first weight or the first percentage carries `+`, or if `?+` is present (`sets.ask-weight-source`: `conformance/sets/percentage-with-plus-then-weight.wkl`, `conformance/sets/weight-then-percentage-with-plus.wkl`, `conformance/sets/weight-with-plus-then-percentage.wkl`).
- **Set timer rest over lone rest:** when a group contains both a set timer and a standalone rest, the set timer's rest (including `?` for default rest) wins in either order **(observed)** (`sets.timer-rest-over-rest`: `conformance/sets/rest-then-set-timer.wkl`, `conformance/sets/rest-then-set-timer-default-rest.wkl`).
- **Section-wide sections (`overrides`):** a section without `count x reps` applies its modifiers to every set group in every set variation on the line, wherever the section is written **(doc)** **(observed)** (`sets.section-wide-values`: `conformance/sets/section-wide-values.wkl`, `conformance/sets/wide-sections-two-rests.wkl`, `conformance/sets/wide-two-rpes.wkl`). A section-wide section accepts a leading `!` (ignored), comma-separated parts, `?+`, and labels (which don't alter set labels) (`sets.section-wide-forms`: `conformance/sets/wide-ask-weight.wkl`, `conformance/sets/wide-comma-after-space.wkl`). After `!` or `,`, an empty part or unreadable text follows the same error placement rules (`sets.mark-then-no-value`: `conformance/sets/empty-part-after-mark-and-spaces.wkl`, `conformance/sets/empty-last-part.wkl`, `conformance/sets/after-mark-or-comma-01.wkl`) **(pending)** (upstream sometimes reports the text itself when only part of the rest parses; open question 91).
- **Combining section-wide parts:** each comma-separated part of an `overrides` section, and each modifier-only group inside a set list, acts as its own section-wide part **(observed)** (`sets.section-wide-comma-parts`: `conformance/sets/comma-groups-3x8-comma-60s-comma-20s-bar-40s.wkl`, `conformance/sets/comma-groups-3x8-slash-5kg-comma-6kg.wkl`, `conformance/sets/ask-weight-in-first-part.wkl`, `conformance/sets/ask-weight-in-second-part.wkl`). Across all parts on a line, the first part supplying a weight, percentage, set timer, or rest wins (with weight still beating percentage); only the first part determines whether to prompt for weight; `auto` in any part applies; the RPE value comes from the first part with a numeric RPE, and logging (`+`) is enabled when the first `@` across all parts has `+` (`sets.rpe-plus-alone`: `conformance/sets/plus-3x8-slash-at-plus-comma-at-8.wkl`, `conformance/sets/plus-3x8-slash-at-plus-slash-at-9.wkl`).
- **Overrides over reuse:** a section-wide override on a reusing line supersedes both the target's set-group values and the target's section-wide values **(observed)** (`sets.section-wide-after-reuse`: `conformance/sets/section-wide-after-reuse.wkl`).

---

## 7. Reuse References

A reuse section begins with `...` and identifies another exercise line to copy sets (and, where applicable, properties) from **(doc)**:

```text
...heavy: Trap Bar Lift, hex bar [2:1]
```

- **Target specification:** optional `label:`, target exercise name, and optional `, equipment` **(doc)** **(observed)** (`reuse.label`: `conformance/reuse/label.wkl`; `reuse.equipment`: `conformance/reuse/default-equipment-written.wkl`, `conformance/reuse/label-and-equipment.wkl`). Whitespace is allowed after `...` and before `[`. Empty labels and padding-only labels count as no label; additional `:` characters after the label's colon are part of the name; empty names and multi-comma equipment parse cleanly and match no line during resolution; nothing at all after `...` is an error immediately after `...` (`reuse.name-forms`: `conformance/reuse/name-colon-deadlift.wkl`, `conformance/reuse/name-a-colon-b-colon-c.wkl`, `conformance/reuse/name-heavy-colon.wkl`, `conformance/reuse/space-after-dots.wkl`; `header.empty-label-and-name`: `conformance/reuse/label-of-no-break-space.wkl`).
- **Day and week bracket:** `[day]` selects that day in the reusing line's own week, `[week:day]` pins an explicit week and day, and omitting the bracket searches all days of the current week **(doc)**. Bracket numbers must be whole numbers (`u32`); a decimal point inside the bracket is an error at the point (`reuse.name-forms`: `conformance/reuse/name-deadlift-bracket.wkl`).
- **Wildcard `_`:** in a set reuse bracket, `_` stands for the current week (in the first slot) or any day (in the sole or second slot): `[_:2]` equals `[2]`, `[1:_]` searches week 1 on any day, and `[_]` or `[_:_]` equals no bracket **(observed)** (`reuse.underscore`: `conformance/reuse/underscore-day-or-week-08.wkl`, `conformance/reuse/underscore-form-26.wkl`, `conformance/reuse/underscore-in-bracket-02.wkl`). Description reuses don't accept `_`, and script reuses (`{ ...Name }`) accept no bracket at all.

---

## 8. Properties

A property section has the form `key: value`. Keys are case-sensitive ASCII identifiers (`[A-Za-z_][A-Za-z0-9_]*`) with optional spaces or tabs before `:` **(doc)** **(observed)**.

### 8.1 General Property Value Grammar

Before validating a key, `progress:`, `update:`, `id:`, `used:`, and unknown keys parse the value under a single general grammar **(observed)**:

- An empty value after `:` is an error immediately after `:` (`properties.value-grammar`: `conformance/properties/empty-id.wkl`, `conformance/properties/empty-update.wkl`).
- A value is `none`, a **number list** (weights, percentages, whole numbers, `Ns` durations, or `NxM` pairs separated by whitespace or commas, where decimals require a load unit and trailing commas are errors) (`properties.number-list`: `conformance/properties/number-list-3-comma-3.wkl`, `conformance/properties/number-list-3-point-5kg-2.wkl`, `conformance/properties/number-list-3-comma.wkl`), or a **function call** `ident [ "(" [ args ] ")" ] [ script ]` (`properties.value-grammar`: `conformance/properties/value-id-word-underscore-digit.wkl`, `conformance/properties/value-note-script-only.wkl`).
- Unreadable text at the start of a value or after a comma is reported at that token if it's a standalone character or if the remaining text parses without it, and immediately after `:` (or `,`) otherwise (`properties.unreadable-value`: `conformance/properties/value-one-space-accented-lp.wkl`, `conformance/properties/value-starts-bar.wkl`, `conformance/properties/value-one-space-point.wkl`).
- Unknown property keys report an error at the key after the value parses, so a value syntax error takes precedence (`properties.unknown-key`: `conformance/properties/unknown-key-first-section.wkl`, `conformance/properties/unknown-key-progress-capital.wkl`, `conformance/properties/tempo-colon-3x5-bar.wkl`).
- Repeated sections with the same key on one line are accepted: the last `progress:`, `update:`, or `superset:` wins **(pending)** (which of two `update:` sections upstream selects isn't yet observed), while multiple `warmup:` sections concatenate their sets in written order (`properties.repeated-key`: `conformance/properties/two-progress.wkl`, `conformance/properties/two-supersets.wkl`, `conformance/properties/two-warmups.wkl`, `conformance/properties/two-ids.wkl`).

### 8.2 Call Arguments

- Function names and state variable names begin with an ASCII letter or `_` and are case-sensitive **(observed)** (`properties.argument-forms`: `conformance/properties/underscore-starts-function-name.wkl`, `conformance/properties/underscore-starts-variable-name.wkl`).
- One leading comma is allowed before the first argument (so `lp(, 5lb)` equals `lp(5lb)`); a second leading comma or a trailing comma is an error (`properties.argument-forms`: `conformance/properties/comma-before-first-argument.wkl`, `conformance/properties/two-commas-before-first-argument.wkl`).
- An argument is either a signed number with an optional unit (`-2.5kg`, `10%`, `3`) or a named state variable `name: value` / `name+: value` (whitespace is permitted on either side of `+`; a `-` followed by whitespace and a number is an error at the number) (`properties.argument-forms`: `conformance/properties/space-before-plus-of-variable.wkl`, `conformance/properties/space-after-plus-of-variable.wkl`, `conformance/properties/sign-then-space-then-number.wkl`).
- Wrong argument counts, wrong argument kinds, and unknown function names are reported at the function name; unreadable first-argument text is reported at the text when it starts with a word character or standalone character or is followed by at most one word before `)` or `,`, and immediately after `(` otherwise (`properties.argument-errors`: `conformance/properties/first-argument-unreadable-after-spaces.wkl`, `conformance/properties/argument-lp-open-question-close.wkl`, `conformance/properties/call-then-number.wkl`) **(pending)** (upstream's position choice when extra tokens follow an unreadable first argument, or for a `\` after `(` and whitespace, remains open; open questions 92 and 93).
- Where a built-in progression expects a count (attempts, reps, or rep threshold), only the whole part of the number is kept (fractions and units are dropped, negative numbers stay negative, values clamp to `i32`), and a leading digit before `.` is required (`.5` fails at the function name, though `.5` is accepted in `tags(...)`) (`properties.count-needs-leading-digit`: `conformance/properties/count-with-fraction.wkl`, `conformance/properties/negative-count.wkl`, `conformance/properties/count-starts-with-point.wkl`, `conformance/properties/tag-starts-with-point.wkl`).
- Named arguments in built-in progressions count positionally: in an increment slot (`increase` or `decrease`), a named argument whose value carries a unit is accepted and supplies `0lb`; in a count slot it's an error at the function name. `tags(...)` discards named arguments (`properties.named-arguments`: `conformance/properties/named-increase-with-unit.wkl`, `conformance/properties/call-lp-open-10lb-comma-by-colon-3-close.wkl`, `conformance/properties/tags-open-a-colon-1-comma-7-close.wkl`).
- In `custom(...)`, repeating a state variable name is accepted and the last value wins (at the first declaration's position) (`properties.repeated-state-variable`: `conformance/properties/state-variable-twice.wkl`, `conformance/properties/state-variable-twice-with-units.wkl`).

### 8.3 Recognized Keys

| Key | Accepted Values | Notes |
| --- | --- | --- |
| `progress` | `none`, `lp(...)`, `dp(...)`, `sum(...)`, `custom(...) <script>` | **(doc)** **(observed)** Optional script after `lp`, `dp`, or `sum` is parsed and ignored (`properties.lp-defaults`: `conformance/properties/lp-then-script-accepted.wkl`). |
| `update` | `custom() <script>` | **(doc)** **(observed)** State variables are forbidden on `update:` (`properties.custom-needs-script`: `conformance/properties/update-lp-then-word.wkl`). |
| `warmup` | `<word>` (such as `none`) or warmup set list | **(doc)** **(observed)** Any single identifier word disables warmups like `none` (`properties.warmup-word`: `conformance/properties/warmup-any-word.wkl`, `conformance/properties/warmup-word-then-text.wkl`). |
| `superset` | Free text excluding `! ( ) [ ] { \| }` | **(doc)** **(observed)** Non-empty after trimming spaces and tabs (`properties.superset-name`: `conformance/properties/superset-a-minus-b.wkl`, `conformance/properties/superset-a-bang-b.wkl`, `conformance/properties/superset-empty.wkl`). |
| `used` | Any general property value (typically `none`) | **(doc)** **(observed)** Every valid property value marks the exercise as a template (`properties.used-value`: `conformance/properties/used-colon-none-question.wkl`, `conformance/properties/empty-used.wkl`). |
| `id` | `tags(n1, ...)` | **(doc)** **(observed)** At least one argument required; `tags()` fails at `tags` (`properties.tags`: `conformance/properties/id-empty.wkl`, `conformance/properties/id-negative-number.wkl`, `conformance/properties/id-colon-tags-open-a-plus-colon-1-close.wkl`). |

Specific rules for `progress:` and `warmup:`:

- **`lp`:** takes `0` to `6` arguments: `(increase, attemptsNeeded, currentAttempt, decrease, failedAttemptsNeeded, currentFailedAttempt)` **(doc)**. `lp()` and bare `lp` are accepted with an increase of `0lb`, and `attemptsNeeded` of `0` is accepted **(observed)** (`properties.lp-defaults`: `conformance/properties/lp-without-parentheses.wkl`, `conformance/properties/lp-increase-without-unit.wkl`, `conformance/properties/lp-negative-count.wkl`). Increases and decreases require a unit (`lb`, `kg`, or `%`) and may be negative.
- **`dp`:** takes `3` arguments: `(increase, minReps, maxReps)` **(doc)**. `maxReps < minReps` is accepted **(observed)** (`write-back.dp`: `conformance/write-back/dp-max-below-min.wkl`).
- **`sum`:** takes `2` arguments: `(repsThreshold, increase)` **(doc)**.
- **`custom`:** accepts zero or more state variables (`name: value` or `name+: value`) and **requires** either a `{~ ... ~}` script block or a `{ ...target }` script reuse **(doc)** **(observed)** (`properties.custom-needs-script`: `conformance/properties/custom-negative-value.wkl`, `conformance/properties/custom-bare-number.wkl`).
- **`warmup` set lists:** comma-separated warmup items, each containing reps (either `count x reps` or a bare whole number meaning `1xN`), at most one load (weight or percentage, no trailing `+`), and at most one rest, in any order, with at least reps or a load present (a load alone means `1x1` at that load) **(doc)** **(observed)** (`properties.warmup-items`: `conformance/properties/warmup-0.wkl`, `conformance/properties/warmup-5kg-comma-1x5.wkl`, `conformance/properties/warmup-rest-and-weight-first.wkl`). Rep ranges, `+`, `?+`, set timers, `auto`, labels, `@` RPE, leading `!`, and duplicate items of the same kind are syntax errors (`conformance/properties/warmup-1x5-minus-5.wkl`, `conformance/properties/warmup-1x5-60s-bar-90s.wkl`, `conformance/properties/warmup-2x3-5.wkl`).

---

## 9. Resolution Semantics

Resolution transforms an as-written program into a resolved schedule of concrete weeks, days, exercises, sets, warmups, descriptions, supersets, and progressions. Only explicit weeks (those with a week heading) and explicit days (those with a day heading) enter the resolved program; explicit weeks are numbered sequentially starting at `1`, and explicit days within each week are numbered starting at `1` **(Workload)**. Exercise lines inside unheaded weeks or days, and lines whose headers failed to parse, aren't placed **(Workload)**.

### 9.1 Exercise List, Equipment, and Identity

- **Caller-supplied catalog:** Workload ships no built-in exercise catalog. The caller supplies an exercise list (both built-in and custom exercises, each optionally carrying a default equipment name) along with the set of known equipment names **(observed)** **(Workload)** (`exercises.unknown-name`: `conformance/exercises/unknown-name.wkl`).
- **Case-insensitive verbatim matching:** exercise names and equipment names match entries in the caller's list case-insensitively, while internal whitespace is preserved verbatim (so `Bench  Press` doesn't match `Bench Press`) **(observed)** (`exercises.name-case`: `conformance/exercises/name-case.wkl`). Workload folds case via Unicode lowercasing and picks the first entry on a case collision **(Workload)** **(pending)** (how upstream folds non-ASCII case and breaks case collisions isn't yet observed).
- **Name and equipment validation:** every variant in a header is checked regardless of `!`. A variant with explicit equipment is valid only when both its name is in the exercise list and its equipment is in the known equipment list; any known equipment pairs validly with any known exercise **(observed)** (`exercises.equipment-with-name`: `conformance/exercises/equipment-other-than-default.wkl`, `conformance/exercises/equipment-upper-case.wkl`, `conformance/exercises/equipment-missing.wkl`, `conformance/exercises/equipment-two-spaces.wkl`). Unknown exercises report once per line at the line's first non-whitespace character, even when the unknown name is a second variant or follows a label (`exercises.unknown-name`: `conformance/exercises/unknown-after-label.wkl`, `conformance/exercises/unknown-second-variation.wkl`, `conformance/exercises/unknown-name-indented.wkl`).
- **Exercise identity:** an exercise is uniquely identified by `(label, names, equipment)`, where `label` is the optional lowercased label, `names` is the ordered sequence of lowercased variant names, and `equipment` is the ordered sequence of lowercased equipment names (using each variant's explicit equipment, or else the exercise's default equipment from the exercise list, or `null` if it has none) **(observed)** (`exercises.identity`: `conformance/exercises/labels-differ-in-case.wkl`, `conformance/exercises/reuse-other-equipment.wkl`, `conformance/exercises/same-variations-twice.wkl`, `conformance/exercises/variations-other-order.wkl`). Consequently, `Front Squat` (with default equipment `barbell`) and `Front Squat, barbell` share one identity, `Front Squat, kettlebell` is a distinct exercise, and `Front Squat | Box Squat` is distinct from `Front Squat` alone.
- **Once per day:** the same exercise identity may appear at most once on a given day; a second line with the same identity on the same day is an error at the second line's first non-whitespace character, while different labels distinguish lines for the same lift **(observed)** (`repeats.once-per-day`: `conformance/repeats/once-per-day.wkl`; `repeats.labels-tell-apart`: `conformance/repeats/labels-tell-apart.wkl`).

### 9.2 Templates (`used: none`)

- **Program-wide scope:** a line carrying a `used:` section marks its exercise identity as a template across the entire program: every line of that exercise, in any week (earlier or later), is omitted from resolved workout days, and none of its lines has its exercise names validated against the exercise list **(doc)** **(observed)** (`exercises.unused-template`: `conformance/exercises/template-and-line-same-day.wkl`, `conformance/exercises/template-keeps-other-equipment.wkl`, `conformance/exercises/template-with-label-keeps-plain.wkl`).
- **Earlier-week copy exception:** a copy repeated into a week earlier than its own written week takes nothing from other lines of its exercise, so that copy is treated as a template only when its own line carries `used:` (`exercises.unused-template`: `conformance/exercises/template-copy-in-earlier-week-is-shown.wkl`, `conformance/exercises/template-copy-in-earlier-week-with-own-mark.wkl`).
- **Available as reuse targets:** templates participate in inheritance and remain searchable by set, script, and description reuses before being omitted from resolved days **(doc)** **(Workload)**.

### 9.3 Weekly Repeats and Day Ordering

- **Range expansion:** an exercise line appears in the week where it's written plus every existing week within its inclusive `[first-last]` range, whether earlier or later than its written week **(observed)** (`repeats.range-either-side`: `conformance/repeats/range-either-side.wkl`). Ranges extending past the final week clamp to the final week (`repeats.range-past-last-week`: `conformance/repeats/range-past-last-week.wkl`), ranges with `first > last` add no weeks, and ranges may start at week `0`. In each target week, the copy lands on the same ordinal day number; weeks with fewer days receive no copy.
- **Explicit override:** a line written directly on a day completely replaces any copy of the same exercise repeated onto that day from another week, even if the written line has no sections **(observed)** (`repeats.written-line-replaces`: `conformance/repeats/written-line-replaces.wkl`).
- **Multiple repeat sources:** when two lines from different weeks repeat the same exercise onto the same day, the earlier-written line wins without error **(observed)** (`repeats.two-sources`: `conformance/repeats/two-sources-one-day.wkl`, `conformance/repeats/two-repeats-of-one-exercise.wkl`).
- **Natural day order:** each placed line remembers its ordinal position among the exercise lines of the day where it was written (excluding lines that themselves write `used: none`, though other lines of a template exercise still count as positions). Within a resolved day, unnumbered lines sort by that original position; on a tie, a repeated line precedes a directly written line, and two repeated lines stay in source order **(observed)** (`repeats.day-order`: `conformance/repeats/explicit-line-position.wkl`, `conformance/repeats/order-repeat-before-written-at-tie.wkl`, `conformance/repeats/position-beside-template-line-01.wkl`).
- **Order numbers:** **(doc)** **(Workload)** **(pending)** lines with an explicit order number `n > 0` (`order 0` counts as unnumbered) are inserted into the unnumbered list in `(order, natural order)` sequence, placing each at 1-based slot `n` (or immediately after the previously inserted numbered line if that falls later, or at the end if the day is shorter). Because upstream's evaluator stores order numbers without reordering days, how upstream's app orders numbered lines alongside unnumbered ones remains open (open question 13); this placement rule is Workload's choice (`repeats.day-order`: `conformance/repeats/order-ties.wkl`, `conformance/repeats/order-with-template.wkl`).

### 9.4 Set Reuse Resolution

- **Resolved per week after repeats:** set reuse runs independently for each placed instance in its own week after weekly repeats are expanded **(observed)** (`reuse.after-repeats`: `conformance/reuse/after-repeats.wkl`). A pinned `[week:day]` selector resolves to that exact week and day in every repeated copy (`reuse.pinned-week-and-day`: `conformance/reuse/pinned-week-and-day.wkl`).
- **Target matching:** reuse matches by exact exercise identity (label, single variant name, and equipment, with omitted equipment defaulting to the exercise's default equipment) **(observed)** (`reuse.label-and-name`: `conformance/reuse/label-and-name.wkl`; `reuse.equipment`: `conformance/reuse/equipment-missing.wkl`, `conformance/reuse/default-equipment-written.wkl`). A multi-variant line is never matched by one of its names (`exercises.identity`: `conformance/exercises/reuse-variation-by-first-name.wkl`).
- **Multiple reuses and self-matching:** when a line has multiple reuse sections, only the last is used **(observed)** (`reuse.last-of-two`: `conformance/reuse/two-reuses.wkl`, `conformance/reuse/two-reuses-first-missing.wkl`). A line counts as a match for its own reuse, so reusing its own exercise without a bracket either collides across days or matches itself, both of which are errors (`reuse.own-line`: `conformance/reuse/own-line.wkl`).
- **Error conditions:** a missing target (or an out-of-range week or day), an unbracketed reuse matching lines on more than one day of the week, self-reuse, and chained reuse (targeting a line that itself has a reuse section) are errors reported at the first reuse's `...`, naming the failing week **(observed)** (`reuse.missing-in-one-week`: `conformance/reuse/missing-in-one-week.wkl`; `reuse.target-on-one-day`: `conformance/reuse/target-on-one-day.wkl`; `reuse.target-without-reuse`: `conformance/reuse/target-without-reuse.wkl`).
- **Two-layer section-wide application:** a reusing line that also writes its own set lists keeps its own set lists instead of copying the target's. In either case, the target line's section-wide values fill in only modifiers that a set group doesn't specify itself (a target weight still wins over a group percentage; a group's own set timer keeps its seconds and rest, and counts up if either it or the target's section-wide timer has `+`; a group with only a rest adopts the target's section-wide timer with the group's rest; whether a set asks for weight remains the group's). Finally, the reusing line's own section-wide overrides replace all matching modifiers **(observed)** (`reuse.section-wide-values`: `conformance/reuse/own-set-list-and-target-wide-only.wkl`, `conformance/reuse/target-wide-weight-and-group-percentage.wkl`, `conformance/reuse/wide-over-target-wide-and-group.wkl`; `reuse.target-count-up-timer`: `conformance/reuse/target-count-up-timer-over-own-timer.wkl`, `conformance/reuse/target-count-up-timer-with-own-rest.wkl`).

### 9.5 Progressions, Update Scripts, and Script Reuse

- **One progression per exercise:** the first written `progress:` other than `none` for an exercise (scanning by week, day, and day position, using each line's last `progress:` section) applies to every instance of that exercise across the entire program, including earlier weeks **(doc)** **(observed)** (`inheritance.progress`: `conformance/inheritance/progress-applies-to-earlier-week.wkl`, `conformance/inheritance/progress-last-section-on-line-01.wkl`). A later line writing a different progression produces an error at the later line's first `progress:` section while keeping the first progression (`inheritance.progress`: `conformance/inheritance/different-progress-twice.wkl`, `conformance/inheritance/equal-progress-twice.wkl`; `inheritance.progress-error-place`: `conformance/inheritance/progress-error-place-01.wkl`). `progress: none` disables progression for its line and repeated copies of that line without error or conflict (`inheritance.progress`: `conformance/inheritance/reuse-with-own-progress-none.wkl`).
- **Earlier-week repeat copies:** a copy repeated into a week earlier than its own line's week never counts as the first to write a progression and never conflicts; it takes the exercise's progression only if its own line writes `progress:` or copies one through set reuse, and a set reuse targeting such a copy copies nothing **(observed)** (`inheritance.progress`: `conformance/inheritance/progress-repeated-into-earlier-week-01.wkl`, `conformance/inheritance/earlier-week-copy-takes-copied-progression.wkl`, `conformance/inheritance/progress-reuse-of-copy-in-earlier-week-01.wkl`).
- **Copying progressions through set reuse:** if an exercise writes no progression anywhere in the program, its first instance whose set reuse resolves copies the target exercise's written progression (even if the target inherited it from another day) **(doc)** **(observed)** (`inheritance.progress`: `conformance/inheritance/reuse-copies-progress.wkl`, `conformance/inheritance/reuse-copies-inherited-progress.wkl`, `conformance/inheritance/reuse-own-progress-wins.wkl`). Copying from a target whose own exercise only copied its progression is an error (`conformance/inheritance/copy-of-copied-progress.wkl`). Reusing a target line that specifies `progress: none` copies nothing and prevents any later instance of the reusing exercise from copying a progression either, while earlier instances still copy (`reuse.progress-none-target`: `conformance/reuse/target-progress-none-same-week.wkl`, `conformance/reuse/copied-then-target-none-in-a-written-week.wkl`, `conformance/reuse/target-none-then-copied-in-a-written-week.wkl`).
- **Update scripts:** `update:` scripts follow the same exercise-wide ownership, conflict, and set-reuse copying rules as `progress:` **(observed)** (`inheritance.update`: `conformance/inheritance/reuse-copies-update.wkl`, `conformance/inheritance/update-script-reuse.wkl`, `conformance/inheritance/update-scripts-differ-in-space.wkl`) **(pending)** (whether an earlier-week repeat copy takes an `update:` script written on another line isn't yet observed; open question 88).
- **Script reuse (`{ ...Name }`):** searches for the named exercise identity anywhere in the program (earlier or later week) and substitutes its inline script block while keeping only the reusing line's own state variables **(doc)** **(observed)** (`inheritance.script-reuse`: `conformance/inheritance/script-reuse-other-week.wkl`, `conformance/inheritance/script-reuse-target-later.wkl`, `conformance/inheritance/state-variables-merge.wkl`, `conformance/inheritance/state-variables-subset.wkl`) **(pending)** (what a reused script reads at runtime when the reusing line omits one of the target's state variables isn't yet observed). Naming a missing exercise, an exercise without a matching `custom` progression/update, or a chained script reuse is an error reported on the first instance that takes the exercise's progression (at its first `progress:`/`update:` section, or at column 0 of its line if it has none) (`inheritance.progress-error-place`: `conformance/inheritance/progress-script-reuse-place-01.wkl`, `conformance/inheritance/script-error-on-earlier-week-copy-before-plain-line.wkl`).
- **Template script-reuse exceptions:** a script reuse may chain through an exercise whose own script is reused from a template exercise when the line writing that reuse has no set reuse **(observed)** (`inheritance.script-through-template`: `conformance/inheritance/script-chain-with-templates-01.wkl`, `conformance/inheritance/script-reuse-of-line-with-set-reuse-01.wkl`) **(pending)** (whether chaining through two or more templates in a row is always an error, and which line of the exercise determines the set-reuse exception, remain open; open questions 89 and 90). Similarly, copying a progression (or update script) whose script is itself reused is an error unless the reused exercise is a template whose script comes directly from a template writing an inline block (`inheritance.copied-script-reuse`: `conformance/inheritance/progress-copied-from-template-01.wkl`, `conformance/inheritance/progress-copied-script-reuse-01.wkl`).

### 9.6 Warmups, Descriptions, and Supersets

- **Warmups:** an instance uses its own `warmup:` if written (`warmup: none` counts as written and blocks inheritance). Otherwise, if its exercise writes a warmup anywhere in the program, it inherits from the nearest earlier week on the same ordinal day number, falling back to the first written warmup of that exercise anywhere in the program. If the exercise writes no warmup anywhere, set reuse copies the target instance's resolved warmup (including inherited warmups), falling back to the same day in the nearest earlier week, and finally to `default` **(doc)** **(observed)** (`inheritance.warmup`: `conformance/inheritance/warmup-from-later-week.wkl`, `conformance/inheritance/warmup-none-carries.wkl`, `conformance/inheritance/reuse-copies-inherited-warmup.wkl`, `conformance/inheritance/copied-warmup-stays-on-its-day.wkl`). Cyclic copy chains resolve to `default` **(Workload)**.
- **Descriptions:**
  - Empty descriptions don't count next to non-empty ones; a lone empty description clears inheritance **(pending)** (whether multiple consecutive empty descriptions clear inheritance isn't yet observed; Workload treats them as no description). Among an exercise line's descriptions, the first marked `!` wins **(pending)** (which of several marked descriptions upstream uses isn't yet observed), or the first description when none is marked **(doc)** **(observed)** (`descriptions.first-without-mark`: `conformance/descriptions/first-without-mark.wkl`; `descriptions.line-text`: `conformance/descriptions/empty-block-then-text.wkl`).
  - A repeated instance carries its source line's description (`descriptions.repeated-line`: `conformance/descriptions/repeated-line.wkl`). A line with no description inherits from the same exercise on the same ordinal day in the nearest earlier week; inheritance stops at an earlier week that lacks that day number (`descriptions.nearest-earlier-week`: `conformance/descriptions/nearest-earlier-week.wkl`, `conformance/descriptions/inherit-stops-at-missing-day-01.wkl`). A copy repeated into an earlier week is excluded from inheritance and takes whatever description its line resolves to in its own written week (`descriptions.copy-in-earlier-week`: `conformance/descriptions/inherit-around-copy-in-earlier-week-01.wkl`, `conformance/descriptions/reuse-past-last-week-01.wkl`).
  - Description reuse resolves only when it's the sole counting description on the line. The day number in `[day]` or `[week:day]` counts days in that week that contain the target exercise (not calendar/ordinal days of the week), and also sees unplaced copies repeated into weeks lacking their day or past the program's final week **(observed)** (`descriptions.reuse-counts-appearances`: `conformance/descriptions/reuse-day-counts-appearances-10.wkl`, `conformance/descriptions/reuse-nth-appearance-02.wkl`; `descriptions.reuse-of-copy-without-day`: `conformance/descriptions/reuse-of-copy-without-day-01.wkl`, `conformance/descriptions/reuse-past-last-week-04.wkl`).
  - An unresolved description reuse silently falls back to its literal text without error, and a target appearing on multiple days takes the first (`descriptions.unresolved-reuse-is-text`: `conformance/descriptions/reuse-unknown-target.wkl`, `conformance/descriptions/reuse-only-marked.wkl`). Reusing a target whose own description is a reuse (or matching itself first) is an error at the first non-whitespace character of the reusing line (`descriptions.reuse-of-reuse`: `conformance/descriptions/reuse-of-reuse.wkl`, `conformance/descriptions/reuse-of-unresolved-reuse.wkl`).
  - Above a week or day heading, `// ...Name` stays plain text, yet if it's a single reuse line, the first exercise line beneath it (when that exercise has no description) is still checked for chained/self description reuse (`descriptions.heading-text`: `conformance/descriptions/heading-reuse-above-week-of-first-exercise.wkl`) **(pending)** (whether that check also reaches repeated copies in other weeks isn't yet observed; Workload doesn't propagate it).
- **Supersets:** `superset:` groups exercises within a single day. Group names are preserved verbatim (case-sensitive) **(pending)** (whether upstream groups names differing only in case isn't yet observed), groups of one exercise are valid, templates don't join groups, and set reuse doesn't copy supersets **(doc)** **(observed)** (`inheritance.superset`: `conformance/inheritance/reuse-copies-superset.wkl`, `conformance/inheritance/superset-case.wkl`, `conformance/inheritance/superset-of-one.wkl`).

### 9.7 Concrete Sets and Value Validation

- **Set expansion:** each set group expands to `count` concrete sets. A line with no set lists resolves to one empty set variation marked `current: true` **(observed)** (`header.name-only`: `conformance/header/name-only-resolved.wkl`). Exactly one exercise variant and one set variation are marked `current: true` (the first carrying `!`, or the first when none carries `!`) **(doc)** **(Workload)**.
- **RPE range:** numeric RPE values aren't upper-bounded (`@11` is valid); negative RPEs are rejected by the parser **(observed)** (`validation.rpe`: `conformance/validation/rpe-eleven.wkl`, `conformance/validation/rpe-zero.wkl`, `conformance/validation/rpe-negative.wkl`).
- **Set label length:** a set label, trimmed of spaces and tabs just inside its parentheses, may contain at most **8 UTF-16 code units** (four supplementary-plane emoji fit; five don't). Only the first label in each comma-separated part of a set list, section-wide override, or warmup is checked, and violations are reported even on templates or unplaced lines **(doc)** **(observed)** (`validation.label-length`: `conformance/validation/label-eight-letters.wkl`, `conformance/validation/label-nine-letters.wkl`, `conformance/validation/label-four-emoji.wkl`, `conformance/validation/second-label-ignored.wkl`, `conformance/validation/label-of-each-section-wide-part.wkl`).
- **Maximum sets per list:** a single set list or warmup may expand to at most **1,000 sets** (sum of primary group counts); lists exceeding 1,000 sets report `resolve.fewer-sets` and truncate to 1,000 sets **(Workload)** (see Section 12).

---

## 10. Built-In Progressions and Write-Back

After an athlete completes a workout, Workload evaluates the built-in progressions (`lp`, `dp`, and `sum`) and writes the resulting changes back into the `.wkl` program text.

### 10.1 Completed Workout Input and Eligibility

A completed workout is supplied as JSON conforming to `schemas/completed-workout.schema.json` **(Workload)**. It identifies the session by `(week, day)`, lists each performed exercise at most once by its `Identity`, and lists each performed set at most once by `(variation, set)` (with `variation: null` for warmup sets), along with `reps`, optional unsigned `weight` (`lb` or `kg`, never `%`), and optional `rpe` (`0` to `10`).

- **Address validation:** the session's `week` and `day`, each listed exercise on that day, and each set index must exist in the resolved program; all working sets listed for an exercise must belong to a single set variation **(Workload)**. Programs with parse, structure, or resolution errors aren't written back.
- **When an exercise evaluates:** only exercises with at least one recorded working set are evaluated. Omitted exercises and exercises listed with zero sets leave weights, reps, and `lp` counters untouched **(observed)** (`write-back.performed-exercises`: `conformance/write-back/exercise-left-out.wkl`, `conformance/write-back/exercise-listed-with-no-sets.wkl`). Warmup sets don't trigger progression **(Workload)** **(pending)**.
- **Copied vs. written progressions:** a progression written directly by an exercise runs regardless of which line of the exercise was performed. A progression copied through set reuse runs only when the performed line's own reuse supplies a progression; when it runs, it uses the exercise's first copied progression and its arguments **(observed)** (`write-back.copied-progression-line`: `conformance/write-back/written-progression-runs-on-every-line.wkl`, `conformance/write-back/copied-progression-supplying-line-done.wkl`, `conformance/write-back/copied-progression-line-supplying-none-done.wkl`, `conformance/write-back/copied-progression-second-supplier-done.wkl`). If the performed line's reuse supplies a different progression kind from the exercise's copied progression, Workload reports an error and leaves the exercise unchanged **(Workload)**.
- `progress: none`, `custom` progressions, and `update:` scripts make no changes in version `0.1.0`.

### 10.2 Progression Evaluation Rules

Let `n` be the number of sets in the performed set variation.

#### Linear Progression (`lp`)

- **Success check:** succeeds when every set of the performed variation is recorded with at least its written reps (the upper bound for a rep range, or the number before `+` for AMRAP); exceeding written reps succeeds, and weight used doesn't affect success **(observed)** (`write-back.lp-success`: `conformance/write-back/more-reps-than-written.wkl`, `conformance/write-back/last-set-short.wkl`, `conformance/write-back/range-short-of-upper-bound.wkl`, `conformance/write-back/heavier-weight-short-of-upper-bound.wkl`).
- **RPE check:** if no RPE is recorded for a set, written RPE is ignored. If an RPE is recorded, the set passes only when the set has a numeric written RPE and `recorded <= written` under IEEE 754 `f64` comparison **(observed)** (`write-back.lp-rpe`: `conformance/write-back/rpe-recorded-below-written.wkl`, `conformance/write-back/rpe-recorded-above-written.wkl`, `conformance/write-back/rpe-recorded-none-written.wkl`, `conformance/write-back/lp-rpe-recorded-barely-above-written.wkl`).
- **Counters, raises, and decreases:** a success increments `currentAttempt` (default `0`) by `1`; reaching `attemptsNeeded` (default `1`; values below `1` act as `1`) raises the weight and resets both counters to `0`. A failure does nothing unless a positive `decrease` is specified and `failedAttemptsNeeded` (default `1`) is positive; then it increments `currentFailedAttempt` (default `0`) by `1`, and reaching `failedAttemptsNeeded` lowers the weight by `decrease` and resets both counters to `0` **(observed)** (`write-back.lp-counters`: `conformance/write-back/success-counts-an-attempt.wkl`, `conformance/write-back/success-reaches-attempts-needed.wkl`, `conformance/write-back/failure-counts-a-failed-attempt.wkl`, `conformance/write-back/failure-reaches-failed-attempts-needed.wkl`).

#### Double Progression (`dp`)

- **Trigger:** acts only when every set of the performed variation is recorded with at least its written reps (the lower bound for a rep range) and passes the same RPE check as `lp` **(observed)** (`write-back.dp`: `conformance/write-back/dp-one-below-maximum.wkl`; `write-back.rpe-dp-and-sum`: `conformance/write-back/dp-rpe-recorded-above-written.wkl`, `conformance/write-back/dp-rpe-recorded-at-written.wkl`, `conformance/write-back/dp-rpe-recorded-none-written.wkl`).
- **Rep increase vs. weight raise:** if every set reaches at least `maxReps`, the weight increases and every set resets to `minReps` (or `0` if `minReps < 0`). Otherwise, set `i` becomes `min(recorded_reps[i] + 1, maxReps)`. Rep ranges keep their upper bound, and AMRAP `+` markers stay intact **(observed)** (`write-back.dp`: `conformance/write-back/dp-range-at-maximum.wkl`, `conformance/write-back/dp-minimum-below-zero.wkl`, `conformance/write-back/dp-amrap-set.wkl`).

#### Rep-Sum Progression (`sum`)

- **Trigger and effect:** ignores recorded RPE (`write-back.rpe-dp-and-sum`: `conformance/write-back/sum-rpe-recorded-above-written.wkl`). When the sum of recorded reps across the performed variation reaches or exceeds `repsThreshold`, each recorded set `i` becomes `weight_used[i] + increase` as an absolute weight, and any unrecorded set becomes `increase` alone **(observed)** (`write-back.sum`: `conformance/write-back/sum-above-threshold.wkl`, `conformance/write-back/sum-set-not-done.wkl`).

#### Starting Weights, Zero Increases, and Out-of-Scope Cases

- **Raises (`lp` and `dp`):** performed set `i` becomes `starting_weight[i] + increase`, where `starting_weight[i]` is the weight used for set `i` (falling back to the set's written weight, or `0` if unweighted). Every other line and set variation of the same exercise gains the same delta `new_weight[i] - written_weight[i]` on set `i` for `i <= n`, leaving sets beyond `n` unchanged **(observed)** (`write-back.raise`: `conformance/write-back/raise-from-weight-used.wkl`, `conformance/write-back/raise-set-without-weight.wkl`, `conformance/write-back/raise-other-set-variation.wkl`, `conformance/write-back/raise-other-day-groups-cross.wkl`).
- **Decreases (`lp`):** every set on every line and set variation of the exercise (including sets beyond `n`) drops by `decrease`, regardless of weight used; weights may go below `0` **(observed)** (`write-back.decrease`: `conformance/write-back/decrease-every-set.wkl`, `conformance/write-back/decrease-below-zero.wkl`).
- **Zero increases:** an increase of `0` follows the same rule: each performed set takes its used weight, unweighted sets gain `0`, and unrecorded sets under `sum` become `0` **(observed)** (`write-back.zero-increase`: `conformance/write-back/zero-increase-heavier-weight-used.wkl`, `conformance/write-back/zero-increase-set-without-weight.wkl`, `conformance/write-back/zero-increase-sum-set-not-done.wkl`).
- **Out of scope in v0.1:** percentage increases/decreases, percentage-based sets whose weight changes, cross-unit increases or used weights **(pending)** (what upstream writes for an unweighted set performed in a different unit isn't yet observed), non-half-kilogram `kg` increments **(pending)** (how upstream rounds arbitrary `kg` increments isn't yet observed), and weights too large for exact decimal arithmetic report an error and leave the exercise unchanged **(Workload)** (upstream resolves these through user settings; see Section 12).

### 10.3 Affected Lines and Surgical Write-Back

- **Exercise boundary:** changes apply across all lines sharing the exercise's `(label, names, equipment)` identity; lines with a different label or equipment are untouched **(observed)** (`write-back.identity`: `conformance/write-back/label-tells-exercises-apart.wkl`, `conformance/write-back/equipment-tells-exercises-apart.wkl`).
- **Templates:** a template (`used: none`) doesn't change when another exercise reuses it and progresses **(observed)** (`write-back.reuse-other-exercise`: `conformance/write-back/reuse-target-progresses.wkl`). A template belonging to the performed exercise also stays unchanged **(Workload)** **(pending)** (whether upstream modifies a template of the performed exercise isn't yet observed; open question 101).
- **Effective weight and preserved modifiers:** only the effective weight changes (first section-wide weight override over group weights; weight over percentage in a group). RPE, rest, timers, set labels, `auto`, `+` weight prompts, `!` markers, and warmups remain unchanged **(observed)** (`write-back.weight-in-effect`: `conformance/write-back/section-wide-weight-over-groups.wkl`, `conformance/write-back/first-section-wide-weight.wkl`, `conformance/write-back/weight-over-percentage.wkl`; `write-back.kept-values`: `conformance/write-back/modifiers-kept.wkl`, `conformance/write-back/asks-weight-kept.wkl`, `conformance/write-back/warmup-kept.wkl`).
- **Reuse interactions:** when a target line changes, lines of *other* exercises reusing it retain their original sets (receiving overrides or explicit sets if needed). A reusing line whose *own* exercise progresses receives those changes, while a line reusing another line of its *own* exercise follows the target **(observed)** (`write-back.reuse-other-exercise`: `conformance/write-back/reuse-target-progresses.wkl`, `conformance/write-back/reuse-target-with-two-variations.wkl`; `write-back.reuse-own-exercise`: `conformance/write-back/reusing-line-progresses.wkl`, `conformance/write-back/same-exercise-reuses-other-day.wkl`).
- **Copied progression divergence:** each exercise tracks its own `lp` counters independently; once a reusing exercise's counters diverge from what its reuse would copy, it gains its own `progress:` section appended to the first line whose reuse supplies the copied progression **(observed)** **(Workload)** (`write-back.copied-progression`: `conformance/write-back/copied-progression-reusing-done.wkl`, `conformance/write-back/copied-counters-target-done.wkl`, `conformance/write-back/copied-progression-later-reuse-source-done.wkl`).
- **Minimal edits and exact formatting:** **(Workload)** Workload edits weights, `count x reps`, and `lp` arguments in place rather than reprinting the whole program, keeping untouched bytes, descriptions, continuations, spacing, and front matter verbatim (`write-back.raise`: `conformance/write-back/untouched-descriptions.wkl`, `conformance/write-back/untouched-spacing-and-line-breaks.wkl`; `write-back.lp-counters`: `conformance/write-back/untouched-continued-line.wkl`; `front-matter.extended-accepted`: `conformance/front-matter/extended-write-back.wkl`). Rewritten weights are exact and formatted in their shortest decimal form in the existing unit (`write-back.shortest-number`: `conformance/write-back/shortest-weight.wkl`, `conformance/write-back/shortest-weight-kilograms.wkl`, `conformance/write-back/shortest-weight-with-decimals.wkl`). Empty set variations (`0xN`) stay empty (`0x1`) when reprinted (`write-back.empty-set-variation`: `conformance/write-back/empty-set-variation-reused.wkl`, `conformance/write-back/empty-set-variation-wide-weight.wkl`).

---

## 11. Data Models, JSON Schemas, and Addressing

### 11.1 Three Representations and JSON Conventions

Workload separates syntax, editing structure, and execution into three distinct representations **(Workload)**:

1. **Lossless syntax tree:** logical lines with raw text and line endings, capable of reproducing any source file byte-for-byte.
2. **As-written program model (`schemas/program.schema.json`):** `frontMatter` (`{ span, text }` or `null`) and `weeks -> days -> entries`, retaining source spans (1-based line, 0-based UTF-16 column, exclusive `end`) and raw text alongside parsed fields.
3. **Resolved program (`schemas/resolved.schema.json`):** expanded `weeks -> days -> exercises -> setVariations -> sets`, plus a deduplicated `progressions` table indexed by each exercise.

All published JSON Schemas use JSON Schema Draft 2020-12 and follow uniform wire conventions: camelCase keys, every key always present (using `null` for absent values), tagged unions discriminated by `"kind"`, whole numbers bounded to 32-bit integers (`u32` or `i32`), and decimal quantities encoded as raw strings (such as `"72.50"`) so no host language's floating-point parser alters precision.

### 11.2 The Address Scheme

External tooling (workout logs, coach annotations, video stubs, analytics, and calendar schedules) needs a stable way to point into a resolved program without embedding external data into `.wkl` files. `schemas/resolved.schema.json` defines four address objects and their `Address` union **(Workload)**:

```text
WeekAddress      { "week": Ordinal }
DayAddress       { "week": Ordinal, "day": Ordinal }
ExerciseAddress  { "week": Ordinal, "day": Ordinal, "exercise": Identity }
SetAddress       { "week": Ordinal, "day": Ordinal, "exercise": Identity,
                   "variation": Ordinal | null, "set": Ordinal }
```

Where:

- **`Ordinal`** is a 1-based unsigned 32-bit integer: explicit week number, explicit day number within its week, set variation number within its exercise, or set number within its list.
- **`Identity`** is `{ "label": string | null, "names": [string, ...], "equipment": [string | null, ...] }`, with all strings lowercased and omitted equipment resolved to each exercise's default equipment. Identities compare byte-for-byte.
- **`variation: null`** addresses a warmup set; a 1-based ordinal addresses a working set within that set variation.
- **Excluded fields:** order numbers (`[2]`), relative display position within a day, and `!` current markers are **never** part of an address. Reordering exercises on a day or moving a `!` marker doesn't break exercise addresses.

**Uniqueness and stability:** within any single resolved program, every address is unique and deterministic for identical source text and identical exercise/equipment lists. However, structural edits can shift ordinals (inserting a week renumbers later weeks; inserting a day, set variation, or set renumbers subsequent items). Therefore, any external record keyed by addresses **must pair each address with a content hash of the exact `.wkl` program text** it was produced against **(Workload)**. Because the round-trip is byte-exact, the hash of the UTF-8 program text uniquely identifies a program version.

### 11.3 Boundary with External Training Records (Informative)

This subsection is informative. As stated in Section 2.2, Workload normatively ends at program text, canonical JSON models, resolved workouts, completed workouts, and progression write-back **(Workload)**. Everything surrounding the program is intentionally left to external formats and services whose designs aren't finalized by this specification.

In the project's current architectural direction (documented in **Training Record and Federation Notes**, where the training record format isn't yet designed and calendar scheduling remains a proposal), external tooling is expected to manage:

- **Program versions:** snapshots of `.wkl` text (both a coach's template and each athlete's diverging running copy), identified by content hash.
- **Workout logs:** records of completed sessions reusing `schemas/completed-workout.schema.json`, paired with the program version hash and actual training date.
- **Annotations (comments and media):** discussion threads, coaching feedback, and content-addressed media references, each targeting `(program_version_hash, Address)`.
- **Schedules and runs:** calendar dates, training-day rules, missed or rescheduled workouts, and multi-block training plans.

---

## 12. Deliberate Differences and Known Open Gaps

Whenever an oracle session observes behavior in Liftosaur that isn't covered by public documentation, Workload's general policy is to match upstream and record the rule as **(observed)**. The twelve items below are the **deliberate differences** where Workload intentionally diverges from upstream commit `e473a6cd08db2979e7a4150acd46ab9f30af9723`, together with the reason for each **(Workload)**. Items 1 to 4 and item 10 are tracked automatically by `RECORDED_DECISIONS` in the oracle comparer (`oracle/decisions/`). Items marked *(provisional)* await final owner confirmation.

| # | Area | Upstream Behavior | Workload Behavior | Reason |
| --- | --- | --- | --- | --- |
| 1 | **Maximum sets per list** (`oracle/decisions/sets/count-1001.wkl`, `oracle/decisions/sets/huge-count.wkl`) | No limit; `1001x1` is accepted, and huge counts such as `4294967296x8` exhaust memory and crash. | Rejects set lists and warmups totaling more than `1000` sets (`resolve.fewer-sets`) and truncates expansion at `1000`. | Bounds memory and execution time safely on untrusted or fuzzed input. |
| 2 | **32-bit numeric bounds** *(provisional)* (`oracle/decisions/reuse/day-beyond-32-bits.wkl`, `oracle/decisions/sets/rest-beyond-32-bits.wkl`) | Accepts arbitrarily large JavaScript numbers for week/day selectors and rest seconds. | Restricts whole numbers in sets, durations, and reuse brackets to `u32` (`0..=4294967295`), clamps property counts/tags to `i32`, and saturates header positions at `u32::MAX`. | Guarantees exact, lossless integer representation across 32-bit platforms and JSON Schema validators. |
| 3 | **Trailing `\` followed by blank lines or EOF** *(provisional)* (`oracle/decisions/lines/backslash-then-end.wkl`, `oracle/decisions/lines/backslash-then-blank-then-day.wkl`, `oracle/decisions/lines/backslash-then-blank-then-week.wkl`) | Accepts the program on initial evaluation, then fails when reloading its own stored form of the day. | Accepts a trailing `\` followed by a line break and blank lines (or EOF) consistently across parsing, storage, and resolution. | Eliminates an internal round-trip inconsistency where valid input can't be reloaded. |
| 4 | **Follow-on script errors** *(provisional)* (`oracle/decisions/inheritance/follow-on-script-error-*.wkl`, 6 cases) | When a set reuse or script reuse fails, sometimes reports a different line's script reuse as not found. | Reports the reuse that actually failed without emitting spurious errors on unrelated lines. | Keeps diagnostics accurate and actionable; the condition triggering upstream's secondary error isn't deterministic from language rules. |
| 5 | **Surgical write-back vs. full reprint** | Reprints every exercise line in canonical form after a workout, altering untouched lines, dropping default equipment, reordering sections, and collapsing continuations. | Applies minimal byte-range edits so untouched text stays byte-for-byte identical, verified against upstream by semantic (resolved) parity. | Preserves coach formatting, comments, continuations, and clean diffs; a separate canonical printer is independent work. |
| 6 | **Preserving `lp` `failedAttemptsNeeded <= 0`** *(provisional; open question 100)* | Upstream's rewriter omits `failedAttemptsNeeded` values of `0` or less when reprinting, silently changing future failure behavior to the default of `1`. | Preserves all existing `lp` arguments verbatim when updating counters. | Prevents silent semantic corruption after write-back. |
| 7 | **Multiple `!` markers** *(provisional; open question 73)* | Upstream's rewriter retains only the last `!` on set variations (and upstream's evaluator doesn't distinguish which of two `!` marks the UI displays). | Consistently selects the first item marked `!` (for exercise variants, set variations, and descriptions), or the first item when none is marked. | Provides one simple, deterministic rule across all three marked constructs. |
| 8 | **Settings-dependent progression changes** | Applies percentage increments, weight changes on percentage sets, cross-unit weights/increments, and non-half-kilogram `kg` rounding using per-user app settings. | Reports these cases as out-of-scope errors in v0.1 and leaves the exercise unchanged rather than guessing hidden defaults. | Keeps the v0.1 core free of implicit user preferences until an explicit settings input model is specified. |
| 9 | **Mixed copied progression kinds** *(provisional; open question 103)* | If an exercise copies progressions through two reuses supplying different kinds (for example `dp` and `lp`), upstream runs the performed line's kind with the first copied progression's arguments. | Reports an error (`evaluate.copied-progression-of-one-kind`) and leaves the exercise unchanged. | Avoids applying one progression's arguments to an incompatible progression algorithm. |
| 10 | **Front matter and extended mode** (`oracle/decisions/front-matter/strict-rejected-interior-syntax.wkl`) | Upstream has no front matter feature; it rejects plain `---` blocks at line `1`, column `0` as an exercise before any heading, and rejects blocks containing Liftoscript syntax errors (such as `tags: [hypertrophy, 4-day]`) at the interior error position (`3:7`) **(observed)**. | Rejects closed `--- ... ---` front matter in default `strict` mode with a single `line.no-front-matter` diagnostic at line `1`, column `0` without cascading into the block body, and accepts opaque `--- ... ---` front matter in opt-in `extended` mode. | Provides a clean extension seam for static document metadata without breaking strict Liftoscript compatibility or flooding users with spurious errors on metadata lines. |
| 11 | **Order-number placement in resolved days** | Evaluator stores each line's order number alongside the day without reordering lines (leaving placement to the UI). | Places numbered lines deterministically within each resolved day according to Section 9.3. | Ensures every consumer of the resolved JSON sees the same workout order without reimplementing ordering logic. |
| 12 | **Error recovery and structured diagnostics** | Stops at the first error and reports only a position and message string. | Recovers at logical lines and top-level `/` boundaries, reporting all diagnostics in source order with structured expectation identifiers and week context. | Supports editors, linters, and coaches fixing multiple mistakes in one pass. |

### 12.1 Known Open Gaps (Observed, Not Yet Applied)

Beyond the deliberate differences above, the project's **Parser Design Notes** ("Observed, not yet applied") record several edge-case behaviors observed in upstream that aren't yet implemented in Workload `0.1.0` **(pending)**:

- **Call-argument forms:** upstream parses several unusual call arguments that Workload currently rejects as syntax, including a leading `+` on numbers (`lp(+5lb)`, `lp(5lb, +2)`), `@` before a number (`tags(@2)`), a spaced sign before a unitless number (`custom(a: - 2)`), and `1 - 2` (`lp(5lb, 1 - 2)`).
- **Tabs around `:` in state variables:** Workload accepts tabs around `:` as ordinary whitespace (so `custom(a\t: 1)` and `custom(a:\t1)` both bind `a` to `1`), whereas upstream keeps a tab before `:` as part of the variable name and reads the value after `:\t` as `0`.
- **Bare carriage return (`\r`):** probes suggest upstream treats a lone `\r` as a line break, whereas Workload treats it as ordinary text (open question 83).
- **Whole-input trailing whitespace and superset names:** upstream trims the whole input before parsing, affecting a trailing no-break space after a superset name, and crashes when reloading a superset name containing only a no-break space (open question 95).
- **Rare error positions:** exact upstream diagnostic positions for `lp(@ 5)`, `lp(5lb, - 2)`, `2x9 \ x \` followed by `/`, partially parseable text after a section-wide `!` or `,` (open question 91), unreadable text in a call's first argument (open question 92), and certain continued lines not starting with `/` (open question 94).
- **Unresolved inheritance/script-reuse edge cases:** whether an earlier-week repeat copy takes an `update:` script written on another line (open question 88), chaining script reuse through two or more templates in a row (open question 89), and which line of an exercise determines the set-reuse exception on template script reuse (open question 90).
- **Errors inside `{~ ... ~}` script bodies:** script contents are opaque in version `0.1.0` and aren't syntax-checked until script semantics are specified.

---

## 13. Formal Grammar and Conformance Verification

The complete, language-neutral formal grammar is published alongside this specification in [docs/grammar.ebnf](grammar.ebnf), written in ISO/IEC 14977 EBNF.

Implementations claim conformance to Workload `0.1.0` by:

1. Passing every case in `conformance/` (each `.wkl` input matched against its `.json` expectation and, where present, its `.workout.json` write-back expectation), respecting the `"mode"` field (`"strict"` by default, or `"extended"`).
2. Reproducing every `.wkl` input byte-for-byte when printing the lossless syntax tree.
3. Producing JSON outputs that validate against `schemas/program.schema.json`, `schemas/resolved.schema.json`, and `schemas/completed-workout.schema.json`, including strict round-trip validation of `Program` and `CompletedWorkout` inputs.
4. Enforcing the unique, deterministic `Address` scheme defined in Section 11.2.
