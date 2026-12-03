//! Sparse byte view and suspended reaction shared by the base and consumer handoffs.

macro_rules! guest {
    () => {
        r#"
        var reply;
        const buffer = new ArrayBuffer(104857600);
        const whole = new Uint8Array(buffer);
        const edge = new Uint8Array(buffer, 4095, 2);
        const last = whole.subarray(whole.length - 1);
        whole[4095] = 17;
        edge[1] = 23;
        last[0] = 31;
        const wide = 1208925819614629174706183n;
        const selected = new Map([[wide, wide + 1n]]);
        whole.child = { wide, method: Array.prototype.some };
        const original = harden(whole);
        let settled = false;
        function consistent(mark) {
            return whole === original && whole.buffer === edge.buffer && last.buffer === buffer
                && whole.length === 104857600 && edge.byteOffset === 4095 && last.length === 1
                && edge[0] === 17 && whole[4096] === mark && whole[8000000] === 0
                && whole[104857599] === 31 && Object.isFrozen(whole.child)
                && selected.get(whole.child.wide) === wide + 1n
                && whole.child.method === Array.prototype.some
                && whole.child.method.call([mark], value => value === whole[4096]);
        }
        async function watch(code) {
            const saved = edge;
            const value = await new Promise(resolve => { reply = resolve; });
            const valid = !settled && saved === edge && consistent(23) && value === 42;
            saved[1] = value;
            settled = true;
            emit(new Uint8Array([valid && consistent(42) ? code : 99]));
        }
    "#
    };
}

pub const SETUP: &str = concat!(guest!(), "watch(97); out(consistent(23) ? 96 : 99);");
pub const CONSUMER_SETUP: &str = concat!(guest!(), "watch(96);");
pub const SETTLE: &str = "reply(42);";
pub const VERIFY: &str = "out(settled && consistent(42) ? 98 : 99);";
pub const SETUP_BUDGET: u64 = 2_000_000;
