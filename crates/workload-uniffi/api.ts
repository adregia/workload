import type { Piece, StructureEdit } from "./dist/builder.js";
import type { Program } from "./dist/program.js";
import type { Resolved } from "./dist/resolved.js";
import type { AthleteSettings } from "./dist/settings.js";
import type { CompletedWorkout } from "./dist/workout.js";

export type { AthleteSettings, CompletedWorkout, Piece, Program, Resolved, StructureEdit };

/** Every type in a parsed program, such as `ProgramTypes.Section`. */
export type * as ProgramTypes from "./dist/program.js";

/** Every type in a resolved program, such as `ResolvedTypes.ResolvedSet`. */
export type * as ResolvedTypes from "./dist/resolved.js";

/** Every type in a piece of program text or a structure edit, such as `BuilderTypes.SectionPiece`. */
export type * as BuilderTypes from "./dist/builder.js";

/** Every type in a completed workout, such as `WorkoutTypes.CompletedSet`. */
export type * as WorkoutTypes from "./dist/workout.js";

/** Every type in an athlete's settings, such as `SettingsTypes.ExerciseSettings`. */
export type * as SettingsTypes from "./dist/settings.js";

/** An error in a program. */
export interface Diagnostic {
  /** The 1-based line. */
  line: number;
  /** The 0-based column in UTF-16 code units, which is how JavaScript indexes strings. */
  column: number;
  /**
   * Usually the text at that position, or `""` at the end of a line. For an exercise or equipment
   * that isn't in the exercise list, it's that name alone, which may come later in the line or be
   * empty. For an edit that `editStructure` can't make, it can be a value from the edit.
   */
  found: string;
  /** What should be there instead, in words. They may change in any version. */
  expected: string;
  /**
   * The stable code of what should be there, such as `resolve.known-exercise`. Match it instead
   * of the words in `expected`: renaming or removing a code, or changing what it covers, is a
   * breaking change.
   */
  code: string;
  /** The 1-based week that the error is in, or `null` when it isn't limited to one week. */
  week: number | null;
}

/** The exercises and equipment that a program may name, compared case-insensitively. */
export interface ExerciseList {
  /** Each exercise is its name, or its name with its default equipment. */
  exercises: readonly (string | { name: string; equipment: string | null })[];
  /** The other equipment that a program may name. Default equipment is always known. */
  equipment?: readonly string[];
}

/** Why a piece can't be printed. */
export interface PieceError {
  /** The problem's path in the piece, such as `variants[0].name`, or `""` for the entire piece. */
  path: string;
  /** What's wrong there, in words. */
  message: string;
}

/**
 * An edit that `writeBack` made to a program. Both ranges are in UTF-16 code units, which is how
 * JavaScript indexes strings, and `end` is exclusive, so `slice(start, end)` returns their text.
 */
export interface TextEdit {
  /** The range of the original text that was replaced. It's empty when text was only inserted. */
  before: { start: number; end: number };
  /** The range of the returned text that replaced it. It's empty when text was only removed. */
  after: { start: number; end: number };
}

/** Why `writeBack` skipped a completed workout or one of its exercises. */
export interface WorkoutError {
  /**
   * The problem's path in the workout, such as `exercises[0].sets[2].set`, or `""` when the
   * program itself has errors.
   */
  path: string;
  /** What should be there instead, in words. They may change in any version. */
  expected: string;
  /**
   * The stable code of what should be there, such as `evaluate.one-rep-max`. Match it instead
   * of the words in `expected`: renaming or removing a code, or changing what it covers, is a
   * breaking change.
   */
  code: string;
}

/** How to read a program. */
export interface Options {
  /** `"extended"` accepts front matter at the start of a program. The default is `"strict"`. */
  mode?: "strict" | "extended";
}

interface Bindings {
  parse(text: string, extended: boolean): string;
  resolve(text: string, exercises: string, extended: boolean): string;
  print(piece: string): string;
  editStructure(text: string, exercises: string, edit: string, extended: boolean): string;
  format(text: string, extended: boolean): string;
  writeBack(
    text: string,
    exercises: string,
    workout: string,
    settings: string,
    extended: boolean,
  ): string;
  InputError: {
    instanceOf(error: unknown): error is { inner: { message: string } };
  };
}

const NOT_JSON = "null";

let connected: Bindings | undefined;

export function connect(bindings: Bindings): void {
  connected = bindings;
}

function rust(): Bindings {
  if (!connected) {
    const functions = "parse, resolve, print, editStructure, format, or writeBack";
    throw new Error(`await init() before the first call to ${functions}`);
  }
  return connected;
}

/**
 * Parses a program.
 *
 * `errors` holds the syntax and structure errors in source order. `program` is present even when
 * there are errors, so that an editor can show a program that's only partly written.
 *
 * @throws {TypeError} If `text` isn't a string.
 */
export function parse(text: string, options?: Options): { program: Program; errors: Diagnostic[] } {
  return JSON.parse(rust().parse(checkedText(text), isExtended(options)));
}

