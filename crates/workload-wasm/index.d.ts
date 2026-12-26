import type { Program } from "./dist/program.js";
import type { Resolved } from "./dist/resolved.js";

export type { Program, Resolved };

/** Every type in a parsed program, such as `ProgramTypes.Section`. */
export type * as ProgramTypes from "./dist/program.js";

/** Every type in a resolved program, such as `ResolvedTypes.ResolvedSet`. */
export type * as ResolvedTypes from "./dist/resolved.js";

/** An error in a program. */
export interface Diagnostic {
  /** The 1-based line. */
  line: number;
  /** The 0-based column in UTF-16 code units, which is how JavaScript indexes strings. */
  column: number;
  /** The text at that position, or `""` at the end of a line. */
  found: string;
  /** What should be there instead, in words. */
  expected: string;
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

/** How to read a program. */
export interface Options {
  /** `"extended"` accepts front matter at the start of a program. The default is `"strict"`. */
  mode?: "strict" | "extended";
}

/**
 * Loads the WebAssembly module. Await it once before you call `parse` or `resolve`.
 *
 * @param source Where to load the module from. The default is the `.wasm` file next to this
 * package's code, which browsers and bundlers can find. Node.js needs the bytes of that file.
 */
export default function init(
  source?: string | URL | Request | Response | BufferSource | WebAssembly.Module,
): Promise<void>;

/**
 * Parses a program.
 *
 * `errors` holds the syntax and structure errors in source order. `program` is present even when
 * there are errors, so that an editor can show a program that's only partly written.
 */
export function parse(text: string, options?: Options): { program: Program; errors: Diagnostic[] };

/**
 * Resolves a program into the concrete sets of each workout.
 *
 * When the program has syntax or structure errors, `errors` holds those and `resolved` is `null`.
 * Otherwise, `errors` holds what the resolver found, and `resolved` is present.
 *
 * @throws {TypeError} If `exercises` isn't an `ExerciseList`.
 */
export function resolve(
  text: string,
  exercises: ExerciseList,
  options?: Options,
): { resolved: Resolved | null; errors: Diagnostic[] };
