//! The native SQLite pack must preserve the opaque checkpoint point contract.

#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use pigiron::sqlite::{
    Change, NextHead, PointKey, Publication, Space, SqliteStore, StoreErrorKind,
};
use pigiron::store::{MemoryStore, Store, StoreGroup};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "pigiron-mask-pack-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create fixture: {error}"),
            }
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mask(owner: u64, generation: u64, depth: u8, prefix: u64) -> PointKey {
    let mut key = vec![0x1a];
    key.extend(owner.to_be_bytes());
    key.extend(generation.to_be_bytes());
    key.push(depth);
    key.extend(prefix.to_be_bytes());
    PointKey {
        space: Space::Heap,
        key,
    }
}

fn points() -> Vec<PointKey> {
    let mut other_space = mask(8, 0, 0, 0);
    other_space.space = Space::Root;
    let mut extra = mask(8, 0, 0, 0);
    extra.key.push(0);
    let mut short = mask(8, 0, 0, 0);
    short.key.pop();
    vec![
        mask(8, 0, 0, 0),
        mask(8, 0, 1, 0),
        mask(8, 0, 1, 1),
        mask(8, 0, 1, 15),
        mask(8, 0, 2, 16),
        mask(8, 0, 2, 17),
        mask(8, 0, 2, 31),
        mask(8, 0, 15, (1 << 60) - 1),
        mask(8, 1, 1, 0),
        mask(9, 0, 1, 0),
        mask(8, 0, 0, 1),
        mask(8, 0, 1, 16),
        mask(8, 0, 16, 0),
        mask(0, 0, 0, 0),
        other_space,
        extra,
        short,
    ]
}

fn edits(keys: &[PointKey]) -> Vec<Change> {
    keys.iter()
        .enumerate()
        .map(|(i, point)| {
            let value = match i {
                0 => vec![0, 0],
                1 => vec![],
                2 => vec![0x80],
                3 => vec![0xff, 0xff],
                4 => vec![0x5a; 8192],
                _ => vec![u8::try_from(i).unwrap(); 2],
            };
            Change::Put(point.clone(), value)
        })
        .collect()
}

fn next(revision: &str, format: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: format.into(),
        consumer: vec![],
    }
}

fn seed(store: &impl Store, keys: &[PointKey]) {
    let mut group = store.begin(None).unwrap();
    assert!(group.read(keys).unwrap().iter().all(Option::is_none));
    group.stage_group(&edits(keys)).unwrap();
    assert!(matches!(
        group.commit(next("seed", "1"), &[]),
        Publication::Committed(_)
    ));
}

fn transition(group: &mut impl StoreGroup, keys: &[PointKey]) {
    group.begin_delivery().unwrap();
    group
        .stage(
            &[
                Change::Put(keys[0].clone(), vec![1, 2, 3]),
                Change::Put(keys[0].clone(), vec![3, 4]),
                Change::Delete(keys[1].clone()),
                Change::Put(keys[1].clone(), vec![5, 6]),
                Change::Delete(keys[2].clone()),
                Change::Put(keys[3].clone(), vec![7]),
                Change::Delete(keys[4].clone()),
                Change::Put(keys[4].clone(), vec![8, 9]),
                Change::Put(keys[5].clone(), vec![10]),
            ],
            &[],
        )
        .unwrap();
}

