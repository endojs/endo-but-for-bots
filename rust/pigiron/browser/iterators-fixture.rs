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
";

pub(super) const SETTLE: &str = "
    numbers[1] = 9;
    var second = cursor.next();
    out(!second.done && second.value[0] === 1 && second.value[1] === 9 ? 28 : 99);
    settle(6);
    out(!released ? 29 : 99);
";

pub(super) const VERIFY: &str = "
    var exhausted = cursor.next();
    numbers[2] = 11;
    out(released && exhausted.done && exhausted.value === undefined &&
        cursor.next().done && numbers.values === numbers[Symbol.iterator] ? 31 : 99);
";
