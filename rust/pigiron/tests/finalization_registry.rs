//! Native Script qualification for the profile-68 active-cell candidate.
#![forbid(unsafe_code)]
#![cfg(all(feature = "conformance-cli", not(target_arch = "wasm32")))]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreGroup},
    vm::{create_finalization_cells_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;
const BUDGET: u64 = 100_000;
#[cfg(feature = "native-sqlite")]
const TAG: u32 = 68;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn complete(group: &mut impl StoreGroup, source: &str, budget: u64, expected: Value) -> u64 {
    let (progress, result) = evaluate(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}: {result:?}\n{source}");
    };
    let Some(Evaluation::Completed(value)) = result else {
        panic!("{result:?}\n{source}");
    };
    assert_eq!(value, expected, "{source}");
    assert_eq!(fuel.schedule, "pigiron-script-work-68");
    assert_eq!(fuel.initial, budget);
    assert_eq!(fuel.consumed + fuel.remaining, budget);
    fuel.consumed
}

fn exhausted(group: &mut impl StoreGroup, source: &str, budget: u64) {
    let result = evaluate(group, 1, source, budget).unwrap();
    let (DeliveryProgress::FuelExhausted { fuel }, None) = result else {
        panic!("expected exhaustion at {budget}: {result:?}\n{source}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-68");
    assert_eq!(fuel.initial, budget);
    assert_eq!(fuel.consumed + fuel.remaining, budget);
}

fn publish(group: impl StoreGroup, revision: &str) {
    let outcome = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: "68".into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
}

const SETUP: &str = r#"
    let callbacks = 0;
    let effects = 0;
    function cleanup(held) { callbacks++; return a; }
    const a = new FinalizationRegistry(cleanup);
    const b = new FinalizationRegistry(cleanup);
    const target = {};
    const token = {};
    const held = { target, owner: a };
    true;
"#;

const SEED: &str = r#"
    a.register(target, held, token);
    a.register(target, held, token);
    b.register(target, undefined, token);
    a.register(target, undefined, undefined);
    a.register(target, 1, FinalizationRegistry);
    a.register(target, 2, FinalizationRegistry.prototype);
    a.register(target, 3, Symbol.iterator);
    callbacks === 0;
"#;

const UNREGISTER_A: &str = "a.unregister(token);";
const READ_A: &str = "a;";
const READ_B: &str = "b;";
const READ_CALLBACK: &str = "cleanup;";
const READ_HELD: &str = "held;";

// check: FINALIZE68-OWNER-1, FINALIZE68-OPS-1
#[test]
fn locked_surface_constructor_order_and_receiver_brand() {
    let source = r#"
        function rejects(action) {
            try { action(); } catch (error) { return error instanceof TypeError; }
            return false;
        }
        const C = FinalizationRegistry;
        const p = C.prototype;
        const { register, unregister } = p;
        const global = Object.getOwnPropertyDescriptor(globalThis, 'FinalizationRegistry');
        const prototype = Object.getOwnPropertyDescriptor(C, 'prototype');
        let calls = 0;
        let gets = 0;
        let traps = 0;
        const callback = () => { calls++; };
        function Target() {}
        const derivedPrototype = Object.create(p);
        const newTarget = new Proxy(Target, {
            get(target, key) {
                if (key !== 'prototype') throw key;
                gets++;
                return derivedPrototype;
            }
        });
        if (!rejects(() => C(callback)) ||
            !rejects(() => Reflect.construct(C, [0], newTarget)) || gets !== 0)
            throw 'constructor validation order';

        const registry = Reflect.construct(C, [callback], newTarget);
        if (gets !== 1 || Object.getPrototypeOf(registry) !== derivedPrototype)
            throw 'constructor prototype';
        Target.prototype = null;
        if (Object.getPrototypeOf(Reflect.construct(C, [callback], Target)) !== p)
            throw 'constructor fallback';
        if (C !== new Compartment().globalThis.FinalizationRegistry ||
            C.length !== 1 || C.name !== 'FinalizationRegistry' ||
            p.constructor !== C || p[Symbol.toStringTag] !== 'FinalizationRegistry' ||
            Object.getPrototypeOf(C) !== Object.getPrototypeOf(Object) ||
            Object.getPrototypeOf(p) !== Object.prototype ||
            !Object.isFrozen(C) || !Object.isFrozen(p) ||
            global.value !== C || global.writable || global.enumerable || global.configurable ||
            prototype.value !== p || prototype.writable || prototype.enumerable ||
            prototype.configurable || register.length !== 2 || unregister.length !== 1 ||
            !rejects(() => new register({})) || !rejects(() => new unregister({})))
            throw 'locked surface';

        const poison = new Proxy(registry, {
            get() { traps++; throw 'get'; },
            getPrototypeOf() { traps++; throw 'getPrototypeOf'; }
        });
        const revoked = Proxy.revocable(registry, {});
        revoked.revoke();
        for (const invalid of [p, Object.create(p), poison, revoked.proxy]) {
            if (!rejects(() => register.call(invalid, {})) ||
                !rejects(() => unregister.call(invalid, {}))) throw 'brand';
        }

        const target = {};
        const token = Symbol('fresh');
        const permanent = Symbol.for('registered');
        if (!rejects(() => register.call(registry, permanent)) ||
            !rejects(() => register.call(registry, target, target, token)) ||
            !rejects(() => register.call(registry, target, undefined, permanent)) ||
            !rejects(() => unregister.call(registry, undefined)) ||
            !rejects(() => unregister.call(registry, permanent)))
            throw 'weak qualification';
        if (!Reflect.setPrototypeOf(registry, null)) throw 'null prototype';
        harden(registry);
        if (!Object.isFrozen(registry) || Object.getPrototypeOf(registry) !== null ||
            register.call(registry, target, permanent, target) !== undefined ||
            !unregister.call(registry, target) || unregister.call(registry, target))
            throw 'ordinary registry wrapper';
        calls === 0 && traps === 0;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[source]);
    complete(&mut group, source, BUDGET, Value::Bool(true));
    publish(group, "locked-surface");
}

