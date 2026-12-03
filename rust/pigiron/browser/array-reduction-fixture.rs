pub const SETUP: &str = "
    let finish, leftResult, rightResult;
    const gate = new Promise(resolve => { finish = resolve; });
    const input = [1, , 3];
    const leftSeed = { number: 0 };
    const rightSeed = { number: 0 };
    function collect(acc, value, index, receiver) {
        if (this !== undefined || receiver !== input || arguments.length !== 4) throw 99;
        if (index === 0 && acc === leftSeed) input[1] = 2;
        if (index === 2 && acc === rightSeed) input[1] = 4;
        acc.number = acc.number * 10 + value;
        return acc;
    }
    const left = Array.prototype.reduce.bind(input, collect, leftSeed);
    const right = Array.prototype.reduceRight;
    async function run() {
        await gate;
        leftResult = left();
        rightResult = right.call(input, collect, rightSeed);
        out(leftResult === leftSeed && leftSeed.number === 123 &&
            rightResult === rightSeed && rightSeed.number === 341 ? 103 : 99);
    }
    run();
    out(leftSeed.number === 0 && rightSeed.number === 0 && !(1 in input) ? 104 : 99);
";

pub const SETTLE: &str = "finish(42);";

pub const VERIFY: &str = "
    out(leftResult === leftSeed && leftSeed.number === 123 &&
        rightResult === rightSeed && rightSeed.number === 341 &&
        input[1] === 4 && right === Array.prototype.reduceRight ? 105 : 99);
";

pub const CONSUMER_SETUP: &str = "
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    const input = [1, , 3];
    const seed = { number: 0 };
    const reduce = Array.prototype.reduce;
    const right = Array.prototype.reduceRight.bind(input, (acc, value, index, receiver) => {
        if (receiver !== input) throw 99;
        if (index === 2) input[1] = 2;
        acc.number = acc.number * 10 + value;
        return acc;
    }, seed);
    gate.then(value => {
        const result = right();
        emit(new Uint8Array([value === 42 && result === seed && seed.number === 321 &&
            reduce.call(input, (acc, item) => acc + item, 0) === 6 ? 106 : 99]));
    });
";