/**
 * Resolves a program into the concrete sets of each workout.
 *
 * When the program has syntax or structure errors, `errors` holds those and `resolved` is `null`.
 * Otherwise, `errors` holds what the resolver found, and `resolved` is present.
 *
 * @throws {TypeError} If `text` isn't a string, or `exercises` isn't an `ExerciseList`.
 */
export function resolve(
  text: string,
  exercises: ExerciseList,
  options?: Options,
): { resolved: Resolved | null; errors: Diagnostic[] } {
  return JSON.parse(
    checked((bindings) =>
      bindings.resolve(checkedText(text), json(exercises), isExtended(options)),
    ),
  );
}

/**
 * Prints one piece of program text, such as a header, a section, or an entire exercise line.
 *
 * The text has no trailing line ending, and it always parses back to the same piece. When program
 * text can't represent the piece, such as a name that contains a `/`, `text` is `null` and `error`
 * explains why.
 */
export function print(
  piece: Piece,
): { text: string; error: null } | { text: null; error: PieceError } {
  return JSON.parse(rust().print(json(piece)));
}

/**
 * Inserts, removes, or moves a week or a day, and returns the entire edited program.
 *
 * Everything that the edit neither inserts nor removes keeps its meaning: repeated lines, week
 * ranges, and reuses follow the weeks and days that they name. When that isn't possible, or the
 * edit names something that doesn't exist in the program, `text` is `null` and `errors` holds the
 * reasons, as positions in the original text. A script that reads a week or day number isn't
 * checked.
 *
 * @throws {TypeError} If `text` isn't a string, `exercises` isn't an `ExerciseList`, or `edit`
 *   isn't a `StructureEdit`.
 */
export function editStructure(
  text: string,
  exercises: ExerciseList,
  edit: StructureEdit,
  options?: Options,
): { text: string; errors: [] } | { text: null; errors: Diagnostic[] } {
  return JSON.parse(
    checked((bindings) =>
      bindings.editStructure(
        checkedText(text),
        json(exercises),
        json(edit),
        isExtended(options),
      ),
    ),
  );
}

/**
 * Lays out a program's text consistently, and returns the entire formatted program.
 *
 * Only the layout changes, never what the program means, and formatting the result again returns
 * it unchanged. When the program has syntax or structure errors, `text` is `null` and `errors`
 * holds them in source order.
 *
 * @throws {TypeError} If `text` isn't a string.
 */
export function format(
  text: string,
  options?: Options,
): { text: string; errors: [] } | { text: null; errors: Diagnostic[] } {
  return JSON.parse(rust().format(checkedText(text), isExtended(options)));
}

/**
 * Writes a completed workout back into a program, and returns the entire rewritten program.
 *
 * Each performed exercise's progression (`lp`, `dp`, or `sum`) changes the weights, reps, and
 * counters that the program gives the exercise. `edits` holds the changes in source order, and
 * everything outside them stays as written.
 *
 * An exercise that can't be written back is skipped: its lines keep their text, `errors` holds the
 * reason, and the other exercises are still written back. Without `settings`, that includes a change
 * that needs them, such as one to a set whose weight is a percentage. The settings also change the
 * weights that are written, because a progression then works from the weights that the athlete can
 * load, so pass them whenever the athlete has them. A program with errors is returned unchanged,
 * with one error whose `path` is empty.
 *
 * @throws {TypeError} If `text` isn't a string, `exercises` isn't an `ExerciseList`, `workout`
 *   isn't a `CompletedWorkout`, or `settings` is present and isn't an `AthleteSettings`.
 */
export function writeBack(
  text: string,
  exercises: ExerciseList,
  workout: CompletedWorkout,
  settings?: AthleteSettings | null,
  options?: Options,
): { text: string; edits: TextEdit[]; errors: WorkoutError[] } {
  return JSON.parse(
    checked((bindings) =>
      bindings.writeBack(
        checkedText(text),
        json(exercises),
        json(workout),
        optionalJson(settings),
        isExtended(options),
      ),
    ),
  );
}

function checkedText(text: unknown): string {
  if (typeof text !== "string") {
    throw new TypeError(`text: expected a string, found ${kindOf(text)}`);
  }
  return text;
}

function kindOf(value: unknown): string {
  if (value == null) {
    return "null";
  }
  if (Array.isArray(value)) {
    return "an array";
  }
  return typeof value === "object" ? "an object" : `a ${typeof value}`;
}

function json(value: unknown): string {
  return JSON.stringify(value) ?? NOT_JSON;
}

// `null` means that there's no value, so a value that only serializes to `null` isn't taken for none.
function optionalJson(value: unknown): string {
  const text = json(value);
  if (value != null && text === NOT_JSON) {
    throw new TypeError("expected an object, found null");
  }
  return text;
}

function checked(call: (bindings: Bindings) => string): string {
  const bindings = rust();
  try {
    return call(bindings);
  } catch (error) {
    throw error != null && bindings.InputError.instanceOf(error)
      ? new TypeError(error.inner.message)
      : error;
  }
}

function isExtended(options?: Options): boolean {
  return options?.mode === "extended";
}
