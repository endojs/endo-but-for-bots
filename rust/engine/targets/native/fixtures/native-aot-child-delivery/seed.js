"use strict";

globalThis.home = 40;
globalThis.child1 = new Compartment({
  globals: { home: 7, shadow: 90 },
  globalLexicals: { shadow: 11 },
});
globalThis.child2 = new Compartment({ globals: { home: 90 } });
const source = "globalThis.home;";
const values = new Uint8Array(8);
values[0] = globalThis.child1.evaluate(source);
try {
  globalThis.child2.evaluate(source);
} catch (error) {
  values[1] = error.name === "EvalError" ? 1 : 0;
  values[2] = error.message === "source not admitted" ? 1 : 0;
}
const installed = globalThis.child1.evaluate('"use strict"; var mappedMarker = 1; const make = (initial) => { let cell = initial; return { bump: () => { cell = cell + 1; return cell; }, read: () => globalThis.home + cell }; }; ({ first: make(7), second: make(7) });');
globalThis.first = installed.first;
globalThis.second = installed.second;
globalThis.alias = installed.first.bump;
const descriptor = Object.getOwnPropertyDescriptor(globalThis.child1.globalThis, "mappedMarker");
values[3] = descriptor.configurable ? 0 : 1;
values[4] = globalThis.child1.evaluate('"use strict"; shadow = shadow + 1; shadow;');
values[5] = globalThis.child1.globalThis.shadow;
values[6] = globalThis.home;
values[7] = globalThis.first.bump.toString() === "function () { [native code] }" ? 1 : 0;
emit(values);