fn heap_key(prefix: u8, owner: &[u8; 8], suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[prefix], owner.as_slice(), suffix].concat(),
    }
}

fn object_identity(group: &mut impl StoreGroup, source: &str) -> [u8; 8] {
    match evaluate(group, 1, source, BUDGET).unwrap() {
        (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Completed(Value::Object(id)))) => {
            id.to_bytes()
        }
        other => panic!("expected object identity: {other:?}"),
    }
}

// check: FINALIZE68-POINTS-1, FINALIZE68-OPS-1, FINALIZE68-WORK-1
#[test]
fn distinct_ordinals_exact_token_ranges_and_metered_retry() {
    const REGISTER_AGAIN: &str = "a.register(target, undefined);";
    const OTHERS: &str = r#"
        !a.unregister(token) && b.unregister(token) && !b.unregister(token)
            && a.unregister(FinalizationRegistry) && !a.unregister(FinalizationRegistry)
            && a.unregister(FinalizationRegistry.prototype)
            && a.unregister(Symbol.iterator) && callbacks === 0;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    install(
        &mut group,
        &[
            SETUP,
            SEED,
            UNREGISTER_A,
            READ_A,
            READ_B,
            READ_CALLBACK,
            READ_HELD,
            OTHERS,
            REGISTER_AGAIN,
        ],
    );
    complete(&mut group, SETUP, BUDGET, Value::Bool(true));
    let miss = complete(&mut group, UNREGISTER_A, BUDGET, Value::Bool(false));
    complete(&mut group, SEED, BUDGET, Value::Bool(true));
    let a = object_identity(&mut group, READ_A);
    let b = object_identity(&mut group, READ_B);
    let callback = object_identity(&mut group, READ_CALLBACK);
    let held = object_identity(&mut group, READ_HELD);
    publish(group, "seed");

    let head = store.snapshot().unwrap().unwrap();
    let cell_keys: Vec<_> = (1u64..=7)
        .map(|ordinal| {
            heap_key(
                0x20,
                if ordinal == 3 { &b } else { &a },
                &ordinal.to_be_bytes(),
            )
        })
        .collect();
    let cells = store.read(&head, &cell_keys).unwrap();
    assert!(cells.iter().all(Option::is_some));
    assert_eq!(
        store.read(&head, &[heap_key(1, &a, &[])]).unwrap(),
        [Some(vec![0x27])]
    );
    let mut state = vec![1];
    state.extend(1u64.to_be_bytes()); // Active constructor's native base compartment.
    state.extend(9u32.to_be_bytes());
    state.push(6);
    state.extend(callback);
    assert_eq!(
        store
            .read(&head, &[heap_key(0x1f, &a, &[]), heap_key(0x1f, &b, &[])])
            .unwrap(),
        [Some(state.clone()), Some(state)]
    );
    let allocation = PointKey {
        space: Space::Allocation,
        key: b"finalization-cell".to_vec(),
    };
    assert_eq!(
        store.read(&head, &[allocation.clone()]).unwrap(),
        [Some(7u64.to_be_bytes().to_vec())]
    );
    let aliased = store
        .read(
            &head,
            &[
                heap_key(0x21, &a, &1u64.to_be_bytes()),
                heap_key(0x21, &a, &2u64.to_be_bytes()),
            ],
        )
        .unwrap();
    let held = [&[6u8][..], &held].concat();
    assert_eq!(aliased, [Some(held.clone()), Some(held)]);
    assert_eq!(
        cells[0], cells[1],
        "equal registrations have different addresses"
    );
    let tokenless = cells[3].as_ref().unwrap();
    assert_eq!(tokenless[usize::from(tokenless[1]) + 2], 0);
    let undefined = heap_key(0x21, &a, &4u64.to_be_bytes());
    assert_eq!(store.read(&head, &[undefined]).unwrap(), [Some(vec![0])]);

    let mut group = store.begin(Some("seed")).unwrap();
    // Each hit adds one four-unit deletion and one two-unit seek.
    let exact = miss + 2 * (4 + 2);
    exhausted(&mut group, UNREGISTER_A, exact - 1);
    assert_eq!(
        complete(&mut group, UNREGISTER_A, exact, Value::Bool(true)),
        exact
    );
    complete(&mut group, OTHERS, BUDGET, Value::Bool(true));
    complete(&mut group, REGISTER_AGAIN, BUDGET, Value::Undefined);
    publish(group, "removed");
    let head = store.snapshot().unwrap().unwrap();
    let cells = store.read(&head, &cell_keys).unwrap();
    for (index, record) in cells.into_iter().enumerate() {
        assert_eq!(record.is_some(), index == 3);
    }
    assert_eq!(
        store
            .read(
                &head,
                &[allocation, heap_key(0x21, &a, &8u64.to_be_bytes())]
            )
            .unwrap(),
        [Some(8u64.to_be_bytes().to_vec()), Some(vec![0])]
    );
}

