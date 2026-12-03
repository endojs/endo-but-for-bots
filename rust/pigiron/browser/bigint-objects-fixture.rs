//! Canonical primitive and wrapper identities through native and browser transfer.

pub const BUDGET: u64 = 100_000;

pub const SETUP: &str = r#"
    let finish, text;
    const gate = new Promise(resolve => { finish = resolve; });
    const peer = new Compartment();
    let digits = 'ffffffff';
    for (let i = 0; i < 7; i++) digits = digits + digits;
    const wide = BigInt('0x' + digits);
    const wrapper = Object(wide);
    const another = Object(wide);
    const zero = Object(0n);
    const saved = BigInt.prototype.valueOf;
    const bound = BigInt.prototype.toString.bind(wrapper, 16);
    globalThis.alias = wrapper;
    async function run() {
        const reply = await gate;
        if (wrapper === another || wrapper !== alias || saved.call(zero) !== 0n ||
            peer.globalThis.BigInt.prototype.valueOf !== saved ||
            saved.call(another) !== wide || BigInt.asUintN(8, wide) !== 255n ||
            Number(BigInt(reply)) !== 42) throw 1;
        text = bound();
        if (text !== digits) throw 2;
        out(117);
    }
    run();
    out(116);
"#;

pub const SETTLE: &str = "finish(42);";
pub const VERIFY: &str =
    "out(text === digits && bound() === digits && saved.call(alias) === wide ? 118 : 99);";

pub const CONSUMER_SETUP: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    const value = BigInt('0x20000000000001');
    const wrapped = Object(value);
    const other = Object(value);
    const get = BigInt.prototype.valueOf.bind(wrapped);
    const text = BigInt.prototype.toString.bind(other, 16);
    async function run() {
        const answer = await gate;
        if (other === wrapped || get() !== value || text() !== '20000000000001' ||
            Number(wrapped) !== 9007199254740992 || BigInt.asIntN(8, 255n) !== -1n ||
            BigInt(answer) !== 42n) throw 1;
        emit(new Uint8Array([answer]));
    }
    run();
"#;
