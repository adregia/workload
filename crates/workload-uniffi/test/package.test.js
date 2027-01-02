import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile, readdir } from "node:fs/promises";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";
import { before, test } from "node:test";

import init, { editStructure, parse, print, resolve } from "workload-uniffi";

import initWasm, * as wasm from "../../workload-wasm/index.js";

const local = (path) => fileURLToPath(new URL(path, import.meta.url));

const exercises = {
  exercises: ["Sled Drag", { name: "Step Up", equipment: "dumbbell" }],
  equipment: ["vest"],
};

let binary;

before(async () => {
  binary = await readFile(new URL(import.meta.resolve("workload-uniffi/workload_uniffi_bg.wasm")));
  await init(binary);
  await initWasm(await readFile(local("../../workload-wasm/dist/workload_wasm_bg.wasm")));
});

test("parse returns the program as written", () => {
  const { program, errors } = parse("# Deload\n## Legs\nStep Up / 3x12 20kg\n");
  assert.deepEqual(errors, []);
  assert.equal(program.frontMatter, null);
  const [week] = program.weeks;
  const [day] = week.days;
  const [entry] = day.entries;
  assert.deepEqual([week.heading.name, day.heading.name], ["Deload", "Legs"]);
  assert.deepEqual(entry.header.variants, [{ name: "Step Up", equipment: null, current: false }]);
  assert.deepEqual(entry.sections, [
    {
      kind: "sets",
      span: { start: { line: 3, column: 9 }, end: { line: 3, column: 19 } },
      text: " 3x12 20kg",
      current: false,
      groups: [
        {
          count: 3,
          reps: { min: 12, max: null, amrap: false },
          second: null,
          modifiers: [{ kind: "load", amount: "20", unit: "kg", asks: false }],
        },
      ],
      wide: [],
    },
  ]);
});

test("parse returns the errors in source order, with columns in UTF-16 code units", () => {
  const { program, errors } = parse("# Deload\nStep Up 🦵 / 2x\n## Legs\nStep Up / 3x12 20q\n");
  assert.deepEqual(errors, [
    {
      line: 2,
      column: 0,
      found: "Step Up 🦵 / 2x",
      expected: "a day line above the exercise line, in the same week",
      week: null,
    },
    { line: 2, column: 15, found: "", expected: "a whole number", week: null },
    {
      line: 4,
      column: 17,
      found: "q",
      expected: "`x`, `lb`, `kg`, `%`, or `s` after the number",
      week: null,
    },
  ]);
  assert.deepEqual(
    program.weeks[0].days.map((day) => day.heading?.name),
    [undefined, "Legs"],
  );
});

test("front matter needs the extended mode", () => {
  const text = "---\nphase: taper\n---\n# Deload\n## Legs\nStep Up / 3x12\n";
  for (const options of [undefined, {}, { mode: "strict" }]) {
    const [error] = parse(text, options).errors;
    assert.deepEqual([error.line, error.column, error.found], [1, 0, "---"]);
    assert.equal(resolve(text, exercises, options).resolved, null);
  }
  const extended = { mode: "extended" };
  const { program, errors } = parse(text, extended);
  assert.deepEqual(errors, []);
  assert.equal(program.frontMatter.text, "phase: taper\n");
  assert.deepEqual(resolve(text, exercises, extended).errors, []);
});

test("resolve returns the concrete sets of each workout", () => {
  const { resolved, errors } = resolve("# Deload\n## Legs\nStep Up / 2x12 20kg, 1x15\n", exercises);
  assert.deepEqual(errors, []);
  const [stepUp] = resolved.weeks[0].days[0].exercises;
  assert.deepEqual(stepUp.exercise, { label: null, names: ["step up"], equipment: ["dumbbell"] });
  assert.deepEqual(
    stepUp.setVariations[0].sets.map((set) => set.reps.min),
    [12, 12, 15],
  );
});

