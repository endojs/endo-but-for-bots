#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::publication::Effect;
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;

const TAG: u32 = 7;
const FUNDED: u64 = 1_000_000;
const BACKING: &str = "[99, 41, 42, 43, 44, 45, 46, 47, 48, 49, 98, 97]";
const OFFSET_ZERO_BACKING: &str = "[41, 42, 43, 44, 45, 46, 47, 48, 49, 98, 97, 96]";
const PAYLOAD: [u8; 9] = [41, 42, 43, 44, 45, 46, 47, 48, 49];

struct Case {
    setup: &'static str,
    backing: &'static str,
    offset: usize,
    length: usize,
    raw_above_empty: u64,
}

// IH-ACC-COPY-1: the valid empty call charges 16 raw, and these margins
// subtract that 16 from the independently calculated copy/allocation debit.
const CASES: [Case; 6] = [
    Case {
        setup: "setup_empty",
        backing: BACKING,
        offset: 1,
        length: 0,
        raw_above_empty: 0,
    },
    Case {
        setup: "setup_one",
        backing: BACKING,
        offset: 1,
        length: 1,
        raw_above_empty: 16_392,
    },
    Case {
        setup: "setup_two",
        backing: BACKING,
        offset: 1,
        length: 2,
        raw_above_empty: 32_776,
    },
    Case {
        setup: "setup_eight",
        backing: BACKING,
        offset: 1,
        length: 8,
        raw_above_empty: 131_080,
    },
    Case {
        setup: "setup_nine",
        backing: BACKING,
        offset: 1,
        length: 9,
        raw_above_empty: 147_472,
    },
    Case {
        setup: "setup_nine_at_zero",
        backing: OFFSET_ZERO_BACKING,
        offset: 0,
        length: 9,
        raw_above_empty: 147_472,
    },
];

fn catalog() -> Program {
    let setups: Vec<_> = CASES
        .iter()
        .map(|case| {
            let source = format!(
                "\"use strict\"; const backing = new Uint8Array({}); \
                 globalThis.payload = new Uint8Array(backing.buffer, {}, {});",
                case.backing, case.offset, case.length,
            );
            (case.setup, source)
        })
        .collect();
    let mut scripts: Vec<_> = setups
        .iter()
        .map(|(name, source)| (*name, source.as_str()))
        .collect();
    scripts.push(("emit_payload", "\"use strict\"; emit(globalThis.payload);"));
    Program::compile(&scripts, TAG).unwrap()
}

fn run_case<S: HeapStore>(case: &Case, store: S, reopen_store: impl Fn(S) -> S) -> u64 {
    let limits = Limits::default();
    let mut machine = DeliveryMachine::create(store, catalog(), limits, b"initial").unwrap();
    machine.deliver(1, case.setup, FUNDED).unwrap();
    machine.publish([1; 16], b"setup").unwrap();
    let seed = machine.committed().unwrap();
    assert_eq!(seed.metadata.frontier, 1);
    assert_eq!(seed.metadata.transaction, b"setup");
    assert!(seed.pending.iter().all(|batch| batch.effects.is_empty()));

    // This warm observation supplies only the common base and the replay
    // thresholds. The table supplies the independent payload-price margins.
    let warm = machine.deliver(2, "emit_payload", FUNDED).unwrap();
    assert_eq!(warm.whole, warm.raw >> 16);
    assert_eq!(warm.remaining, FUNDED - warm.whole);
    machine.abort().unwrap();
    assert_eq!(machine.committed().unwrap(), seed);

    let store = reopen_store(machine.into_store());
    let mut machine = DeliveryMachine::resume(store, catalog(), limits).unwrap();
    assert_eq!(machine.committed().unwrap(), seed);
    let cold = machine.deliver(2, "emit_payload", FUNDED).unwrap();
    assert_eq!(cold, warm, "funded receipt for {}", case.setup);
    machine.abort().unwrap();

    if let Some(short) = warm.whole.checked_sub(1) {
        match machine.deliver(2, "emit_payload", short) {
            Err(Error::Fuel {
                attempted_raw: Some(raw),
                attempted_whole: Some(whole),
                remaining: 0,
                ..
            }) => {
                assert_eq!(whole, raw >> 16);
                assert!(short < whole);
                assert!(raw <= warm.raw);
            }
            other => panic!("one-short receipt for {}: {other:?}", case.setup),
        }
        assert_eq!(machine.committed().unwrap(), seed);
    }

    let exact = machine.deliver(2, "emit_payload", warm.whole).unwrap();
    assert_eq!(exact.raw, warm.raw);
    assert_eq!(exact.whole, warm.whole);
    assert_eq!(exact.remaining, 0);
    assert_eq!(machine.committed().unwrap(), seed);
    machine.publish([2; 16], b"emitted").unwrap();
    let store = reopen_store(machine.into_store());
    let machine = DeliveryMachine::resume(store, catalog(), limits).unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.metadata.frontier, 2);
    assert_eq!(published.metadata.transaction, b"emitted");
    assert_ne!(published.metadata.head, seed.metadata.head);
    let effects: Vec<_> = published
        .pending
        .into_iter()
        .flat_map(|batch| batch.effects)
        .collect();
    assert_eq!(
        effects,
        vec![Effect {
            tag: TAG,
            bytes: PAYLOAD[..case.length].to_vec(),
        }],
        "durable payload for {}",
        case.setup,
    );
    warm.raw
}

fn check_prices(raw: &[u64]) {
    assert_eq!(raw.len(), CASES.len());
    for (case, &observed) in CASES.iter().zip(raw) {
        assert_eq!(
            observed,
            raw[0] + case.raw_above_empty,
            "independent payload price margin for {}",
            case.setup,
        );
    }
}

#[test]
fn matched_emit_margins_survive_memory_resume() {
    let raw: Vec<_> = CASES
        .iter()
        .map(|case| run_case(case, MemoryStore::new(), |store| store))
        .collect();
    check_prices(&raw);
}

#[test]
fn matched_emit_margins_survive_sqlite_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let profile = catalog().profile_for(Limits::default());
    let raw: Vec<_> = CASES
        .iter()
        .map(|case| {
            let path = dir.path().join(format!("{}.sqlite", case.setup));
            let store = SqliteHeapStore::open_publication(&path, profile).unwrap();
            run_case(case, store, |store| {
                drop(store);
                SqliteHeapStore::open_publication(&path, profile).unwrap()
            })
        })
        .collect();
    check_prices(&raw);
}
