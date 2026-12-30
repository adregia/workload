import type * as Wasm from "../../workload-wasm/index.js";
import type * as Native from "../index.native.js";
import type * as Uniffi from "workload-uniffi";

type Identical<A, B> =
  (<T>() => T extends A ? 1 : 2) extends <T>() => T extends B ? 1 : 2 ? true : false;

type AllTrue<T extends true[]> = T;

export type Checks = AllTrue<
  [
    Identical<typeof Uniffi, typeof Wasm>,
    Identical<typeof Native, typeof Wasm>,
    Identical<Uniffi.Diagnostic, Wasm.Diagnostic>,
    Identical<Uniffi.ExerciseList, Wasm.ExerciseList>,
    Identical<Uniffi.Options, Wasm.Options>,
    Identical<Uniffi.Program, Wasm.Program>,
    Identical<Uniffi.Resolved, Wasm.Resolved>,
    Identical<Uniffi.ProgramTypes.Section, Wasm.ProgramTypes.Section>,
    Identical<Uniffi.ResolvedTypes.Address, Wasm.ResolvedTypes.Address>,
  ]
>;
