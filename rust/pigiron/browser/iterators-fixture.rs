pub(super) const SETUP: &str = "
    var released = false;
    var settle;
    var pending = new Promise(resolve => { settle = resolve; });
    Promise.all([pending, Promise.resolve(7)]).then(values => {
        released = values.length === 2 && values[0] === 6 && values[1] === 7;
        out(released ? 30 : 99);
    });
    var numbers = [4, 5];
    var cursor = numbers.entries();
    var first = cursor.next().value;
    out(!released && first[0] === 0 && first[1] === 4 ? 27 : 99);
    var nextReads = 0;
    var pos = 0;
    var saved = {};
    Object.defineProperty(saved, 'next', {configurable: true, get: function () {
        ++nextReads;
        return function () { return ++pos <= 2 ? {value: pos} : {done: true}; };
    }});
    var input = {};
    input[Symbol.iterator] = function () { return saved; };
    async function traverse() {
        for (const part of input) {
            if (part === 1) await pending;
            out(part + 31);
        }
    }
    traverse();
";

pub(super) const SETTLE: &str = "
    numbers[1] = 9;
    var second = cursor.next();
    out(!second.done && second.value[0] === 1 && second.value[1] === 9 ? 28 : 99);
    Object.defineProperty(saved, 'next', {value: function () { throw 99; }});
    settle(6);
    out(!released ? 29 : 99);
";

pub(super) const VERIFY: &str = "
    var exhausted = cursor.next();
    numbers[2] = 11;
    out(nextReads === 1 && pos === 3 && released && exhausted.done && exhausted.value === undefined &&
        cursor.next().done && numbers.values === numbers[Symbol.iterator] ? 31 : 99);
";
