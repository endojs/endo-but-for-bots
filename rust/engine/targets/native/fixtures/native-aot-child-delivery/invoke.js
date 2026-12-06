"use strict";

const child = globalThis.child1;
const first = globalThis.first;
const second = globalThis.second;
const alias = globalThis.alias;
const firstRead = first.read;
const secondRead = second.read;
const ids = new Uint8Array(4);
ids[0] = alias === first.bump ? 1 : 0;
ids[1] = first.bump !== second.bump ? 1 : 0;
ids[2] = firstRead !== secondRead ? 1 : 0;
ids[3] = alias.toString() === "function () { [native code] }" ? 1 : 0;
emit(ids);
const values = new Uint8Array(11);
values[0] = child.evaluate("globalThis.home;");
values[1] = firstRead();
values[2] = secondRead();
values[3] = alias();
values[4] = firstRead();
values[5] = secondRead();
values[6] = second.bump();
values[7] = child.evaluate('"use strict"; shadow = shadow + 1; shadow;');
values[8] = child.globalThis.shadow;
values[9] = globalThis.home;
try {
  globalThis.child2.evaluate("globalThis.home;");
} catch (error) {
  values[10] = error.name === "EvalError" && error.message === "source not admitted" ? 1 : 0;
}
emit(values);
