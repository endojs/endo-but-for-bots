pub(super) const SETUP: &str = r#"
    'use strict';
    let ancestor = {drop: 1, shadow: 1, tail: 1};
    let object = Object.create(ancestor);
    object[2] = 1;
    object[1] = 1;
    object.drop = 1;
    object.toggle = 1;
    Object.defineProperty(object, 'shadow', {value: 1});
    Object.defineProperty(object, 'accessor', {enumerable: true, get: function () { out(99); }});
    object[Symbol.iterator] = function () { out(99); };
    let alias = object;
    let sink = {};
    let rhs = 0, targets = 0, closes = 0, body = '';
    let rejectFinally, releaseTarget, releaseFinally;
    let targetGate = new Promise(done => { releaseTarget = done; });
    let finallyGate = new Promise(done => { releaseFinally = done; });
    let rejectGate = new Promise((done, reject) => { rejectFinally = reject; });
    let input = {};
    input[Symbol.iterator] = function () {
            return {
                next: function () { return {value: 1, done: false}; },
                return: function () { closes++; return {}; }
            };
    };
    async function target() {
        for (sink[(targets++, targets === 1 ? await targetGate : 'key')] in (rhs++, alias)) {
            body += sink.key + ',';
        }
        out(body === '1,2,accessor,drop,tail,late,' ? 101 : 99);
    }
    async function protectedBody(gate, marker) {
        try {
            outer: for (const key in (rhs++, object)) {
                if (key !== '1') break;
                for (const value of input) {
                    try {
                        out(value === 1 ? marker : 99);
                        continue outer;
                    } finally {
                        await gate;
                        out(104);
                    }
                }
            }
            out(105);
        } catch (reason) {
            out(reason === 73 ? 106 : 99);
        }
    }
    target();
    protectedBody(finallyGate, 102);
    protectedBody(rejectGate, 103);
    out(rhs === 3 && targets === 1 && closes === 0 && body === '' &&
        sink.key === undefined && alias === object ? 107 : 99);
"#;

pub(super) const SETTLE: &str = r#"
    'use strict';
    out(90);
    delete alias.drop;
    alias.added = 1;
    Object.defineProperty(alias, 'toggle', {enumerable: false});
    delete alias[1];
    alias[1] = 1;
    ancestor.late = 1;
    releaseTarget('key');
    releaseFinally(0);
    rejectFinally(73);
"#;

pub(super) const VERIFY: &str = r#"
    'use strict';
    out(rhs === 3 && targets === 6 && closes === 2 && alias === object &&
        Object.getPrototypeOf(alias) === ancestor && sink.key === 'late' &&
        body === '1,2,accessor,drop,tail,late,' && alias.added === 1 ? 108 : 99);
"#;
