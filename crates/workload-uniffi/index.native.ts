import { connect } from "./api.js";
import * as bindings from "./dist/native/index";
import type webInit from "./index.js";

export { editStructure, parse, print, resolve } from "./api.js";
export type {
  BuilderTypes,
  Diagnostic,
  ExerciseList,
  Options,
  Piece,
  PieceError,
  Program,
  ProgramTypes,
  Resolved,
  ResolvedTypes,
  StructureEdit,
} from "./api.js";

// Importing the bindings has already installed the native module.
connect(bindings);

const init: typeof webInit = async () => {};
export default init;