#[test]
fn opaque_points_match_memory_across_savepoint_retry_reopen_and_backup() {
    let fixture = Fixture::new();
    let path = fixture.0.join("packed.sqlite");
    let native = SqliteStore::open(&path).unwrap();
    let memory = MemoryStore::new();
    let mut keys = points();
    // Cross the bounded cache window, including a repeated oldest key.
    let extra: Vec<_> = (16..=300).map(|owner| mask(owner, 0, 1, 0)).collect();
    seed(&native, &keys);
    seed(&memory, &keys);
    let head = native.snapshot().unwrap().unwrap();
    let mut group = native.begin(Some("seed")).unwrap();
    let mut reference = memory.begin(Some("seed")).unwrap();
    let original = native.read(&head, &keys).unwrap();
    assert_eq!(
        original,
        memory
            .read(&memory.snapshot().unwrap().unwrap(), &keys)
            .unwrap()
    );
    assert_eq!(group.read_bounded(&keys[0], 2).unwrap(), original[0]);
    assert_eq!(group.read_bounded(&keys[1], 0).unwrap(), original[1]);
    assert_eq!(group.read_bounded(&keys[4], 8192).unwrap(), original[4]);

    for _ in 0..3 {
        transition(&mut group, &keys);
        transition(&mut reference, &keys);
        assert_eq!(group.read(&keys).unwrap(), reference.read(&keys).unwrap());
        assert_eq!(native.read(&head, &keys).unwrap(), original);
        group.discard_delivery().unwrap();
        reference.discard_delivery().unwrap();
        assert_eq!(group.read(&keys).unwrap(), original);
    }

    transition(&mut group, &keys);
    transition(&mut reference, &keys);
    let mut churn: Vec<_> = extra
        .iter()
        .map(|key| Change::Put(key.clone(), vec![0x11, 0x22]))
        .collect();
    churn.push(Change::Put(keys[0].clone(), vec![0x33, 0x44]));
    group.stage(&churn, &[]).unwrap();
    reference.stage(&churn, &[]).unwrap();
    keys.extend(extra);
    keys.push(keys[0].clone());
    let expected = reference.read(&keys).unwrap();
    assert_eq!(group.read(&keys).unwrap(), expected);
    group.finish_delivery().unwrap();
    reference.finish_delivery().unwrap();
    assert!(matches!(
        group.commit(next("updated", "1"), &[]),
        Publication::Committed(_)
    ));
    assert!(matches!(
        reference.commit(next("updated", "1"), &[]),
        Publication::Committed(_)
    ));
    assert_eq!(
        native.read(&head, &keys).unwrap_err().kind,
        StoreErrorKind::Stale
    );
    let backup = fixture.0.join("backup.sqlite");
    native.backup(&backup).unwrap();
    drop(native);
    for file in [path, backup] {
        let store = SqliteStore::open(file).unwrap();
        let current = store.snapshot().unwrap().unwrap();
        assert_eq!(store.read(&current, &keys).unwrap(), expected);
    }
}

#[test]
fn sqlite_failure_rolls_back_plain_and_packed_points_and_allows_retry() {
    let fixture = Fixture::new();
    let path = fixture.0.join("packed.sqlite");
    let store = SqliteStore::open(&path).unwrap();
    let keys = points();
    seed(&store, &keys);
    let head = store.snapshot().unwrap().unwrap();
    let original = store.read(&head, &keys).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_pack BEFORE INSERT ON pigiron_set_mask_pack          BEGIN SELECT RAISE(ABORT, 'injected point failure'); END",
    )
    .unwrap();
    let mut group = store.begin(Some("seed")).unwrap();
    group.begin_delivery().unwrap();
    let error = group
        .stage(
            &[
                Change::Put(keys[15].clone(), vec![99]),
                Change::Put(keys[2].clone(), vec![98]),
                Change::Put(keys[0].clone(), vec![97, 96]),
            ],
            &[],
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("injected point failure"),
        "{error}"
    );
    drop(group);
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    assert_eq!(store.read(&head, &keys).unwrap(), original);
    db.execute_batch("DROP TRIGGER reject_pack").unwrap();
    let mut retry = store.begin(Some("seed")).unwrap();
    transition(&mut retry, &keys);
    retry.finish_delivery().unwrap();
    assert!(matches!(
        retry.commit(next("retry", "1"), &[]),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let actual = store.read(&head, &keys).unwrap();
    assert_eq!(actual[0], Some(vec![3, 4]));
    assert_eq!(actual[2], None);
    assert_eq!(actual[5], Some(vec![10]));
}

#[test]
fn packed_reads_enforce_logical_bounds_and_reject_corruption() {
    let fixture = Fixture::new();
    let path = fixture.0.join("packed.sqlite");
    let store = SqliteStore::open(&path).unwrap();
    let keys = points();
    seed(&store, &keys);
    let head = store.snapshot().unwrap().unwrap();
    for (point, bound) in [(&keys[0], 1), (&keys[4], 8191)] {
        let mut group = store.begin(Some("seed")).unwrap();
        let error = group.read_bounded(point, bound).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        drop(group);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
    }

    // Correct-length physical data must still pass slot validation.
    let db = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE pigiron_set_mask_pack SET value = zeroblob(36) WHERE space = 1 AND key = ?1",
            [&keys[0].key],
        )
        .unwrap(),
        1
    );
    let error = store.read(&head, &keys[..1]).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.to_string().contains("invalid packed Set mask slots"));
    assert_eq!(
        store.read(&head, &keys[4..5]).unwrap(),
        [Some(vec![0x5a; 8192])]
    );

    assert_eq!(
        db.execute(
            "DELETE FROM pigiron_collection WHERE space = 1 AND key = ?1",
            [&keys[4].key],
        )
        .unwrap(),
        1
    );
    let error = store.read(&head, &keys[4..5]).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.to_string().contains("invalid packed Set mask escape"));
}

