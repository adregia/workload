import type * as Native from "../index.native.js";
import type * as Web from "workload-uniffi";

type Identical<A, B> =
  (<T>() => T extends A ? 1 : 2) extends <T>() => T extends B ? 1 : 2 ? true : false;

type AllTrue<T extends true[]> = T;

export type Checks = AllTrue<
  [
    Identical<typeof Native, typeof Web>,
    Identical<Native.Diagnostic, Web.Diagnostic>,
    Identical<Native.ExerciseList, Web.ExerciseList>,
    Identical<Native.Options, Web.Options>,
    Identical<Native.Piece, Web.Piece>,
    Identical<Native.PieceError, Web.PieceError>,
    Identical<Native.Program, Web.Program>,
    Identical<Native.Resolved, Web.Resolved>,
    Identical<Native.StructureEdit, Web.StructureEdit>,
    Identical<Native.BuilderTypes.SectionPiece, Web.BuilderTypes.SectionPiece>,
    Identical<Native.ProgramTypes.Section, Web.ProgramTypes.Section>,
    Identical<Native.ResolvedTypes.Address, Web.ResolvedTypes.Address>,
  ]
>;
