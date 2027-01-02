import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile, readdir } from "node:fs/promises";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";
import { before, test } from "node:test";

import init, { editStructure, format, parse, print, resolve, writeBack } from "workload-uniffi";

const local = (path) => fileURLToPath(new URL(path, import.meta.url));

const exercises = {
  exercises: ["Sled Drag", { name: "Step Up", equipment: "dumbbell" }],
  equipment: ["vest"],
};

let binary;

before(async () => {
  binary = await readFile(new URL(import.meta.resolve("workload-uniffi/workload_uniffi_bg.wasm")));
  await init(binary);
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
      code: "program.day-line",
      week: null,
    },
    {
      line: 2,
      column: 15,
      found: "",
      expected: "a whole number",
      code: "number.whole-number",
      week: null,
    },
    {
      line: 4,
      column: 17,
      found: "q",
      expected: "`x`, `lb`, `kg`, `%`, or `s` after the number",
      code: "sets.count-or-unit",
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
  const text = "# Deload\n## Legs\nStep Up / 2x12\n# Peak\n## Legs\nPlank, weight vest / 4x5\nStep Up / ...Thruster\n";
  const { resolved, errors } = resolve(text, exercises);
  assert.deepEqual(errors, [
    {
      line: 6,
      column: 0,
      found: "Plank",
      expected: "an exercise from the exercise list",
      code: "resolve.known-exercise",
      week: null,
    },
    {
      line: 6,
      column: 0,
      found: "weight vest",
      expected: "equipment from the exercise list",
      code: "resolve.known-equipment",
      week: null,
    },
    {
      line: 7,
      column: 10,
      found: "...Thruster",
      expected: "an exercise line that the reuse names",
      code: "resolve.reuse-target",
      week: 2,
    },
  ]);
  assert.equal(resolved.weeks.length, 2);
});

test("the unknown exercise names are the `found` of the errors with their code", () => {
  const text = "# Deload\n## Legs\nlight: Plank, rope | step up | Moon Walk / 2x12\n  Step Up, rope / 1x8\n";
  const unknown = (wanted) =>
    resolve(text, exercises)
      .errors.filter(({ code }) => code === wanted)
      .map(({ found }) => found);
  assert.deepEqual(unknown("resolve.known-exercise"), ["Plank", "Moon Walk"]);
  assert.deepEqual(unknown("resolve.known-equipment"), ["rope", "rope"]);
});

test("a program with syntax or structure errors isn't resolved", () => {
  for (const text of ["# Deload\n## Legs\nPlank / 3x\n", "# Deload\nPlank / 3x12\n"]) {
    const { errors } = parse(text);
    assert.equal(errors.length, 1);
    assert.deepEqual(resolve(text, exercises), { resolved: null, errors });
  }
});

test("an exercise list that can't be used is a TypeError", () => {
  for (const [value, message] of [
    [undefined, "expected an object, found null"],
    [["Step Up"], "expected an object, found an array"],
    [{}, "missing key `exercises`"],
    [{ exercises: [], gear: [] }, "gear: unknown key; expected only `exercises`, `equipment`"],
    [{ exercises: [true] }, "exercises[0]: expected an exercise name or an object, found a boolean"],
    [{ exercises: [{ name: "Step Up" }] }, "exercises[0]: missing key `equipment`"],
  ]) {
    assert.throws(() => resolve("", value), { name: "TypeError", message });
  }
  assert.deepEqual(resolve("", { exercises: [] }).errors, []);
});

test("print returns the text of a piece", () => {
  const { program } = parse("# Deload\n## Legs\nStep Up / 3x12 20kg\n");
  const [entry] = program.weeks[0].days[0].entries;
  const [{ span, text, ...sets }] = entry.sections;
  sets.groups[0].reps.max = 15;
  assert.deepEqual(print(sets), { text: "3x12-15 20kg", error: null });
  const line = { kind: "line", header: entry.header, sections: [sets] };
  assert.deepEqual(print(line), { text: "Step Up / 3x12-15 20kg", error: null });
});

