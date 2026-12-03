//! Directed strict guest entry points for the BigInt object profile.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{create_bigint_objects_compartment, evaluate, DeliveryProgress, Endowment, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::BigIntObjects57;
const GRANT: u64 = 5_000_000;
const TAG: u32 = 57;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn completed(group: &mut impl StoreGroup, source: &str, grant: u64) -> u64 {
    let result = evaluate(group, 1, source, grant).unwrap();
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) =
        result
    else {
        panic!("expected true with {grant} credits: {result:?}\n{source}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    fuel.consumed
}

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bigint_objects_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[source]);
    completed(&mut group, source, GRANT);
}

#[test]
fn boolean_bigint_results_charge_their_exact_encoded_width() {
    let convert = "BigInt(flag); true;";
    let mut costs = Vec::new();
    for seed in ["let flag = false; true;", "let flag = true; true;"] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_bigint_objects_compartment(&mut group, 1, &[]).unwrap();
        install(&mut group, &[seed, convert]);
        completed(&mut group, seed, GRANT);
        publish(group, "seed");
        let mut attempt = store.begin(Some("seed")).unwrap();
        let exact = completed(&mut attempt, convert, GRANT);
        assert!(matches!(
            evaluate(&mut attempt, 1, convert, exact - 1).unwrap(),
            (DeliveryProgress::FuelExhausted { .. }, None)
        ));
        assert_eq!(completed(&mut attempt, convert, exact), exact);
        costs.push(exact);
    }
    // Pin total delivery costs, including emission and handling of the returned
    // BigInt. The conversion alone emits two encoded bytes for 0n and three for 1n.
    assert_eq!(costs, [16, 19]);
}

#[test]
fn manifest_methods_are_frozen_and_shared_without_ambient_authority() {
    check(
        r#"
        'use strict';
        function frozenOwn(owner, key, value) {
            const desc = Object.getOwnPropertyDescriptor(owner, key);
            return desc && desc.value === value && !desc.writable && !desc.enumerable &&
                !desc.configurable;
        }
        const peer = new Compartment({ localOnly: 9 });
        const proto = BigInt.prototype;
        const methodProto = Object.getPrototypeOf(Object);
        const callables = [
            [BigInt, 'asUintN', 2], [BigInt, 'asIntN', 2],
            [proto, 'toLocaleString', 0], [proto, 'toString', 0], [proto, 'valueOf', 0]
        ];
        for (let i = 0; i < callables.length; i++) {
            const [owner, key, length] = callables[i];
            const method = owner[key];
            if (!frozenOwn(owner, key, method) || !frozenOwn(method, 'length', length) ||
                !frozenOwn(method, 'name', key) || Object.getPrototypeOf(method) !== methodProto ||
                Object.isExtensible(method) || Reflect.ownKeys(method).join(',') !== 'length,name') {
                throw key;
            }
            try { Reflect.construct(function () {}, [], method); throw 1; }
            catch (error) { if (!(error instanceof TypeError)) throw error; }
        }
        const keys = Reflect.ownKeys(proto);
        frozenOwn(globalThis, 'BigInt', BigInt) &&
            frozenOwn(BigInt, 'length', 1) && frozenOwn(BigInt, 'name', 'BigInt') &&
            frozenOwn(BigInt, 'prototype', proto) && frozenOwn(proto, 'constructor', BigInt) &&
            frozenOwn(proto, Symbol.toStringTag, 'BigInt') &&
            Reflect.ownKeys(BigInt).join(',') === 'length,name,prototype,asUintN,asIntN' &&
            keys.length === 5 && keys[0] === 'constructor' && keys[1] === 'toLocaleString' &&
            keys[2] === 'toString' && keys[3] === 'valueOf' && keys[4] === Symbol.toStringTag &&
            !Object.isExtensible(BigInt) && !Object.isExtensible(proto) &&
            Object.getPrototypeOf(BigInt) === methodProto && Object.getPrototypeOf(proto) === Object.prototype &&
            peer.globalThis.BigInt === BigInt && peer.globalThis.BigInt.prototype === proto &&
            peer.globalThis.BigInt.asIntN === BigInt.asIntN && proto.toString !== proto.toLocaleString &&
            typeof globalThis.Intl === 'undefined' && typeof peer.globalThis.Intl === 'undefined' &&
            peer.globalThis.localOnly === 9 && typeof globalThis.localOnly === 'undefined' &&
            typeof globalThis.Date === 'undefined' && typeof BigInt.parseInt === 'undefined';
        "#,
    );
}

