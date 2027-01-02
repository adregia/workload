import { connect } from "./api.js";
import * as bindings from "./dist/native/index";
import type webInit from "./index.js";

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

// Importing the bindings has already installed the native module.
connect(bindings);

const init: typeof webInit = async () => {};
export default init;
