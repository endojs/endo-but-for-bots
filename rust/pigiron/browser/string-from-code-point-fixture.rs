//! Exercise saved String.fromCodePoint references across browser deliveries.

pub const SETUP: &str = r#"
    let finish, result;
    const gate = new Promise(resolve => { finish = resolve; });
    globalThis.saved = String.fromCodePoint;
    const bound = saved.bind(null, 0xd800, 65);
    const peer = new Compartment();
    let trace = '';
    const first = {
        get [Symbol.toPrimitive]() {
            trace += 'G';
            return function (hint) {
                if (this !== first || hint !== 'number') throw 1;
                trace += 'A';
                return 0x10000;
            };
        },
    };
    const second = { valueOf() { trace += 'B'; return 0xdfff; } };
    async function resume() {
        await gate;
        if (saved !== String.fromCodePoint || saved !== peer.globalThis.String.fromCodePoint ||
            bound(0x10ffff) !== '\ud800A\udbff\udfff') throw 2;
        result = Reflect.apply(saved, null, [first, second]);
        if (result !== '\ud800\udc00\udfff' || trace !== 'GAB' ||
            result.charCodeAt(2) !== 0xdfff) throw 3;
        out(111);
    }
    resume();
    out(result === undefined && trace === '' ? 110 : 99);
"#;

pub const SETTLE: &str = "finish(42);";

pub const VERIFY: &str = r#"
    out(result === '\ud800\udc00\udfff' && trace === 'GAB' &&
        saved === String.fromCodePoint && bound(0x10ffff) === '\ud800A\udbff\udfff' ? 112 : 99);
"#;

pub const CONSUMER_SETUP: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    globalThis.saved = String.fromCodePoint;
    const peer = new Compartment();
    const bound = saved.bind(undefined, 0xdfff, 65);
    let trace = '';
    const last = { valueOf() { trace += 'B'; return -0; } };
    const first = {
        [Symbol.toPrimitive](hint) {
            if (this !== first || hint !== 'number') throw 1;
            trace += 'A';
            if (saved(0x1f600) !== '\ud83d\ude00') throw 2;
            return 0x10ffff;
        },
    };
    async function resume() {
        const value = await gate;
        if (saved !== String.fromCodePoint || saved !== peer.globalThis.String.fromCodePoint ||
            bound(0xd800) !== '\udfffA\ud800') throw 3;
        const text = saved.call(null, first, last, 0xd800);
        if (text !== '\udbff\udfff\0\ud800' || trace !== 'AB') throw 4;
        emit(new Uint8Array([value, text.length, text.charCodeAt(2), trace.length]));
    }
    resume();
"#;