test("print copies the sets of a resolved exercise", () => {
  const text = "# Deload\n## Legs\nStep Up / 2x12 20kg, 1x15 / !1x8 @9 / 60s\n";
  const [{ setVariations }] = resolve(text, exercises).resolved.weeks[0].days[0].exercises;
  const piece = { kind: "set-variations", variations: setVariations };
  assert.deepEqual(print(piece), { text: "2x12 20kg 60s, 1x15 60s / !1x8 @9 60s", error: null });
});

test("a piece that can't be printed is an error with its path, and never throws", () => {
  const { text, error } = print({ kind: "week", name: "Deload\n## Legs" });
  assert.equal(text, null);
  assert.equal(error.path, "name");
  assert.deepEqual(print(undefined), {
    text: null,
    error: { path: "", message: "expected an object, found null" },
  });
});

test("editStructure returns the edited text, or the errors as positions in the original", () => {
  const text = "---\n---\n# Peak\n## Legs\nStep Up[1-2] / 3x12\n# Deload\n## Legs\n";
  const extended = { mode: "extended" };
  assert.deepEqual(editStructure(text, exercises, { kind: "move-week", week: 2, to: 1 }, extended), {
    text: "---\n---\n# Deload\n## Legs\nStep Up[1-2] / 3x12\n# Peak\n## Legs\n",
    errors: [],
  });
  const missing = { kind: "remove-day", week: 2, day: 3 };
  const expected = "a day that exists in the week";
  const code = "edit.day-in-week";
  assert.deepEqual(editStructure(text, exercises, missing, extended), {
    text: null,
    errors: [{ line: 6, column: 0, found: "3", expected, code, week: 2 }],
  });
  const [error] = editStructure(text, exercises, missing).errors;
  assert.equal(error.expected, "a program with no errors");
  assert.equal(error.code, "edit.program-without-errors");
});

// `usize` has 32 bits in WebAssembly, so arithmetic on a week number could wrap around there.
test("editStructure keeps the largest week number", () => {
  const insert = { kind: "insert-week", at: 1, name: "Taper", days: ["Legs"] };
  const remove = { kind: "remove-week", week: 1 };
  const text = "# Deload\n## Legs\n# Peak\n## Legs\n";
  for (const [weeks, inserted] of [
    ["2-4294967295", "3-4294967295"],
    ["2-99999999999", "3-99999999999"],
    ["2-4294967294", "3-4294967295"],
    ["4294967295-4294967295", "4294967295-4294967295"],
  ]) {
    const edited = editStructure(`${text}Step Up [${weeks}] / 3x12\n`, exercises, insert);
    const expected = `# Taper\n## Legs\n${text}Step Up [${inserted}] / 3x12\n`;
    assert.deepEqual(edited, { text: expected, errors: [] });
  }
  const repeated = "# Deload\n## Legs\nStep Up [1-4294967295] / 3x12\n# Peak\n## Legs\n";
  assert.deepEqual(editStructure(repeated, exercises, remove), {
    text: "# Peak\n## Legs\nStep Up [1-4294967295] / 3x12\n",
    errors: [],
  });
});

test("an exercise list or an edit that can't be read is a TypeError", () => {
  for (const [list, edit, message] of [
    [{}, { kind: "remove-week", week: 1 }, "missing key `exercises`"],
    [exercises, undefined, "expected an object, found null"],
    [exercises, { kind: "move-week", week: 2, to: 0 }, "to: expected a number from 1, found 0"],
  ]) {
    assert.throws(() => editStructure("", list, edit), { name: "TypeError", message });
  }
});

test("format returns the formatted text, or the syntax and structure errors", () => {
  const text = "---\nphase: taper\n---\n\n\n#Deload 🏔\n##Legs\n  Step Up/3x12  /60s";
  const formatted = "---\nphase: taper\n---\n\n# Deload 🏔\n## Legs\nStep Up / 3x12 / 60s\n";
  const extended = { mode: "extended" };
  assert.deepEqual(format(text, extended), { text: formatted, errors: [] });
  assert.deepEqual(format(formatted, extended), { text: formatted, errors: [] });
  assert.deepEqual(format(text), { text: null, errors: parse(text).errors });
  assert.deepEqual(format("# Deload\nStep Up/3x\n"), {
    text: null,
    errors: [
      {
        line: 2,
        column: 0,
        found: "Step Up/3x",
        expected: "a day line above the exercise line, in the same week",
        code: "program.day-line",
        week: null,
      },
      {
        line: 2,
        column: 10,
        found: "",
        expected: "a whole number",
        code: "number.whole-number",
        week: null,
      },
    ],
  });
});

