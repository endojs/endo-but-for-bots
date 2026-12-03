let ready, closes = 0;
const pending = new Promise(yes => { ready = yes; });
const iterable = {
    [Symbol.asyncIterator]() { return this; },
    next() { return pending; },
    return() { closes++; return {}; },
};
async function run() {
    for await (const item of iterable) {
        out(new Uint8Array([item]));
        break;
    }
    out(new Uint8Array([closes]));
}
run();
