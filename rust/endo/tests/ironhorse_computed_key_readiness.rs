//! Frozen native delivery observations around computed-key intrinsic preparation.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore, SmallState};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryReceipt;

const FUEL: u64 = 1_000_000;
const SEED: &str = "globalThis.probeKey = 'p'; globalThis.probeTarget = { p: 7 };";

// Observed on 29a8e179f using these exact scripts and D2 catalog.
// The first refused debit and successful gross replay debit both equal raw.
#[derive(Clone, Copy, Debug)]
struct Frozen {
    raw: u64,
    settled_before_refusal: u64,
    installed_names: u32,
    total_names: u32,
}

fn expect_output<S: HeapStore>(machine: &DeliveryMachine<S>, ordinal: u64, expected: &[u8]) {
    let head = machine.committed().unwrap();
    assert_eq!(head.frontier, ordinal);
    let effects = &head.pending.last().unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].tag, 7);
    assert_eq!(effects[0].bytes, expected);
}

fn expect_names(store: &impl HeapStore, count: usize, frozen: Frozen) {
    let state = SmallState::decode(&store.read_small_state().unwrap()).unwrap();
    let total = u32::try_from(state.names.len()).unwrap();
    assert_eq!(total, frozen.total_names);
    assert_eq!(state.name_floor.unwrap_or(total), frozen.installed_names);
    let seen: Vec<_> = state
        .names
        .iter()
        .filter_map(|name| name.as_str())
        .filter(|name| name.starts_with("runtimeKeyProbe"))
        .collect();
    let names: Vec<_> = (0..count).map(|i| format!("runtimeKeyProbe{i}")).collect();
    assert_eq!(seen, names);
}

fn seed<S: HeapStore>(store: S, program: Program) -> DeliveryMachine<S> {
    let mut machine = DeliveryMachine::create(store, program, Limits::default(), b"").unwrap();
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    machine
}

fn exercise<S: HeapStore>(
    stores: (S, S),
    reopen: impl Fn(S) -> S,
    program: impl Fn() -> Program,
    count: usize,
    initial: &[u8],
    subsequent: &[u8],
    frozen: Frozen,
) {
    let limits = Limits::default();
    let (warm_store, cold_store) = stores;
    let mut warm = seed(warm_store, program());
    let whole = frozen.raw >> 16;
    assert_eq!(
        warm.deliver(2, "work", FUEL).unwrap(),
        DeliveryReceipt {
            raw: frozen.raw,
            whole,
            remaining: FUEL - whole
        }
    );
    warm.publish([2; 16], b"warm").unwrap();
    expect_output(&warm, 2, initial);
    expect_names(&warm.into_store(), count, frozen);

    let boot = seed(cold_store, program());
    let seed = boot.committed().unwrap();
    let mut cold = DeliveryMachine::resume(reopen(boot.into_store()), program(), limits).unwrap();
    assert_eq!(cold.committed().unwrap(), seed);
    let refused = cold.deliver(2, "work", whole - 1).unwrap_err();
    let Error::Fuel {
        attempted_raw: Some(attempted),
        attempted_whole: Some(refused_whole),
        last_settled_raw: settled,
        remaining: 0,
    } = refused
    else {
        panic!("unexpected refusal: {refused:?}");
    };
    assert_eq!(refused_whole, whole);
    assert_eq!(settled, frozen.settled_before_refusal);
    assert_eq!(attempted, frozen.raw);
    assert_eq!(cold.committed().unwrap(), seed);
    assert_eq!(
        cold.deliver(2, "work", whole).unwrap(),
        DeliveryReceipt {
            raw: frozen.raw,
            whole,
            remaining: 0,
        }
    );

    assert!(matches!(
        cold.deliver(3, "fail", 0),
        Err(Error::Fuel { .. })
    ));
    let usage = cold.usage();
    assert_eq!(usage.replay_executions, 1);
    assert_eq!(usage.replay_raw, u128::from(frozen.raw));
    assert_eq!(usage.replay_gross_raw, u128::from(frozen.raw));
    assert_eq!(cold.committed().unwrap(), seed);
    cold.publish([2; 16], b"replayed").unwrap();
    expect_output(&cold, 2, initial);

    let published = cold.committed().unwrap();
    let store = reopen(cold.into_store());
    expect_names(&store, count, frozen);
    let mut resumed = DeliveryMachine::resume(store, program(), limits).unwrap();
    assert_eq!(resumed.committed().unwrap(), published);
    resumed.deliver(3, "read", FUEL).unwrap();
    resumed.publish([3; 16], b"cold read").unwrap();
    expect_output(&resumed, 3, subsequent);
}

