// This file loads upstream's AGPL-3.0 modules at run time and is flagged for
// the legal review in OVE-22. It reads only the fields the projection below
// names, so it never copies whole upstream objects (or progression scripts)
// into the results. The program text a workout case records is the one
// exception: that text is the observation, so it's copied whole.
//
// A case can kill its worker (running out of heap aborts Node, which no
// try/catch survives) or hang it, so when a worker dies or goes quiet for
// CASE_SECONDS, the parent records the case in flight as a crash and starts
// a new worker after it.

"use strict";

const childProcess = require("child_process");
const fs = require("fs");
const path = require("path");

const CASE_SECONDS = 60;
const LOAD_SECONDS = 300;
const WORKER_HEAP_MB = 1024;
const RESULTS_FD = 3;
const NAMES_ONLY_THIS_FILE_MAY_USE = [
  "PlannerEvaluator_evaluateFull",
  "PlannerEvaluator_forceEvaluate",
  "PlannerProgram_evaluateText",
  "Settings_build",
  "exerciseData",
  "rm1",
  "Exercise_all",
  "plannerEvaluator",
  "plannerProgram",
  "evaluatedWeeks",
  "exerciseVariations",
  "evaluatedSetVariations",
  "isCurrent",
  "minrep",
  "maxrep",
  "isAmrap",
  "askWeight",
  "logRpe",
  "setTimer",
  "isOverflowSetTimer",
  "warmupSets",
  "resolvedWarmups",
  "numberOfSets",
  "stateMetadata",
  "userPrompted",
  "notused",
  "vtype",
  "defaultEquipment",
  "exerciseType",
  "leverageMachine",
  "medicineball",
  "trapbar",
  "ezbar",
  "PlannerProgram_generateFullText",
  "Program_create",
  "Program_getDayNumber",
  "Program_nextHistoryRecord",
  "PlannerProgramExercise_currentEvaluatedSetVariationIndex",
  "Playground_run",
  "plannerProgramExercise",
  "playground",
  "programExerciseId",
  "dayInWeek",
  "programText",
  "updatedProgramText",
  "change_reps",
  "change_weight",
  "change_rpe",
  "complete_set",
  "finish_workout",
];

const WORKOUT_CLOCK_MS = Date.UTC(2026, 0, 1);
const REJECTED_WORKOUT = { before: null, text: null, unsupported: "the program was rejected", crash: null };

// How a program writes each of upstream's equipment keys after an exercise
// name. Each name was determined by running a single line through the
// evaluator: the raw keys themselves aren't accepted, apart from those written
// the same way.
const EQUIPMENT_AS_WRITTEN = {
  barbell: "barbell",
  dumbbell: "dumbbell",
  kettlebell: "kettlebell",
  cable: "cable",
  band: "band",
  bodyweight: "bodyweight",
  smith: "smith machine",
  leverageMachine: "leverage machine",
  medicineball: "medicine ball",
  trapbar: "trap bar",
  ezbar: "ez bar",
};

function main() {
  const args = parseArgs(process.argv.slice(2));
  if (args.worker) {
    work(args.upstream);
  } else {
    lead(args).catch((error) => {
      console.error(`oracle: ${error.message}`);
      process.exit(1);
    });
  }
}

function parseArgs(argv) {
  const args = { worker: false, builtin: false };
  for (let index = 0; index < argv.length; index++) {
    const flag = argv[index];
    const value = () => {
      const next = argv[++index];
      if (next === undefined) fail(`${flag} needs a value`);
      return next;
    };
    if (flag === "--upstream") args.upstream = path.resolve(value());
    else if (flag === "--out") args.out = path.resolve(value());
    else if (flag === "--inputs") args.inputs = path.resolve(value());
    else if (flag === "--builtin") args.builtin = true;
    else if (flag === "--worker") args.worker = true;
    else fail(`unknown argument ${flag}`);
  }
  if (!args.upstream) fail("--upstream <dir> is required");
  if (!args.worker) {
    if (!args.out) fail("--out <file> is required");
    if (args.builtin === Boolean(args.inputs)) fail("give exactly one of --inputs <dir> and --builtin");
  }
  return args;
}

