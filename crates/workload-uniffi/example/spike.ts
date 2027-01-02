import init, {
  editStructure,
  format,
  parse,
  print,
  resolve,
  writeBack,
  type CompletedWorkout,
  type ExerciseList,
} from "workload-uniffi";

const ERROR_AFTER_AN_EMOJI = `# Base
## Carry
Sandbag Walk 🎒 / 3xx
`;

const EXERCISE_NOT_IN_THE_LIST = `# Base
## Carry
Sandbag Walk / 2x20 30kg
Rope Row / 3x8
`;

const CHANGE_AFTER_AN_EMOJI = `# Base 🏔
## Carry
Sandbag Walk / 1x20 30kg / progress: lp(2.5kg)
`;

const WORKOUT: CompletedWorkout = {
  week: 1,
  day: 1,
  exercises: [
    {
      exercise: { label: null, names: ["sandbag walk"], equipment: ["sandbag"] },
      sets: [{ variation: 1, set: 1, reps: 20, weight: null, rpe: null }],
    },
  ],
};

const EXERCISES: ExerciseList = { exercises: [{ name: "Sandbag Walk", equipment: "sandbag" }] };

export type Spike = Awaited<ReturnType<typeof run>>;

export async function run(platform: string, wasm?: Parameters<typeof init>[0]) {
  await init(wasm);
  return {
    platform,
    parse: parse(ERROR_AFTER_AN_EMOJI),
    resolve: resolve(EXERCISE_NOT_IN_THE_LIST, EXERCISES),
    print: print({ kind: "day", name: "Carry 🎒" }),
    editStructure: editStructure(CHANGE_AFTER_AN_EMOJI, EXERCISES, {
      kind: "insert-week",
      at: 2,
      name: "Peak",
      days: ["Carry"],
    }),
    format: format("#Base 🏔\n\n\n##Carry\n  Sandbag Walk/1x20"),
    writeBack: writeBack(CHANGE_AFTER_AN_EMOJI, EXERCISES, WORKOUT),
    typeError: typeErrorOf(() => resolve(EXERCISE_NOT_IN_THE_LIST, { exercises: [7 as never] })),
  };
}

function typeErrorOf(call: () => void): string | null {
  try {
    call();
    return null;
  } catch (error) {
    return error instanceof TypeError ? error.message : `not a TypeError: ${error}`;
  }
}
