//! Saved Array and TypedArray callables and a bound Uint8Array across await.

pub const SETUP: &str = r#"
    let finish, text;
    const gate = new Promise(resolve => { finish = resolve; });
    const peer = new Compartment();
    globalThis.saved = Array.prototype.toString;
    const bytes = new Uint8Array([1, 2, 3]);
    const join = bytes.join.bind(bytes);
    const receiver = { get join() {
        return function () { return this === receiver ? bytes : null; };
    }};
    async function run() {
        await gate;
        if (saved !== bytes.toString || saved !== peer.globalThis.Array.prototype.toString ||
            saved.call(receiver) !== bytes) throw 1;
        text = join({ toString() { bytes[1] = 42; return ':'; } });
        if (text !== '1:42:3' || String([1, 2]) !== '1,2' || saved.call(bytes) !== '1,42,3') throw 2;
        out(114);
    }
    run();
    out(113);
"#;

pub const SETTLE: &str = "finish(42);";

pub const VERIFY: &str =
    "out(text === '1:42:3' && saved === bytes.toString && join('') === '1423' ? 115 : 99);";

pub const CONSUMER_SETUP: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    globalThis.saved = Array.prototype.toString;
    const bytes = new Uint8Array([3, 4]);
    const join = bytes.join.bind(bytes);
    async function run() {
        const value = await gate;
        if (saved !== bytes.toString || saved.call(bytes) !== '3,4' ||
            join({ toString() { bytes[0] = value; return '-'; } }) !== '42-4' ||
            [bytes, 7].toString() !== '42,4,7') throw 3;
        emit(new Uint8Array([value]));
    }
    run();
"#;