function fail(message) {
  console.error(`oracle: ${message}`);
  process.exit(2);
}

async function lead(args) {
  const cases = args.builtin ? builtinCases(args.upstream) : inputCases(args.inputs);
  const results = [];
  let exercises = null;
  while (results.length < cases.length) {
    const start = results.length;
    const inputs = cases.slice(start).map((c) => ({ text: c.input, workout: c.workout ?? null, settings: c.settings ?? null }));
    const run = await runWorker(args.upstream, inputs);
    if (run.exercises === null) {
      throw new Error(`the worker stopped before loading upstream: ${run.reason}`);
    }
    exercises = exercises || run.exercises;
    results.push(...run.results);
    if (run.reason !== null) {
      const crashed = { error: null, crash: run.reason, resolved: null };
      if (inputs[run.results.length].workout !== null) {
        crashed.workout = { before: null, text: null, unsupported: null, crash: run.reason };
      }
      results.push(crashed);
    }
  }
  const named = cases.map((c, index) => ({ name: c.name, input: c.input, ...results[index] }));
  const file = {
    upstream: upstreamCommit(args.upstream),
    equipment: Object.values(EQUIPMENT_AS_WRITTEN),
    exercises: exercises || [],
    cases: named,
  };
  fs.mkdirSync(path.dirname(args.out), { recursive: true });
  fs.writeFileSync(args.out, `${JSON.stringify(file, null, 2)}\n`);
  const count = (test) => named.filter(test).length;
  console.log(
    `oracle: wrote ${named.length} cases to ${args.out}: ` +
      `${count((c) => c.resolved !== null)} accepted, ${count((c) => c.error !== null)} rejected, ` +
      `${count((c) => c.crash !== null)} crashed`,
  );
}

function inputCases(dir) {
  const found = [];
  const walk = (folder) => {
    for (const entry of fs.readdirSync(folder, { withFileTypes: true })) {
      if (entry.name.startsWith(".")) continue;
      const full = path.join(folder, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.name.endsWith(".wkl")) found.push(full);
    }
  };
  walk(dir);
  const name = (file) => path.relative(dir, file).split(path.sep).join("/").replace(/\.wkl$/, "");
  return found
    .map((file) => ({
      name: name(file),
      input: fs.readFileSync(file, "utf8"),
      workout: readWorkout(file),
      settings: readSettings(file),
    }))
    .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
}

function readBeside(wkl, suffix) {
  const file = wkl.replace(/\.wkl$/, suffix);
  if (!fs.existsSync(file)) return { file, value: null };
  try {
    return { file, value: JSON.parse(fs.readFileSync(file, "utf8")) };
  } catch (error) {
    throw new Error(`${file} isn't JSON: ${error.message}`);
  }
}

function readSettings(wkl) {
  const { file, value } = readBeside(wkl, ".settings.json");
  if (value !== null && !isSettings(value)) {
    throw new Error(`${file} isn't an athlete's settings (see schemas/athlete-settings.schema.json)`);
  }
  return value;
}

function isSettings(s) {
  const object = (x) => x !== null && typeof x === "object";
  const decimal = (x) => typeof x === "string" && /^[0-9]+(\.[0-9]+)?$/.test(x);
  const unit = (x) => x === "lb" || x === "kg";
  const nullOr = (test) => (x) => x === null || test(x);
  const exercise = (e) =>
    object(e) &&
    typeof e.name === "string" &&
    nullOr((x) => typeof x === "string")(e.equipment) &&
    nullOr((x) => object(x) && decimal(x.amount) && unit(x.unit))(e.oneRepMax) &&
    nullOr((x) => decimal(x) && Number(x) > 0)(e.rounding);
  return object(s) && unit(s.unit) && Array.isArray(s.exercises) && s.exercises.every(exercise);
}

function readWorkout(wkl) {
  const { file, value: workout } = readBeside(wkl, ".workout.json");
  if (workout === null) return null;
  if (!isWorkout(workout)) {
    throw new Error(`${file} isn't a completed workout (see schemas/completed-workout.schema.json)`);
  }
  return workout;
}

