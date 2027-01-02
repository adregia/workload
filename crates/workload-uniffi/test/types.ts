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
    Identical<Uniffi.Piece, Wasm.Piece>,
    Identical<Uniffi.PieceError, Wasm.PieceError>,
    Identical<Uniffi.Program, Wasm.Program>,
    Identical<Uniffi.Resolved, Wasm.Resolved>,
    Identical<Uniffi.StructureEdit, Wasm.StructureEdit>,
    Identical<Uniffi.BuilderTypes.SectionPiece, Wasm.BuilderTypes.SectionPiece>,
    Identical<Uniffi.ProgramTypes.Section, Wasm.ProgramTypes.Section>,
    Identical<Uniffi.ResolvedTypes.Address, Wasm.ResolvedTypes.Address>,
    Identical<Native.Diagnostic, Wasm.Diagnostic>,
    Identical<Native.ExerciseList, Wasm.ExerciseList>,
    Identical<Native.Options, Wasm.Options>,
    Identical<Native.Piece, Wasm.Piece>,
    Identical<Native.PieceError, Wasm.PieceError>,
    Identical<Native.Program, Wasm.Program>,
    Identical<Native.Resolved, Wasm.Resolved>,
    Identical<Native.StructureEdit, Wasm.StructureEdit>,
    Identical<Native.BuilderTypes.SectionPiece, Wasm.BuilderTypes.SectionPiece>,
    Identical<Native.ProgramTypes.Section, Wasm.ProgramTypes.Section>,
    Identical<Native.ResolvedTypes.Address, Wasm.ResolvedTypes.Address>,
  ]
>;
