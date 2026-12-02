//! Source-level coverage of profile 15 literal and binding copies.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, OBJECT_REST_SPREAD_FORMAT},
    vm::{
        create_object_rest_spread_compartment, run_delivery, DeliveryProgress, Endowment,
        FuelAccounting,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::ObjectRestSpread;
const BUDGET: u64 = 2_000_000;
const TAG: u32 = 15;

fn provision(group: &mut impl StoreGroup, sources: &[&str]) {
    create_object_rest_spread_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}"));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn run(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    let progress = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-15");
    fuel
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: OBJECT_REST_SPREAD_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn outputs(store: &MemoryStore, revision: &str) -> Vec<Vec<u8>> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|output| {
            assert_eq!(output.tag, TAG);
            output.payload
        })
        .collect()
}

fn check(source: &str, count: usize) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    run(&mut group, source, BUDGET);
    publish(group, "checked");
    assert_eq!(outputs(&store, "checked"), [vec![1; count]]);
}

#[test]
fn literals_copy_data_with_direct_definitions_and_exact_prototypes() {
    check(
        r#"
        let attempts = 0;
        let prototype = {};
        Object.defineProperty(prototype, 'x', {
            set: function () { attempts++; throw 91; }
        });
        Object.defineProperty(prototype, 'y', { value: 92 });
        const shared = {};
        const source = { x: shared, y: 2 };
        Object.defineProperty(source, '__proto__', { value: shared, enumerable: true });
        source[Symbol.iterator] = function () { attempts++; throw 93; };
        Object.freeze(source);
        const before = { '__pr\u006fto__': prototype, x: 4, ...source, z: 8, ...null };
        const after = { ...undefined, ...source, x: 5 };
        const shorthandValue = {};
        const __proto__ = shorthandValue;
        const shorthand = { ...null, __proto__ };
        const descriptor = Object.getOwnPropertyDescriptor(before, 'x');
        emit(new Uint8Array([
            Object.getPrototypeOf(before) === prototype && before.__proto__ === shared,
            before.x === shared && before.y === 2 && after.x === 5,
            descriptor.writable && descriptor.enumerable && descriptor.configurable,
            Object.getOwnPropertyNames(before).join(',') === 'x,y,__proto__,z',
            Object.getOwnPropertySymbols(before)[0] === Symbol.iterator && attempts === 0,
            Object.getPrototypeOf({ __proto__: null }) === null,
            Object.getPrototypeOf({ __proto__: emit }) === emit,
            Object.getPrototypeOf({ __proto__: Array.prototype }) === Array.prototype,
            Object.getPrototypeOf({ __proto__: 7 }) === Object.prototype,
            Object.getPrototypeOf(shorthand) === Object.prototype && shorthand.__proto__ === shorthandValue
        ]));
        "#,
        10,
    );
}

#[test]
fn all_keys_are_snapshotted_before_live_metadata_and_gets() {
    check(
        r#"
        const source = Object.create({ removed: 90 });
        let effects = '';
        Object.defineProperty(source, 'first', {
            enumerable: true,
            get: function () {
                if (this === source) effects += 'A';
                delete source.removed;
                Object.defineProperty(source, 'hidden', { enumerable: false });
                Object.defineProperty(source, 'revealed', { enumerable: true });
                delete source.recreated;
                Object.defineProperty(source, 'recreated', {
                    enumerable: true, configurable: true, get: function () { effects += 'R'; return 8; }
                });
                source.added = 9;
                return 1;
            }
        });
        source.removed = 2;
        source.hidden = 3;
        Object.defineProperty(source, 'revealed', { value: 4, configurable: true });
        source.recreated = 5;
        Object.defineProperty(source, Symbol.iterator, {
            enumerable: true, get: function () { effects += 'S'; return 6; }
        });
        let first = { ...source };
        let second = { ...source };
        let caught = false, finished = 0;
        const later = {};
        Object.defineProperty(later, 'throws', {
            enumerable: true, get: function () { effects += 'T'; throw 17; }
        });
        try { let abandoned = { ...source, ...later, last: (finished = 1) }; }
        catch (error) { caught = error === 17; }
        emit(new Uint8Array([
            effects === 'ARSARSARST',
            Object.getOwnPropertyNames(first).join(',') === 'first,revealed,recreated',
            Object.getOwnPropertyNames(second).join(',') === 'first,revealed,recreated,added',
            first.revealed === 4 && first.recreated === 8 && first[Symbol.iterator] === 6,
            second.added === 9 && !('removed' in first) && !('hidden' in first),
            caught && finished === 0
        ]));
        "#,
        6,
    );
}

