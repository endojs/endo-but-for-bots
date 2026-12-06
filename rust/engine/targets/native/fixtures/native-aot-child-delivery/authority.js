"use strict";

const values = new Uint8Array(11);
const child = globalThis.child1;
try {
  child.evaluate("globalThis.homE;");
} catch (error) {
  values[0] = error.name === "EvalError" && error.message === "source not admitted" ? 1 : 0;
}
let touches = 0;
const arg = () => {
  touches = touches + 1;
  return "globalThis.home;";
};
try {
  child.evaluate.call({}, arg());
} catch (error) {
  values[1] = error.name === "TypeError" ? 1 : 0;
}
values[2] = touches;
values[3] = child.evaluate(arg());
const nonString = { toString: arg };
const inert = (ctor, index) => {
  try {
    ctor(nonString);
  } catch (error) {
    values[index] = error.name === "TypeError" && error.message === "secure mode" ? 1 : 0;
  }
};
inert((function () {}).constructor, 4);
inert((function* () {}).constructor, 5);
inert((async function () {}).constructor, 6);
inert((async function* () {}).constructor, 7);
values[8] = touches;
try {
  Function(nonString);
} catch (error) {
  values[9] = error.name === "EvalError" && error.message === "source not admitted" ? 1 : 0;
}
values[10] = touches;
emit(values);