#[test]
fn to_object_and_getv_expose_real_bigint_brands_to_borrowed_calls() {
    check(
        r#"
        'use strict';
        const proto = BigInt.prototype;
        const prim = 0x10000000000000001n;
        const boxed = Object(prim);
        const second = new Object(prim);
        const get = proto.valueOf;
        const fromValueOf = Object.prototype.valueOf.call(prim);
        function badBrand(value) {
            try { get.call(value); } catch (error) { return error instanceof TypeError; }
            return false;
        }
        if (boxed === second || second === fromValueOf || Object(boxed) !== boxed ||
            Object.getPrototypeOf(boxed) !== proto || Object.getPrototypeOf(prim) !== proto ||
            Reflect.ownKeys(boxed).length !== 0 || Object.keys(prim).length !== 0 ||
            Object.getOwnPropertyNames(prim).length !== 0 || Object.getOwnPropertySymbols(prim).length !== 0 ||
            Object.getOwnPropertyDescriptor(prim, 'valueOf') !== undefined ||
            Object.prototype.hasOwnProperty.call(prim, 'valueOf') ||
            Object.prototype.propertyIsEnumerable.call(prim, 'valueOf') ||
            (prim).valueOf !== get || (prim).valueOf() !== prim || get.call(fromValueOf) !== prim ||
            prim.toString(16) !== '10000000000000001') throw 1;
        if (!badBrand(proto) || !badBrand(Object.create(proto)) || !badBrand(Object(Symbol())) ||
            !badBrand({valueOf() { throw 2; }}) || !(second instanceof BigInt) ||
            !(Object.create(proto) instanceof BigInt) || proto instanceof BigInt) throw 3;
        try { Reflect.ownKeys(prim); throw 4; }
        catch (error) { if (!(error instanceof TypeError)) throw error; }
        try { (prim).missing = 1; throw 5; }
        catch (error) { if (!(error instanceof TypeError)) throw error; }
        if (!delete (prim).missing || Array.prototype.join.call(prim) !== '' ||
            Array.prototype.toString.call(prim) !== '[object BigInt]' ||
            Object.prototype.toString.call(proto) !== '[object BigInt]') throw 6;
        const values = Array.prototype.map.call(prim, () => { throw 7; });
        if (values.length !== 0) throw 8;
        Object.defineProperty(boxed, 'valueOf', { value() { throw 9; } });
        Object.defineProperty(boxed, 'length', { value: 1 });
        Object.defineProperty(boxed, '0', { value: true });
        const mapped = Array.prototype.map.call(boxed, (value, index, receiver) => {
            if (receiver !== boxed || index !== 0 || value !== true) throw 10;
            return get.call(receiver);
        });
        Object.setPrototypeOf(boxed, null);
        Object.freeze(boxed);
        mapped[0] === prim && get.call(boxed) === prim && proto.toString.call(boxed, 16) === '10000000000000001' &&
            Object.prototype.toString.call(boxed) === '[object Object]' &&
            Object.isFrozen(boxed) && !(boxed instanceof BigInt);
        "#,
    );
}