// check: FINALIZE68-WORK-1
#[test]
fn register_meter_charges_only_reached_token_qualification() {
    const INPUTS: &str = "let input; const fresh = Symbol('fresh');";
    const OBJECT_TOKEN: &str = "input = token; true;";
    const SYMBOL_TOKEN: &str = "input = fresh; true;";
    const REGISTER: &str = "a.register(target, undefined, input);";

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    install(
        &mut group,
        &[SETUP, INPUTS, OBJECT_TOKEN, SYMBOL_TOKEN, REGISTER],
    );
    complete(&mut group, SETUP, BUDGET, Value::Bool(true));
    complete(&mut group, INPUTS, BUDGET, Value::Undefined);

    let absent = complete(&mut group, REGISTER, BUDGET, Value::Undefined);
    complete(&mut group, OBJECT_TOKEN, BUDGET, Value::Bool(true));
    let object = complete(&mut group, REGISTER, BUDGET, Value::Undefined);
    assert_eq!(object, absent + 2);

    complete(&mut group, SYMBOL_TOKEN, BUDGET, Value::Bool(true));
    let symbol = complete(&mut group, REGISTER, BUDGET, Value::Undefined);
    assert_eq!(symbol, object + 1);
}

#[cfg(feature = "native-sqlite")]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

// check: FINALIZE68-DURABLE-1, FINALIZE68-WORK-1
#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_reopen_and_fuel_exhaustion_preserve_cells_frontier_and_output() {
    use pigiron::{sqlite::SqliteStore, vm::Endowment};

    const SEAL: &str = "let sealed = 1; out(new Uint8Array([39])); true;";
    const ACTION: &str = r#"
        effects++;
        out(new Uint8Array([41]));
        if (!a.unregister(token)) throw 'lost registrations';
        out(new Uint8Array([43]));
        effects === 1 && callbacks === 0;
    "#;
    const OBSERVE: &str = r#"
        sealed === 1 && effects === 1 && !a.unregister(token) && b.unregister(token)
            && callbacks === 0;
    "#;

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    {
        let store = SqliteStore::open_finalization_cells(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(
            &mut group,
            1,
            &[Endowment {
                name: "out".into(),
                tag: TAG,
            }],
        )
        .unwrap();
        install(&mut group, &[SETUP, SEED, SEAL, ACTION, OBSERVE]);
        complete(&mut group, SETUP, BUDGET, Value::Bool(true));
        complete(&mut group, SEED, BUDGET, Value::Bool(true));
        publish(group, "seed");
    }

    let store = SqliteStore::open_finalization_cells(&path).unwrap();
    let before = store.snapshot().unwrap().unwrap();
    let exact = {
        let mut probe = store.begin(Some("seed")).unwrap();
        complete(&mut probe, SEAL, BUDGET, Value::Bool(true));
        complete(&mut probe, ACTION, BUDGET, Value::Bool(true))
    };
    let mut group = store.begin(Some("seed")).unwrap();
    complete(&mut group, SEAL, BUDGET, Value::Bool(true));
    exhausted(&mut group, ACTION, exact - 1);
    assert_eq!(store.snapshot().unwrap(), Some(before.clone()));
    assert_eq!(
        complete(&mut group, ACTION, exact, Value::Bool(true)),
        exact
    );
    publish(group, "retried");
    drop(store);

    let store = SqliteStore::open_finalization_cells(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(before.frontier, "2");
    assert_eq!(head.frontier, "4");
    let batch = store.batch(&head, "retried").unwrap().unwrap();
    assert_eq!(batch.len(), 3);
    for (index, (record, expected)) in batch.iter().zip([39, 41, 43]).enumerate() {
        assert_eq!(record.ordinal, index as u64);
        assert_eq!(record.tag, TAG);
        assert_eq!(record.payload, [expected]);
    }
    let mut group = store.begin(Some("retried")).unwrap();
    complete(&mut group, OBSERVE, BUDGET, Value::Bool(true));
}
