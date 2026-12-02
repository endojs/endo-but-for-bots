//! Receiver, conversion and dispatch boundaries for object methods and super.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, OBJECT_METHODS_FORMAT},
    vm::{create_object_methods_compartment, run_delivery, DeliveryProgress, Endowment},
};

fn check(source: &str, expected: &[u8]) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_object_methods_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 16,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::ObjectMethods;
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("compile fixture: {error:?}"));
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let progress = run_delivery(&mut group, 1, source, 100_000).unwrap();
    assert!(
        matches!(
            progress,
            DeliveryProgress::Quiescent { fuel } if fuel.schedule == "pigiron-script-work-16"
        ),
        "{progress:?}"
    );
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "tested".into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "tested").unwrap().unwrap_or_default();
    assert_eq!(batch.len(), 1, "{batch:?}");
    assert_eq!(batch[0].tag, 16);
    assert_eq!(batch[0].payload, expected);
}

#[test]
fn super_preserves_base_and_one_key_conversion_with_exact_receivers() {
    check(
        r#"
        let trace = '';
        const receiver = {};
        const first = {
            get x() { trace += this === receiver ? 'G' : 'g'; return 3; },
            set x(value) { trace += this === receiver && value === 5 ? 'S' : 's'; }
        };
        const next = {
            get x() { trace += 'N'; return this; },
            set x(value) { trace += 'n'; }
        };
        const home = {
            __proto__: first,
            read(k) { return super[k]; },
            compound(k) { return super[k] += (trace += 'R', 2); },
            write(k) { return super[k] = (trace += 'R', 5); },
            discard(k) { return delete super[k()]; }
        };
        const key = {
            [Symbol.toPrimitive]() {
                trace += 'K';
                Object.setPrototypeOf(home, next);
                return 'x';
            }
        };
        const read = home.read.call(receiver, key);
        Object.setPrototypeOf(home, first);
        const compound = home.compound.call(receiver, key);
        Object.setPrototypeOf(home, first);
        const write = home.write.call(receiver, key);
        const primitive = home.read.call(null, 'x') === null;
        Object.setPrototypeOf(home, null);
        let typed = 0;
        try { home.read(key); } catch (e) { if (e instanceof TypeError) typed++; }
        try { home.write(key); } catch (e) { if (e instanceof TypeError) typed++; }
        try { home.discard(() => { trace += 'E'; return key; }); }
        catch (e) { if (e instanceof ReferenceError) typed++; }
        emit(new Uint8Array([
            read === 3, compound === 5, write === 5, primitive, typed === 3,
            trace === 'KGKGRSRKSNRE'
        ]));
        "#,
        &[1; 6],
    );
}

#[test]
fn distinct_typed_array_super_receiver_does_not_convert_invalid_indices() {
    check(
        r#"
        let bytes = new Uint8Array(1);
        bytes[0] = 23;
        let home = { __proto__: bytes, setAt(k, v) { return super[k] = v; } };
        let conversions = 0;
        let value = { valueOf() { conversions++; return 7; } };
        let receiver = {};
        let inside = home.setAt.call(receiver, '0', value);
        let outside = home.setAt.call(receiver, '1', value);
        let negativeZero = home.setAt.call(receiver, '-0', value);
        emit(new Uint8Array([
            inside === value, receiver['0'] === value,
            outside === value && negativeZero === value,
            Object.getOwnPropertyDescriptor(receiver, '1') === undefined,
            Object.getOwnPropertyDescriptor(receiver, '-0') === undefined,
            bytes[0], conversions
        ]));
        "#,
        &[1, 1, 1, 1, 1, 23, 0],
    );
}