function isWorkout(w) {
  const object = (x) => x !== null && typeof x === "object";
  const ordinal = (n) => Number.isInteger(n) && n >= 1;
  const decimal = (s) => typeof s === "string" && /^[0-9]+(\.[0-9]+)?$/.test(s);
  const nameOrNull = (s) => s === null || typeof s === "string";
  const identity = (i) =>
    object(i) &&
    nameOrNull(i.label) &&
    Array.isArray(i.names) &&
    i.names.every((n) => typeof n === "string") &&
    Array.isArray(i.equipment) &&
    i.equipment.every(nameOrNull);
  const weight = (x) => x === null || (object(x) && decimal(x.amount) && (x.unit === "lb" || x.unit === "kg"));
  const set = (s) =>
    object(s) &&
    (s.variation === null || ordinal(s.variation)) &&
    ordinal(s.set) &&
    Number.isInteger(s.reps) &&
    s.reps >= 0 &&
    weight(s.weight) &&
    (s.rpe === null || decimal(s.rpe));
  const exercise = (e) => object(e) && identity(e.exercise) && Array.isArray(e.sets) && e.sets.every(set);
  return object(w) && ordinal(w.week) && ordinal(w.day) && Array.isArray(w.exercises) && w.exercises.every(exercise);
}

function builtinCases(upstream) {
  const dir = path.join(upstream, "programs", "builtin");
  return fs
    .readdirSync(dir)
    .filter((file) => file.endsWith(".md"))
    .sort()
    .map((file) => {
      const text = fs.readFileSync(path.join(dir, file), "utf8");
      const block = /^```liftoscript[^\n]*\n([\s\S]*?)^```/m.exec(text);
      return { name: `builtin/${file.replace(/\.md$/, "")}`, input: block ? block[1] : text };
    });
}

function upstreamCommit(upstream) {
  const git = (...args) => childProcess.execFileSync("git", ["-C", upstream, ...args], { encoding: "utf8" });
  return { commit: git("rev-parse", "HEAD").trim(), dirty: git("status", "--porcelain").trim() !== "" };
}

function runWorker(upstream, inputs) {
  const tsNode = path.join(upstream, "node_modules", ".bin", "ts-node");
  const heap = `--max-old-space-size=${WORKER_HEAP_MB}`;
  const env = {
    ...process.env,
    NODE_OPTIONS: `${process.env.NODE_OPTIONS || ""} ${heap}`.trim(),
    TS_NODE_TRANSPILE_ONLY: "1",
    TS_NODE_PROJECT: path.join(upstream, "tsconfig.json"),
  };
  const child = childProcess.spawn(process.execPath, [tsNode, __filename, "--worker", "--upstream", upstream], {
    cwd: upstream,
    env,
    stdio: ["pipe", "ignore", "pipe", "pipe"],
  });
  return new Promise((resolve) => {
    let exercises = null;
    const results = [];
    let pending = "";
    let stderr = "";
    let timedOut = false;
    let timer = null;
    const arm = (seconds) => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        timedOut = true;
        child.kill("SIGKILL");
      }, seconds * 1000);
    };
    const stopReason = (code, signal) => {
      if (timedOut) {
        return `upstream took longer than ${exercises === null ? LOAD_SECONDS : CASE_SECONDS} seconds`;
      }
      const how = signal ? `signal ${signal}` : `code ${code}`;
      const last = lastErrorLine(stderr);
      return `upstream process exited with ${how}${last ? `: ${last}` : ""}`;
    };
    const closeHandlerReportsIt = () => {};
    child.stdin.on("error", closeHandlerReportsIt);
    child.stdin.end(JSON.stringify(inputs));
    arm(LOAD_SECONDS);
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (chunk) => {
      stderr = (stderr + chunk).slice(-64 * 1024);
    });
    const lines = child.stdio[RESULTS_FD];
    lines.setEncoding("utf8");
    lines.on("data", (chunk) => {
      pending += chunk;
      let end;
      while ((end = pending.indexOf("\n")) !== -1) {
        const line = JSON.parse(pending.slice(0, end));
        pending = pending.slice(end + 1);
        if (exercises === null) exercises = line;
        else results.push(line);
        stderr = "";
        arm(CASE_SECONDS);
      }
    });
    child.on("error", (error) => {
      clearTimeout(timer);
      resolve({ exercises, results, reason: `upstream process could not start: ${error.message}` });
    });
    child.on("close", (code, signal) => {
      clearTimeout(timer);
      const finished = exercises !== null && results.length === inputs.length;
      resolve({ exercises, results, reason: finished ? null : stopReason(code, signal) });
    });
  });
}

