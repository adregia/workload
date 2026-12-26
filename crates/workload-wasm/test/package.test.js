import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";
import { before, test } from "node:test";

import init, { parse, resolve } from "workload-wasm";

const local = (path) => fileURLToPath(new URL(path, import.meta.url));

const exercises = {
  exercises: ["Ring Dip", { name: "Row", equipment: "barbell" }],
  equipment: ["sled"],
};

let binary;

before(async () => {
  binary = await readFile(new URL(import.meta.resolve("workload-wasm/workload_wasm_bg.wasm")));
  await init(binary);
});

test("parse returns the program as written", () => {
  const { program, errors } = parse("# Base\n## Pull\nRow / 4x6 60kg\n");
  assert.deepEqual(errors, []);
  assert.equal(program.frontMatter, null);
  const [week] = program.weeks;
  const [day] = week.days;
  const [entry] = day.entries;
  assert.deepEqual([week.heading.name, day.heading.name], ["Base", "Pull"]);
  assert.equal(entry.header.variants[0].name, "Row");
  const [section] = entry.sections;
  assert.equal(section.kind, "sets");
  assert.equal(section.groups[0].count, 4);
  assert.deepEqual(section.groups[0].reps, { min: 6, max: null, amrap: false });
  assert.deepEqual(entry.span, { start: { line: 3, column: 0 }, end: { line: 3, column: 14 } });
});

test("parse returns the errors in source order with the partial program", () => {
  const { program, errors } = parse("Row 🚣 / 3x\n# Base\n## Pull\nRow / 4x6 20y\n");
  assert.deepEqual(errors, [
    {
      line: 1,
      column: 0,
      found: "Row 🚣 / 3x",
      expected: "a day line above the exercise line, in the same week",
      week: null,
    },
    { line: 1, column: 11, found: "", expected: "a whole number", week: null },
    {
      line: 4,
      column: 12,
      found: "y",
      expected: "`x`, `lb`, `kg`, `%`, or `s` after the number",
      week: null,
    },
  ]);
  assert.deepEqual(
    program.weeks.map((week) => week.heading?.name),
    [undefined, "Base"],
  );
});

test("front matter needs the extended mode", () => {
  const text = "---\ngoal: strength\n---\n# Base\n## Pull\nRow / 4x6\n";
  for (const options of [undefined, {}, { mode: "strict" }]) {
    const [error] = parse(text, options).errors;
    assert.deepEqual([error.line, error.column, error.found], [1, 0, "---"]);
    assert.equal(resolve(text, exercises, options).resolved, null);
  }
  const extended = { mode: "extended" };
  const { program, errors } = parse(text, extended);
  assert.deepEqual(errors, []);
  assert.equal(program.frontMatter.text, "goal: strength\n");
  assert.deepEqual(resolve(text, exercises, extended).errors, []);
});

test("resolve returns the concrete sets of each workout", () => {
  const text = "# Base\n## Pull\nRow / 2x6 60kg, 1x9\nRing Dip[1-2] / 3x8\n# Build\n## Push\n";
  const { resolved, errors } = resolve(text, exercises);
  assert.deepEqual(errors, []);
  const [base, build] = resolved.weeks;
  const [row] = base.days[0].exercises;
  assert.deepEqual(row.exercise, { label: null, names: ["row"], equipment: ["barbell"] });
  assert.deepEqual(
    row.setVariations[0].sets.map((set) => set.reps.min),
    [6, 6, 9],
  );
  const [dip] = build.days[0].exercises;
  assert.deepEqual(dip.exercise.names, ["ring dip"]);
});

test("resolver errors come with the resolved program", () => {
  const text = "# Base\n## Pull\nRow / 4x6\n# Build\n## Pull\nLunge / 2x9\nRow / ...Plank\n";
  const { resolved, errors } = resolve(text, exercises);
  assert.deepEqual(errors, [
    {
      line: 6,
      column: 0,
      found: "Lunge",
      expected: "an exercise and equipment from the exercise list",
      week: null,
    },
    {
      line: 7,
      column: 6,
      found: "...Plank",
      expected: "an exercise line that the reuse names",
      week: 2,
    },
  ]);
  assert.equal(resolved.weeks.length, 2);
});

test("a program with syntax or structure errors isn't resolved", () => {
  for (const text of ["# Base\n## Pull\nLunge / 3x\n", "# Base\nLunge / 3x8\n"]) {
    const { errors } = parse(text);
    assert.equal(errors.length, 1);
    assert.deepEqual(resolve(text, exercises), { resolved: null, errors });
  }
});

test("an exercise list that can't be used is a TypeError", () => {
  for (const [value, message] of [
    [undefined, "expected an object, found null"],
    [["Row"], "expected an object, found an array"],
    [{}, "missing key `exercises`"],
    [{ exercises: ["Row", 5] }, "exercises[1]: expected an exercise name or an object, found a number"],
    [{ exercises: [{ name: "Row" }] }, "exercises[0]: missing key `equipment`"],
  ]) {
    assert.throws(() => resolve("", value), { name: "TypeError", message });
  }
  assert.deepEqual(resolve("", { exercises: [] }).errors, []);
});

test("the binary holds no local paths", () => {
  for (const path of [homedir(), process.env.CARGO_HOME, local("../../..")]) {
    if (path) {
      assert.equal(binary.includes(path), false, path);
    }
  }
});

test("the version is the version of the crate", async () => {
  const { version } = JSON.parse(await readFile(local("../package.json"), "utf8"));
  const workspace = await readFile(local("../../../Cargo.toml"), "utf8");
  assert.equal(version, workspace.match(/^version = "(.+)"$/m)[1]);
});

test("the package holds only the files that its users need", () => {
  const args = ["pack", "--dry-run", "--json"];
  const out = execFileSync("npm", args, { cwd: local(".."), encoding: "utf8" });
  // npm 12 keys the result by package name, and earlier versions return an array.
  const [{ files }] = Object.values(JSON.parse(out));
  assert.deepEqual(files.map((file) => file.path).sort(), [
    "LICENSE-APACHE",
    "LICENSE-MIT",
    "README.md",
    "dist/program.d.ts",
    "dist/resolved.d.ts",
    "dist/workload_wasm.js",
    "dist/workload_wasm_bg.wasm",
    "index.d.ts",
    "index.js",
    "package.json",
  ]);
});
