//! Exercise the opt-in native profile through the consumer-facing writer API.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, Checkpoint, MemoryStore, NextHead, OutboundRecord, PointKey, Publication,
        Reconciliation, Space, Store, StoreErrorKind, StoreGroup, FINALIZATION_CELLS_FORMAT,
        FINALIZATION_CLEANUP_FORMAT,
    },
    vm::{
        create_finalization_cells_compartment, create_finalization_registry_compartment,
        run_cleanup_delivery, run_collection, run_delivery, CleanupDeliveryInput, CollectionInput,
        DeliveryProgress, Endowment,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry69;
const BUDGET: u64 = 500_000;
const COMPARTMENT: u64 = 1;
const TAG: u32 = 69;
const ALL: CleanupDeliveryInput = CleanupDeliveryInput {
    callback_limit: u64::MAX,
};
const ZERO: CleanupDeliveryInput = CleanupDeliveryInput { callback_limit: 0 };

const SEED: &str = r#"
    let target = {};
    const token = {};
    const owner = new FinalizationRegistry(number => {
        out(new Uint8Array([number]));
        if (number === 1) {
            Promise.resolve().then(() => out(new Uint8Array([4])));
        }
        if (number === 2) throw "finish after synchronous callbacks";
    });
    const other = new FinalizationRegistry(number => out(new Uint8Array([number])));
    owner.register(target, 1);
    other.register(target, 5);
    owner.register(target, 3, token);
    owner.register(target, 2);
"#;
const RELEASE: &str = "target = undefined;";
const UNREGISTER: &str = "out(new Uint8Array([owner.unregister(token) ? 6 : 7]));";

fn endowment() -> [Endowment; 1] {
    [Endowment {
        name: "out".into(),
        tag: TAG,
    }]
}

fn quiescent(progress: DeliveryProgress, budget: u64) -> u64 {
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected completion, got {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-69");
    assert_eq!(fuel.initial, budget);
    assert_eq!(fuel.consumed + fuel.remaining, budget);
    fuel.consumed
}

fn exhausted(progress: DeliveryProgress, budget: u64) {
    let DeliveryProgress::FuelExhausted { fuel } = progress else {
        panic!("expected fuel exhaustion, got {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-69");
    assert_eq!(fuel.initial, budget);
    assert_eq!(fuel.consumed + fuel.remaining, budget);
}

fn publish(group: impl StoreGroup, revision: &str, format_version: &str) {
    assert_eq!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: format_version.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(Checkpoint {
            revision: revision.into(),
            format_version: format_version.into(),
        })
    );
}

fn ordinal_key() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: b"finalization-collection".to_vec(),
    }
}

fn assert_batch(store: &impl Store, revision: &str, bytes: &[u8]) {
    let head = store.snapshot().unwrap().unwrap();
    let records: Vec<_> = bytes
        .iter()
        .enumerate()
        .map(|(ordinal, &byte)| OutboundRecord {
            revision: revision.into(),
            ordinal: ordinal as u64,
            tag: TAG,
            payload: vec![byte],
        })
        .collect();
    assert_eq!(
        store.batch(&head, revision).unwrap(),
        (!records.is_empty()).then_some(records)
    );
}

fn seed(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_finalization_registry_compartment(&mut group, COMPARTMENT, &endowment()).unwrap();
    assert_eq!(group.checkpoint_format(), FINALIZATION_CLEANUP_FORMAT);
    let predecessor =
        compile_artifact_for_profile(SEED, ScriptProfile::FinalizationRegistry68).unwrap();
    assert!(install_for_profile(&mut group, COMPARTMENT, &predecessor, PROFILE).is_err());
    for source in [SEED, RELEASE, UNREGISTER] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        assert_eq!(&artifact.bytes()[..8], b"PIGIRON\0");
        assert_eq!(
            &artifact.bytes()[8..20],
            &[2, 0, 69, 0, 1, 0, 0, 0, 0, 0, 0, 0]
        );
        install_for_profile(&mut group, COMPARTMENT, &artifact, PROFILE).unwrap();
    }
    quiescent(
        run_delivery(&mut group, COMPARTMENT, SEED, BUDGET).unwrap(),
        BUDGET,
    );
    publish(group, "seed", FINALIZATION_CLEANUP_FORMAT);
    assert_batch(store, "seed", &[]);
}

