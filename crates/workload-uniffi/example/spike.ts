import init, { parse, resolve, type ExerciseList } from "workload-uniffi";

const ERROR_AFTER_AN_EMOJI = `# Base
## Carry
Sandbag Walk 🎒 / 3xx
`;

const EXERCISE_NOT_IN_THE_LIST = `# Base
## Carry
Sandbag Walk / 2x20 30kg
Rope Row / 3x8
`;

const EXERCISES: ExerciseList = { exercises: [{ name: "Sandbag Walk", equipment: "sandbag" }] };

export type Spike = Awaited<ReturnType<typeof run>>;

export async function run(platform: string, wasm?: Parameters<typeof init>[0]) {
  await init(wasm);
  return {
    platform,
    parse: parse(ERROR_AFTER_AN_EMOJI),
    resolve: resolve(EXERCISE_NOT_IN_THE_LIST, EXERCISES),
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
