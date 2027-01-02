import init, {
  editStructure,
  parse,
  print,
  resolve,
  type BuilderTypes,
  type Diagnostic,
  type ExerciseList,
  type Piece,
  type PieceError,
  type Program,
  type ProgramTypes,
  type Resolved,
  type ResolvedTypes,
  type StructureEdit,
} from "workload-wasm";

const exercises: ExerciseList = {
  exercises: ["Ring Dip", { name: "Row", equipment: null }],
};

function describe(section: ProgramTypes.Section): string {
  switch (section.kind) {
    case "sets":
      return `${section.groups.length} groups`;
    case "reuse":
      // @ts-expect-error Only a set list or section-wide overrides have groups.
      return section.groups;
    default:
      return section.kind;
  }
}

function sets(resolved: Resolved): ResolvedTypes.ResolvedSet[] {
  const days = resolved.weeks.flatMap((week) => week.days);
  const done = days.flatMap((day) => day.exercises);
  return done.flatMap((exercise) => exercise.setVariations).flatMap((variation) => variation.sets);
}

function label(piece: Piece): string {
  const printed = print(piece);
  if (printed.error) {
    const { path, message }: PieceError = printed.error;
    return `${path}: ${message}`;
  }
  return printed.text;
}

function edited(text: string, edit: StructureEdit): string {
  const result = editStructure(text, exercises, edit);
  if (result.text === null) {
    return result.errors.map(({ expected }) => expected).join(", ");
  }
  // @ts-expect-error An edit that succeeds has no errors.
  result.errors[0].line;
  return result.text;
}

export async function use(text: string): Promise<string[]> {
  await init();
  await init(new URL("https://example.com/workload_wasm_bg.wasm"));

  const parsed: { program: Program; errors: Diagnostic[] } = parse(text, { mode: "extended" });
  const days = parsed.program.weeks.flatMap((week) => week.days);
  const sections = days.flatMap((day) => day.entries).flatMap((entry) => entry.sections);

  const { resolved } = resolve(text, exercises);
  // @ts-expect-error `resolved` is null when the program has syntax or structure errors.
  resolved.weeks;
  // @ts-expect-error There's no such mode.
  parse(text, { mode: "loose" });
  // @ts-expect-error An exercise list needs `exercises`.
  resolve(text, { equipment: ["sled"] });

  const rest: BuilderTypes.SectionPiece = {
    kind: "overrides",
    groups: [[{ kind: "rest", seconds: 60 }]],
  };
  const copied = (resolved ? resolved.weeks : [])
    .flatMap((week) => week.days)
    .flatMap((day) => day.exercises)
    .map(({ setVariations }) => label({ kind: "set-variations", variations: setVariations }));
  // @ts-expect-error A week line needs a name.
  print({ kind: "week" });

  // @ts-expect-error Only an edit of a day can change every week.
  edited(text, { kind: "remove-week", week: "every" });

  return [
    edited(text, { kind: "insert-week", at: 1, name: "Base", days: ["Pull"] }),
    edited(text, { kind: "move-day", week: "every", day: 1, to: 2 }),
    ...sections.map(describe),
    ...copied,
    label(rest),
    String(resolved ? sets(resolved).length : 0),
  ];
}
