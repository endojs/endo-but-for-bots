// @ts-check
"use strict";

function counter() {
  let cell = 0;
  return {
    inc() {
      cell += 1;
      return cell;
    },
    read() {
      return cell;
    },
    home() {
      return globalThis.home;
    },
  };
}

const shared = counter();
const isolated = counter();
let fulfill;
let reject;
let finish;
const gate = new Promise((resolve, fail) => {
  fulfill = resolve;
  reject = fail;
});
const pause = new Promise(resolve => {
  finish = resolve;
});
const result = (async function () {
  try {
    await gate;
    shared.inc();
    emit(new Uint8Array([11]));
    Promise.resolve().then(() => emit(new Uint8Array([14])));
    for (let i = 0; i < 4096; i += 1) {
      globalThis.witness = shared.read();
    }
    return 21;
  } catch (error) {
    shared.inc();
    emit(new Uint8Array([12]));
    Promise.resolve().then(() => emit(new Uint8Array([14])));
    throw error;
  } finally {
    emit(new Uint8Array([13]));
    await pause;
    emit(new Uint8Array([15]));
  }
})();
result.then(
  value => emit(new Uint8Array([value])),
  reason => emit(new Uint8Array([reason])),
);
({ shared, incAlias: shared.inc, isolated, fulfill, reject, finish, result, resultAlias: result });