test("resolver errors come with the resolved program", () => {
  const text = "# Deload\n## Legs\nStep Up / 2x12\n# Peak\n## Legs\nPlank / 4x5\nStep Up / ...Thruster\n";
  const { resolved, errors } = resolve(text, exercises);
  assert.deepEqual(errors, [
    {
      line: 6,
      column: 0,
      found: "Plank",
      expected: "an exercise and equipment from the exercise list",
      week: null,
    },
    {
      line: 7,
      column: 10,
      found: "...Thruster",
      expected: "an exercise line that the reuse names",
      week: 2,
    },
  ]);
  assert.equal(resolved.weeks.length, 2);
});

test("an exercise list that can't be used is a TypeError, as in workload-wasm", () => {
  for (const [value, message] of [
    [undefined, "expected an object, found null"],
    [{}, "missing key `exercises`"],
    [{ exercises: [], gear: [] }, "gear: unknown key; expected only `exercises`, `equipment`"],
    [{ exercises: [true] }, "exercises[0]: expected an exercise name or an object, found a boolean"],
  ]) {
    assert.throws(() => resolve("", value), { name: "TypeError", message });
    assert.throws(() => wasm.resolve("", value), { name: "TypeError", message });
  }
});

test("print returns the text of a piece, or an error with its path", () => {
  assert.deepEqual(print({ kind: "day", name: "Legs" }), { text: "## Legs", error: null });
  assert.deepEqual(print(undefined), {
    text: null,
    error: { path: "", message: "expected an object, found null" },
  });
});

test("every conformance piece prints as in workload-wasm", async () => {
  const folder = local("../../../conformance/print/");
  const cases = (await readdir(folder)).filter((path) => path.endsWith(".json"));
  assert.notEqual(cases.length, 0);
  for (const path of cases) {
    for (const { piece } of JSON.parse(await readFile(folder + path, "utf8")).print) {
      assert.deepEqual(print(piece), wasm.print(piece), path);
    }
  }
});

test("editStructure returns the edited text or the errors, or throws, as in workload-wasm", () => {
  const text = "# Peak\n## Legs\nStep Up[1-2] / 3x12\n# Deload\n## Legs\n";
  const edit = { kind: "move-week", week: 2, to: 1 };
  const edited = "# Deload\n## Legs\nStep Up[1-2] / 3x12\n# Peak\n## Legs\n";
  assert.deepEqual(editStructure(text, exercises, edit), { text: edited, errors: [] });
  for (const [list, wrong, message] of [
    [{}, edit, "missing key `exercises`"],
    [exercises, undefined, "expected an object, found null"],
    [exercises, { ...edit, to: 0 }, "to: expected a number from 1, found 0"],
  ]) {
    assert.throws(() => editStructure(text, list, wrong), { name: "TypeError", message });
    assert.throws(() => wasm.editStructure(text, list, wrong), { name: "TypeError", message });
  }
});

test("every conformance edit gives the same result as in workload-wasm", async () => {
  const folder = local("../../../conformance/edits/");
  const cases = (await readdir(folder)).filter((path) => path.endsWith(".json"));
  assert.notEqual(cases.length, 0);
  for (const path of cases) {
    const text = await readFile(folder + path.replace(".json", ".wkl"), "utf8");
    const { exercises: names, edits } = JSON.parse(await readFile(folder + path, "utf8"));
    for (const { edit, text: expected } of edits) {
      const edited = editStructure(text, { exercises: names }, edit);
      assert.equal(edited.text, expected, path);
      assert.deepEqual(edited, wasm.editStructure(text, { exercises: names }, edit), path);
    }
  }
});

test("every conformance input gives the same results as in workload-wasm", async () => {
  const folder = local("../../../conformance/");
  const inputs = await readdir(folder, { recursive: true });
  const programs = inputs.filter((path) => path.endsWith(".wkl"));
  assert.notEqual(programs.length, 0);
  for (const path of programs) {
    const text = await readFile(folder + path, "utf8");
    for (const mode of ["strict", "extended"]) {
      assert.deepEqual(parse(text, { mode }), wasm.parse(text, { mode }), path);
      const resolved = resolve(text, exercises, { mode });
      assert.deepEqual(resolved, wasm.resolve(text, exercises, { mode }), path);
    }
  }
});