const stepUp = { label: null, names: ["step up"], equipment: ["dumbbell"] };

function stepUpsDone(...reps) {
  const sets = reps.map((done, index) => {
    return { variation: 1, set: index + 1, reps: done, weight: null, rpe: null };
  });
  return { week: 1, day: 1, exercises: [{ exercise: stepUp, sets }] };
}

function assertEditsRebuild(original, { text, edits }, message = "the edits rebuild the text") {
  let rebuilt = "";
  let kept = 0;
  for (const { before, after } of edits) {
    assert.ok(kept <= before.start && before.start <= before.end, message);
    assert.ok(before.end <= original.length, message);
    rebuilt += original.slice(kept, before.start);
    assert.equal(after.start, rebuilt.length, message);
    assert.ok(after.start <= after.end && after.end <= text.length, message);
    rebuilt += text.slice(after.start, after.end);
    kept = before.end;
  }
  assert.equal(rebuilt + original.slice(kept), text, message);
}

test("writeBack returns the rewritten text and its edits, with ranges in UTF-16 code units", () => {
  const text = `// Knees out 🦵
# Deload
## Legs
Step Up / 2x12 20kg / progress: lp(2.5kg)
Sled Drag / 4x20 60kg
# Peak 🏔
## Legs
Step Up / 2x8 30kg
`;
  const written = writeBack(text, exercises, stepUpsDone(12, 12));
  assert.deepEqual(written, {
    text: `// Knees out 🦵
# Deload
## Legs
Step Up / 2x12 22.5kg / progress: lp(2.5kg)
Sled Drag / 4x20 60kg
# Peak 🏔
## Legs
Step Up / 2x8 32.5kg
`,
    edits: [
      { before: { start: 48, end: 52 }, after: { start: 48, end: 54 } },
      { before: { start: 129, end: 133 }, after: { start: 131, end: 137 } },
    ],
    errors: [],
  });
  const slices = written.edits.map(({ before, after }) => [
    text.slice(before.start, before.end),
    written.text.slice(after.start, after.end),
  ]);
  assert.deepEqual(slices, [
    ["20kg", "22.5kg"],
    ["30kg", "32.5kg"],
  ]);
  assertEditsRebuild(text, written);
});

test("writeBack needs the athlete's settings for a change that depends on them", () => {
  const text = "# Deload\n## Legs\nStep Up / 1x12 80% / progress: lp(5kg)\n";
  const expected = "a weight, not a percentage, on a set whose weight changes";
  const code = "evaluate.weight-not-percentage";
  const skipped = { text, edits: [], errors: [{ path: "exercises[0]", expected, code }] };
  for (const settings of [undefined, null]) {
    assert.deepEqual(writeBack(text, exercises, stepUpsDone(12), settings), skipped);
  }
  const oneRepMax = { amount: "50", unit: "kg" };
  const settings = {
    unit: "kg",
    exercises: [{ name: "step up", equipment: "dumbbell", oneRepMax, rounding: "2.5" }],
  };
  const written = writeBack(text, exercises, stepUpsDone(12), settings);
  assert.deepEqual(written.errors, []);
  assert.equal(written.text, "# Deload\n## Legs\nStep Up / 1x12 45kg / progress: lp(5kg)\n");
});

test("writeBack skips an exercise with an error and still writes the others back", () => {
  const text = "# Deload 🏔\n## Legs\nSled Drag / 1x20\nStep Up / 1x12 20kg / progress: lp(5kg)\n";
  const sledDrag = { label: null, names: ["sled drag"], equipment: [null] };
  const noSuchSet = { variation: 1, set: 7, reps: 20, weight: null, rpe: null };
  const workout = stepUpsDone(12);
  workout.exercises.unshift({ exercise: sledDrag, sets: [noSuchSet] });
  const written = writeBack(text, exercises, workout);
  assert.equal(written.text, text.replace("20kg", "25kg"));
  assert.deepEqual(
    written.errors.map(({ path, code }) => [path, code]),
    [["exercises[0].sets[0].set", "evaluate.set-in-variation"]],
  );
  assert.equal(written.edits.length, 1);
  assertEditsRebuild(text, written);
});

