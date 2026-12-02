pub(super) const SETUP: &str = r#"
    let prefix = '';
    for (let n = 0; n < 8; n++) prefix = prefix + prefix + 'a';
    let text = prefix + '\uD83D\uDE00\uD800';
    let iterator = text[Symbol.iterator]();
    let alias = iterator;
    let cached = iterator.next;
    let exhausted = ''[Symbol.iterator]();
    let exhaustedAlias = exhausted;
    let firstDone = cached.call(exhausted);
    let resolve;
    let gate = new Promise(function (done) { resolve = done; });
    let count = 0;
    let pairResult, isolatedResult;
    async function collect() {
        for (const value of iterator) {
            count++;
            if (count === 1) {
                out(value === 'a' ? 61 : 99);
                await gate;
            } else if (count === 2) {
                pairResult = value;
                out(value === '\uD83D\uDE00' && value.length === 2 ? 63 : 99);
            } else {
                isolatedResult = value;
                out(value === '\uD800' && value.length === 1 ? 64 : 99);
            }
        }
        out(count === 3 ? 65 : 99);
    }
    for (let n = 0; n < 254; n++) {
        if (cached.call(iterator).value !== 'a') out(99);
    }
    collect();
    Object.defineProperty(iterator, 'next', {value: function () { out(99); throw 99; }});
    out(iterator === alias && exhausted === exhaustedAlias && firstDone.done
        && firstDone.value === undefined ? 62 : 99);
"#;

pub(super) const SETTLE: &str = "out(90); resolve(0);";

pub(super) const VERIFY: &str = r#"
    let end = cached.call(alias);
    let again = cached.call(exhaustedAlias);
    let proto = Object.getPrototypeOf(exhaustedAlias);
    let keys = Reflect.ownKeys(proto);
    let desc = Object.getOwnPropertyDescriptor(proto, 'next');
    let tag = Object.getOwnPropertyDescriptor(proto, Symbol.toStringTag);
    let factory = String.prototype[Symbol.iterator];
    let factoryDesc = Object.getOwnPropertyDescriptor(String.prototype, Symbol.iterator);
    let factoryKeys = Reflect.ownKeys(factory);
    let nextKeys = Reflect.ownKeys(cached);
    let stringKeys = Reflect.ownKeys(String.prototype);
    function locked(d) { return !d.writable && !d.enumerable && !d.configurable; }
    let shape = keys.length === 2 && keys[0] === 'next' && keys[1] === Symbol.toStringTag
        && desc.value === cached && locked(desc) && tag.value === 'String Iterator' && locked(tag)
        && factoryDesc.value === factory && locked(factoryDesc) && stringKeys[4] === Symbol.iterator
        && factory.name === '[Symbol.iterator]' && factory.length === 0
        && cached.name === 'next' && cached.length === 0
        && factoryKeys.length === 2 && factoryKeys[0] === 'length' && factoryKeys[1] === 'name'
        && nextKeys.length === 2 && nextKeys[0] === 'length' && nextKeys[1] === 'name';
    let resultKeys = Reflect.ownKeys(end);
    out(alias === iterator && exhaustedAlias === exhausted && end.done && end.value === undefined
        && again.done && again !== firstDone && again.value === undefined && end !== again
        && count === 3 && pairResult === '\uD83D\uDE00' && isolatedResult === '\uD800'
        && shape
        && Object.getPrototypeOf(proto) === Iterator.prototype
        && exhaustedAlias[Symbol.iterator]() === exhaustedAlias
        && Object.getPrototypeOf(end) === Object.prototype && resultKeys.length === 2
        && resultKeys[0] === 'value' && resultKeys[1] === 'done' ? 66 : 99);
    let sample = '\u0000\uD800x\uDC00\u0301\u200D\uD83D\uDE00';
    const [nul, lead, , ...tail] = sample;
    out(nul === '\u0000' && lead === '\uD800' && tail.length === 4
        && tail[0] === '\uDC00' && tail[1] === '\u0301' && tail[2] === '\u200D'
        && tail[3] === '\uD83D\uDE00' ? 67 : 99);
    Promise.all(sample).then(function (all) {
        out(all.length === 7 && all[0] === nul && all[1] === lead && all[2] === 'x'
            && all[3] === tail[0] && all[4] === tail[1] && all[5] === tail[2]
            && all[6] === tail[3] ? 68 : 99);
    });
"#;
