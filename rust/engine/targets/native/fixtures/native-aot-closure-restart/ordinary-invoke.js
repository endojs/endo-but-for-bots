"use strict";

const first = globalThis.restartFirst;
const second = globalThis.restartSecond;
const alias = globalThis.restartAlias;
const identity = new Uint8Array(4);
identity[0] = alias === first.bump ? 1 : 0;
identity[1] = first.bump !== second.bump ? 1 : 0;
identity[2] = first.read !== second.read ? 1 : 0;
identity[3] = first.bump !== first.read ? 1 : 0;
emit(identity);

const firstRead = first.read;
const secondRead = second.read;
const values = new Uint8Array(8);
values[0] = firstRead();
values[1] = secondRead();
values[2] = alias();
values[3] = firstRead();
values[4] = secondRead();
values[5] = second.bump();
globalThis.restartHome = 43;
values[6] = firstRead();
values[7] = secondRead();
emit(values);
