#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    env,
    num::NonZeroU128,
    path::Path,
    process::{self, Command},
};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{Head, NextHead, OutboundRecord, Publication, Reconciliation, Space, StoreGroup},
    vm::{
        admit_guest_compartment, create_promise_combinators_compartment,
        initialize_consumer_for_profile, open_consumer, recover_resolver, release_resolver,
        retain_resolver, run_delivery, run_resolver_delivery, DeliveryProgress, Endowment, Lineage,
        Origin, PinEntropy, Scalar,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
use cold::Fixture;

const PROFILE: ScriptProfile = ScriptProfile::PromiseCombinators;
const LINEAGE: Lineage = Lineage::new([29; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const TAG: u32 = 29;
const BUDGET: u64 = 100_000;

// The opposing calls execute in another compartment. They must enter the
// original callback home and address one shared slot in that home.
const CHILD: &str = r#"
    globalThis.marker = 90;
    (function (win, lose, payload) {
        const first = win.call(Object.freeze({}), payload, 42);
        const second = lose('opposing');
        return first === undefined && second === undefined && globalThis.marker === 90;
    });
"#;

const CHECK: &str = r#"
    const descriptors = Object.getOwnPropertyDescriptor;
    const errors = errorAlias.errors;
    const desc = descriptors(errorAlias, 'errors');
    const a = settledAlias[0], b = settledAlias[1];
    const payloadDesc = descriptors(a, 'value');
    const arrayDesc = descriptors(errors, '0');
    const ok = checks && gets === 2 && thenCalls === 3 && marker === 17
        && anyAlias === errorAlias && errors === errorsAlias && errors.length === 2
        && errors[0] === 43 && errors[1] === payload && payload.error === errorAlias
        && errorAlias instanceof AggregateError
        && Reflect.ownKeys(errorAlias).join(',') === 'errors'
        && desc.value === errors && desc.writable && !desc.enumerable && desc.configurable
        && arrayDesc.writable && arrayDesc.enumerable && arrayDesc.configurable
        && settledAlias === resultAlias && Object.isFrozen(resultAlias)
        && Object.getPrototypeOf(resultAlias) === Array.prototype
        && Object.getPrototypeOf(a) === Object.prototype
        && a.value === payload && a.self === a && Reflect.ownKeys(a).join(',') === 'status,value,self'
        && payloadDesc.writable && payloadDesc.enumerable && payloadDesc.configurable
        && b.status === 'rejected' && b.reason === undefined
        && Object.prototype.hasOwnProperty.call(b, 'reason')
        && lateAny('too late') === undefined;
    out(new Uint8Array([ok ? 70 : 0]));
"#;

fn setup_source() -> String {
    format!(
        r#"
        globalThis.marker = 17;
        var gets = 0, thenCalls = 0, checks = true, payload = {{}};
        var settledAlias, resultAlias, anyAlias, errorAlias, errorsAlias, lateAny;
        var child = new Compartment();
        function Capability(executor) {{
            executor(value => {{
                resultAlias = value;
                out(new Uint8Array([31]));
                return 62;
            }}, reason => {{ throw reason; }});
            return payload;
        }}
        const staticProto = {{
            get resolve() {{ gets++; return input => input; }},
            get [Symbol.species]() {{ throw 'unwanted species lookup'; }}
        }};
        Object.setPrototypeOf(Capability, staticProto);
        globalThis.start = function () {{
            let fulfill, reject;
            const sync = {{ get then() {{
                return function (good, bad) {{
                    thenCalls++;
                    checks = checks && this === sync && good !== bad
                        && good.length === 1 && bad.name === ''
                        && !Object.prototype.hasOwnProperty.call(good, 'prototype');
                    good(payload);
                    bad('opposing');
                }};
            }} }};
            const delay = {{ then(good, bad) {{
                thenCalls++;
                fulfill = good;
                reject = bad;
            }} }};
            checks = checks && Promise.allSettled.call(Capability, [sync, delay]) === payload;

            let native, resumed, again;
            native = new Promise((resolve, reject) => {{ globalThis.nativeReply = reject; }});
            resumed = new Promise(resolve => {{ globalThis.resumeReply = resolve; }});
            again = new Promise(resolve => {{ globalThis.checkReply = resolve; }});
            (async function () {{
                try {{
                    const useInChild = child.evaluate({CHILD:?});
                    function AnyCapability(executor) {{ return new Promise(executor); }}
                    Object.defineProperty(AnyCapability, 'resolve', {{ get() {{
                        gets++;
                        return input => input;
                    }} }});
                    const alias = {{ then(good, bad) {{ thenCalls++; lateAny = bad; }} }};
                    const result = Promise.any.call(AnyCapability, [native, alias]);
                    result.catch(reason => {{
                        anyAlias = errorAlias = reason;
                        errorsAlias = reason.errors;
                        payload.error = reason;
                        out(new Uint8Array([51]));
                    }});

                    // After clearing the source aliases, only the suspended guest
                    // activation and the private slot keep this callback pair alive.
                    const lose = fulfill, win = reject;
                    fulfill = reject = undefined;
                    await resumed;
                    out(new Uint8Array([21]));
                    checks = checks && lateAny(payload) === undefined && lateAny(99) === undefined;
                    checks = checks && win() === 62 && useInChild(lose, win, payload);
                    settledAlias = resultAlias;
                    checks = checks && settledAlias.length === 2
                        && settledAlias[0].status === 'fulfilled' && settledAlias[0].value === payload;
                    settledAlias[0].self = settledAlias[0];
                    Object.defineProperty(settledAlias[0], 'status', {{
                        get() {{ throw 'snapshot getter'; }},
                        set(value) {{ throw 'snapshot setter'; }},
                        enumerable: true,
                        configurable: true
                    }});
                    Object.freeze(settledAlias);
                    out(new Uint8Array([41]));

                    await again;
                    checks = checks && useInChild(win, lose, payload);
                    {CHECK}
                }} catch (reason) {{
                    out(new Uint8Array([1]));
                    throw reason;
                }}
            }})();
        }};
    "#
    )
}

const CREATE: &str = "globalThis.start(); globalThis.start = undefined;";
const CLEAR: &str = r#"
    globalThis.resumeReply = globalThis.nativeReply = globalThis.checkReply = undefined;
    out(new Uint8Array([11]));
"#;

const REVISIONS: [&str; 4] = ["pending", "mixed", "settled", "duplicates"];
const OUTPUTS: [&[u8]; 4] = [&[11], &[21, 31, 41], &[51], &[70]];
const PIN_NAMES: [&str; 3] = ["resumeReply", "nativeReply", "checkReply"];

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn assert_batch(store: &SqliteStore, head: &Head, phase: usize) {
    let revision = REVISIONS[phase];
    let expected: Vec<_> = OUTPUTS[phase]
        .iter()
        .enumerate()
        .map(|(ordinal, byte)| OutboundRecord {
            revision: revision.into(),
            ordinal: ordinal as u64,
            tag: TAG,
            payload: vec![*byte],
        })
        .collect();
    assert_eq!(store.batch(head, revision).unwrap(), Some(expected));
}

fn seed(store: &SqliteStore) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_promise_combinators_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    let source = setup_source();
    for script in [&source, CREATE, CLEAR] {
        install(&mut group, script);
    }
    let run = |group: &mut _, script| {
        let DeliveryProgress::Quiescent { fuel } = run_delivery(group, 1, script, BUDGET).unwrap()
        else {
            panic!("setup did not quiesce: {script}");
        };
        assert_eq!(fuel.schedule, "pigiron-script-work-29");
    };
    run(&mut group, &source);
    let child = compile_artifact_for_profile(CHILD, PROFILE).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &child).unwrap();
    run(&mut group, CREATE);
    for (index, name) in PIN_NAMES.iter().enumerate() {
        let pin = retain_resolver(
            &mut group,
            ORIGIN,
            &name.encode_utf16().collect::<Vec<_>>(),
            PinEntropy::new([index as u8 + 1; 16]),
            REVISIONS[0],
        )
        .unwrap()
        .unwrap_or_else(|| panic!("missing resolver {name}"));
        assert_eq!(pin.serial().get(), index as u128 + 1);
    }
    run(&mut group, CLEAR);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: REVISIONS[0].into(),
                format_version: "29+consumer-invoke-1".into(),
                consumer: vec![29],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    assert_batch(store, &store.snapshot().unwrap().unwrap(), 0);
}

fn advance(store: &SqliteStore, phase: usize, exact: Option<u64>, crash: bool) -> u64 {
    let before = store.snapshot().unwrap().unwrap();
    assert_eq!(before.format_version, "29+consumer-invoke-1");
    assert_eq!(before.revision, REVISIONS[phase - 1]);
    let token = recover_resolver(
        store,
        &before,
        ORIGIN,
        NonZeroU128::new(phase as u128).unwrap(),
    )
    .unwrap()
    .unwrap();
    let mut group = open_consumer(store, &before, LINEAGE).unwrap();
    let reply = Scalar::NumberBits(43.0f64.to_bits());
    if let Some(exact) = exact {
        assert!(matches!(
            run_resolver_delivery(&mut group, ORIGIN, &token, reply, exact - 1).unwrap(),
            DeliveryProgress::FuelExhausted { fuel } if fuel.consumed < exact
        ));
        assert_eq!(store.snapshot().unwrap(), Some(before.clone()));
        assert_eq!(store.batch(&before, REVISIONS[phase]).unwrap(), None);
        if crash {
            process::exit(17);
        }
    }
    let DeliveryProgress::Quiescent { fuel } =
        run_resolver_delivery(&mut group, ORIGIN, &token, reply, exact.unwrap_or(BUDGET)).unwrap()
    else {
        panic!("resolver delivery failed at {}", REVISIONS[phase]);
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-29+consumer-invoke-1");
    if let Some(exact) = exact {
        assert_eq!(fuel.consumed, exact);
    }
    assert!(release_resolver(&mut group, ORIGIN, &token).unwrap());
    assert!(matches!(
        group.commit(
            NextHead {
                revision: REVISIONS[phase].into(),
                format_version: before.format_version,
                consumer: before.consumer,
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let after = store.snapshot().unwrap().unwrap();
    assert_batch(store, &after, phase);
    fuel.consumed
}

type PointRow = (u8, Vec<u8>, Vec<u8>);

fn persisted_points(path: &Path) -> Vec<PointRow> {
    let connection = rusqlite::Connection::open(path).unwrap();
    let mut query = connection
        .prepare(
            "SELECT space, key, value FROM pigiron_record
             UNION ALL SELECT 1, key, value FROM pigiron_collection
             UNION ALL SELECT 5, key, value FROM pigiron_set_mask_pack ORDER BY 1, 2",
        )
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn assert_aggregate_points(points: &[PointRow], phase: usize) {
    const AGGREGATE: &[u8] = b"script-promise-combinator/";
    const ELEMENT: &[u8] = b"script-promise-combinator-element/";
    const SLOT: &[u8] = b"script-promise-combinator-slot/";
    let family = |prefix: &[u8]| {
        points
            .iter()
            .filter_map(move |(space, key, value)| {
                if *space != Space::Execution as u8 {
                    return None;
                }
                key.strip_prefix(prefix)
                    .map(|suffix| (suffix, value.as_slice()))
            })
            .collect::<Vec<_>>()
    };
    let aggregates = family(AGGREGATE);
    let elements = family(ELEMENT);
    let slots = family(SLOT);
    assert_eq!(aggregates.len(), 2);
    assert_eq!(elements.len(), 6);
    assert_eq!(slots.len(), 4);

    for (aggregate, header) in aggregates {
        assert_eq!(aggregate.len(), 8);
        assert_eq!(header.len(), 46);
        let kind = usize::from(header[0]);
        let home = &header[1..9];
        let pending = [[1, 2], [0, 1], [0, 0], [0, 0]][phase][kind];
        assert_eq!(&header[33..41], &[0, 0, 0, 2, 0, 0, 0, 2]);
        assert_eq!(&header[41..46], &[0, 0, 0, pending, 1]);
        for index in 0..2u32 {
            let key = [aggregate, &index.to_be_bytes()].concat();
            let (_, slot) = slots.iter().find(|(suffix, _)| *suffix == key).unwrap();
            assert_eq!(slot.len(), 24);
            let (fulfill, reject) = (&slot[..8], &slot[8..16]);
            assert_ne!(reject, [0; 8]);
            assert_ne!(fulfill, reject);
            assert_eq!(fulfill == [0; 8], kind == 1);
            let filled = match (kind, index) {
                (0, 0) => true,
                (0, 1) | (1, 1) => phase >= 1,
                (1, 0) => phase >= 2,
                _ => unreachable!(),
            };
            assert_eq!(slot[16..] != [0; 8], filled);
            for (role, callback) in [(0, fulfill), (1 + kind as u8, reject)] {
                if callback == [0; 8] {
                    continue;
                }
                let (_, record) = elements.iter().find(|(id, _)| *id == callback).unwrap();
                assert_eq!(
                    *record,
                    [&[role], home, aggregate, &index.to_be_bytes()].concat()
                );
            }
        }
    }
}

#[test]
#[ignore = "fresh process entry"]
fn promise_combinators_child() {
    let path = env::var_os("PIGIRON_COMBINATORS_SQLITE").unwrap();
    let phase = env::var("PIGIRON_COMBINATORS_PHASE")
        .unwrap()
        .parse()
        .unwrap();
    let store = SqliteStore::open(path).unwrap();
    if phase == 0 {
        seed(&store);
    } else {
        let exact = env::var("PIGIRON_COMBINATORS_FUEL")
            .unwrap()
            .parse()
            .unwrap();
        let crash = env::var_os("PIGIRON_COMBINATORS_CRASH").is_some();
        advance(&store, phase, Some(exact), crash);
    }
}

fn child(path: &Path, phase: usize, exact: u64, crash: bool) {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "promise_combinators_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_COMBINATORS_SQLITE", path)
        .env("PIGIRON_COMBINATORS_PHASE", phase.to_string())
        .env("PIGIRON_COMBINATORS_FUEL", exact.to_string())
        .env_remove("PIGIRON_COMBINATORS_CRASH");
    if crash {
        command.env("PIGIRON_COMBINATORS_CRASH", "1");
    }
    let child = command.output().unwrap();
    assert_eq!(
        child.status.code(),
        Some(if crash { 17 } else { 0 }),
        "phase {phase}:\n{}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
}

#[test]
fn promise_combinators_keep_the_same_frontier_through_subprocess_restarts() {
    let warm_fixture = Fixture::new();
    let warm = SqliteStore::open(warm_fixture.path()).unwrap();
    let cold_fixture = Fixture::new();
    let cold_path = cold_fixture.path();
    seed(&warm);
    for phase in 0..REVISIONS.len() {
        let exact = if phase == 0 {
            0
        } else {
            advance(&warm, phase, None, false)
        };
        if phase == 1 {
            let points = persisted_points(&cold_path);
            child(&cold_path, phase, exact, true);
            let cold = SqliteStore::open(&cold_path).unwrap();
            let head = cold.snapshot().unwrap().unwrap();
            assert_eq!(head.revision, REVISIONS[phase - 1]);
            assert_eq!(cold.batch(&head, REVISIONS[phase]).unwrap(), None);
            assert_eq!(
                cold.reconcile(Some(&head.revision), REVISIONS[phase], true),
                Reconciliation::Unpublished
            );
            assert_eq!(persisted_points(&cold_path), points);
        }
        child(&cold_path, phase, exact, false);
        let cold = SqliteStore::open(&cold_path).unwrap();
        let head = cold.snapshot().unwrap().unwrap();
        assert_eq!(warm.snapshot().unwrap().as_ref(), Some(&head));
        assert_batch(&cold, &head, phase);
        let points = persisted_points(&cold_path);
        assert_aggregate_points(&points, phase);
        assert_eq!(persisted_points(&warm_fixture.path()), points);
    }
}