#[test]
fn super_set_honors_receiver_descriptors_and_exotic_definitions() {
    check(
        r#"
        const base = { x: 0, 0: 0, get noSetter() { return 1; } };
        const home = { __proto__: base, write(key, value) { return super[key] = value; } };
        const writable = {}, accessor = {}, readonly = {};
        let setterCalls = 0, errors = 0;
        Object.defineProperty(writable, 'x', { value: 1, writable: true });
        Object.defineProperty(accessor, 'x', { set: function () { setterCalls++; } });
        Object.defineProperty(readonly, 'x', { value: 1 });
        for (const receiver of [accessor, readonly, false]) {
            try { home.write.call(receiver, 'x', 7); }
            catch (e) { if (e instanceof TypeError) errors++; }
        }
        try { home.write.call({}, 'noSetter', 7); }
        catch (e) { if (e instanceof TypeError) errors++; }
        home.write.call(writable, 'x', 8);
        const data = Object.getOwnPropertyDescriptor(writable, 'x');
        const target = new Uint8Array(1);
        const source = { valueOf() { return 257; } };
        const result = home.write.call(target, '0', source);
        const array = [];
        home.write.call(array, '0', 11);
        emit(new Uint8Array([
            errors === 4 && setterCalls === 0 && base.x === 0,
            data.value === 8 && data.writable && !data.enumerable && !data.configurable,
            result === source && target[0] === 1,
            array[0] === 11 && array.length === 1
        ]));
        "#,
        &[1; 4],
    );
}

#[test]
fn computed_method_and_accessor_names_and_rebound_lexical_homes() {
    check(
        r#"
        let events = '';
        const key = { [Symbol.toPrimitive]() { events += 'K'; return '\uD800'; } };
        const value = { name: 'untouched' };
        const original = {
            __proto__: { n: 4 },
            [key]: (events += 'V', value),
            ['named']: (() => 1),
            1e0() { return arguments[0]; },
            [Symbol.iterator]() { return super.n; },
            set paired(value = 7) { this.target = value; },
            get paired() { return this.target; },
            make() { return () => () => [super.n, this]; },
            nested() { return { __proto__: { n: 8 }, getN() { return super.n; } }.getN(); }
        };
        const receiver = {};
        const detached = original.make;
        const nested = detached.bind(receiver)()();
        const copy = { ...original };
        const desc = Object.getOwnPropertyDescriptor(original, 'paired');
        desc.set.call(receiver);
        Object.setPrototypeOf(original, { n: 6 });
        let errors = 0;
        for (const method of [original.make, desc.get, desc.set]) {
            Object.defineProperty(method, 'prototype', { get: function () { events += 'P'; throw 91; } });
            try { new method((events += 'A')); }
            catch (e) { if (e instanceof TypeError) errors++; }
        }
        const pair = nested.call({});
        emit(new Uint8Array([
            events === 'KVAAA' && original['\uD800'] === value && original.named.name === 'named',
            original[1].name === '1' && original[1](12) === 12,
            original[Symbol.iterator].name === '[Symbol.iterator]' && copy[Symbol.iterator]() === 6,
            desc.get.name === 'get paired' && desc.set.name === 'set paired'
                && desc.get.length === 0 && desc.set.length === 0 && desc.get.call(receiver) === 7,
            pair[0] === 6 && pair[1] === receiver && original.nested() === 8,
            errors === 3
        ]));
        "#,
        &[1; 6],
    );
}

#[test]
fn numeric_method_keys_match_ordinary_number_to_string_conversion() {
    check(
        r#"
        const n = 1352529997329081.25;
        const o = { [n]() { return 7; }, [-n]() { return 8; } };
        emit(new Uint8Array([o['' + n](), o['' + -n](), o[n](), o[-n]()]));
    "#,
        &[7, 8, 7, 8],
    );
}

#[test]
fn canonical_numeric_index_agrees_for_get_set_and_own_key_reflection() {
    check(
        r#"
        const bytes = new Uint8Array(0);
        const canonical = '1352529997329081.2';
        const ordinary = '1352529997329081.3';
        bytes[canonical] = 8;
        bytes[ordinary] = 9;
        const names = Object.getOwnPropertyNames(bytes);
        let visited = 0;
        for (let name in bytes) { if (name === ordinary) visited++; }
        emit(new Uint8Array([bytes[canonical] === undefined, bytes[ordinary], names[0] === ordinary, visited]));
    "#,
        &[1, 9, 1, 1],
    );
}
