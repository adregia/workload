# Diagnostic Codes

Every error that Workload reports about a program, or about writing a completed workout back into one, has a code and a description in words. A code names one kind of error, and no two kinds share one.

Renaming or removing a code, or changing what it covers, is a breaking change under [section 1.4 of the specification](spec.md#14-versioning-and-change-numbering). The words may change in any version. To act on one kind of error, match its code; to tell a person what's wrong, show the words.

In the [npm package](../crates/workload-uniffi/README.md), an error's `code` is next to its words in `expected`. In the Rust library, `Expected::code` and `EvaluateExpected::code` return the code, and `Display` writes the words. For example, an app that offers to add the exercises missing from its list takes the `found` of every error with the code `resolve.known-exercise`:

```js
const { errors } = resolve("# Base\n## Pull\nheavy: Tire Flip, rope | Row / 3x8\n", {
  exercises: ["Row"],
});
const unknown = errors.filter(({ code }) => code === "resolve.known-exercise");
unknown.map(({ found }) => found); // ["Tire Flip"]
```

The unknown equipment, `rope`, is an error of its own with the code `resolve.known-equipment`. Both errors are at the first non-whitespace character of the exercise line, and neither `found` includes the label. A name is reported on each exercise line that writes it, and its case can differ from one line to the next. The exception is an exercise that has a template (a line with a `used:` section): a template needn't name a real exercise, so none of that exercise's lines is checked. A name inside a reuse (`...Keg Toss`) isn't reported with these codes either: a reuse that finds no line to copy has the code `resolve.reuse-target`. `found` is empty when a line has no name after its label (`heavy:`), or no equipment after a comma (`Row,`).

The words describe what should be there, not what's wrong, and the codes follow the same convention. `resolve.known-exercise` therefore means that the exercise *isn't* in the exercise list, and `resolve.known-equipment` that the equipment isn't.

A piece of program text that can't be printed is reported with a message and no code.

## Errors in a program

The part of a code before the `.` tells where the error comes from:

- `line`, `exercise`, `header`, `sets`, `reuse`, `property`, and `number`: the syntax of the program.
- `program`: its structure, such as an exercise line with no day line above it.
- `resolve`: the resolver, such as a reuse that names no exercise line.
- `edit`: an edit of the program's weeks or days that can't be made.

| Code | Words |
| --- | --- |
| `line.script-block-close` | `~}` to close the script block |
| `line.front-matter-close` | `---` to close the front matter block |
| `line.no-front-matter` | a program without front matter (front matter requires extended mode) |
| `exercise.section-before-continuation` | a section before the `\` continuation |
| `exercise.line-break-after-continuation` | a line break after the `\` continuation |
| `exercise.continuation-outside-brackets` | `)` or `}` before the `\` continuation |
| `exercise.section-after-continuation` | `/` at the start of the continued line |
| `exercise.section-end` | `/` or the end of the line |
| `header.exercise-name` | an exercise name |
| `header.name-text` | a name without `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `\|`, or `!` |
| `header.position` | an order number or a week range |
| `header.position-end` | `]` |
| `header.header-end` | `/` or the end of the line after `]` |
| `sets.set-item` | count `x` reps, a weight, `@` RPE, a time, `auto`, or a set label |
| `sets.count-or-unit` | `x`, `lb`, `kg`, `%`, or `s` after the number |
| `sets.count-and-reps` | count `x` reps in the set group |
| `sets.rpe-value` | an RPE number after `@` |
| `sets.ask-load` | `+` directly after `?` |
| `sets.set-label-text` | text in the set label |
| `sets.set-label-end` | `)` to close the set label |
| `sets.rest-after-count-up` | `\|` and a rest time directly after the count-up `+` |
| `sets.timer-rest` | a rest time in seconds or `?` directly after `\|` |
| `sets.warmup-item` | count `x` reps, a weight, or a rest time |
| `sets.warmup-once` | one count `x` reps, one weight, and one rest time in a warmup set |
| `sets.section-wide-value` | a weight, `@` RPE, a time, `auto`, or a set label |
| `sets.unit` | `lb`, `kg`, `%`, or `s` after the number |
| `reuse.start` | `...` before the exercise to reuse |
| `reuse.exercise-name` | the name of the exercise to reuse |
| `reuse.name-text` | a name to reuse without `/`, `{`, `}`, `(`, `)`, `#`, `[`, `]`, `\|`, or `!` |
| `reuse.day` | a day, or a week and a day as `week:day` |
| `reuse.day-after-week` | a day after `:` |
| `reuse.day-end` | `]` after the day |
| `property.progression` | `none`, `lp`, `dp`, `sum`, or `custom` |
| `property.custom-call` | `custom` and its script |
| `property.used-none` | `none` after `used:` |
| `property.tags` | `tags` and at least one tag number |
| `property.argument-value` | a number, with an optional `lb`, `kg`, or `%`, as the argument |
| `property.argument-end` | `,` or `)` after the argument |
| `property.argument-count` | as many arguments as the function takes |
| `property.increment` | an increase or decrease with `lb`, `kg`, or `%` |
| `property.variable-name` | a state variable written as `name: value` |
| `property.variable-separator` | `:` or `+:` after the state variable name |
| `property.variable-value` | a number, with an optional `lb`, `kg`, or `%` |
| `property.script` | a `{~`…`~}` script block or a `{ ...name }` script to reuse |
| `property.no-state-variables` | no state variables, which belong on `progress:` |
| `property.script-reuse-end` | `}` after the reused exercise |
| `property.superset-name` | a superset group name |
| `property.key-colon` | `:` after the property's key |
| `property.known-key` | one of the keys `progress`, `update`, `warmup`, `superset`, `used`, or `id` |
| `property.value` | `none`, a number, or a function call as the value |
| `number.whole-number` | a whole number |
| `number.smaller-number` | a number no greater than 4294967295 |
| `program.day-line` | a day line above the exercise line, in the same week |
| `program.week-line` | a week line above the day line |
| `resolve.known-exercise` | an exercise from the exercise list |
| `resolve.known-equipment` | equipment from the exercise list |
| `resolve.exercise-once-per-day` | an exercise that is not already on this day |
| `resolve.reuse-target` | an exercise line that the reuse names |
| `resolve.week-in-program` | a week that the program has |
| `resolve.day-in-week` | a day that the week has |
| `resolve.target-on-one-day` | the line to reuse on one day of the week, or its day as `[day]` or `[week:day]` |
| `resolve.target-other-than-self` | a line to reuse other than this line itself |
| `resolve.target-without-reuse` | a line to reuse that does not reuse another line |
| `resolve.target-with-own-progression` | a `progress:` on this line, or a line to reuse whose exercise has a `progress:` section instead of copying one |
| `resolve.one-progression-per-exercise` | the progression this exercise already has, or `progress: none` |
| `resolve.one-update-per-exercise` | the update script this exercise already has |
| `resolve.target-with-script` | an exercise to reuse whose script is a `{~ ~}` block of its own |
| `resolve.target-with-own-script` | a `progress:` or `update:` on this line, or a line to reuse whose script is not itself reused |
| `resolve.description-without-reuse` | a line to reuse whose description does not reuse another |
| `resolve.shorter-set-label` | a set label of at most 8 characters |
| `resolve.fewer-sets` | at most 1000 sets in one set list or warmup |
| `edit.program-without-errors` | a program with no errors |
| `edit.week-in-program` | a week that exists in the program |
| `edit.day-in-week` | a day that exists in the week |
| `edit.position-in-range` | a position that the week or day can have |
| `edit.heading-name` | a name that a week or day heading can contain |
| `edit.reuse-target-kept` | a reuse whose target remains after the edit |
| `edit.repeat-kept` | a repeated line that stays on the same day number in all of its weeks |
| `edit.weeks-in-one-range` | a repeated line whose weeks a single week range can cover |
| `edit.same-meaning` | a line whose meaning the edit preserves |

