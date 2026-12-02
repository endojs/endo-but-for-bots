pub(super) const SETUP: &str = "
    let marker = { number: 10 };
    let owner = {};
    let original = owner;
    let release;
    let gate = new Promise(resolve => { release = resolve; });
    owner.method = function (first, entries, last) {
        let slot = Object.getOwnPropertyDescriptor(entries, '2');
        out(this === original && first === marker && first.number === 19
            && entries.length === 5 && !(0 in entries) && !(4 in entries)
            && (1 in entries) && slot.value === undefined
            && slot.writable && slot.enumerable && slot.configurable
            ? 143 : 99);
        return first.number + entries[1] + entries[3] + last;
    };
    async function task() {
        let value = owner.method(...[marker], [, ...[20, undefined], await gate,,], 30);
        out(value);
    }
    task();
    out(140);
";

pub(super) const SETTLE: &str = "
    owner.method = function () { out(99); };
    owner = {};
    marker.number = 19;
    release(40);
    out(142);
";

pub(super) const VERIFY: &str = "
    out(owner !== original && marker.number === 19 ? 144 : 99);
";
