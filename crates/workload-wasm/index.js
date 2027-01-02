import * as wasm from "./dist/workload_wasm.js";

const NOT_JSON = "null";

let isReady = false;

export default async function init(source) {
  await wasm.default({ module_or_path: source });
  isReady = true;
}

export function parse(text, options) {
  return JSON.parse(rust().parse(checkedText(text), isExtended(options)));
}

export function resolve(text, exercises, options) {
  const ready = rust();
  const args = [checkedText(text), json(exercises), isExtended(options)];
  return JSON.parse(checked(() => ready.resolve(...args)));
}

export function print(piece) {
  return JSON.parse(rust().print(json(piece)));
}

export function editStructure(text, exercises, edit, options) {
  const ready = rust();
  const args = [checkedText(text), json(exercises), json(edit), isExtended(options)];
  return JSON.parse(checked(() => ready.edit_structure(...args)));
}

function rust() {
  if (!isReady) {
    throw new Error("await init() before the first call to parse, resolve, print, or editStructure");
  }
  return wasm;
}

function checkedText(text) {
  if (typeof text !== "string") {
    throw new TypeError(`text: expected a string, found ${kindOf(text)}`);
  }
  return text;
}

function kindOf(value) {
  if (value == null) {
    return "null";
  }
  if (Array.isArray(value)) {
    return "an array";
  }
  return typeof value === "object" ? "an object" : `a ${typeof value}`;
}

function json(value) {
  return JSON.stringify(value) ?? NOT_JSON;
}

function checked(call) {
  try {
    return call();
  } catch (error) {
    throw typeof error === "string" ? new TypeError(error) : error;
  }
}

function isExtended(options) {
  return options?.mode === "extended";
}
