import { connect } from "./api.js";
import * as bindings from "./dist/native/index";
import type webInit from "./index.js";

export { parse, resolve } from "./api.js";
export type {
  Diagnostic,
  ExerciseList,
  Options,
  Program,
  ProgramTypes,
  Resolved,
  ResolvedTypes,
} from "./api.js";

// Importing the bindings has already installed the native module.
connect(bindings);

const init: typeof webInit = async () => {};
export default init;
