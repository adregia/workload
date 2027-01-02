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
} from "workload-uniffi";

const exercises: ExerciseList = {
  exercises: ["Sled Drag", { name: "Step Up", equipment: null }],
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

function position(error: Diagnostic): string {
  const numbers: number[] = [error.line, error.column];
  const texts: string[] = [error.found, error.expected];
  const week: number | null = error.week;
  return [...numbers, ...texts, week].join(" ");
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
  await init(new URL("https://example.com/workload_uniffi_bg.wasm"));

  const parsed: { program: Program; errors: Diagnostic[] } = parse(text, { mode: "extended" });
  const days = parsed.program.weeks.flatMap((week) => week.days);
  const sections = days.flatMap((day) => day.entries).flatMap((entry) => entry.sections);

  const { resolved } = resolve(text, exercises);
  // @ts-expect-error `resolved` is null when the program has syntax or structure errors.
  resolved.weeks;
  parse(text, { mode: "strict" });
  // @ts-expect-error There's no such mode.
  parse(text, { mode: "loose" });
  // @ts-expect-error An exercise list needs `exercises`.
  resolve(text, { equipment: ["vest"] });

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
    edited(text, { kind: "insert-week", at: 1, name: "Deload", days: ["Legs"] }),
    edited(text, { kind: "move-day", week: "every", day: 1, to: 2 }),
    ...parsed.errors.map(position),
    ...sections.map(describe),
    ...copied,
    label(rest),
    String(resolved ? sets(resolved).length : 0),
  ];
}
