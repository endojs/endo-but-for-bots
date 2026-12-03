// @ts-check
var reply;
const read = Object.getOwnPropertyDescriptor;
const readAll = Object.getOwnPropertyDescriptors;
const define = Object.defineProperty;
const defineAll = Object.defineProperties;
const create = Object.create;
const objectPrototype = Object.prototype;
const functionPrototype = Object.getPrototypeOf(read);
const sourceKey = Symbol('checkpoint');
const prototype = { inherited: 3 };
let trace = '';
let passed = false;
const source = {
  data: 40,
  get accessor() {
    trace += 'unexpected;';
    return 0;
  },
  [sourceKey]: 2,
};
const saved = readAll(source);
const target = create(prototype, { first: { value: 1, enumerable: true } });
const gate = new Promise(resolve => {
  reply = resolve;
});

async function resume() {
  const supplied = await gate;
  const fields = {
    get value() {
      trace += 'value;';
      return supplied;
    },
    get writable() {
      trace += 'writable;';
      return true;
    },
  };
  const map = {
    get result() {
      trace += 'map;';
      return fields;
    },
    [sourceKey]: { value: saved[sourceKey].value },
  };
  const returned = defineAll(target, map);
  const singular = read(target, 'result');
  const all = readAll(target);
  const keys = Reflect.ownKeys(all);
  passed =
    returned === target &&
    define(target, 'added', { value: saved.data.value }) === target &&
    target.added === 40 &&
    target.inherited === 3 &&
    Object.getPrototypeOf(target) === prototype &&
    Object.getPrototypeOf(saved) === objectPrototype &&
    Object.getPrototypeOf(saved.accessor) === objectPrototype &&
    Object.getPrototypeOf(readAll) === functionPrototype &&
    Object.getPrototypeOf(defineAll) === functionPrototype &&
    read === Object.getOwnPropertyDescriptor &&
    readAll === Object.getOwnPropertyDescriptors &&
    read !== readAll &&
    define === Object.defineProperty &&
    defineAll === Object.defineProperties &&
    define !== defineAll &&
    create === Object.create &&
    saved.accessor.get === read(source, 'accessor').get &&
    saved.accessor.set === undefined &&
    singular.value === 42 &&
    singular.writable &&
    !singular.enumerable &&
    !singular.configurable &&
    all.result.value === 42 &&
    all[sourceKey].value === 2 &&
    keys.length === 3 &&
    keys[0] === 'first' &&
    keys[1] === 'result' &&
    keys[2] === sourceKey &&
    trace === 'map;value;writable;';
  if (!passed) throw 1;
  emit(new Uint8Array([42]));
}
resume();
