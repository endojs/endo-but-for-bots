pub(super) const SETUP: &str = "
    let release, saved;
    const gate = new Promise(resolve => { release = resolve; });
    const receiver = { marker: 7, value: 0 };
    const original = {
        get entry() { out(this === receiver ? 161 : 99); return this.marker; },
        set entry(value) { out(this === receiver ? 163 : 99); this.value = value; }
    };
    const changed = {
        get entry() { out(this === receiver ? 164 : 99); return this.value + 20; }
    };
    const key = {
        [Symbol.toPrimitive]() { out(160); return 'entry'; }
    };
    const home = {
        __proto__: original,
        async run() {
            saved = () => super.entry;
            const result = super[key] += await gate;
            const throughArrow = saved.call({});
            const later = super.entry;
            out(result === 12 && throughArrow === 32 && later === 32 ? 165 : 99);
        }
    };
    home.run.call(receiver);
";

pub(super) const SETTLE: &str = "
    Object.setPrototypeOf(home, changed);
    release(5);
    out(162);
";

pub(super) const VERIFY: &str = "
    out(saved.call(null) === 32 && receiver.value === 12 ? 166 : 99);
";
