"use strict";

globalThis.child1 = new Compartment({ globals: { home: 7 } });
globalThis.child2 = new Compartment({ globals: { home: 90 } });
const source = "globalThis.home;";
const values = new Uint8Array(2);
values[0] = globalThis.child1.evaluate(source);
values[1] = globalThis.child2.evaluate(source);
emit(values);
