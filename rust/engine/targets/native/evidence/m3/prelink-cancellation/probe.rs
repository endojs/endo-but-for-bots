#![cfg(feature = "native-delivery")]
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryControl;
use std::sync::{atomic::AtomicBool, Arc};

const FUEL: u64 = 100_000_000;
const SEED: &str = r#"
globalThis.probeState = { marker: 7 };
const padding = 'x'.repeat(48);
for (let i = 0; i < 424; i++) JSON.parse('{"cancelHistory' + padding + i + '":0}');
"#;
const NOVEL: &str = r#"
probeState.novelBeforeCancellation = probeState.marker + 1;
emit(new Uint8Array([probeState.novelBeforeCancellation]));
"#;

fn catalog() -> Program {
    Program::compile_combined_lookup(
        &[
            ("seed", SEED),
            (
                "prefix",
                "probeState.marker += 10; emit(new Uint8Array([probeState.marker]));",
            ),
            ("novel", NOVEL),
            ("malformed", NOVEL),
        ],
        7,
    )
    .unwrap()
}

fn control() -> DeliveryControl {
    DeliveryControl {
        cancellation: Some(Arc::new(AtomicBool::new(true))),
        ..DeliveryControl::default()
    }
}

fn run<S: HeapStore>(store: S, reopen: impl FnOnce(S) -> S, backend: &str) {
    let limits = Limits::default();
    let early = std::env::var_os("IH_PRELINK_CANCEL_EARLY").is_some();
    let mut machine = DeliveryMachine::create(store, catalog(), limits, b"").unwrap();
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    let mut machine =
        DeliveryMachine::resume(reopen(machine.into_store()), catalog(), limits).unwrap();
    let predecessor = machine.committed().unwrap();
    machine.deliver(2, "prefix", FUEL).unwrap();

    for (label, ordinal, entry, fuel, expected) in [
        ("unknown", 3, "absent", FUEL, "unknown entry"),
        ("wrong-ordinal", 4, "novel", FUEL, "wrong input position"),
        (
            "unrepresentable-fuel",
            3,
            "novel",
            u64::MAX,
            "unrepresentable fuel",
        ),
    ] {
        println!("phase backend={backend} {label}");
        let error = machine
            .deliver_controlled(ordinal, entry, fuel, control())
            .unwrap_err();
        assert!(matches!(error, Error::Rejected(label) if label == expected));
        assert_eq!(machine.committed().unwrap(), predecessor);
        assert_eq!(machine.usage().inputs, 1);
        println!("result {error:?} inputs=1");
    }
    println!("phase backend={backend} malformed");
    let error = machine
        .deliver_controlled(3, "malformed", FUEL, control())
        .unwrap_err();
    assert!(matches!(
        (&error, early),
        (Error::Rejected("VM entry refused"), false) | (Error::Cancelled, true)
    ));
    assert_eq!(machine.committed().unwrap(), predecessor);
    let expected_inputs = u64::from(!early);
    assert_eq!(machine.usage().inputs, expected_inputs);
    println!("result {error:?} inputs={expected_inputs}");
    if early {
        machine.deliver(2, "prefix", FUEL).unwrap();
    }

    println!("phase backend={backend} pre-cancelled-valid");
    let error = machine
        .deliver_controlled(3, "novel", FUEL, control())
        .unwrap_err();
    assert!(matches!(error, Error::Cancelled));
    assert_eq!(machine.committed().unwrap(), predecessor);
    assert_eq!(machine.usage().inputs, 0);
    assert_eq!(machine.usage().output_records, 0);
    println!("result {error:?} inputs=0 outputs=0");

    println!("phase backend={backend} funded-valid");
    machine.deliver(2, "prefix", FUEL).unwrap();
    let receipt = machine.deliver(3, "novel", FUEL).unwrap();
    assert_eq!(machine.usage().inputs, 2);
    machine.publish([2; 16], b"retry").unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.frontier, 3);
    let observed: Vec<_> = published
        .pending
        .last()
        .unwrap()
        .effects
        .iter()
        .map(|effect| (effect.tag, effect.bytes.as_slice()))
        .collect();
    assert_eq!(observed, [(7, &[17][..]), (7, &[18][..])]);
    println!("result {receipt:?} frontier=3 effects={observed:?}");
}

#[test]
fn prelink_cancellation() {
    run(MemoryStore::new(), |s| s, "memory");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cancel.db");
    let profile = catalog().profile();
    let open = || SqliteHeapStore::open_publication(&path, profile).unwrap();
    run(
        open(),
        |store| {
            drop(store);
            open()
        },
        "sqlite",
    );
}
