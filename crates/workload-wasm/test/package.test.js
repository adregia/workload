import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";
import { before, test } from "node:test";

import init, { editStructure, parse, print, resolve } from "workload-wasm";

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

test("print returns the text of a piece", () => {
  const { program } = parse("# Base\n## Pull\nRow / 4x6 60kg\n");
  const [entry] = program.weeks[0].days[0].entries;
  const [{ span, text, ...sets }] = entry.sections;
  sets.groups[0].reps.max = 8;
  assert.deepEqual(print(sets), { text: "4x6-8 60kg", error: null });
  const line = { kind: "line", header: entry.header, sections: [sets] };
  assert.deepEqual(print(line), { text: "Row / 4x6-8 60kg", error: null });
});

test("print copies the sets of a resolved exercise", () => {
  const text = "# Base\n## Pull\nRow / 2x6 60kg, 1x9 / !1x4 @9 / 90s\n";
  const [{ setVariations }] = resolve(text, exercises).resolved.weeks[0].days[0].exercises;
  const piece = { kind: "set-variations", variations: setVariations };
  assert.deepEqual(print(piece), { text: "2x6 60kg 90s, 1x9 90s / !1x4 @9 90s", error: null });
});

test("a piece that can't be printed is an error with its path, and never throws", () => {
  const { text, error } = print({ kind: "week", name: "Base\n## Pull" });
  assert.equal(text, null);
  assert.equal(error.path, "name");
  assert.deepEqual(print(undefined), {
    text: null,
    error: { path: "", message: "expected an object, found null" },
  });
});

test("editStructure returns the edited text, and the original has the errors", () => {
  const text = "---\n---\n# Base\n## Pull\nRow[1-2] / 4x6\n# Build\n## Pull\n";
  const extended = { mode: "extended" };
  assert.deepEqual(editStructure(text, exercises, { kind: "remove-week", week: 1 }, extended), {
    text: "---\n---\n# Build\n## Pull\nRow / 4x6\n",
    errors: [],
  });
  const missing = { kind: "remove-day", week: 2, day: 3 };
  const expected = "a day that exists in the week";
  assert.deepEqual(editStructure(text, exercises, missing, extended), {
    text: null,
    errors: [{ line: 6, column: 0, found: "3", expected, week: 2 }],
  });
  const [error] = editStructure(text, exercises, missing).errors;
  assert.equal(error.expected, "a program with no errors");
});

// `usize` has 32 bits in WebAssembly, so arithmetic on a week number could wrap around there.
test("editStructure keeps the largest week number", () => {
  const insert = { kind: "insert-week", at: 1, name: "Rest", days: ["Pull"] };
  const remove = { kind: "remove-week", week: 1 };
  const text = "# Base\n## Pull\n# Build\n## Pull\n";
  for (const [weeks, inserted] of [
    ["2-4294967295", "3-4294967295"],
    ["2-99999999999", "3-99999999999"],
    ["2-4294967294", "3-4294967295"],
    ["4294967295-4294967295", "4294967295-4294967295"],
  ]) {
    const edited = editStructure(`${text}Row [${weeks}] / 4x6\n`, exercises, insert);
    const expected = `# Rest\n## Pull\n${text}Row [${inserted}] / 4x6\n`;
    assert.deepEqual(edited, { text: expected, errors: [] });
  }
  const repeated = "# Base\n## Pull\nRow [1-4294967295] / 4x6\n# Build\n## Pull\n";
  assert.deepEqual(editStructure(repeated, exercises, remove), {
    text: "# Build\n## Pull\nRow [1-4294967295] / 4x6\n",
    errors: [],
  });
});

test("an exercise list or an edit that can't be read is a TypeError", () => {
  for (const [list, edit, message] of [
    [{}, { kind: "remove-week", week: 1 }, "missing key `exercises`"],
    [exercises, undefined, "expected an object, found null"],
    [exercises, { kind: "remove-week", week: 0 }, "week: expected a number from 1, found 0"],
  ]) {
    assert.throws(() => editStructure("", list, edit), { name: "TypeError", message });
  }
});

test("program text that isn't a string is a TypeError", () => {
  const edit = { kind: "remove-week", week: 1 };
  for (const [text, found] of [
    [undefined, "null"],
    [null, "null"],
    [123, "a number"],
    [["# Build"], "an array"],
    [{ text: "# Build" }, "an object"],
  ]) {
    const error = { name: "TypeError", message: `text: expected a string, found ${found}` };
    assert.throws(() => parse(text), error);
    assert.throws(() => resolve(text, exercises), error);
    assert.throws(() => editStructure(text, exercises, edit), error);
  }
  assert.deepEqual(parse("").errors, []);
});

test("each function says to await init when it hasn't run", () => {
  const script = `
    import { editStructure, parse, print, resolve } from "workload-wasm";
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
    "dist/builder.d.ts",
    "dist/program.d.ts",
    "dist/resolved.d.ts",
    "dist/workload_wasm.js",
    "dist/workload_wasm_bg.wasm",
    "index.d.ts",
    "index.js",
    "package.json",
  ]);
});