#[cfg(feature = "browser-cli")]
#[test]
fn transfer_between_layout_two_and_packed_store_preserves_logical_images() {
    use pigiron::program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile};
    use pigiron::store::SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT;
    use pigiron::vm::{
        create_set_composition_compartment, initialize_consumer_for_profile, run_delivery,
        DeliveryProgress, Lineage,
    };

    let fixture = Fixture::new();
    let packed_path = fixture.0.join("packed.sqlite");
    let packed = SqliteStore::open(&packed_path).unwrap();
    let make_layout_two = |name: &str| {
        let path = fixture.0.join(name);
        let ddl = include_str!("support/sqlite-split-map.sql")
            .replace("user_version = 1", "user_version = 2")
            .replace("X'12'", "X'12', X'18', X'19', X'1A'");
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(&ddl)
            .unwrap();
        SqliteStore::open(path).unwrap()
    };
    let historical = make_layout_two("historical.sqlite");
    let round_trip = make_layout_two("round-trip.sqlite");
    let lineage = "19".repeat(32);
    let mut group = historical.begin(None).unwrap();
    let profile = ScriptProfile::SetComposition;
    initialize_consumer_for_profile(&mut group, Lineage::new([0x19; 32]), profile).unwrap();
    create_set_composition_compartment(&mut group, 1, &[]).unwrap();
    let script = "
        globalThis.items = new Set();
        for (let n = 0; n < 40; n += 1) items.add(n);
        items.clear();
        for (let n = 0; n < 40; n += 1) items.add(n * 2);
        items.delete(30);
    ";
    let artifact = compile_artifact_for_profile(script, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, script, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        group.commit(
            next("seed", SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT),
            &[]
        ),
        Publication::Committed(_)
    ));
    let before = historical.export_transfer(&lineage).unwrap();
    let image = before.to_json();
    let keys: Vec<_> = image["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry[0][0] == 1 && entry[0][1][0] == 0x1a)
        .map(|entry| PointKey {
            space: Space::Heap,
            key: serde_json::from_value(entry[0][1].clone()).unwrap(),
        })
        .collect();
    assert!(keys.len() >= 32);
    packed.import_transfer(&before, &lineage).unwrap();
    let after = packed.export_transfer(&lineage).unwrap();
    assert_eq!(before.to_json(), after.to_json());
    round_trip.import_transfer(&after, &lineage).unwrap();
    assert_eq!(
        round_trip.export_transfer(&lineage).unwrap().to_json(),
        before.to_json()
    );
    let head = packed.snapshot().unwrap().unwrap();
    assert_eq!(
        packed.read(&head, &keys).unwrap(),
        round_trip.read(&head, &keys).unwrap()
    );
}
