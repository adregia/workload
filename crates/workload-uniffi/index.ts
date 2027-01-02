import { connect } from "./api.js";
import load from "./dist/web/wasm-bindgen/index.js";
import * as bindings from "./dist/web/workload_uniffi.js";

export { editStructure, format, parse, print, resolve, writeBack } from "./api.js";
export type {
  AthleteSettings,
  BuilderTypes,
  CompletedWorkout,
  Diagnostic,
  ExerciseList,
  Options,
  Piece,
  PieceError,
  Program,
  ProgramTypes,
  Resolved,
  ResolvedTypes,
  SettingsTypes,
  StructureEdit,
  TextEdit,
  WorkoutError,
  WorkoutTypes,
} from "./api.js";

/**
 * Prepares the package. Await it once before you call the other functions.
 *
 * On the Web and in Node.js, it loads the WebAssembly module. On iOS and Android, the native code is
 * part of the app, so it does nothing.
 *
 * @param source Where to load the module from. The default is the `.wasm` file next to this
 * package's code, which browsers and bundlers can find. Node.js needs the bytes of that file.
 */
export default async function init(
  source?: string | URL | Request | Response | BufferSource | WebAssembly.Module,
): Promise<void> {
  await load({ module_or_path: source });
  bindings.default.initialize();
  connect(bindings);
}
