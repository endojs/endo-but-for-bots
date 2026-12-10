/// Build the guest fixture outside the measured hardening delivery.
pub fn seed(size: usize, subview: bool, dense: bool, expandos: usize) -> String {
    assert!(size >= 8);
    assert!(!subview || size == 8);
    format!(
        "'use strict';\nconst size = {size}, subview = {subview}, dense = {dense}, expandos = {expandos};\n{SEED}"
    )
}

const SEED: &str = r#"
const buffer = new ArrayBuffer(subview ? 100 * 1024 * 1024 : size);
const backing = new Uint8Array(buffer);
if (dense) {
    // Post-submission fixture optimization: copy populated blocks to keep
    // per-byte dirty-range bookkeeping out of dense seed construction.
    let done = Math.min(4096, backing.length);
    new Uint8Array(buffer, 0, done).fill(61);
    while (done < backing.length) {
        const count = Math.min(done, backing.length - done);
        backing.set(new Uint8Array(buffer, 0, count), done);
        done += count;
    }
} else {
    for (let i = 0; i < backing.length; i += 4096) backing[i] = 61;
}
const offset = subview ? 4096 : 0;
const view = new Uint8Array(buffer, offset, size);
const firstAlias = new Uint8Array(buffer, subview ? offset - 1 : 0, subview ? size + 1 : 1);
const lastAlias = subview ? firstAlias : new Uint8Array(buffer, size - 1, 1);
const firstAliasIndex = subview ? 1 : 0;
const lastAliasIndex = subview ? size : 0;
view[0] = 17;
view[size - 1] = 29;

const indexed = [0, 1, Math.floor(size / 2), size - 1].map(
    index => [index, Object.getOwnPropertyDescriptor(view, index)]
);
const ordinary = [];
const counts = { get: 0, set: 0 };
let graph;
let shared;
let symbol;
let getter;
let setter;
const extra = [];
if (expandos > 0) {
    shared = { marker: 31 };
    graph = { left: shared, right: shared };
    shared.parent = graph;
    symbol = Symbol('shared graph');
    getter = function () { counts.get += 1; return graph; };
    setter = function () { counts.set += 1; };
    Object.defineProperty(view, 'graph', {
        value: graph, writable: true, enumerable: true, configurable: true
    });
    Object.defineProperty(view, symbol, {
        value: graph, writable: true, enumerable: false, configurable: true
    });
    Object.defineProperty(view, 'access', {
        get: getter, set: setter, enumerable: true, configurable: true
    });
    for (let i = 1; i < expandos; i += 1) {
        const key = 'edge' + i;
        const child = { marker: i, shared };
        Object.defineProperty(view, key, {
            value: child, writable: true, enumerable: true, configurable: true
        });
        extra.push([key, child, i]);
    }
    for (const key of ['graph', symbol, 'access', ...extra.map(entry => entry[0])]) {
        ordinary.push([key, Object.getOwnPropertyDescriptor(view, key)]);
    }
}
globalThis.__ihU8hFixture = {
    buffer, view, firstAlias, lastAlias, firstAliasIndex, lastAliasIndex,
    indexed, ordinary, counts, graph, shared, symbol, getter, setter, extra
};
'ok';
"#;

/// Call only the native hardener and check its return identity in this delivery.
pub fn harden() -> &'static str {
    r#"'use strict';
{
    const view = globalThis.__ihU8hFixture.view;
    if (harden(view) !== view) throw new Error('native harden returned a different view');
}
'ok';
"#
}