function lastErrorLine(stderr) {
  const lines = stderr.split("\n").map((line) => line.trim()).filter(Boolean);
  const errors = lines.filter((line) => /^(FATAL ERROR|[A-Za-z]*Error)\b/.test(line));
  return (errors.length ? errors : lines).pop() || "";
}

function work(upstream) {
  const inputs = JSON.parse(fs.readFileSync(0, "utf8"));
  const up = loadUpstream(upstream);
  const write = (value) => fs.writeSync(RESULTS_FD, `${JSON.stringify(value)}\n`);
  write(up.exercises());
  for (const { text, workout, settings } of inputs) {
    up.use(settings);
    const result = evaluate(up, text);
    if (workout !== null) result.workout = result.error ? REJECTED_WORKOUT : perform(up, text, workout);
    write(result);
  }
}

function loadUpstream(upstream) {
  const load = (file) => require(path.join(upstream, file));
  const evaluator = load("src/pages/planner/plannerEvaluator");
  const program = load("src/pages/planner/models/plannerProgram");
  const { Settings_build } = load("src/models/settings");
  const { Exercise_all } = load("src/models/exercise");
  const programs = load("src/models/program");
  const plannerExercise = load("src/pages/planner/models/plannerProgramExercise");
  const playground = load("src/playground/playground");
  const noStats = () => ({ weight: {}, length: {}, percentage: {} });
  let given = null;
  // Upstream's default settings, with the case's settings overriding
  // the defaults. An exercise with no rounding increment keeps upstream's
  // default equipment, and one with no one-rep max keeps upstream's estimate.
  const settings = () => {
    const defaults = Settings_build();
    if (given === null) return defaults;
    const known = Exercise_all(defaults.exercises);
    const exerciseData = {};
    for (const { name, equipment, oneRepMax, rounding } of given.exercises) {
      const exercise = known.find((candidate) => candidate.name.toLowerCase() === name);
      if (!exercise) throw new Error(`the settings name an exercise upstream doesn't have: ${name}`);
      const written = Object.entries(EQUIPMENT_AS_WRITTEN).find(([, value]) => value === equipment);
      if (equipment !== null && !written) throw new Error(`the settings name unknown equipment: ${equipment}`);
      exerciseData[written ? `${exercise.id}_${written[0]}` : exercise.id] = {
        ...(oneRepMax && { rm1: { value: Number(oneRepMax.amount), unit: oneRepMax.unit } }),
        ...(rounding && { rounding: Number(rounding) }),
      };
    }
    return { ...defaults, units: given.unit, exerciseData };
  };
  return {
    exercises: () =>
      Exercise_all(Settings_build().exercises).map((exercise) => {
        return { name: exercise.name, equipment: writtenEquipment(exercise.defaultEquipment) };
      }),
    evaluateFull: (text, settings) => evaluator.PlannerEvaluator_evaluateFull(text, settings),
    storedWeeks: (text) => program.PlannerProgram_evaluateText(text),
    evaluateStored: (weeks, settings) =>
      evaluator.PlannerEvaluator_forceEvaluate({ vtype: "planner", name: "oracle", weeks }, settings),
    use: (athleteSettings) => {
      given = athleteSettings;
    },
    settings,
    fullText: (weeks) => program.PlannerProgram_generateFullText(weeks),
    startWorkout: (weeks, week, day) => {
      const planner = { vtype: "planner", name: "oracle", weeks };
      const started = { ...programs.Program_create("oracle", "oracle"), planner };
      const dayNumber = programs.Program_getDayNumber(planner, week, day);
      return programs.Program_nextHistoryRecord(started, settings(), noStats(), dayNumber);
    },
    presentedSetVariation: (e) => plannerExercise.PlannerProgramExercise_currentEvaluatedSetVariationIndex(e) + 1,
    simulate: (text, week, day, commands) =>
      playground.Playground_run({ programText: text, week, day, commands }, settings(), noStats()),
  };
}

