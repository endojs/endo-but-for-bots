pub(super) const SETUP: &str = "
    let release, coercions = 0, getterCalls = 0;
    const gate = new Promise(resolve => { release = resolve; });
    const registered = Symbol.for('registry');
    const isolated = Symbol('registry');
    const wrapper = Object(Symbol('wrapper-only'));
    const data = {};
    const hardKey = Symbol('hard');
    const accessKey = Symbol('accessor');
    const hardened = { [hardKey]: data, get [accessKey]() { getterCalls++; return data; } };
    const getter = Object.getOwnPropertyDescriptor(hardened, accessKey).get;
    harden(hardened);
    const map = new Map([[registered, registered], [isolated, isolated]]);
    const captured = ((id) => () => id)(isolated);

    const exclusion = {
        [Symbol.toPrimitive](hint) {
            coercions++;
            if (hint !== 'string') throw 99;
            return registered;
        }
    };
    async function runLiteral() {
        const literal = { [exclusion]: await gate, [isolated]: 10 };
        out(literal[registered] === 7 && literal[isolated] === 10 ? 192 : 99);
    }
    async function runRest() {
        const source = { [registered]: 7, [isolated]: 10 };
        const { [exclusion]: discarded, absent = await gate, ...rest } = source;
        out(discarded === 7 && absent === 7 && !(registered in rest)
            && rest[isolated] === 10 && coercions === 2 ? 193 : 99);
        out(map.has(registered) && map.get(registered) === registered
            && map.get(captured()) === isolated && registered !== isolated
            && Symbol.prototype.valueOf.call(wrapper).description === 'wrapper-only' ? 199 : 99);
    }
    runLiteral();
    runRest();
    Symbol.for('registry-only');
    out(190);
";

pub(super) const SETTLE: &str = "
    out(191);
    const newId = Symbol.for({
        toString() {
            out(194);
            return 'retry';
        }
    });
    release(7);
    out(Symbol.keyFor(newId) === 'retry' ? 195 : 99);
";

pub(super) const VERIFY: &str = "
    out(Symbol.keyFor(Symbol.for('registry-only')) === 'registry-only'
        && Symbol.for('retry') === newId && coercions === 2 && getterCalls === 0
        && Object.isFrozen(hardened) && Object.isFrozen(getter) && Object.isFrozen(data)
        && Object.getOwnPropertyDescriptor(hardened, accessKey).get === getter ? 196 : 99);
";
