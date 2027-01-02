# workload-uniffi

The parser, resolver, printer, and structure editor of [Workload](https://github.com/adregia/workload), a language for training
programs that's compatible with Liftoscript, for React Native and the Web. An app calls the same
functions on every platform. iOS and Android run native code, and browsers and Node.js run
WebAssembly. TypeScript types are included.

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
import init, { editStructure, parse, print, resolve } from "workload-uniffi";

await init(); // Await it once, before the first call.

const text = `# Deload
## Legs
Step Up / 3x12 20kg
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

| Path                                                   | Contents                                                        |
| ------------------------------------------------------ | --------------------------------------------------------------- |
| `dist/web`                                             | The bindings for the Web, and the `.wasm` file                  |
| `dist/native`                                          | The bindings for React Native, and the code that installs them  |
| `android`, `ios`, `cpp`, `WorkloadUniffi.podspec`      | The Turbo Module that connects React Native to the Rust library |
| `android/src/main/jniLibs`                             | The Rust library for Android                                    |
| `WorkloadUniffiFramework.xcframework`                  | The Rust library for iOS                                        |
| `dist/{program,resolved,builder}.d.ts`                 | The types generated from `schemas/`                             |
| `api.js`, `index.js`, `api.d.ts`, `index.d.ts`         | `api.ts` and `index.ts` compiled, and their types               |
| `LICENSE-APACHE`, `LICENSE-MIT`                        | Copies of the repository's license files                        |
| `../workload-uniffi-web/src/workload_uniffi_module.rs` | The Rust code that the bindings for the Web call                |

## License

MIT or Apache-2.0, at your option. The UniFFI code in the compiled libraries is under
[MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/), and so is the dependency `@ubjs/core`.
