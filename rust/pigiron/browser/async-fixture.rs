pub(super) const SETUP: &str = "
    out(typeof indexedDB === 'undefined' && typeof fetch === 'undefined' &&
        typeof Date === 'undefined' && typeof setTimeout === 'undefined' ? 10 : 99);
    let release;
    let gate = new Promise(function (resolve) { release = resolve; });
    let owner = { base: 20 };
    let bytes = new Uint8Array([0, 5, 0]);
    let left = bytes.subarray(0, 2);
    let right = bytes.subarray(1, 3);
    let change;
    let inspect;
    let start = function () {
        let captured = 30;
        change = function (n) { captured = n; };
        async function retained(value) {
            let argumentObject = arguments;
            value = 99;
            {
                let local = this;
                let before = left;
                let alias = right;
                let answer = (out(1), local.base) + await gate;
                out(2);
                before[1] = captured;
                out(local === owner && this === owner && arguments === argumentObject &&
                    arguments[0] === 7 && value === 99 && before === left &&
                    alias === right && alias[0] === captured ? answer : 99);
                return alias;
            }
        }
        owner.run = retained;
        inspect = function () { return captured; };
        return owner.run(7);
    };
    let result = start();
    result.then(function (view) { out(view === right ? view[0] : 99); });
";

pub(super) const SETTLE: &str =
    "change(40); release(3); gate.then(function () { out(11); }); out(9);";
pub(super) const VERIFY: &str = "
    release(99);
    out(inspect() === 40 && left[1] === 40 && owner.run.name === 'retained' &&
        owner.run.length === 1 ? 5 : 99);
    result.then(function (view) { out(view === right ? 6 : 99); });
";
