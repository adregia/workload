import init, {
  parse,
  resolve,
  type Diagnostic,
  type ExerciseList,
  type Program,
  type ProgramTypes,
  type Resolved,
  type ResolvedTypes,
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

  return [...sections.map(describe), String(resolved ? sets(resolved).length : 0)];
}
