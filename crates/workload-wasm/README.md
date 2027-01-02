# workload-wasm

The parser, resolver, printer, and structure editor of [Workload](https://github.com/adregia/workload), a language for training
programs that's compatible with Liftoscript, compiled to WebAssembly for the browser. TypeScript types
are included.

## Usage

```js
import init, { editStructure, parse, print, resolve } from "workload-wasm";

await init(); // Loads the .wasm file. Await it once, before the first call.

const text = `# Base
## Pull
Row / 4x6 60kg
`;

const { program, errors } = parse(text);
console.log(program.weeks[0].days[0].entries[0].headerText); // "Row "

const exercises = {
  exercises: ["Ring Dip", { name: "Row", equipment: "barbell" }],
  equipment: ["cable"],
};
const { resolved } = resolve(text, exercises);
console.log(resolved.weeks[0].days[0].exercises[0].setVariations[0].sets.length); // 4

console.log(print({ kind: "week", name: "Peak" }).text); // "# Peak"

const deload = { kind: "insert-week", at: 2, name: "Deload", days: ["Pull"] };
console.log(editStructure(text, exercises, deload).text); // The program with a second week
```

### `init(source?)`

By default, `init` fetches the `.wasm` file that's next to the package's code. Pass a URL or a `Response`
to load it from elsewhere. In Node.js, pass the bytes of the file:

```js
import { readFile } from "node:fs/promises";

await init(await readFile(new URL(import.meta.resolve("workload-wasm/workload_wasm_bg.wasm"))));
```

### `parse(text, options?)`

Returns `{ program, errors }`. `errors` holds the syntax and structure errors in source order. `program`
is the program as written, and it's present even when there are errors.

### `resolve(text, exercises, options?)`

Returns `{ resolved, errors }`. `resolved` holds the concrete sets of each workout. When the program has
syntax or structure errors, `resolved` is `null` and `errors` holds those errors. Otherwise, `errors` holds
what the resolver found, such as an unknown exercise.

Workload ships no exercise list, so pass the exercises that a program may name:

- `exercises`: each is a name, or an object with a `name` and its default `equipment` (which may be `null`).
  An object needs both keys.
- `equipment` (optional): the other equipment that a program may name. Default equipment is always known.

Names are compared case-insensitively.

`resolve` throws a `TypeError` when the list doesn't fit this format. Every function that takes program
text throws one when the text isn't a string.

### `print(piece)`

Prints one piece of program text from its values, for an editor that changes a program through forms.
Returns `{ text, error }`, one of which is always `null`. `text` has no trailing line ending, and it
always parses back to the same piece.

A piece has a `kind`, together with the keys that `parse` returns for the same part of a program, except
those that record source text (`span`, `text`, `headerText`, `headerSpan`, and the `column` of a
description's reuse):

```js
const [entry] = program.weeks[0].days[0].entries;
const [{ span, text: source, ...sets }] = entry.sections;
sets.groups[0].reps.max = 8;
print({ kind: "line", header: entry.header, sections: [sets] }).text; // "Row / 4x6-8 60kg"
```

The kinds are `header`, `sets`, `overrides`, `reuse`, `property`, `line`, `week`, `day`, `description`,
`note`, and `set-variations`. The last of these prints the `setVariations` of a resolved exercise as set
lists, which can give a reusing line its own copy of the sets it reuses.

`print` doesn't throw for a piece that program text can't represent, such as a name that contains a `/`.
Instead, `error` is `{ path, message }`, where `path` is the location in the piece, such as
`variants[0].name`. A piece holds nothing from the rest of the program, so call `resolve` again after
inserting the text.

### `editStructure(text, exercises, edit, options?)`

Inserts, removes, or moves a week or a day. Returns `{ text, errors }`, where `text` is the entire edited
program and `errors` is empty.

```js
editStructure(text, exercises, { kind: "insert-week", at: 2, name: "Deload", days: ["Pull"] });
editStructure(text, exercises, { kind: "remove-week", week: 2 });
editStructure(text, exercises, { kind: "move-week", week: 2, to: 4 });
editStructure(text, exercises, { kind: "insert-day", week: 1, at: 2, name: "Push" });
editStructure(text, exercises, { kind: "remove-day", week: "every", day: 2 });
editStructure(text, exercises, { kind: "move-day", week: 1, day: 3, to: 1 });
```

Weeks and days are identified by their numbers in the resolved program, and `at` and `to` are the numbers
after the edit. `"every"` edits the day in each week that has it. Prefer it when lines repeat across
weeks, because a repeated line lands on the same day number in all of them.

Everything that the edit neither inserts nor removes keeps its meaning: repeated lines, week ranges, and
reuses follow the weeks and days that they name. When that isn't possible, `text` is `null` and `errors`
holds the reasons, as [positions in the original text](#errors-in-a-program). A program with errors can't
be edited. A script (`{~ ... ~}`) that reads a week or day number is neither checked nor changed.

`editStructure` throws a `TypeError` only when the text isn't a string, or the exercise list or the edit
doesn't fit its format.

### Options

`{ mode: "extended" }` accepts front matter at the start of a program. The default mode is `"strict"`.

### Errors in a program

Each error is `{ line, column, found, expected, week }`. `line` is 1-based, and `column` is 0-based in
UTF-16 code units, which is how JavaScript indexes strings. `found` is empty at the end of a line. `week` is
`null` unless the error is limited to one week.

### Types

The package exports the types `Program`, `Resolved`, `Piece`, `StructureEdit`, `PieceError`, `Diagnostic`,
`ExerciseList`, and `Options`. The types nested in the first four are in `ProgramTypes`, `ResolvedTypes`,
and `BuilderTypes`, such as `ProgramTypes.Section`.
Every union of objects has a `kind` to narrow on, except `ResolvedTypes.Address`.

## Example page

[`example/index.html`](https://github.com/adregia/workload/blob/main/crates/workload-wasm/example/index.html)
shows the errors, the resolved program, and the program as written, and updates them as you type. To open it from a checkout of the repository, run
these commands in the repository's root, and then go to <http://localhost:8000/example/>:

```sh
just wasm
python3 -m http.server -d crates/workload-wasm
```

## License

MIT or Apache-2.0, at your option.