#[test]
fn exact_explicit_conversions_and_constructor_roles_follow_native_dispatch() {
    check(
        r#"
        'use strict';
        const marker = {};
        let events = '';
        const numeric = {
            [Symbol.toPrimitive](hint) { events += hint; return 2 ** 100; }
        };
        const wrapped = Object(9007199254740995n);
        if (BigInt(numeric) !== 1267650600228229401496703205376n || events !== 'number' ||
            BigInt(true) !== 1n || BigInt(false) !== 0n || BigInt(-0) !== 0n ||
            BigInt(' \u00a0-0018\u2028') !== -18n || BigInt('0Xff') !== 255n ||
            BigInt('0o11') !== 9n || BigInt('0B101') !== 5n || BigInt(' \t ') !== 0n ||
            BigInt(new Number(7)) !== 7n || BigInt(Object(-2n)) !== -2n ||
            Number(9007199254740993n) !== 9007199254740992 ||
            Number(wrapped) !== 9007199254740996 || new Number(wrapped).valueOf() !== 9007199254740996 ||
            Number(-9007199254740995n) !== -9007199254740996 ||
            Number(BigInt.asUintN(1025, -1n)) !== Infinity ||
            Number(-BigInt.asUintN(1025, -1n)) !== -Infinity || Number.isFinite(1n)) throw 1;
        function throws(fn, kind) {
            try { fn(); } catch (error) { return error === kind || error instanceof kind; }
            return false;
        }
        if (!throws(() => BigInt(), TypeError) || !throws(() => BigInt(null), TypeError) ||
            !throws(() => BigInt(Symbol()), TypeError) || !throws(() => BigInt('1_0'), SyntaxError) ||
            !throws(() => BigInt('-0x1'), SyntaxError) || !throws(() => BigInt('1n'), SyntaxError) ||
            !throws(() => BigInt('\ud800'), SyntaxError) || !throws(() => BigInt(1.25), RangeError) ||
            !throws(() => BigInt(Infinity), RangeError) || !throws(() => BigInt(NaN), RangeError) ||
            !throws(() => +(1n), TypeError) || !throws(() => +wrapped, TypeError)) throw 2;
        const poison = {get valueOf() { events += '!'; throw marker; }};
        try { BigInt(poison); throw 3; } catch (error) { if (error !== marker) throw error; }
        if (!throws(() => new BigInt((events += 'arg', poison)), TypeError) ||
            !throws(() => Reflect.construct(BigInt, [poison]), TypeError) ||
            events !== 'number!arg') throw 4;
        function F() {}
        const alternate = Reflect.construct(F, [], BigInt);
        const ordinary = Reflect.construct(Object, [1n], F);
        class Child extends BigInt {}
        !throws(() => Reflect.construct(F, [], BigInt), TypeError) &&
            throws(() => new Child(1), TypeError) &&
            Object.getPrototypeOf(alternate) === BigInt.prototype &&
            throws(() => BigInt.prototype.valueOf.call(alternate), TypeError) &&
            Object.getPrototypeOf(ordinary) === F.prototype &&
            throws(() => BigInt.prototype.valueOf.call(ordinary), TypeError);
        "#,
    );
}

#[test]
fn index_validation_text_brand_and_locale_preserve_observable_order() {
    check(
        r#"
        'use strict';
        let trace = '';
        const marker = {};
        const bits = { [Symbol.toPrimitive](hint) { trace += 'B' + hint; return 8.75; }};
        const value = { [Symbol.toPrimitive](hint) { trace += 'V' + hint; return '-129'; }};
        if (BigInt.asIntN(bits, value) !== 127n || trace !== 'BnumberVnumber' ||
            BigInt.asUintN(8, -129n) !== 127n || BigInt.asUintN(8, true) !== 1n ||
            BigInt.asUintN(-0.5, '42') !== 0n || BigInt.asIntN(2 ** 53 - 1, -3n) !== -3n ||
            BigInt.asUintN(2 ** 53 - 1, 3n) !== 3n) throw 1;
        function fail(fn, expected) {
            try { fn(); } catch (error) {
                return error === expected || (typeof expected === 'function' && error instanceof expected);
            }
            return false;
        }
        const poison = {valueOf() { trace += '!'; throw marker; }};
        if (!fail(() => BigInt.asUintN(-1, poison), RangeError) ||
            !fail(() => BigInt.asUintN(1n, poison), TypeError) ||
            !fail(() => BigInt.asIntN(2 ** 53, poison), RangeError) ||
            !fail(() => BigInt.asIntN(8, 1), TypeError) ||
            !fail(() => BigInt.asUintN(0, poison), marker) ||
            !fail(() => BigInt.prototype.toString.call(BigInt.prototype, poison), TypeError) ||
            trace !== 'BnumberVnumber!') throw 2;
        const instance = Object(-129n);
        Object.defineProperty(instance, 'toString', {value() { throw marker; }});
        if (!fail(() => BigInt.prototype.toString.call(instance, poison), marker) ||
            !fail(() => BigInt.prototype.toString.call(instance, Symbol()), TypeError) ||
            !fail(() => BigInt.prototype.toString.call(instance, 2n), TypeError) ||
            !fail(() => BigInt.prototype.toString.call(instance, 37), RangeError) ||
            trace !== 'BnumberVnumber!!') throw 3;
        const text = BigInt.prototype.toString;
        text.call(instance, 16.99) === '-81' && text.call(36n, 36) === '10' &&
            text.call(129n, 3) === '11210' && text.call(0n, 2) === '0' &&
            BigInt.prototype.toLocaleString.call(instance, poison, poison) === '-129' &&
            trace === 'BnumberVnumber!!';
        "#,
    );
}