fn clear(store: &impl Store) -> u64 {
    let seed = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some("seed")).unwrap();
    quiescent(
        run_delivery(&mut group, COMPARTMENT, RELEASE, BUDGET).unwrap(),
        BUDGET,
    );
    assert_eq!(
        run_cleanup_delivery(&mut group, ZERO, 0).unwrap(),
        DeliveryProgress::Rejected
    );
    exhausted(run_collection(&mut group, CollectionInput, 0).unwrap(), 0);
    assert_eq!(
        quiescent(run_cleanup_delivery(&mut group, ALL, 2).unwrap(), 2),
        2
    );
    assert_eq!(group.read_bounded(&ordinal_key(), 8).unwrap(), None);

    let fuel = quiescent(
        run_collection(&mut group, CollectionInput, BUDGET).unwrap(),
        BUDGET,
    );
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), seed);

    let mut group = store.begin(Some("seed")).unwrap();
    quiescent(
        run_delivery(&mut group, COMPARTMENT, RELEASE, BUDGET).unwrap(),
        BUDGET,
    );
    quiescent(run_cleanup_delivery(&mut group, ALL, 2).unwrap(), 2);
    exhausted(
        run_collection(&mut group, CollectionInput, fuel - 1).unwrap(),
        fuel - 1,
    );
    assert_eq!(group.read_bounded(&ordinal_key(), 8).unwrap(), None);
    assert_eq!(
        quiescent(
            run_collection(&mut group, CollectionInput, fuel).unwrap(),
            fuel,
        ),
        fuel
    );
    publish(group, "cleared", FINALIZATION_CLEANUP_FORMAT);
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "4");
    assert_eq!(
        store.read(&head, &[ordinal_key()]).unwrap(),
        [Some(1u64.to_be_bytes().to_vec())]
    );
    assert_batch(store, "cleared", &[]);
    fuel
}

fn clean(store: &impl Store) -> u64 {
    let cleared = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some("cleared")).unwrap();
    quiescent(
        run_delivery(&mut group, COMPARTMENT, UNREGISTER, BUDGET).unwrap(),
        BUDGET,
    );
    let fuel = quiescent(
        run_cleanup_delivery(&mut group, ALL, BUDGET).unwrap(),
        BUDGET,
    );
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), cleared);
    assert_batch(store, "cleaned", &[]);

    let mut group = store.begin(Some("cleared")).unwrap();
    quiescent(
        run_delivery(&mut group, COMPARTMENT, UNREGISTER, BUDGET).unwrap(),
        BUDGET,
    );
    exhausted(
        run_cleanup_delivery(&mut group, ALL, fuel - 1).unwrap(),
        fuel - 1,
    );
    assert_eq!(store.snapshot().unwrap().unwrap(), cleared);
    assert_eq!(
        quiescent(run_cleanup_delivery(&mut group, ALL, fuel).unwrap(), fuel),
        fuel
    );
    publish(group, "cleaned", FINALIZATION_CLEANUP_FORMAT);
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "6");
    assert_eq!(
        store.reconcile(Some("cleared"), "cleaned", true),
        Reconciliation::Committed(Checkpoint {
            revision: "cleaned".into(),
            format_version: FINALIZATION_CLEANUP_FORMAT.into(),
        })
    );
    // Unregister's effect, the two synchronous callbacks, then the FIFO reaction.
    assert_batch(store, "cleaned", &[6, 1, 2, 4]);
    fuel
}

fn finish(store: &impl Store) {
    assert_batch(store, "cleaned", &[6, 1, 2, 4]);
    let mut group = store.begin(Some("cleaned")).unwrap();
    quiescent(
        run_cleanup_delivery(&mut group, ALL, BUDGET).unwrap(),
        BUDGET,
    );
    assert_eq!(
        quiescent(run_cleanup_delivery(&mut group, ALL, 2).unwrap(), 2),
        2
    );
    publish(group, "finished", FINALIZATION_CLEANUP_FORMAT);
    assert_batch(store, "finished", &[5]);
    assert_batch(store, "cleaned", &[6, 1, 2, 4]);
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "8");
    assert_eq!(
        store.read(&head, &[ordinal_key()]).unwrap(),
        [Some(1u64.to_be_bytes().to_vec())]
    );
}

fn unknown_root(store: &impl Store) {
    seed(store);
    let mut group = store.begin(Some("seed")).unwrap();
    quiescent(
        run_delivery(&mut group, COMPARTMENT, RELEASE, BUDGET).unwrap(),
        BUDGET,
    );
    let root = PointKey {
        space: Space::Root,
        key: b"unknown-host-root".to_vec(),
    };
    group
        .stage_group(&[Change::Put(root.clone(), vec![1])])
        .unwrap();
    assert_eq!(
        run_collection(&mut group, CollectionInput, BUDGET)
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat,
    );
    assert_eq!(group.read_bounded(&ordinal_key(), 8).unwrap(), None);
    group.stage_group(&[Change::Delete(root)]).unwrap();
    quiescent(
        run_collection(&mut group, CollectionInput, BUDGET).unwrap(),
        BUDGET,
    );
    publish(group, "retried", FINALIZATION_CLEANUP_FORMAT);
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "3");
    assert_eq!(
        store.read(&head, &[ordinal_key()]).unwrap(),
        [Some(1u64.to_be_bytes().to_vec())]
    );
    assert_batch(store, "retried", &[]);
}

#[test]
fn memory_unclassified_root_prevents_collection_without_consuming_an_input() {
    unknown_root(&MemoryStore::new());
}

