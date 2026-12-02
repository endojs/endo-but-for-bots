// The six awaits are pending when the setup delivery publishes.
pub(super) const SETUP: &str = "
    function word(x) {
        const unsigned = x < 0 ? x + 4294967296 : x;
        emit(new Uint8Array([
            Math.floor(unsigned / 16777216), Math.floor(unsigned / 65536) % 256,
            Math.floor(unsigned / 256) % 256, unsigned % 256,
        ]));
    }
    const unrelated = [];
    for (let i = 0; i < 128; i++) {
        unrelated[i] = { unrelatedPayload: i };
    }
    let resolveRight, resolveKey, rejectRight;
    const right = new Promise(resolve => { resolveRight = resolve; });
    const keyReady = new Promise(resolve => { resolveKey = resolve; });
    const failure = new Promise((resolve, reject) => { rejectRight = reject; });
    let calls = 0, finished = 0, caught = 0, binaryResult;
    const sym = Symbol('destination');
    const key = { [Symbol.toPrimitive]() { calls++; return calls === 1 ? sym : 'other'; } };
    const obj = { [sym]: -1, other: 7, before: 1073741824 };
    let receiver = obj;
    const oldBase = { get field() { return -2147483648; }, set field(v) { this.saved = v; } };
    const home = { __proto__: oldBase, async apply() {
        try { word(super.field >>= await right); finished++; }
        finally { out(241); }
    }};
    globalThis.shadow = 5;
    async function member() { word(receiver[key] >>>= await right); finished++; }
    async function globalRef() { shadow ^= await right; finished++; }
    async function binary() { word(binaryResult = obj.before << await right); finished++; }
    async function awaitedKey() { obj[await keyReady] |= 1; finished++; }
    async function rejection() {
        try { obj.other &= await failure; }
        catch (reason) { caught = reason; finished++; }
        finally { out(242); }
    }
    member(); home.apply(); globalRef(); binary(); awaitedKey(); rejection();
    out(calls === 1 && finished === 0 ? 240 : 99);
";
pub(super) const SETTLE: &str = "
    let shadow = 11;
    obj[sym] = 40; obj.before = 6;
    receiver = { [sym]: 60 };
    key[Symbol.toPrimitive] = function () { calls++; return 'other'; };
    Object.setPrototypeOf(home, { set field(v) { throw v; } });
    resolveRight(1); resolveKey('before'); rejectRight(13);
";
pub(super) const VERIFY: &str = "
    out(finished === 6 && calls === 1 && caught === 13 && obj.other === 7
        && obj[sym] === 2147483647 && receiver[sym] === 60 && home.saved === -1073741824
        && binaryResult === -2147483648 && shadow === 4 && globalThis.shadow === 5 && obj.before === 7 ? 243 : 99);
    word(-1 >>> 0); word(1 << -1); word(-2147483648 >> 33);
    word(~4294967296); word(2 ** 84 >> 32); word((2 ** 83 + 2 ** 31) >>> 32);
    out(1 / (-0 >>> 0) === Infinity && -1 >>> 0 === 4294967295
        && 1 << -1 === -2147483648 && Math.pow(2, 8) === 256 ? 244 : 99);
";
