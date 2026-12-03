var reply;
const gate = new Promise(resolve => { reply = resolve; });
let probe;
async function make() {
    class Base { constructor() { return Map; } }
    class Stamp extends Base {
        get #slot() { return this.#value; }
        [(probe = o => #slot in o, await gate)]() { return 5; }
        #value = 12;
        static read(o) { return o.#slot; }
    }
    const value = new Stamp();
    out(new Uint8Array([value === Map, probe(Map), Stamp.read(Map), Stamp.prototype[29].call(value)]));
}
make();
