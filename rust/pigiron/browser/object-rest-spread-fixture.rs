pub(super) const SETUP: &str = "
    const alias = {};
    const prototype = { inherited: 1 };
    const source = {};
    let release, saved, calls = 0;
    const gate = new Promise(resolve => { release = resolve; });
    Object.defineProperty(source, 'first', {
        enumerable: true,
        get: function () {
            calls++;
            delete source.stale;
            Object.defineProperty(source, 'visible', { enumerable: true });
            source.added = 8;
            out(this === source ? 150 : 99);
            return alias;
        }
    });
    source.stale = 2;
    Object.defineProperty(source, 'visible', { value: 3, configurable: true });
    Object.defineProperty(source, '__proto__', { value: alias, enumerable: true });
    const lateSource = {};
    Object.defineProperty(lateSource, 'last', {
        enumerable: true,
        get: function () { out(this === lateSource && alias.flag === 17 ? 153 : 99); return alias; }
    });
    async function work() {
        saved = { __proto__: prototype, ...source, waited: await gate, ...lateSource };
        out(saved.first === saved.last && saved.first === alias && calls === 1
            && !('stale' in saved) && !('added' in saved) && saved.visible === 3
            && saved.waited === 9 ? 154 : 99);
    }
    work();
";

pub(super) const SETTLE: &str = "
    alias.flag = 17;
    release(9);
    out(152);
";

pub(super) const VERIFY: &str = "
    const data = Object.getOwnPropertyDescriptor(saved, '__proto__');
    out(Object.getPrototypeOf(saved) === prototype && saved.__proto__ === alias
        && data.value === alias && data.writable && data.enumerable && data.configurable
        && saved.last.flag === 17
        && Object.getOwnPropertyNames(saved).join(',') === 'first,visible,__proto__,waited,last'
        ? 155 : 99);
";
