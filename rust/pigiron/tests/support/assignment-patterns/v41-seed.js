let release;
const gate = new Promise(resolve => { release = resolve; });
async function* sequence() { yield gate; return 9; }
const selected = sequence();
selected.next().then(r => out(new Uint8Array([r.value, r.done ? 1 : 0])));
selected.next().then(r => out(new Uint8Array([r.value, r.done ? 1 : 0])));
