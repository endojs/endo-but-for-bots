var reply;
const gate = new Promise(resolve => { reply = resolve; });
let converted = 0;
let complete;
async function build(x) {
    const saved = arguments;
    class Base {
        constructor(n) { this.n = n; }
    }
    class Old extends Base {
        [((converted += 1), "first")]() { return this.n; }
        [await gate]() { return saved[0] + this.n; }
    }
    complete = Old;
    const instance = new Old(6);
    out(new Uint8Array([converted, instance.first(), instance[29](), complete === Old]));
}
build(13);