test("writeBack leaves a program as written when the workout or the program has errors", () => {
  const text = "---\nphase: taper\n---\n# Deload\n## Legs\nStep Up / 1x12 20kg / progress: lp(5kg)\n";
  const extended = { mode: "extended" };
  const missing = { ...stepUpsDone(12), week: 2 };
  assert.deepEqual(writeBack(text, exercises, missing, null, extended), {
    text,
    edits: [],
    errors: [
      { path: "week", expected: "a week that the program has", code: "evaluate.week-in-program" },
    ],
  });
  assert.deepEqual(writeBack(text, exercises, stepUpsDone(12)), {
    text,
    edits: [],
    errors: [
      { path: "", expected: "a program with no errors", code: "evaluate.program-without-errors" },
    ],
  });
  const written = writeBack(text, exercises, stepUpsDone(12), null, extended);
  assert.equal(written.text, text.replace("20kg", "25kg"));
});

test("an exercise list, a workout, or settings that can't be read is a TypeError", () => {
  const workout = stepUpsDone(12);
  const halfRep = stepUpsDone(12, 7.5);
  const notWhole = "exercises[0].sets[1].reps: expected a whole number from 0 to 4294967295, found 7.5";
  for (const [list, done, settings, message] of [
    [{}, workout, null, "missing key `exercises`"],
    [exercises, undefined, null, "expected an object, found null"],
    [exercises, halfRep, null, notWhole],
    [exercises, workout, {}, "missing key `unit`"],
    [exercises, workout, [], "expected an object, found an array"],
    [exercises, workout, NaN, "expected an object, found null"],
    [exercises, workout, () => {}, "expected an object, found null"],
    [exercises, workout, { toJSON: () => null }, "expected an object, found null"],
  ]) {
    assert.throws(() => writeBack("", list, done, settings), { name: "TypeError", message });
  }
});

// An expectation lists only the keys that its case is about, so only those are compared.
function listedIn(expected, actual) {
  if (Array.isArray(expected) && Array.isArray(actual) && expected.length === actual.length) {
    return actual.map((item, index) => listedIn(expected[index], item));
  }
  if (isObject(expected) && isObject(actual)) {
    const keys = Object.keys(expected);
    return Object.fromEntries(keys.map((key) => [key, listedIn(expected[key], actual[key])]));
  }
  return actual;
}

function isObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

// A case gives an error's code under `expected`, where the package has the words.
function withCodes(errors) {
  return errors.map(({ expected, ...error }) => {
    return expected === undefined ? error : { ...error, code: expected };
  });
}

function assertHolds(expected, actual, message) {
  assert.deepEqual(listedIn(expected, actual), expected, message);
}

// The package reports these with the syntax errors, and a case lists them apart, under `structure`.
const STRUCTURE_ERRORS = ["program.day-line", "program.week-line"];

function isStructureError(error) {
  return STRUCTURE_ERRORS.includes(error.code);
}

