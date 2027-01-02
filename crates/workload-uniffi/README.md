# workload-uniffi

The parser, resolver, printer, structure editor, formatter, and write-back engine of
[Workload](https://github.com/adregia/workload), a language for training programs that's compatible
with Liftoscript, for React Native and the Web. An app calls the same functions on every platform.
iOS and Android run native code, and browsers and Node.js run WebAssembly. TypeScript types are
included.

Its [example app](https://github.com/adregia/workload/tree/main/crates/workload-uniffi/example)
gets the same results on an Android emulator, on an iPhone simulator, and in Chromium as in Node.js.

## Install

Each GitHub release carries this package as a tarball, which npm installs from its URL. For version
`X.Y.Z`, run:

```sh
npm install https://github.com/adregia/workload/releases/download/vX.Y.Z/workload-uniffi-X.Y.Z.tgz
```

An Expo app also needs the steps in [In an Expo app](#in-an-expo-app).

## Usage

```js
import init, { editStructure, format, parse, print, resolve, writeBack } from "workload-uniffi";

await init(); // Await it once, before the first call.

const text = `# Deload
## Legs
Step Up / 3x12 20kg / progress: lp(2.5kg)
`;

const { program, errors } = parse(text);
console.log(program.weeks[0].days[0].entries[0].headerText); // "Step Up "

const exercises = {
  exercises: ["Sled Drag", { name: "Step Up", equipment: "dumbbell" }],
  equipment: ["vest"],
};
const { resolved } = resolve(text, exercises);
console.log(resolved.weeks[0].days[0].exercises[0].setVariations[0].sets.length); // 3

console.log(print({ kind: "week", name: "Peak" }).text); // "# Peak"

const peak = { kind: "insert-week", at: 2, name: "Peak", days: ["Legs"] };
console.log(editStructure(text, exercises, peak).text); // The program with a second week

console.log(format("#Deload\n##Legs\nStep Up/3x12").text); // "# Deload\n## Legs\nStep Up / 3x12\n"

const [stepUp] = resolved.weeks[0].days[0].exercises;
const sets = [1, 2, 3].map((set) => ({ variation: 1, set, reps: 12, weight: null, rpe: null }));
const workout = { week: 1, day: 1, exercises: [{ exercise: stepUp.exercise, sets }] };
console.log(writeBack(text, exercises, workout).text); // The program with 22.5kg in place of 20kg
```

### `init(source?)`

On iOS and Android, the native code is part of the app, so `init` does nothing.

On the Web, `init` fetches the `.wasm` file that's in the package. Pass a URL or a `Response` to load
it from elsewhere. In Node.js, pass the bytes of the file:

```js
import { readFile } from "node:fs/promises";

await init(await readFile(new URL(import.meta.resolve("workload-uniffi/workload_uniffi_bg.wasm"))));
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
sets.groups[0].reps.max = 15;
print({ kind: "line", header: entry.header, sections: [sets] }).text; // "Step Up / 3x12-15 20kg"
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
editStructure(text, exercises, { kind: "insert-week", at: 2, name: "Peak", days: ["Legs"] });
editStructure(text, exercises, { kind: "remove-week", week: 2 });
editStructure(text, exercises, { kind: "move-week", week: 2, to: 4 });
editStructure(text, exercises, { kind: "insert-day", week: 1, at: 2, name: "Arms" });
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

### `format(text, options?)`

Lays out the entire program consistently, without changing what it means. Returns `{ text, errors }`, where
`text` is the formatted program and `errors` is empty. When the program has syntax or structure errors, `text`
is `null` and `errors` holds them, as [`parse`](#parsetext-options) returns them.

```js
format("#Deload\n\n\n##Legs\n  Step Up/3x12 20kg").text; // "# Deload\n\n## Legs\nStep Up / 3x12 20kg\n"
```

It follows the same [rules](https://github.com/adregia/workload#format-rules) as the `workload format`
command, and formatting its result again returns the same text.

### `writeBack(text, exercises, workout, settings?, options?)`

Writes a completed workout back into the program: each performed exercise's progression (`lp`, `dp`, or
`sum`) changes the weights, reps, and counters that the program gives the exercise. Returns
`{ text, edits, errors }`. `text` is the entire rewritten program, and it's always present.

`workout` holds what the athlete did in one session. It names its week, day, exercises, and sets as the
resolved program does, so each `exercise` is the `exercise` of a resolved exercise:

```js
const text = "# Deload 🏔\n## Legs\nStep Up / 1x12 20kg / progress: lp(2.5kg)\n";
const [stepUp] = resolve(text, exercises).resolved.weeks[0].days[0].exercises;
const sets = [{ variation: 1, set: 1, reps: 12, weight: null, rpe: null }];
const workout = { week: 1, day: 1, exercises: [{ exercise: stepUp.exercise, sets }] };

const written = writeBack(text, exercises, workout);
written.text; // "# Deload 🏔\n## Legs\nStep Up / 1x12 22.5kg / progress: lp(2.5kg)\n"
written.edits; // [{ before: { start: 35, end: 39 }, after: { start: 35, end: 41 } }]
text.slice(35, 39); // "20kg"
written.text.slice(35, 41); // "22.5kg"
```

`edits` lists the changes in source order, so that an editor can apply or highlight them. `before` is a range
of the original text, and `after` is the range of `text` that replaced it, both in UTF-16 code units.
Everything outside these ranges stays as written.

`settings` holds the athlete's unit, along with the one-rep max and the rounding increment of each exercise:

```js
const settings = {
  unit: "kg",
  exercises: [
    {
      name: "step up",
      equipment: "dumbbell",
      oneRepMax: { amount: "50", unit: "kg" },
      rounding: "2.5",
    },
  ],
};
const percent = "# Deload\n## Legs\nStep Up / 1x12 80% / progress: lp(5kg)\n";
writeBack(percent, exercises, workout, settings).text; // "# Deload\n## Legs\nStep Up / 1x12 45kg / progress: lp(5kg)\n"
writeBack(percent, exercises, workout).errors[0].path; // "exercises[0]"
```

Pass the settings whenever the athlete has them, because they change what's written and not only what's
possible. With a rounding increment, a progression works from the weights that the athlete can load, so the
same workout can give a different weight with the settings than without them, and neither result has an error.
Without the settings, a change that needs them (a percentage, a weight in another unit, or an increase or a
decrease in `kg` that isn't a multiple of `0.5kg`) is an error, and its exercise stays unchanged.

Each of `errors` is `{ path, expected, code }`, where `path` is the location in the workout, such as
`exercises[0].sets[2].set`. `expected` is in words, and `code` is stable, as in
[the errors in a program](#errors-in-a-program). For example, `evaluate.one-rep-max` means that the settings
lack a one-rep max that the change needs. An exercise with an error is skipped, and the others are still
written back. A program that lacks the workout's week or day, or that has errors itself (reported as one error
with an empty `path`), is returned unchanged.

`writeBack` throws a `TypeError` only when the text isn't a string, or the exercise list, the workout, or the
settings don't fit their format. The types `CompletedWorkout` and `AthleteSettings` describe the last two:
every key is required, and `null` stands for an absent value.

### Options

`{ mode: "extended" }` accepts front matter at the start of a program. The default mode is `"strict"`.

### Errors in a program

Each error is `{ line, column, found, expected, code, week }`. `line` is 1-based, and `column` is 0-based in
UTF-16 code units, which is how JavaScript indexes strings. `found` is usually the text at that position, and
it's empty at the end of a line. Two kinds of error differ: for a name that isn't in the exercise list, it's
that name alone (see below), and for an edit that `editStructure` can't make, it can be a value from the edit,
such as a day number that the week doesn't have. `week` is `null` unless the error is limited to one week.

`expected` says in words what should be there instead, and `code` names the same thing for an app to match.
Renaming or removing a code, or changing what it covers, is a breaking change under
[section 1.4 of the specification](https://github.com/adregia/workload/blob/main/docs/spec.md#14-versioning-and-change-numbering),
while the words may change in any version. Match the code, and show the words.

Each exercise name and each equipment name that isn't in the exercise list is an error of its own, at the
first non-whitespace character of its line, with that name alone as `found`. An app can collect the exercises
to add by their code:

```js
const { errors } = resolve("# Deload\n## Legs\nStep Up, sandbag | Sled Drag / 2x12\n", {
  exercises: ["Step Up"],
});
const unknown = errors.filter(({ code }) => code === "resolve.known-exercise");
unknown.map(({ found }) => found); // ["Sled Drag"]
```

The unknown equipment, `sandbag`, has the code `resolve.known-equipment` instead. A name is reported on each
exercise line that writes it, and `found` is empty when a line has no name after its label (`heavy:`), or no
equipment after a comma (`Step Up,`). The exception is an exercise that has a template (a line with a `used:`
section): a template needn't name a real exercise, so none of that exercise's lines is checked.

[Diagnostic Codes](https://github.com/adregia/workload/blob/main/docs/diagnostic-codes.md) lists every code
with its words.

### Types

The package exports the types `Program`, `Resolved`, `Piece`, `StructureEdit`, `CompletedWorkout`,
`AthleteSettings`, `PieceError`, `TextEdit`, `WorkoutError`, `Diagnostic`, `ExerciseList`, and `Options`. The
types nested in the first six are in `ProgramTypes`, `ResolvedTypes`, `BuilderTypes`, `WorkoutTypes`, and
`SettingsTypes`, such as `ProgramTypes.Section`.
Every union of objects has a `kind` to narrow on, except `ResolvedTypes.Address`.

## In an Expo app

The example app uses Expo SDK 57 and React Native 0.86. The package contains native code, so it doesn't
run in Expo Go.

1. Install `uniffi-bindgen-react-native` next to this package, with
   `npm install --save-exact uniffi-bindgen-react-native@0.31.0-8`. The Android and iOS builds read C++
   headers from it. npm installs `@ubjs/core`, which the package's JavaScript imports, by itself.
2. Build the app with the Gradle property `reactNativeArchitectures=arm64-v8a,x86_64`. The package has no
   library for 32-bit devices. With Expo's default, the build succeeds, but the app has nothing to load on
   those devices.
3. For the Web, add `wasm` to `resolver.assetExts` in `metro.config.js`.
4. For the Web, pass the URL of the `.wasm` file to `init`. Metro bundles the app into one script, so
   `init` can't find the file by itself. The example imports the URL in
   [`wasm.web.ts`](https://github.com/adregia/workload/blob/main/crates/workload-uniffi/example/wasm.web.ts),
   a file that only the Web build uses, and passes it to `init`:

   ```js
   import init from "workload-uniffi";
   import url from "workload-uniffi/workload_uniffi_bg.wasm";

   await init(url);
   ```

## How it's built

[uniffi-bindgen-react-native](https://github.com/jhugman/uniffi-bindgen-react-native) (ubrn) reads the
functions that `src/lib.rs` exports, and generates the code that calls them. `api.ts` wraps that code
so that callers pass and receive plain objects. The generated code imports ubrn's JavaScript runtime,
`@ubjs/core`, which npm installs with this package. `@ubjs/core` and `uniffi-bindgen-react-native` in
`package.json`, and `uniffi-runtime-javascript` in `crates/workload-uniffi-web/Cargo.toml`, must have the
same version. A test fails if they don't.

Run these commands in the repository's root:

| Command                       | Result                                                                                |
| ----------------------------- | ------------------------------------------------------------------------------------- |
| `just uniffi`                 | The package for the Web and Node.js                                                   |
| `just uniffi-android`         | The same, with the Android library. Needs the Android NDK                             |
| `just uniffi-ios`             | The same, with the iOS library. Needs a Mac with Xcode                                |
| `just uniffi-pack`            | A tarball with both libraries in `target/uniffi-pack`. Needs the NDK and a Mac        |
| `just uniffi-pack android`    | The same tarball without the iOS library. Needs the Android NDK                       |
| `just uniffi-example android` | The example app's results on Android compared with Node.js. Also takes `ios` or `web` |

`just uniffi-pack` deletes the libraries of earlier builds, builds both again, and fails if the tarball
lacks either of them. On Linux it fails before it builds anything, because only a Mac can build the iOS
library.

Git ignores everything that these commands generate:

| Path                                                    | Contents                                                        |
| ------------------------------------------------------- | --------------------------------------------------------------- |
| `dist/web`                                              | The bindings for the Web, and the `.wasm` file                  |
| `dist/native`                                           | The bindings for React Native, and the code that installs them  |
| `android`, `ios`, `cpp`, `WorkloadUniffi.podspec`       | The Turbo Module that connects React Native to the Rust library |
| `android/src/main/jniLibs`                              | The Rust library for Android                                    |
| `WorkloadUniffiFramework.xcframework`                   | The Rust library for iOS                                        |
| `dist/{program,resolved,builder,workout,settings}.d.ts` | The types generated from `schemas/`                             |
| `api.js`, `index.js`, `api.d.ts`, `index.d.ts`          | `api.ts` and `index.ts` compiled, and their types               |
| `LICENSE-APACHE`, `LICENSE-MIT`                         | Copies of the repository's license files                        |
| `../workload-uniffi-web/src/workload_uniffi_module.rs`  | The Rust code that the bindings for the Web call                |

## License

MIT or Apache-2.0, at your option. The UniFFI code in the compiled libraries is under
[MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/), and so is the dependency `@ubjs/core`.
