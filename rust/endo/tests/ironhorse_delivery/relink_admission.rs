#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;
use std::fmt::Write;

#[test]
fn a_relink_admission_refusal_keeps_the_staged_prefix_and_its_reservation() {
    let many_new_names = (0..2_000)
        .map(|i| format!("globalThis.admissionBoundaryFreshName{i};"))
        .collect::<String>();
    let entries = [
        (
            "fill_property_ids",
            "for (let i = 0; i < 63000; ++i) {
                    let object = {};
                    object[Symbol()] = 1;
                }
                emit(new Uint8Array([41]));",
        ),
        ("unknown_binding", many_new_names.as_str()),
        ("work_exhaustion", "for (;;) {}"),
    ];
    let fresh = |limits| {
        DeliveryMachine::create(
            MemoryStore::new(),
            Program::compile(&entries, 7).unwrap(),
            limits,
            b"",
        )
        .unwrap()
    };
    let mut probe = fresh(Limits::default());
    probe
        .deliver(1, "fill_property_ids", 1_000_000_000)
        .unwrap();
    let max_recovery_work = probe.usage().recovery_reserve;
    drop(probe);

    let mut machine = fresh(Limits {
        max_recovery_work,
        ..Limits::default()
    });
    machine
        .deliver(1, "fill_property_ids", 1_000_000_000)
        .unwrap();

    let before = machine.usage();
    let refused = machine.deliver(2, "unknown_binding", 100_000);
    eprintln!(
        "refused: {refused:?}\nbefore: {before:?}\nafter: {:?}",
        machine.usage()
    );
    assert!(matches!(refused, Err(Error::Rejected("VM entry refused"))));
    let after = machine.usage();
    let next = machine.deliver(2, "work_exhaustion", 20);
    eprintln!("next: {next:?}");

    machine.publish([1; 16], b"one").unwrap();
    let committed = machine.committed().unwrap();
    assert_eq!(committed.frontier, 1);
    assert_eq!(committed.pending[0].effects[0].bytes, [41]);
    assert!(matches!(next, Err(Error::Fuel { .. })));
    assert_eq!(after.recovery_attempts, before.recovery_attempts);
    assert_eq!(after.recovery_spent, before.recovery_spent);
}

#[test]
fn known_and_novel_names_keep_their_prices_through_replay() {
    // Prices and outputs from abf8c1b56, before the lookup implementation changed.
    const KNOWN: &str = "'use strict'; emit(new Uint8Array([lookupValue]));";
    const NOVEL: &str =
        "'use strict'; emit(new Uint8Array([lookupValue + ({lookupNovel:1}).lookupNovel]));";
    let padding = [0, 32, 512].map(|count| {
        let mut script = String::from("'use strict';");
        for i in 0..count {
            write!(script, "globalThis.lookupPad{i} = {i};").unwrap();
        }
        script
    });
    let entries = [
        ("empty", padding[0].as_str()),
        ("small", padding[1].as_str()),
        ("large", padding[2].as_str()),
        ("seed", "globalThis.lookupValue = 40;"),
        ("known", KNOWN),
        ("novel", NOVEL),
    ];
    let catalog = || Program::compile(&entries, 7).unwrap();

    fn check<S: HeapStore>(
        store: S,
        reopen: impl Fn(S) -> S,
        catalog: &impl Fn() -> Program,
        padding: &str,
    ) {
        let limits = Limits::default();
        let mut machine = DeliveryMachine::create(store, catalog(), limits, b"").unwrap();
        machine.deliver(1, padding, 1_000_000_000).unwrap();
        machine.deliver(2, "seed", 1_000_000).unwrap();
        machine.publish([1; 16], b"seed").unwrap();
        let seed = machine.committed().unwrap();
        assert!(seed.pending.is_empty());
        let mut machine =
            DeliveryMachine::resume(reopen(machine.into_store()), catalog(), limits).unwrap();
        let known = machine.deliver(3, "known", 37).unwrap();
        assert_eq!(
            (known.raw, known.whole, known.remaining),
            (2_461_336, 37, 0)
        );
        assert!(matches!(
            machine.deliver(4, "novel", 46),
            Err(Error::Fuel { .. })
        ));
        assert_eq!(machine.committed().unwrap(), seed);
        let usage = machine.usage();
        assert_eq!(usage.replay_executions, 1);
        assert_eq!(usage.replay_raw, u128::from(known.raw));
        let novel = machine.deliver(4, "novel", 47).unwrap();
        assert_eq!(
            (novel.raw, novel.whole, novel.remaining),
            (3_084_720, 47, 0)
        );
        machine.publish([2; 16], b"known and novel").unwrap();
        let saved = machine.committed().unwrap();
        assert_eq!(saved.frontier, 4);
        assert_eq!(saved.pending.len(), 1);
        let effects = &saved.pending[0].effects;
        assert_eq!(effects.len(), 2);
        assert_eq!(
            (effects[0].tag, effects[0].bytes.as_slice()),
            (7, &[40][..])
        );
        assert_eq!(
            (effects[1].tag, effects[1].bytes.as_slice()),
            (7, &[41][..])
        );
        let mut machine =
            DeliveryMachine::resume(reopen(machine.into_store()), catalog(), limits).unwrap();
        assert_eq!(machine.committed().unwrap(), saved);
        assert_eq!(machine.deliver(5, "novel", 47).unwrap(), novel);
    }

    for seed in ["empty", "small", "large"] {
        check(MemoryStore::new(), |store| store, &catalog, seed);
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("relink.sqlite");
        let profile = catalog().profile();
        let open = || SqliteHeapStore::open_publication(&db, profile).unwrap();
        check(
            open(),
            |store| {
                drop(store);
                open()
            },
            &catalog,
            seed,
        );
    }
}
