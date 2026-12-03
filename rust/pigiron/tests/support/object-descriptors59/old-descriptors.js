// @ts-check
'use strict';
emit(new Uint8Array([59, 0]));
let calls = 0;
function getter() {
  calls += 1;
  return 42;
}
const source = Object.create(null);
Object.defineProperty(source, 'data', {
  value: 7,
  writable: true,
  enumerable: false,
  configurable: true,
});
Object.defineProperty(source, 'accessor', {
  get: getter,
  enumerable: true,
  configurable: false,
});
const data = Object.getOwnPropertyDescriptor(source, 'data');
const accessor = Object.getOwnPropertyDescriptor(source, 'accessor');
const oldDataOrder = Reflect.ownKeys(data).join(',');
const oldAccessorOrder = Reflect.ownKeys(accessor).join(',');
let unreadable = false;
let undefinable = false;
try {
  Object.getOwnPropertyDescriptors(source);
} catch (error) {
  unreadable = error instanceof TypeError;
}
try {
  Object.defineProperties({}, { data: data });
} catch (error) {
  undefinable = error instanceof TypeError;
}
if (
  typeof globalThis.discardedDescriptorProbe !== 'undefined' ||
  calls !== 0 ||
  Object.getPrototypeOf(source) !== null ||
  data.value !== 7 ||
  data.writable !== true ||
  data.enumerable !== false ||
  data.configurable !== true ||
  accessor.get !== getter ||
  accessor.set !== undefined ||
  accessor.enumerable !== true ||
  accessor.configurable !== false ||
  oldDataOrder !== 'enumerable,configurable,writable,value' ||
  oldAccessorOrder !== 'enumerable,configurable,get,set' ||
  typeof Object.getOwnPropertyDescriptors !== 'undefined' ||
  typeof Object.defineProperties !== 'undefined' ||
  !unreadable ||
  !undefinable
) {
  throw 1;
}
emit(new Uint8Array([59, 1]));
true;
