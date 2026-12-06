use super::{DeliveryMachine, Error, Limits, Program, SqliteHeapStore, FUEL};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_vm::DeliveryReceipt;
use serde::Deserialize;

const SEED: &str =
    include_str!("../../../engine/targets/native/fixtures/native-combined-discovery/seed.js");
const MIXED: &str =
    include_str!("../../../engine/targets/native/fixtures/native-combined-discovery/mixed.js");
const MATRIX: &str =
    include_str!("../../../engine/targets/native/fixtures/native-combined-discovery/receipts.json");
const OUTPUT: [u8; 18] = [1, 1, 1, 1, 2, 2, 2, 2, 0, 1, 2, 3, 4, 5, 6, 7, 7, 0];

#[derive(Deserialize, Debug)]
struct Layout {
    prototype: bool,
    compact: bool,
    count: usize,
    raw: u64,
}

fn publish_seed<S: HeapStore>(store: S, catalog: Program) -> S {
    let mut machine = DeliveryMachine::create(store, catalog, Limits::default(), b"").unwrap();
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    machine.into_store()
}

fn run<S: HeapStore>(store: S, catalog: Program, layout: &Layout) {
    let mut machine = DeliveryMachine::resume(store, catalog, Limits::default()).unwrap();
    let seed = machine.committed().unwrap();
    let whole = layout.raw >> 16;
    let err = machine.deliver(2, "mixed", whole - 1).unwrap_err();
    assert!(matches!(err, Error::Fuel { .. }), "{layout:?}: {err:?}");
    assert_eq!(machine.committed().unwrap(), seed);
    let receipt = machine.deliver(2, "mixed", whole).unwrap();
    assert_eq!(
        receipt,
        DeliveryReceipt {
            raw: layout.raw,
            whole,
            remaining: 0
        },
        "{layout:?}"
    );
    // The refused successor forces the same combined selector during private replay.
    let err = machine.deliver(3, "next", 0).unwrap_err();
    assert!(matches!(err, Error::Fuel { .. }), "{err:?}");
    assert_eq!(machine.usage().replay_executions, 1);
    assert_eq!(machine.usage().replay_raw, u128::from(receipt.raw));
    assert_eq!(machine.committed().unwrap(), seed);
    machine.deliver(3, "next", FUEL).unwrap();
    machine.publish([2; 16], b"combined").unwrap();
    let saved = machine.committed().unwrap();
    assert_eq!(saved.frontier, 3);
    let effects = &saved.pending.last().unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].tag, 7);
    assert_eq!(effects[0].bytes, OUTPUT);
}

#[test]
fn mixed_prices_rollback_and_replay() {
    let layouts: Vec<Layout> = serde_json::from_str(MATRIX).unwrap();
    assert_eq!(layouts.len(), 16);
    for layout in &layouts {
        let seed = SEED
            .replace("@COUNT@", &layout.count.to_string())
            .replace("@COMPACT@", if layout.compact { "true" } else { "false" })
            .replace(
                "@PROTOTYPE@",
                if layout.prototype { "true" } else { "false" },
            );
        let entries = [("seed", seed.as_str()), ("mixed", MIXED), ("next", "0;")];
        let program = || Program::compile_combined(&entries, 7).unwrap();
        run(
            publish_seed(MemoryStore::new(), program()),
            program(),
            layout,
        );
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("d1.sqlite");
        let profile = program().profile();
        let open = || SqliteHeapStore::open_publication(&db, profile).unwrap();
        drop(publish_seed(open(), program()));
        run(open(), program(), layout);
    }
}

#[test]
fn combined_catalog_isolation() {
    let entries = [("entry", "0;")];
    let combined = Program::compile_combined(&entries, 7).unwrap();
    let profile = combined.profile();
    let make = || Program::compile_combined(&entries, 7).unwrap();
    let prior = [
        Program::compile,
        Program::compile_sort,
        Program::compile_typed_sort,
    ];
    for compile in prior {
        let other = compile(&entries, 7).unwrap();
        assert_ne!(profile, other.profile());
        let fresh =
            DeliveryMachine::create(MemoryStore::new(), make(), Limits::default(), b"").unwrap();
        assert!(DeliveryMachine::resume(fresh.into_store(), other, Limits::default()).is_err());
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("catalog.sqlite");
        let store = SqliteHeapStore::open_publication(&db, profile).unwrap();
        drop(DeliveryMachine::create(store, make(), Limits::default(), b"").unwrap());
        assert!(
            SqliteHeapStore::open_publication(&db, compile(&entries, 7).unwrap().profile())
                .is_err()
        );
    }
}