function evaluate(up, text) {
  try {
    const error = fullEvaluatorError(up, text);
    if (error) return { error, crash: null, resolved: null };
    const resolved = { weeks: weeksFromStoredForm(up, text) };
    requireNoUndefined(resolved, "resolved");
    return { error: null, crash: null, resolved };
  } catch (error) {
    return { error: null, crash: String((error && error.message) || error), resolved: null };
  }
}

function fullEvaluatorError(up, text) {
  const full = up.evaluateFull(text, up.settings()).evaluatedWeeks;
  if (full.success) return null;
  const { message, line, offset } = full.error;
  if (!Number.isInteger(line) || line < 1 || !Number.isInteger(offset) || offset < 0) {
    throw new Error(`upstream rejected the program at an unusable position (${line}:${offset}): ${message}`);
  }
  return { message: String(message), line, column: offset };
}

function weeksFromStoredForm(up, text) {
  const stored = up.storedWeeks(text);
  const evaluated = up.evaluateStored(stored, up.settings()).evaluatedWeeks;
  return stored.map((week, w) => ({
    week: w + 1,
    name: week.name,
    description: week.description ?? null,
    days: week.days.map((day, d) => {
      const result = evaluated[w][d];
      if (!result.success) {
        throw new Error(`week ${w + 1}, day ${d + 1} failed in the stored form: ${result.error.message}`);
      }
      return {
        day: d + 1,
        name: day.name,
        description: day.description ?? null,
        exercises: result.data.filter((e) => !e.notused).map(exercise),
      };
    }),
  }));
}

class Unsupported extends Error {}

function perform(up, text, workout) {
  let before = null;
  try {
    return withFixedClockAndIds(() => {
      const weeks = up.storedWeeks(text);
      before = up.fullText(weeks);
      const commands = [...workoutCommands(up, weeks, workout), "finish_workout()"];
      const run = up.simulate(text, workout.week, workout.day, commands);
      if (!run.success) throw new Error(String(run.error));
      if (typeof run.data.updatedProgramText !== "string") {
        throw new Error("upstream finished the workout without returning program text");
      }
      return { before, text: run.data.updatedProgramText, unsupported: null, crash: null };
    });
  } catch (error) {
    const message = String((error && error.message) || error);
    const unsupported = error instanceof Unsupported;
    return { before, text: null, unsupported: unsupported ? message : null, crash: unsupported ? null : message };
  }
}

