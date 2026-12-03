//! Mixed BigInt comparisons and saved coercion hooks across checkpoint transfer.

pub const BUDGET: u64 = 100_000;

pub const SETUP: &str = r#"
    let finish, trace = '', passed = false;
    const gate = new Promise(resolve => { finish = resolve; });
    const big = 9007199254740993n;
    const left = Object(big);
    const right = Object(big);
    const saved = BigInt.prototype.valueOf;
    globalThis.alias = left;
    left[Symbol.toPrimitive] = hint => {
        trace += 'L:' + hint + ';';
        out(120);
        return saved.call(left);
    };
    right[Symbol.toPrimitive] = hint => {
        trace += 'R:' + hint + ';';
        return '9007199254740992';
    };
    async function run() {
        const answer = await gate;
        if (answer !== 42 || left !== alias || left === right ||
            !(left > right) || trace !== 'L:number;R:number;' ||
            !(big > 9007199254740992) || !(big <= '9007199254740993') ||
            big == 9007199254740992 || !(big == '9007199254740993') ||
            !(1n == true) || 1n === 1 || !(big < Infinity) ||
            big <= 'invalid' || big >= NaN) throw 1;
        passed = true;
        out(121);
    }
    run();
    out(119);
"#;

pub const SETTLE: &str = "finish(42);";
pub const VERIFY: &str =
    "out(passed && alias === left && saved.call(alias) === big && trace === 'L:number;R:number;' ? 122 : 99);";

pub const CONSUMER_SETUP: &str = r#"
    var reply;
    let trace = '';
    const gate = new Promise(resolve => { reply = resolve; });
    const wrapped = Object(9007199254740993n);
    const distinct = Object(9007199254740993n);
    const saved = BigInt.prototype.valueOf;
    wrapped[Symbol.toPrimitive] = hint => {
        trace += 'wrapper:' + hint + ';';
        return saved.call(wrapped);
    };
    const bound = function (hint) {
        trace += 'text:' + hint + ';';
        return '9007199254740992';
    }.bind(undefined);
    distinct[Symbol.toPrimitive] = bound;
    async function run() {
        const answer = await gate;
        if (wrapped === distinct || !(wrapped > distinct) ||
            !('9007199254740993' == wrapped) ||
            trace !== 'wrapper:number;text:number;wrapper:default;' ||
            !(BigInt(answer) == answer) ||
            !(BigInt(answer) > '41') || !(BigInt(answer) < 42.5)) throw 1;
        emit(new Uint8Array([answer]));
    }
    run();
"#;