#[test]
fn rest_and_spread_preserve_exotic_indices_and_exact_exclusions() {
    check(
        r#"
        const spelling = '\uD83D\uDE00\uD800';
        const str = { ...spelling };
        const wrapped = { ...new String(spelling) };
        let array = [, 4,,];
        Object.setPrototypeOf(array, { '0': 7 });
        const sparse = { ...array };
        const bytes = new Uint8Array([5, 6]);
        bytes.note = 9;
        const copied = { ...bytes };
        let conversions = 0;
        const selector = {};
        Object.defineProperty(selector, Symbol.toPrimitive, {
            value: function (hint) { if (hint === 'string') conversions++; return Symbol.iterator; }
        });
        const source = { keep: bytes };
        source[Symbol.iterator] = function () { throw 91; };
        const { [selector]: excluded, ...rest } = source;
        const { '1': ignored, ...bytesRest } = bytes;
        emit(new Uint8Array([
            Object.getOwnPropertyNames(str).join(',') === '0,1,2',
            str[0] === '\uD83D' && str[1] === '\uDE00' && str[2] === '\uD800',
            wrapped[1] === str[1] && !('length' in wrapped),
            Object.getOwnPropertyNames(sparse).join(',') === '1' && sparse[1] === 4,
            Object.getOwnPropertyNames(copied).join(',') === '0,1,note'
                && copied[0] === 5 && copied[1] === 6 && copied.note === 9,
            typeof excluded === 'function' && conversions === 1
                && !(Symbol.iterator in rest) && rest.keep === bytes,
            ignored === 6 && bytesRest[0] === 5 && !('1' in bytesRest) && bytesRest.note === 9
        ]));
        "#,
        7,
    );
}

#[test]
fn nullish_binding_sources_throw_before_evaluating_explicit_keys() {
    check(
        r#"
        let checks = 0, keyCalls = 0;
        function key() { keyCalls++; throw 99; }
        function restParam({...r}) { return r; }
        try { let {[key()]: x, ...r} = null; }
        catch (e) { if (e instanceof TypeError) checks++; }
        try { restParam(undefined); }
        catch (e) { if (e instanceof TypeError) checks++; }
        try { for (let {...r} = undefined; false;) {} }
        catch (e) { if (e instanceof TypeError) checks++; }
        try { for (let {...r} of [null]) {} }
        catch (e) { if (e instanceof TypeError) checks++; }
        try { try { throw null; } catch ({...r}) {} }
        catch (e) { if (e instanceof TypeError) checks++; }
        try { for (let {missing: {...r} = null} in {a: 1}) {} }
        catch (e) { if (e instanceof TypeError) checks++; }
        let keyCopy;
        for (let {...chars} in {hi: 0}) keyCopy = chars;
        emit(new Uint8Array([
            checks === 6, keyCalls === 0,
            keyCopy[0] === 'h' && keyCopy[1] === 'i' && !('length' in keyCopy),
            Object.getOwnPropertyNames({...null, ...undefined}).length === 0
        ]));
        "#,
        4,
    );
}

#[test]
fn max_snapshot_name_budget_is_exact_and_checked_before_getters() {
    const SETUP: &str = "
        let wide = 'x', tail = 'x';
        for (let i = 0; i < 15; i++) wide += wide;
        for (let i = 0; i < 14; i++) tail += tail + 'x';
        const prefix = wide + tail, alphabet = 'ABCDEFGHIJKLMNOP';
        const source = {};
        let copied, calls = 0;
        Object.defineProperty(source, prefix + alphabet[0], {
            enumerable: true, get: function () { calls++; return 1; }
        });
        for (let i = 1; i < 16; i++) source[prefix + alphabet[i]] = i;
    ";
    const COPY: &str = "copied = {...source};";
    const OVER: &str = "source.beyond = 1;";
    const CHECK: &str = "
        emit(new Uint8Array([calls === 1 && copied[prefix + 'P'] === 15]));
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SETUP, COPY, OVER, CHECK]);
    run(&mut group, SETUP, BUDGET);
    publish(group, "seed");

    let mut control = store.begin(Some("seed")).unwrap();
    let exact = run(&mut control, COPY, BUDGET).consumed;
    control.discard().unwrap();

    let mut group = store.begin(Some("seed")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, COPY, exact - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert_eq!(run(&mut group, COPY, exact).remaining, 0);
    run(&mut group, OVER, BUDGET);
    assert!(matches!(
        run_delivery(&mut group, 1, COPY, BUDGET).unwrap(),
        DeliveryProgress::ResourceExhausted {
            resource: "own-key-result-code-units",
            ..
        }
    ));
    run(&mut group, CHECK, BUDGET);
    publish(group, "copied");
    assert_eq!(outputs(&store, "copied"), [vec![1]]);
}