// Upstream's workout simulation addresses exercises by their index in the
// started workout and sets by their index within an exercise's working sets,
// so we start the workout once here to match each listed exercise by identity.
function workoutCommands(up, weeks, workout) {
  const { week, day } = workout;
  if (!weeks[week - 1]) throw new Unsupported(`the program has no week ${week}`);
  if (!weeks[week - 1].days[day - 1]) throw new Unsupported(`week ${week} of the program has no day ${day}`);
  const listed = up.evaluateStored(weeks, up.settings()).evaluatedWeeks[week - 1][day - 1];
  if (!listed.success) {
    throw new Error(`week ${week}, day ${day} failed in the stored form: ${listed.error.message}`);
  }
  const started = up.startWorkout(weeks, week, day);
  if (started.week !== week || started.dayInWeek !== day) {
    throw new Error(`upstream started week ${started.week}, day ${started.dayInWeek} instead`);
  }
  const presented = started.entries.map((entry) => {
    const e = listed.data.find((candidate) => candidate.key === entry.programExerciseId);
    if (!e) throw new Error(`upstream started an exercise the day doesn't list: ${entry.programExerciseId}`);
    return { identity: JSON.stringify(identity(e)), variation: up.presentedSetVariation(e), sets: entry.sets.length };
  });
  const commands = [];
  workout.exercises.forEach((done, index) => {
    const which = `exercise ${index + 1} of the workout`;
    const { label, names, equipment } = done.exercise;
    const wanted = JSON.stringify({ label, names, equipment });
    const places = presented.flatMap((p, place) => (p.identity === wanted ? [place] : []));
    if (places.length !== 1) {
      const count = places.length === 0 ? "no exercise" : "more than one exercise";
      throw new Unsupported(`upstream presents ${count} on that day with the identity of ${which}`);
    }
    const { variation, sets } = presented[places[0]];
    for (const set of done.sets) {
      if (set.variation === null) {
        throw new Unsupported(`${which} lists a warmup set, which upstream's workout simulation can't record`);
      }
      if (set.variation !== variation) {
        const shown = `set variation ${variation}`;
        throw new Unsupported(`upstream presents ${shown} of ${which} on that day, not set variation ${set.variation}`);
      }
      if (set.set > sets) {
        throw new Unsupported(`upstream presents ${sets} sets of ${which} on that day, so it has no set ${set.set}`);
      }
      const at = `${places[0] + 1}, ${set.set}`;
      commands.push(`change_reps(${at}, ${set.reps})`);
      if (set.weight !== null) commands.push(`change_weight(${at}, ${Number(set.weight.amount)}${set.weight.unit})`);
      if (set.rpe !== null) commands.push(`change_rpe(${at}, ${Number(set.rpe)})`);
      commands.push(`complete_set(${at})`);
    }
  });
  return commands;
}

// Started workouts record the current timestamp and upstream generates random
// IDs, so both are pinned while a workout runs: `Date` returns WORKOUT_CLOCK_MS
// and `Math.random` resets to the same deterministic sequence for every workout.
function withFixedClockAndIds(run) {
  const RealDate = global.Date;
  const realRandom = Math.random;
  function FixedDate(...args) {
    if (!new.target) return new RealDate(WORKOUT_CLOCK_MS).toString();
    return new RealDate(...(args.length === 0 ? [WORKOUT_CLOCK_MS] : args));
  }
  FixedDate.prototype = RealDate.prototype;
  FixedDate.now = () => WORKOUT_CLOCK_MS;
  FixedDate.parse = RealDate.parse;
  FixedDate.UTC = RealDate.UTC;
  let state = 1;
  global.Date = FixedDate;
  Math.random = () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state / 2 ** 32;
  };
  try {
    return run();
  } finally {
    global.Date = RealDate;
    Math.random = realRandom;
  }
}

function requireNoUndefined(value, where) {
  if (value === undefined) {
    throw new Error(`upstream gave no value for ${where}, which the comparer would skip`);
  }
  if (Array.isArray(value)) {
    value.forEach((item, index) => requireNoUndefined(item, `${where}[${index}]`));
  } else if (value !== null && typeof value === "object") {
    for (const key of Object.keys(value)) requireNoUndefined(value[key], `${where}.${key}`);
  }
}