test("the binary holds no local paths", () => {
  for (const path of [homedir(), process.env.CARGO_HOME, local("../../..")]) {
    if (path) {
      assert.equal(binary.includes(path), false, path);
    }
  }
});

test("program text that isn't a string is a TypeError, as in workload-wasm", () => {
  const edit = { kind: "remove-week", week: 1 };
  for (const [text, found] of [
    [undefined, "null"],
    [123, "a number"],
    [["# Deload"], "an array"],
    [{ text: "# Deload" }, "an object"],
  ]) {
    const error = { name: "TypeError", message: `text: expected a string, found ${found}` };
    for (const package_ of [{ parse, resolve, editStructure }, wasm]) {
      assert.throws(() => package_.parse(text), error);
      assert.throws(() => package_.resolve(text, exercises), error);
      assert.throws(() => package_.editStructure(text, exercises, edit), error);
    }
  }
});

test("a list that can't be serialized is reported after the call to init", () => {
  const script = `
    import { resolve } from "workload-uniffi";
    const list = {};
    list.exercises = [list];
    try {
      resolve("", list);
    } catch (error) {
      console.log(error.message);
    }
  `;
  const args = ["--input-type=module", "--eval", script];
  const out = execFileSync(process.execPath, args, { cwd: local(".."), encoding: "utf8" });
  assert.equal(out, "await init() before the first call to parse, resolve, print, or editStructure\n");
});

test("each function says to await init when it hasn't run", () => {
  const script = `
    import { editStructure, parse, print, resolve } from "workload-uniffi";
    const exercises = { exercises: [] };
    for (const call of [
      () => parse(""),
      () => resolve("", exercises),
      () => print({ kind: "week", name: "Deload" }),
      () => editStructure("", exercises, { kind: "remove-week", week: 1 }),
    ]) {
      try {
        call();
      } catch (error) {
        console.log(error.message);
      }
    }
  `;
  const args = ["--input-type=module", "--eval", script];
  const out = execFileSync(process.execPath, args, { cwd: local(".."), encoding: "utf8" });
  const message = "await init() before the first call to parse, resolve, print, or editStructure\n";
  assert.equal(out, message.repeat(4));
});

test("the package depends on the runtime of the ubrn version that generated its bindings", async () => {
  const { dependencies, devDependencies, peerDependencies } = JSON.parse(
    await readFile(local("../package.json"), "utf8"),
  );
  const ubrn = devDependencies["uniffi-bindgen-react-native"];
  assert.deepEqual(dependencies, { "@ubjs/core": ubrn });
  assert.equal(peerDependencies["uniffi-bindgen-react-native"], ubrn);
  const web = await readFile(local("../../workload-uniffi-web/Cargo.toml"), "utf8");
  assert.ok(web.includes(`\nuniffi-runtime-javascript = { version = "=${ubrn}"`), `crates/workload-uniffi-web/Cargo.toml must pin uniffi-runtime-javascript to ${ubrn}`);
});

test("the package holds only the files that its users need", () => {
  const args = ["pack", "--dry-run", "--json"];
  const out = execFileSync("npm", args, { cwd: local(".."), encoding: "utf8" });
  // npm 12 keys the result by package name, and earlier versions return an array.
  const [{ files }] = Object.values(JSON.parse(out));
  const generatedByUbrn = /^(WorkloadUniffiFramework\.xcframework|android|cpp|dist\/native|ios)\//;
  const paths = files
    .map((file) => file.path)
    .filter((path) => !generatedByUbrn.test(path));
  assert.deepEqual(paths.sort(), [
    "LICENSE-APACHE",
    "LICENSE-MIT",
    "README.md",
    "WorkloadUniffi.podspec",
    "api.d.ts",
    "api.js",
    "dist/builder.d.ts",
    "dist/program.d.ts",
    "dist/resolved.d.ts",
    "dist/web/wasm-bindgen/index.js",
    "dist/web/wasm-bindgen/index_bg.wasm",
    "dist/web/workload_uniffi.js",
    "index.d.ts",
    "index.js",
    "index.native.ts",
    "package.json",
  ]);
});
