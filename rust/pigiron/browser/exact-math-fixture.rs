pub(super) const SETUP: &str = "
    let release;
    const gate = new Promise(resolve => { release = resolve; });
    const saved = { math: Math, half: Math.f16round, root: Math.sqrt };
    const tie = 1 + 1 / 2048;
    const input = { valueOf() { out(this === input ? 172 : 99); return tie + 1 / 33554432; } };
    const tiny = { valueOf() { out(this === tiny ? 173 : 99); return 5e-324; } };
    const rounded = saved.half.bind(null, input);
    async function task() {
        const half = saved.half, root = saved.root;
        await gate;
        const higher = rounded();
        const smallest = root(tiny);
        out(saved.math === Math && half === Math.f16round && root === Math.sqrt
            && higher === 1 + 1 / 1024 && half(tie) === 1
            && 1 / half(-1 / 33554432) === -Infinity
            && smallest === 2.2227587494850775e-162 && 1 / root(-0) === -Infinity
            ? 174 : 99);
    }
    task();
    out(170);
";

pub(super) const SETTLE: &str = "release(); out(171);";

pub(super) const VERIFY: &str = "
    const method = Object.getOwnPropertyDescriptor(saved.math, 'f16round');
    out(method.value === saved.half && !method.writable && !method.enumerable
        && !method.configurable && typeof saved.math.random === 'undefined'
        && rounded.name === 'bound f16round'
        ? 175 : 99);
";
