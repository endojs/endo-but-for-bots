var reply;
const gate = new Promise(resolve => { reply = resolve; });
const symbol = Symbol('saved');
let conversions = 0;
const key = { toString() { conversions++; return 'slot'; } };
const original = { marker: 3 };
let current = original;
async function assign() {
    const n = current[key] ??= await gate;
    out(new Uint8Array([n, original?.slot, conversions, current.slot === undefined]));
}
assign();
current = { [symbol]: original };
