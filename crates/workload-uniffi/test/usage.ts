import init, {
  editStructure,
  format,
  parse,
  print,
  resolve,
  writeBack,
  type AthleteSettings,
  type BuilderTypes,
  type CompletedWorkout,
  type Diagnostic,
  type ExerciseList,
  type Piece,
  type PieceError,
  type Program,
  type ProgramTypes,
  type Resolved,
  type ResolvedTypes,
  type SettingsTypes,
  type StructureEdit,
  type TextEdit,
  type WorkoutError,
  type WorkoutTypes,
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
  const texts: string[] = [error.found, error.expected, error.code];
  const week: number | null = error.week;
  return [...numbers, ...texts, week].join(" ");
}

function edited(text: string, edit: StructureEdit): string {
  const result = editStructure(text, exercises, edit);
  if (result.text === null) {
    return result.errors.map(({ code, expected }) => `${code}: ${expected}`).join(", ");
  }
  // @ts-expect-error An edit that succeeds has no errors.
  result.errors[0].line;
  return result.text;
}

function formatted(text: string): string {
  const result = format(text, { mode: "extended" });
  if (result.text === null) {
    return result.errors.map(position).join("\n");
  }
  // @ts-expect-error A program that can be formatted has no errors.
  result.errors[0].line;
  return result.text;
}

const sledDrag: SettingsTypes.ExerciseSettings = {
  name: "sled drag",
  equipment: null,
  oneRepMax: { amount: "120", unit: "kg" },
  rounding: "2.5",
};
const settings: AthleteSettings = { unit: "kg", exercises: [sledDrag] };

function asPlanned({ exercise, setVariations }: ResolvedTypes.ResolvedExercise) {
  const sets = setVariations[0].sets.map(
    (set, index): WorkoutTypes.CompletedSet => ({
      variation: 1,
      set: index + 1,
      reps: set.reps?.min ?? 0,
      weight: null,
      rpe: null,
    }),
  );
  return { exercise, sets };
}

function completed(text: string, day: ResolvedTypes.ResolvedDay): string[] {
  const workout: CompletedWorkout = { week: 1, day: 1, exercises: day.exercises.map(asPlanned) };
  const written = writeBack(text, exercises, workout, settings, { mode: "extended" });
  const edits: TextEdit[] = written.edits;
  const errors: WorkoutError[] = written.errors;
  writeBack(text, exercises, workout);
  writeBack(text, exercises, workout, null);
  // @ts-expect-error The options come after the settings.
  writeBack(text, exercises, workout, { mode: "extended" });
  // @ts-expect-error A workout names its week and day.
  writeBack(text, exercises, { exercises: [] });
  // @ts-expect-error A weight is in `lb` or `kg`, never a percentage.
  const weight: WorkoutTypes.Weight = { amount: "80", unit: "%" };
  return [
    written.text.toUpperCase(),
    weight.amount,
    ...edits.map(({ before, after }) => `${before.start}-${before.end}: ${after.start}-${after.end}`),
    ...errors.map(({ path, expected, code }) => `${path}: ${expected} (${code})`),
  ];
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
    formatted(text),
    ...(resolved ? completed(text, resolved.weeks[0].days[0]) : []),
    ...parsed.errors.map(position),
    ...sections.map(describe),
    ...copied,
    label(rest),
    String(resolved ? sets(resolved).length : 0),
  ];
}
