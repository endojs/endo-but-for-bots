"use strict";

let touches = 0;
const receiver = () => {
  touches = touches + 1;
  return globalThis.child1;
};
const argument = () => {
  touches = touches + 1;
  return "globalThis.homE;";
};
const values = new Uint8Array(9);
try {
  receiver().evaluate(argument());
} catch (error) {
  values[0] = error.name === "EvalError" && error.message === "source not admitted" ? 1 : 0;
}
values[1] = touches;
const nonString = { toString: argument };
try {
  globalThis.child1.evaluate(nonString);
} catch (error) {
  values[2] = error.name === "TypeError" ? 1 : 0;
}
values[3] = touches;
try {
  eval("globalThis.home;");
} catch (error) {
  values[4] = error.name === "EvalError" ? 1 : 0;
}
const indirect = eval;
try {
  indirect("globalThis.home;");
} catch (error) {
  values[5] = error.name === "EvalError" ? 1 : 0;
}
values[6] = eval(nonString) === nonString && indirect(nonString) === nonString ? 1 : 0;
try {
  Function(nonString);
} catch (error) {
  values[7] = error.name === "TypeError" && error.message === "secure mode" ? 1 : 0;
}
values[8] = touches;
emit(values);
