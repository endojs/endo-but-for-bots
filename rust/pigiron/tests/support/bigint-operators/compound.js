// @ts-check
var reply;
let stored = -3n;
let trace = '';
let passed = false;
const gate = new Promise(resolve => {
  reply = resolve;
});
const holder = {
  get value() {
    trace += 'get;';
    return stored;
  },
  set value(value) {
    trace += 'set;';
    stored = value;
  },
};
const replacement = { value: 99n };
let active = holder;
const key = {
  [Symbol.toPrimitive](hint) {
    trace += 'key:' + hint + ';';
    return 'value';
  },
};
function choose() {
  trace += 'base;';
  return active;
}
async function run() {
  const result = (choose()[key] **= BigInt(await gate) - 39n);
  if (
    result !== -27n ||
    stored !== -27n ||
    replacement.value !== 99n ||
    trace !== 'base;key:string;get;set;' ||
    ~0n !== -1n ||
    -257n >> 8n !== -2n ||
    1n >> -9n !== 512n ||
    (6n & 3n) !== 2n ||
    (6n | 3n) !== 7n ||
    (6n ^ 3n) !== 5n
  )
    throw 1;
  passed = true;
  emit(new Uint8Array([42]));
}
run();
active = replacement;