test("every conformance case holds through the package", async () => {
  const folder = local("../../../conformance/");
  const files = await readdir(folder, { recursive: true });
  const programs = files.filter((path) => path.endsWith(".wkl"));
  const readJson = async (path) => JSON.parse(await readFile(folder + path, "utf8"));
  const beside = new Set(files);
  let workouts = 0;
  assert.notEqual(programs.length, 0);
  for (const path of programs) {
    const text = await readFile(folder + path, "utf8");
    const expectation = await readJson(path.replace(/wkl$/, "json"));
    const options = { mode: expectation.mode ?? "strict" };

    const parsed = parse(text, options);
    const syntax = parsed.errors.filter((error) => !isStructureError(error));
    assertHolds(withCodes(expectation.diagnostics), syntax, path);
    if ("structure" in expectation) {
      const structure = parsed.errors.filter(isStructureError);
      assertHolds(withCodes(expectation.structure), structure, path);
    }
    if ("model" in expectation) {
      assertHolds(expectation.model, parsed.program, path);
    }

    const formatted = format(text, options);
    if (parsed.errors.length === 0) {
      assert.equal(typeof formatted.text, "string", path);
      assert.deepEqual(format(formatted.text, options), { text: formatted.text, errors: [] }, path);
    } else {
      assert.deepEqual(formatted, { text: null, errors: parsed.errors }, path);
    }

    for (const { piece, text: printed, error } of expectation.print ?? []) {
      const expected = error ? { text: null, error } : { text: printed, error: null };
      assertHolds(expected, print(piece), path);
    }

    if (!("exercises" in expectation)) {
      continue;
    }
    const list = { exercises: expectation.exercises, equipment: expectation.equipment };
    const resolved = resolve(text, list, options);
    if (parsed.errors.length === 0) {
      assertHolds(withCodes(expectation.resolution), resolved.errors, path);
      assert.notEqual(resolved.resolved, null, path);
      assertHolds(expectation.resolved ?? {}, resolved.resolved, path);
    } else {
      assert.deepEqual(resolved, { resolved: null, errors: parsed.errors }, path);
    }
    for (const { edit, text: edited, errors } of expectation.edits ?? []) {
      const expected = { text: edited, errors: withCodes(errors) };
      assertHolds(expected, editStructure(text, list, edit, options), path);
    }

    const workout = path.replace(/wkl$/, "workout.json");
    if (beside.has(workout)) {
      const settings = path.replace(/wkl$/, "settings.json");
      const athlete = beside.has(settings) ? await readJson(settings) : undefined;
      const written = writeBack(text, list, await readJson(workout), athlete, options);
      assert.deepEqual([written.text, written.errors], [expectation.written, []], path);
      assertEditsRebuild(text, written, path);
      workouts += 1;
    }
  }
  assert.equal(workouts, files.filter((path) => path.endsWith(".workout.json")).length);
});

test("the binary holds no local paths", () => {
  for (const path of [homedir(), process.env.CARGO_HOME, local("../../..")]) {
    if (path) {
      assert.equal(binary.includes(path), false, path);
    }
  }
});

test("program text that isn't a string is a TypeError", () => {
  const edit = { kind: "remove-week", week: 1 };
  for (const [text, found] of [
    [undefined, "null"],
    [null, "null"],
    [123, "a number"],
    [["# Deload"], "an array"],
    [{ text: "# Deload" }, "an object"],
  ]) {
    const error = { name: "TypeError", message: `text: expected a string, found ${found}` };
    assert.throws(() => parse(text), error);
    assert.throws(() => resolve(text, exercises), error);
    assert.throws(() => editStructure(text, exercises, edit), error);
    assert.throws(() => format(text), error);
    assert.throws(() => writeBack(text, exercises, stepUpsDone(12)), error);
  }
  assert.deepEqual(parse("").errors, []);
});

const NOT_READY =
  "await init() before the first call to parse, resolve, print, editStructure, format, or writeBack\n";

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
  assert.equal(out, NOT_READY);
});

test("each function says to await init when it hasn't run", () => {
  const script = `
    import { editStructure, format, parse, print, resolve, writeBack } from "workload-uniffi";
    const exercises = { exercises: [] };
    for (const call of [
      () => parse(""),
      () => resolve("", exercises),
      () => print({ kind: "week", name: "Deload" }),
      () => editStructure("", exercises, { kind: "remove-week", week: 1 }),
      () => format(""),
      () => writeBack("", exercises, { week: 1, day: 1, exercises: [] }),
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
  assert.equal(out, NOT_READY.repeat(6));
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
    "dist/settings.d.ts",
    "dist/web/wasm-bindgen/index.js",
    "dist/web/wasm-bindgen/index_bg.wasm",
    "dist/web/workload_uniffi.js",
    "dist/workout.d.ts",
    "index.d.ts",
    "index.js",
    "index.native.ts",
    "package.json",
  ]);
});