fn crossstore(
    work: &str,
    read: &str,
    count: usize,
    initial: &[u8],
    subsequent: &[u8],
    frozen: Frozen,
) {
    let program = || {
        Program::compile_combined_lookup(
            &[
                ("seed", SEED),
                ("work", work),
                ("fail", "0;"),
                ("read", read),
            ],
            7,
        )
        .unwrap()
    };
    exercise(
        (MemoryStore::new(), MemoryStore::new()),
        |store| store,
        program,
        count,
        initial,
        subsequent,
        frozen,
    );
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("cold.sqlite");
    let profile = program().profile();
    let open = || SqliteHeapStore::open_publication(&db, profile).unwrap();
    exercise(
        (
            SqliteHeapStore::open_publication(&dir.path().join("warm.sqlite"), profile).unwrap(),
            open(),
        ),
        |store| {
            drop(store);
            open()
        },
        program,
        count,
        initial,
        subsequent,
        frozen,
    );
}

#[test]
fn locked_computed_key_readiness_crossstore() {
    for (action, value, observations) in [
        (
            "out[0] = probeTarget.p;",
            7,
            [
                (2_837_856, 2_706_784, 472),
                (3_231_640, 3_100_568, 472),
                (60_108_032, 59_976_960, 472),
            ],
        ),
        (
            "out[0] = probeTarget[probeKey];",
            7,
            [
                (3_034_464, 2_903_392, 472),
                (3_428_248, 3_297_176, 473),
                (60_304_640, 60_173_568, 600),
            ],
        ),
        (
            "probeTarget[probeKey] = probeTarget.p + 16; out[0] = probeTarget.p;",
            23,
            [
                (3_624_288, 3_493_216, 472),
                (4_018_072, 3_887_000, 473),
                (60_894_464, 60_763_392, 600),
            ],
        ),
    ] {
        for (count, (raw, settled_before_refusal, installed_names)) in
            [0u32, 1, 128].into_iter().zip(observations)
        {
            let names = (0..count)
                .map(|i| format!(r#""runtimeKeyProbe{i}":{i}"#))
                .collect::<Vec<_>>()
                .join(",");
            let work = format!(
                "const out = new Uint8Array(1);
                 JSON.parse('{{{names}}}');
                 {action}
                 emit(out);"
            );
            crossstore(
                &work,
                "const bytes = new Uint8Array(1); bytes[0] = probeTarget.p; emit(bytes);",
                count as usize,
                &[value],
                &[value],
                Frozen {
                    raw,
                    settled_before_refusal,
                    installed_names,
                    total_names: 472 + count,
                },
            );
        }
    }
}

#[test]
fn computed_key_coercion_and_accessor_order_crossstore() {
    crossstore(
        r#"
            let audit = 0;
            const target = {
                v: 7,
                get p() { audit = audit * 10 + 2; return this.v; },
                set p(value) { audit = audit * 10 + 3; this.v = value; }
            };
            const key = {
                [Symbol.toPrimitive](hint) {
                    audit = audit * 10 + (hint === 'string' ? 1 : 9);
                    return 'p';
                }
            };
            const out = new Uint8Array(4);
            JSON.parse('{"runtimeKeyProbe0":0}');
            out[0] = target[key];
            target[key] = 91;
            out[1] = target.v;
            out[2] = audit >> 8;
            out[3] = audit & 255;
            probeTarget.p = target.v;
            emit(out);
        "#,
        "const bytes = new Uint8Array(1); bytes[0] = probeTarget.p; emit(bytes);",
        1,
        &[7, 91, 4, 189],
        &[91],
        Frozen {
            raw: 13_891_752,
            settled_before_refusal: 13_760_680,
            installed_names: 478,
            total_names: 478,
        },
    );
}