fn preselected_writer(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    group.enable_finalization_registry_format().unwrap();
    publish(group, "selected", FINALIZATION_CLEANUP_FORMAT);
    let mut group = store.begin(Some("selected")).unwrap();
    quiescent(run_cleanup_delivery(&mut group, ALL, 2).unwrap(), 2);
    create_finalization_registry_compartment(&mut group, 1, &[]).unwrap();
    create_finalization_registry_compartment(&mut group, 2, &[]).unwrap();
    quiescent(
        run_collection(&mut group, CollectionInput, BUDGET).unwrap(),
        BUDGET,
    );
    publish(group, "first", FINALIZATION_CLEANUP_FORMAT);
    let mut group = store.begin(Some("first")).unwrap();
    create_finalization_registry_compartment(&mut group, 3, &[]).unwrap();
    quiescent(run_cleanup_delivery(&mut group, ALL, 2).unwrap(), 2);
    publish(group, "second", FINALIZATION_CLEANUP_FORMAT);
    assert_batch(store, "second", &[]);
}

#[test]
fn memory_accepts_first_and_subsequent_compartments_after_preselection() {
    preselected_writer(&MemoryStore::new());
}

#[test]
fn memory_publication_restores_eligibility_and_replays_rolled_back_inputs() {
    let store = MemoryStore::new();
    seed(&store);
    clear(&store);
    clean(&store);
    finish(&store);
}

fn reject_69_on_68(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, COMPARTMENT, &endowment()).unwrap();
    let old_profile = ScriptProfile::FinalizationRegistry68;
    let artifact = compile_artifact_for_profile(SEED, old_profile).unwrap();
    install_for_profile(&mut group, COMPARTMENT, &artifact, old_profile).unwrap();
    assert!(matches!(
        run_delivery(&mut group, COMPARTMENT, SEED, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "original", FINALIZATION_CELLS_FORMAT);
    let before = store.snapshot().unwrap().unwrap();

    let mut group = store.begin(Some("original")).unwrap();
    assert_eq!(
        create_finalization_registry_compartment(&mut group, COMPARTMENT, &endowment())
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat
    );
    let successor = compile_artifact_for_profile(SEED, PROFILE).unwrap();
    assert!(install_for_profile(&mut group, COMPARTMENT, &successor, old_profile).is_err());
    for err in [
        run_collection(&mut group, CollectionInput, 0).unwrap_err(),
        run_cleanup_delivery(&mut group, ZERO, 0).unwrap_err(),
        run_cleanup_delivery(&mut group, ALL, BUDGET).unwrap_err(),
    ] {
        assert_eq!(err.kind, StoreErrorKind::UnsupportedFormat);
    }
    assert_eq!(group.checkpoint_format(), FINALIZATION_CELLS_FORMAT);
    assert_eq!(group.read_bounded(&ordinal_key(), 8).unwrap(), None);
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), before);
    assert_batch(store, "original", &[]);
}

#[test]
fn memory_refuses_cleanup_inputs_on_format_68() {
    reject_69_on_68(&MemoryStore::new());
}

#[cfg(feature = "native-sqlite")]
mod sqlite {
    use super::*;
    use pigiron::sqlite::SqliteStore;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static SERIAL: AtomicUsize = AtomicUsize::new(0);
            loop {
                let path = std::env::temp_dir().join(format!(
                    "pigiron-public-cleanup-{}-{}",
                    std::process::id(),
                    SERIAL.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(err) => panic!("create SQLite fixture: {err}"),
                }
            }
        }

        fn database(&self) -> PathBuf {
            self.0.join("fixture.sqlite")
        }

        fn open(&self) -> SqliteStore {
            SqliteStore::open_finalization_registry(self.database()).unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn sqlite_unclassified_root_prevents_collection_without_consuming_an_input() {
        let fixture = Fixture::new();
        unknown_root(&fixture.open());
    }

    #[test]
    fn sqlite_accepts_first_and_subsequent_compartments_after_preselection() {
        let fixture = Fixture::new();
        preselected_writer(&fixture.open());
    }

    #[test]
    fn sqlite_reopens_published_history_and_matches_memory_fuel() {
        let fixture = Fixture::new();
        let memory = MemoryStore::new();
        seed(&memory);
        seed(&fixture.open());
        assert_eq!(clear(&memory), clear(&fixture.open()));
        assert_eq!(clean(&memory), clean(&fixture.open()));
        finish(&fixture.open());
        assert!(SqliteStore::open(fixture.database()).is_err());
        assert!(SqliteStore::open_finalization_cells(fixture.database()).is_err());
        let connection = rusqlite::Connection::open(fixture.database()).unwrap();
        let layout: u32 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(layout, 6);
    }

    #[test]
    fn sqlite_refuses_cleanup_inputs_and_open_on_format_68() {
        let fixture = Fixture::new();
        let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        reject_69_on_68(&store);
        drop(store);
        assert!(SqliteStore::open_finalization_registry(fixture.database()).is_err());
    }
}
