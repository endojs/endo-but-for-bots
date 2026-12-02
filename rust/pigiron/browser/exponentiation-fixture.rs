// A consumer may checkpoint each quiescent delivery with all six awaits pending.
pub(super) const SETUP: &str = "
    const unrelated = [];
    for (let i = 0; i < 128; i++) {
        unrelated[i] = { unrelatedPayload: i };
    }
    let resolveRight, resolveKey, rejectRight;
    const right = new Promise(resolve => { resolveRight = resolve; });
    const keyReady = new Promise(resolve => { resolveKey = resolve; });
    const failure = new Promise((resolve, reject) => { rejectRight = reject; });
    let calls = 0, finished = 0;
    const sym = Symbol('destination');
    const key = { [Symbol.toPrimitive]() { calls++; return calls === 1 ? sym : 'other'; } };
    const obj = { [sym]: 3, other: 7, before: 2 };
    let receiver = obj;
    let caught = 0;
    const oldBase = { get field() { return 4; }, set field(v) { this.saved = v; } };
    const home = { __proto__: oldBase, async apply() {
        try { out((super.field **= await right) === 16 ? 232 : 99); finished++; }
        finally { out(233); }
    }};
    const alias = Math.pow;
    const bound = alias.bind(null, 2);
    globalThis.shadow = 5;
    async function member() {
        out((receiver[key] **= await right) === 9 ? 231 : 99);
        finished++;
    }
    async function globalRef() { shadow **= await right; finished++; }
    async function binary() {
        const base = obj.before;
        out((base ** await right) === 4 ? 234 : 99);
        finished++;
    }
    async function awaitedKey() { obj[await keyReady] **= 2; finished++; }
    async function rejection() {
        try { obj.other **= await failure; }
        catch (reason) { caught = reason; finished++; }
    }
    member(); home.apply(); globalRef(); binary(); awaitedKey(); rejection();
    out(calls === 1 && finished === 0 ? 230 : 99);
";
pub(super) const SETTLE: &str = "
    let shadow = 11;
    obj[sym] = 40; obj.before = 6;
    receiver = { [sym]: 60 };
    key[Symbol.toPrimitive] = function () { calls++; return 'other'; };
    Object.setPrototypeOf(home, { set field(v) { throw v; } });
    resolveRight(2); resolveKey('before'); rejectRight(13);
";
pub(super) const VERIFY: &str = "
    out(finished === 6 && calls === 1 && caught === 13 && obj.other === 7
        && obj[sym] === 9 && receiver[sym] === 60 && home.saved === 16 && shadow === 25
        && globalThis.shadow === 5 && obj.before === 36 ? 235 : 99);
    out(alias === Math.pow && bound(10) === 1024
        && 1 / alias(-0, 3) === -Infinity ? 236 : 99);
";