#[test]
fn copied_and_explicit_string_values_pay_the_same_width_surcharge() {
    const SETUP: &str = "
        let payload = 1;
        const source = { key: payload };
        let copied;
    ";
    const STRING: &str = "
        payload = 'abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklm';
        source.key = payload;
    ";
    const COPY: &str = "copied = { direct: payload, ...source };";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SETUP, STRING, COPY]);
    run(&mut group, SETUP, BUDGET);
    let number = run(&mut group, COPY, BUDGET).consumed;
    run(&mut group, STRING, BUDGET);
    let string = run(&mut group, COPY, BUDGET).consumed;
    // Each 65-code-unit Value needs two credits before definition.
    assert_eq!(string, number + 4);
}

#[test]
fn a_resumed_literal_abandons_its_partial_target_when_a_later_getter_throws() {
    const SETUP: &str = "
        function out(x) { emit(new Uint8Array([x])); }
        let release, exposed, calls = 0;
        const gate = new Promise(resolve => { release = resolve; });
        const first = {}, second = {};
        Object.defineProperty(first, 'before', {
            enumerable: true, get: function () { calls++; out(31); return 1; }
        });
        Object.defineProperty(second, 'after', {
            enumerable: true, get: function () { out(33); throw 17; }
        });
        async function task() {
            try { exposed = { ...first, midway: await gate, ...second, skipped: out(99) }; }
            catch (error) { out(error === 17 ? 34 : 99); }
        }
        task();
    ";
    const RESUME: &str = "release(2); out(32);";
    const CHECK: &str = "out(exposed === undefined && calls === 1 ? 35 : 99);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SETUP, RESUME, CHECK]);
    run(&mut group, SETUP, BUDGET);
    publish(group, "pending");
    assert_eq!(outputs(&store, "pending"), [vec![31]]);

    let mut control = store.begin(Some("pending")).unwrap();
    let exact = run(&mut control, RESUME, BUDGET).consumed;
    control.discard().unwrap();

    let mut group = store.begin(Some("pending")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, RESUME, exact - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert_eq!(run(&mut group, RESUME, exact).remaining, 0);
    run(&mut group, CHECK, BUDGET);
    publish(group, "resumed");
    assert_eq!(
        outputs(&store, "resumed"),
        [vec![32], vec![33], vec![34], vec![35]]
    );
}

#[test]
fn rest_binding_uses_the_reference_selected_before_its_getters() {
    const SETUP: &str = "
        globalThis.preserved = 1;
        globalThis.gone = 1;
        let deleted = false, laterGets = 0;
        const during = {}, earlier = {};
        Object.defineProperty(during, 'key', {
            enumerable: true,
            get: function () { deleted = delete globalThis.preserved; return 2; }
        });
        Object.defineProperty(earlier, 'key', {
            enumerable: true,
            get: function () { delete globalThis.gone; return 3; }
        });
        Object.defineProperty(earlier, 'later', {
            enumerable: true,
            get: function () { laterGets++; return 4; }
        });
    ";
    const COPY: &str = "
        var {...preserved} = during;
        let unresolvable = false;
        try { var { key: chosen, ...gone } = earlier; }
        catch (error) { unresolvable = error instanceof ReferenceError; }
        emit(new Uint8Array([
            deleted && globalThis.preserved.key === 2,
            unresolvable && typeof gone === 'undefined' && chosen === 3 && laterGets === 1
        ]));
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SETUP, COPY]);
    run(&mut group, SETUP, BUDGET);
    run(&mut group, COPY, BUDGET);
    publish(group, "checked");
    assert_eq!(outputs(&store, "checked"), [vec![1, 1]]);
}