/// Check hardened state, exercise alias writes, and recheck after a second harden.
/// Restoring the endpoint values allows this observation to run again after reopen.
pub fn verify() -> &'static str {
    r#"'use strict';
{
    const f = globalThis.__ihU8hFixture;
    const { view, buffer, firstAlias, lastAlias, firstAliasIndex, lastAliasIndex } = f;
    const last = view.length - 1;
    const check = (condition, label) => { if (!condition) throw new Error(label); };
    const checkIndexed = (firstValue, lastValue) => {
        for (const [key, before] of f.indexed) {
            const descriptor = Object.getOwnPropertyDescriptor(view, key);
            const value = key === 0 ? firstValue : key === last ? lastValue : before.value;
            check(descriptor && descriptor.value === value &&
                descriptor.writable === before.writable &&
                descriptor.enumerable === before.enumerable &&
                descriptor.configurable === before.configurable,
                'indexed descriptor changed at ' + key);
        }
    };
    const checkOrdinary = () => {
        check(!Object.isExtensible(view), 'hardened view is extensible');
        check(view.buffer === buffer && firstAlias.buffer === buffer &&
            lastAlias.buffer === buffer, 'backing buffer identity changed');
        for (const [key, before] of f.ordinary) {
            const descriptor = Object.getOwnPropertyDescriptor(view, key);
            const label = String(key);
            check(descriptor && descriptor.enumerable === before.enumerable &&
                descriptor.configurable === false, 'ordinary flags changed at ' + label);
            if ('value' in before) {
                check(descriptor.value === before.value && descriptor.writable === false,
                    'ordinary data descriptor changed at ' + label);
            } else {
                check(descriptor.get === before.get && descriptor.set === before.set &&
                    descriptor.get === f.getter && descriptor.set === f.setter,
                    'accessor identity changed at ' + label);
                check(Object.isFrozen(f.getter) && Object.isFrozen(f.setter),
                    'accessor function is not frozen');
            }
        }
        if (f.graph) {
            check(view.graph === f.graph && view[f.symbol] === f.graph &&
                f.graph.left === f.shared && f.graph.right === f.shared &&
                f.shared.parent === f.graph, 'ordinary sharing or cycle changed');
            check(Object.isFrozen(f.graph) && Object.isFrozen(f.shared) &&
                f.shared.marker === 31, 'ordinary descendant is not frozen or its marker changed');
            for (const [key, child, marker] of f.extra) {
                check(view[key] === child && Object.isFrozen(child) &&
                    child.marker === marker && child.shared === f.shared,
                    'extra ordinary edge changed at ' + key);
            }
        }
        check(f.counts.get === 0 && f.counts.set === 0, 'harden invoked an accessor');
    };
    const checkBytes = (firstValue, lastValue) => {
        check(view[0] === firstValue && view[last] === lastValue &&
            firstAlias[firstAliasIndex] === firstValue &&
            lastAlias[lastAliasIndex] === lastValue, 'endpoint bytes or aliases changed');
        checkIndexed(firstValue, lastValue);
    };

    checkOrdinary();
    checkBytes(17, 29);
    let rejected = false;
    try {
        view.__ihU8hNewProperty = true;
    } catch (error) {
        if (!(error instanceof TypeError)) throw error;
        rejected = true;
    }
    check(rejected && !Object.getOwnPropertyDescriptor(view, '__ihU8hNewProperty'),
        'hardened view accepted a new ordinary property');

    view[0] = 43;
    view[last] = 59;
    checkBytes(43, 59);
    firstAlias[firstAliasIndex] = 71;
    lastAlias[lastAliasIndex] = 83;
    checkBytes(71, 83);
    check(harden(view) === view, 'second harden returned a different view');
    checkOrdinary();
    checkBytes(71, 83);

    firstAlias[firstAliasIndex] = 17;
    lastAlias[lastAliasIndex] = 29;
    checkBytes(17, 29);
}
'ok';
"#
}

/// Check the state recovered from an authoritative seed after a fuel refusal.
pub fn verify_seed() -> &'static str {
    r#"'use strict';
{
    const f = globalThis.__ihU8hFixture;
    const { view, buffer, firstAlias, lastAlias, firstAliasIndex, lastAliasIndex } = f;
    const last = view.length - 1;
    const check = (condition, label) => { if (!condition) throw new Error(label); };
    check(Object.isExtensible(view), 'recovered seed view is nonextensible');
    check(view.buffer === buffer && firstAlias.buffer === buffer &&
        lastAlias.buffer === buffer, 'recovered seed backing buffer identity changed');
    for (const [key, before] of [...f.indexed, ...f.ordinary]) {
        const after = Object.getOwnPropertyDescriptor(view, key);
        check(after && after.enumerable === before.enumerable &&
            after.configurable === before.configurable &&
            ('value' in before
                ? after.value === before.value && after.writable === before.writable
                : after.get === before.get && after.set === before.set),
            'recovered seed descriptor changed at ' + String(key));
    }
    const checkBytes = (firstValue, lastValue) => {
        check(view[0] === firstValue && view[last] === lastValue &&
            firstAlias[firstAliasIndex] === firstValue &&
            lastAlias[lastAliasIndex] === lastValue, 'recovered seed endpoint alias changed');
    };
    checkBytes(17, 29);
    view[0] = 47;
    view[last] = 53;
    checkBytes(47, 53);
    firstAlias[firstAliasIndex] = 17;
    lastAlias[lastAliasIndex] = 29;
    checkBytes(17, 29);
    if (f.graph) {
        check(view.graph === f.graph && view[f.symbol] === f.graph &&
            f.graph.left === f.shared && f.graph.right === f.shared &&
            f.shared.parent === f.graph, 'recovered seed sharing or cycle changed');
        check(Object.isExtensible(f.graph) && Object.isExtensible(f.shared) &&
            Object.isExtensible(f.getter) && Object.isExtensible(f.setter),
            'recovered seed descendant is nonextensible');
        check(f.shared.marker === 31, 'recovered seed descendant marker changed');
        f.shared.marker = 37;
        check(f.graph.left.marker === 37 && f.graph.right.marker === 37,
            'recovered seed descendant rejected a write');
        f.shared.marker = 31;
        for (const [key, child, marker] of f.extra) {
            check(view[key] === child && Object.isExtensible(child) &&
                child.marker === marker && child.shared === f.shared,
                'recovered seed extra ordinary edge changed at ' + key);
            child.marker = -1;
            check(child.marker === -1, 'recovered seed extra descendant rejected a write');
            child.marker = marker;
        }
    }
    check(f.counts.get === 0 && f.counts.set === 0, 'seed accessors were invoked');
}
'ok';
"#
}
