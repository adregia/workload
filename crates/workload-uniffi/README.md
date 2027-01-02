# workload-uniffi

The parser, resolver, printer, and structure editor of [Workload](https://github.com/adregia/workload), a language for training
programs that's compatible with Liftoscript, for React Native and the Web. An app calls the same
functions on every platform. iOS and Android run native code, and browsers and Node.js run
WebAssembly. TypeScript types are included.

This package is a spike. Its [example app](https://github.com/adregia/workload/tree/main/crates/workload-uniffi/example)
gets the same results on an Android emulator, on an iPhone simulator, and in Chromium as in Node.js.

## Install

Each GitHub release is meant to carry this package as a tarball, which npm installs from its URL. No
release exists yet, and the workflow job that uploads the tarball has never run. For version `X.Y.Z`,
run:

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

const exercises = { exercises: ["Sled Drag", { name: "Step Up", equipment: "dumbbell" }] };
const { resolved } = resolve(text, exercises);
console.log(resolved.weeks[0].days[0].exercises[0].setVariations[0].sets.length); // 3

console.log(print({ kind: "week", name: "Peak" }).text); // "# Peak"

const peak = { kind: "insert-week", at: 2, name: "Peak", days: ["Legs"] };
console.log(editStructure(text, exercises, peak).text); // The program with a second week
```

The functions, options, errors, and types are the same as in
[`workload-wasm`](https://github.com/adregia/workload/blob/main/crates/workload-wasm/README.md), whose
README describes them.

### `init(source?)`

On iOS and Android, the native code is part of the app, so `init` does nothing.

On the Web, `init` fetches the `.wasm` file that's in the package. Pass a URL or a `Response` to load
it from elsewhere. In Node.js, pass the bytes of the file:

```js
import { readFile } from "node:fs/promises";

await init(await readFile(new URL(import.meta.resolve("workload-uniffi/workload_uniffi_bg.wasm"))));
```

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
