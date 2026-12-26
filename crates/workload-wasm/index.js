import * as wasm from "./dist/workload_wasm.js";

const UNUSABLE_LIST = "null";

export default async function init(source) {
  await wasm.default({ module_or_path: source });
}

export function parse(text, options) {
  return JSON.parse(wasm.parse(text, isExtended(options)));
}

export function resolve(text, exercises, options) {
  const list = JSON.stringify(exercises) ?? UNUSABLE_LIST;
  let result;
  try {
    result = wasm.resolve(text, list, isExtended(options));
  } catch (error) {
    throw typeof error === "string" ? new TypeError(error) : error;
  }
  return JSON.parse(result);
}

function isExtended(options) {
  return options?.mode === "extended";
}