const SETUP: &str = r#"
    let mark = 0, result;
    const bits = {valueOf() {
        mark = 1;
        emit(new Uint8Array([66]));
        Promise.resolve().then(() => {
            if (mark !== 2) throw 7;
            mark = 3;
            emit(new Uint8Array([74]));
        });
        return 8;
    }};
    const value = {valueOf() {
        if (mark !== 1) throw 8;
        mark = 2;
        emit(new Uint8Array([86]));
        return '-129';
    }};
    const huge = {valueOf() {
        mark = 1;
        emit(new Uint8Array([88]));
        Promise.resolve().then(() => { mark = 9; emit(new Uint8Array([90])); });
        return 2 ** 53 - 1;
    }};
    true;
"#;
const RUN: &str =
    "result = BigInt.asIntN(bits, value); emit(new Uint8Array([Number(result)])); result === 127n;";
const RESOURCE: &str =
    "try { result = BigInt.asUintN(huge, value); } catch (e) { mark = 99; } finally { mark = 98; }";
const CLEAN: &str = "mark === 0 && result === undefined;";
const CHECK: &str = "mark === 3 && result === 127n;";

#[test]
fn guest_effects_commit_in_order_and_disappear_at_resource_or_fuel_stop() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bigint_objects_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    install(&mut group, &[SETUP, RUN, RESOURCE, CLEAN, CHECK]);
    completed(&mut group, SETUP, GRANT);
    publish(group, "seed");

    let mut control = store.begin(Some("seed")).unwrap();
    let exact = completed(&mut control, RUN, GRANT);
    completed(&mut control, CHECK, GRANT);
    control.discard().unwrap();

    let head = store.snapshot().unwrap().unwrap();
    let mut attempt = store.begin(Some("seed")).unwrap();
    assert!(matches!(
        evaluate(&mut attempt, 1, RESOURCE, GRANT).unwrap(),
        (
            DeliveryProgress::ResourceExhausted {
                resource: "bigint-magnitude-bytes",
                ..
            },
            None
        )
    ));
    completed(&mut attempt, CLEAN, GRANT);
    assert!(matches!(
        evaluate(&mut attempt, 1, RUN, exact - 1).unwrap(),
        (DeliveryProgress::FuelExhausted { fuel }, None) if fuel.initial == exact - 1
    ));
    completed(&mut attempt, CLEAN, GRANT);
    assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
    assert!(store.batch(&head, "done").unwrap().is_none());
    assert_eq!(completed(&mut attempt, RUN, exact), exact);
    completed(&mut attempt, CHECK, GRANT);
    publish(attempt, "done");

    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "done").unwrap().unwrap();
    let mut reopened = store.begin(Some(&head.revision)).unwrap();
    completed(&mut reopened, CHECK, GRANT);
    reopened.discard().unwrap();
    assert_eq!(batch.len(), 4);
    let ordered = [66, 86, 127, 74];
    for (ordinal, (effect, value)) in batch.iter().zip(ordered).enumerate() {
        assert_eq!((effect.ordinal, effect.tag), (ordinal as u64, TAG));
        assert_eq!(effect.payload, vec![value]);
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    let outcome = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
}

#[test]
fn radix_output_limit_is_applied_after_the_exact_sign_and_digit_width() {
    const AT_LIMIT: &str = "
        const binary = BigInt.asUintN(65536, -1n).toString(2);
        binary.length === 65536 && binary[0] === '1' && binary[65535] === '1';
    ";
    const TOO_LONG: &str = "(-BigInt.asUintN(65536, -1n)).toString(2);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bigint_objects_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[AT_LIMIT, TOO_LONG]);
    completed(&mut group, AT_LIMIT, 12_000_000);
    let result = evaluate(&mut group, 1, TOO_LONG, 12_000_000).unwrap();
    assert!(
        matches!(
            result,
            (
                DeliveryProgress::ResourceExhausted {
                    resource: "string-code-units",
                    ..
                },
                None
            )
        ),
        "{result:?}"
    );
}
