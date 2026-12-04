// @ts-check
'use strict';
function check(value) {
  if (!value) throw new Error('Object enumeration value mismatch');
}
function entries(target, names, values) {
  const a = Object.entries(target);
  const b = Object.values(target);
  check(a.length === names.length && a.length === b.length);
  for (let n = 0; n < a.length; n++) {
    check(a[n][0] === names[n] && a[n][1] === values[n] && b[n] === values[n]);
  }
}
const stored = {};
const sparse = [];
sparse[47381] = stored;
sparse[2] = undefined;
sparse.tail = -5;
entries(sparse, ['2','47381','tail'], [undefined,stored,-5]);
const buffer = new ArrayBuffer(8);
const all = new Uint8Array(buffer);
all[1] = 19;
all[2] = 31;
all[3] = 43;
const view = new Uint8Array(buffer, 2, 2);
view.x = stored;
entries(view, ['0','1','x'], [31,43,stored]);
entries('a\ud800b\udfff', ['0','1','2','3'], ['a','\ud800','b','\udfff']);
function viaArguments(a, b) { entries(arguments, ['0','1'], [a,b]); }
viaArguments(stored, undefined);
entries(12, [], []);
entries(false, [], []);
entries(Symbol('empty'), [], []);
entries(3n, [], []);
for (const method of [Object.entries,Object.values]) {
  check(method({}) !== method({}));
  for (const input of [undefined,null]) {
    let rejected = false;
    try { method(input); } catch (e) { rejected = e instanceof TypeError; }
    check(rejected);
  }
}
true;