## Errors from write-back

Each of these is the reason that write-back skipped a completed workout or one of its exercises.

| Code | Words |
| --- | --- |
| `evaluate.week-in-program` | a week that the program has |
| `evaluate.day-in-week` | a day that the week has |
| `evaluate.exercise-on-day` | an exercise that the day has |
| `evaluate.set-variation` | a set variation that the exercise has |
| `evaluate.set-in-variation` | a set that the set variation has |
| `evaluate.warmup-set` | a set that the exercise's warmup has |
| `evaluate.one-set-variation` | the set variation of the exercise's other working sets |
| `evaluate.program-without-errors` | a program with no errors |
| `evaluate.increase-in-weight` | an increase or decrease in `lb` or `kg` |
| `evaluate.weight-not-percentage` | a weight, not a percentage, on a set whose weight changes |
| `evaluate.increase-in-unit` | an increase or decrease in the unit of the weights it changes |
| `evaluate.weight-used-in-unit` | a weight used in the unit of the weight written |
| `evaluate.increase-in-halves` | an increase or decrease in `kg` that is a whole number of halves |
| `evaluate.one-rep-max` | a one-rep max for the exercise in the athlete's settings |
| `evaluate.weight-in-range` | weights small enough to compute |
| `evaluate.one-text-per-line` | a repeated line that can be written out in each of its weeks |
| `evaluate.writable-change` | a change that the text can say without changing another line's meaning |
| `evaluate.copied-progression-of-one-kind` | a line that copies the same kind of progression as its exercise does |