function exercise(e) {
  const variations = e.exerciseVariations;
  const marked = variations.some((v) => v.isCurrent);
  const descriptions = ((e.descriptions && e.descriptions.values) || []).map((d) => ({
    text: d.value,
    current: Boolean(d.isCurrent),
  }));
  const shown = descriptions.find((d) => d.current) || descriptions[0];
  const projected = { exercise: identity(e) };
  // Upstream flags every marked variant and set variation. Workload reports which
  // one is current: the first marked. Which of several the app uses is a pending
  // in-app test, so only the first mark is compared.
  const firstMarked = variations.findIndex((v) => v.isCurrent);
  if (marked) projected.variants = variations.map((v, index) => ({ current: index === firstMarked }));
  const firstMarkedSets = e.evaluatedSetVariations.findIndex((v) => v.isCurrent);
  const setsMarked = firstMarkedSets !== -1;
  return {
    ...projected,
    description: shown ? shown.text : null,
    superset: e.superset ? e.superset.name : null,
    warmup: warmup(e),
    setVariations: e.evaluatedSetVariations.map((v, index) => ({
      variation: index + 1,
      ...(setsMarked ? { current: index === firstMarkedSets } : {}),
      sets: v.sets.map((s, i) => workingSet(s, i)),
    })),
    progression: progression(e.progress),
    extra: {
      order: e.order,
      tags: e.tags || [],
      descriptions,
      update: Boolean(e.update),
      progressState: progressState(e.progress),
      current: {
        variants: variations.map((v) => Boolean(v.isCurrent)),
        setVariations: e.evaluatedSetVariations.map((v) => Boolean(v.isCurrent)),
      },
    },
  };
}

function identity(e) {
  return {
    label: e.label != null ? e.label.toLowerCase() : null,
    names: e.exerciseVariations.map((v) => v.name.toLowerCase()),
    equipment: e.exerciseVariations.map((v) => writtenEquipment(v.exerciseType && v.exerciseType.equipment)),
  };
}

function writtenEquipment(key) {
  if (key === undefined || key === null) return null;
  const written = EQUIPMENT_AS_WRITTEN[key];
  if (written === undefined) throw new Error(`no written name is known for the equipment ${key}`);
  return written;
}

function workingSet(s, index) {
  return {
    set: index + 1,
    reps: { min: s.minrep ?? s.maxrep, max: s.minrep != null ? s.maxrep : null, amrap: Boolean(s.isAmrap) },
    load: s.weight ? { amount: s.weight.value, unit: s.weight.unit } : null,
    asksLoad: Boolean(s.askWeight),
    rpe: s.rpe != null || s.logRpe ? { value: s.rpe ?? null, logs: Boolean(s.logRpe) } : null,
    timer: s.setTimer != null ? { seconds: s.setTimer, countsUp: Boolean(s.isOverflowSetTimer) } : null,
    rest: s.timer ?? null,
    auto: Boolean(s.auto),
    label: s.label ?? null,
  };
}

function warmup(e) {
  if (e.warmupSets === undefined && e.resolvedWarmups === undefined) return { kind: "default" };
  const entries = (e.resolvedWarmups && e.resolvedWarmups.sets) || [];
  if (entries.length === 0) return { kind: "none" };
  const sets = [];
  for (const entry of entries) {
    const load =
      entry.percentage != null
        ? { amount: entry.percentage, unit: "%" }
        : entry.weight
          ? { amount: entry.weight.value, unit: entry.weight.unit }
          : null;
    for (let n = 0; n < entry.numberOfSets; n++) {
      sets.push({
        set: sets.length + 1,
        reps: { min: entry.reps, max: null, amrap: false },
        load,
        rest: entry.timer ?? null,
      });
    }
  }
  return { kind: "sets", sets };
}

function progressState(progress) {
  if (!progress || !progress.state) return null;
  const state = {};
  for (const name of Object.keys(progress.state)) {
    const value = progress.state[name];
    const measured = value !== null && typeof value === "object";
    state[name] = measured ? { amount: value.value, unit: value.unit } : { amount: value ?? null, unit: null };
  }
  return state;
}

function progression(progress) {
  if (!progress || progress.type === "none") return null;
  const { type, state } = progress;
  if (type === "lp" || type === "dp" || type === "sum") {
    return { kind: type, increase: { amount: state.increment.value, unit: state.increment.unit } };
  }
  if (type === "custom") {
    const metadata = progress.stateMetadata || {};
    const variables = Object.keys(state).map((name) => {
      const value = state[name];
      return {
        name,
        prompts: Boolean(metadata[name] && metadata[name].userPrompted),
        value: typeof value === "number" ? { amount: value, unit: null } : { amount: value.value, unit: value.unit },
      };
    });
    return { kind: "custom", variables };
  }
  throw new Error(`unknown progression kind ${JSON.stringify(type)}`);
}

main();
