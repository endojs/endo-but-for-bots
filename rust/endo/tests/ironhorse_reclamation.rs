//! Native SQLite collection with deferred and eager physical row reclamation.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use std::{fs, path::Path};

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::{
    decode_slot,
    publication::{PublicationHead, PublicationProfile, PublicationSnapshot},
    store::{chunk_extent_count, free_seg_count, slot_page_count, CommitToken, HeapStore},
    SLOTS_PER_PAGE, SLOT_RECORD_BYTES,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{DeliveryQuota, DeliveryReceipt, Kind, Slot};
use rusqlite::{Connection, OpenFlags};

const FUEL: u64 = 1_000_000_000;
const TAG: u32 = 7;
const INIT: &str = r#"
    globalThis.registry = new FinalizationRegistry(held => {
        emit(new Uint8Array([held]));
        Promise.resolve().then(() => emit(new Uint8Array([held + 100])));
    });
    globalThis.map = new Map();
    (() => {
        const old = { label: 11 };
        const older = { label: 22 };
        map.set(1, old);
        map.set(2, older);
        globalThis.oldRef = new WeakRef(old);
        globalThis.olderRef = new WeakRef(older);
        registry.register(old, 11);
        registry.register(older, 22);
    })();
    globalThis.mapRef = new WeakRef(map);
    0;
"#;
const SCRIPTS: &[(&str, &str)] = &[
    (
        "clear",
        r#"
        map.clear();
        (() => {
            const current = { label: 33 };
            map.set(3, current);
            globalThis.currentRef = new WeakRef(current);
            registry.register(current, 33);
        })();
        0;
        "#,
    ),
    ("append", "map.set(4, 44); 0;"),
    (
        "replace",
        "(() => { const value = map.get(3); map.delete(3); map.set(5, value); })(); 0;",
    ),
    (
        "read",
        r#"
        const value = currentRef.deref();
        if (map && (map.get(5) !== value || value.label !== 33 || map.size !== 1)) throw 1;
        emit(new Uint8Array([
            oldRef.deref() !== undefined,
            olderRef.deref() !== undefined,
            value !== undefined,
            mapRef.deref() !== undefined,
        ]));
        0;
        "#,
    ),
    ("drop", "map = undefined; 0;"),
    (
        "reuse",
        r#"
        (() => {
            const targets = [];
            for (let i = 0; i < 256; i++) targets.push(Object.create(null));
            globalThis.reusedRefs = targets.map(value => new WeakRef(value));
        })();
        0;
        "#,
    ),
    (
        "read_reuse",
        r#"
        if (reusedRefs.some(ref => ref.deref() !== undefined)) throw 2;
        emit(new Uint8Array([1]));
        0;
        "#,
    ),
];

type Machine = DeliveryMachine<SqliteHeapStore>;

fn program() -> Program {
    Program::compile_collection(SCRIPTS, TAG, INIT).unwrap()
}

fn open(path: &Path, profile: PublicationProfile) -> SqliteHeapStore {
    SqliteHeapStore::open_reclaiming_collection_publication(path, profile).unwrap()
}

fn resume(path: &Path) -> Machine {
    let program = program();
    DeliveryMachine::resume_indexed(open(path, program.profile()), program, Limits::default())
        .unwrap()
}

fn fork(source: &Path, destination: &Path) {
    // Checkpoint the closed history before copying its main database file.
    let db = Connection::open(source).unwrap();
    let checkpoint: (i64, i64, i64) = db
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .unwrap();
    assert_eq!(checkpoint, (0, 0, 0));
    drop(db);
    fs::copy(source, destination).unwrap();
}

fn read_db(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn physical_rows(path: &Path) -> Vec<(u64, u64, u64)> {
    let db = read_db(path);
    let mut statement = db
        .prepare("SELECT namespace, generation, ordinal FROM mutable_map_row ORDER BY 1, 2, 3")
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn prepare(path: &Path) -> PublicationHead {
    let program = program();
    let store =
        SqliteHeapStore::create_reclaiming_collection_publication(path, program.profile()).unwrap();
    let mut machine =
        DeliveryMachine::create_indexed(store, program, Limits::default(), b"seed").unwrap();
    machine.deliver(1, "clear", FUEL).unwrap();
    machine.publish([1; 16], b"clear and reseed").unwrap();
    let head = machine.committed().unwrap().head;
    drop(machine);
    let rows = physical_rows(path);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].1, rows[1].1);
    assert!(rows[1].1 < rows[2].1);
    head
}

fn prune(
    path: &Path,
    profile: PublicationProfile,
    head: PublicationHead,
    expected_removed: &[u32],
) -> u64 {
    let mut store = open(path, profile);
    let before = store.read_publication(profile).unwrap();
    let manifest = store.manifest().unwrap();
    let directory = store.mutable_map_directory().unwrap();
    let wal = path.with_extension("db-wal");
    let before_wal = fs::metadata(&wal).map_or(0, |metadata| metadata.len());
    for &removed in expected_removed {
        assert_eq!(
            store.prune_retired_map_rows(profile, head, 1).unwrap(),
            removed
        );
    }
    let wal_growth = fs::metadata(&wal)
        .map_or(0, |metadata| metadata.len())
        .checked_sub(before_wal)
        .unwrap();
    assert_eq!(store.read_publication(profile).unwrap(), before);
    assert_eq!(store.manifest().unwrap(), manifest);
    assert_eq!(store.mutable_map_directory().unwrap(), directory);
    drop(store);
    let store = open(path, profile);
    assert_eq!(store.read_publication(profile).unwrap(), before);
    assert_eq!(store.manifest().unwrap(), manifest);
    assert_eq!(store.mutable_map_directory().unwrap(), directory);
    wal_growth
}

fn without_pairing_tokens(mut snapshot: PublicationSnapshot) -> PublicationSnapshot {
    // Commits mint independent pairing tokens. The proof digest also hashes
    // its predecessor's token. Compare the other fields and ordered effects.
    snapshot.metadata.head.heap = CommitToken::ZERO;
    for proof in snapshot
        .metadata
        .last_proof
        .iter_mut()
        .chain(snapshot.pending.iter_mut().map(|batch| &mut batch.proof))
    {
        proof.expected.heap = CommitToken::ZERO;
        proof.committed.heap = CommitToken::ZERO;
        proof.transition_digest = [0; 32];
    }
    snapshot
}

fn publish_pair(
    machines: &mut [Machine; 2],
    ordinal: u64,
    transaction: &str,
    stage: impl Fn(&mut Machine) -> Result<DeliveryReceipt, Error>,
) {
    assert_eq!(
        stage(&mut machines[0]).unwrap(),
        stage(&mut machines[1]).unwrap()
    );
    let common_predecessor =
        machines[0].committed().unwrap().head == machines[1].committed().unwrap().head;
    for machine in machines.iter_mut() {
        let previous = machine.committed().unwrap().head;
        machine
            .publish([ordinal.try_into().unwrap(); 16], transaction.as_bytes())
            .unwrap();
        let committed = machine.committed().unwrap();
        let proof = committed.last_proof.unwrap();
        assert_eq!(committed.frontier, ordinal);
        assert_eq!(proof.expected, previous);
        assert_eq!(proof.committed, committed.head);
        assert_ne!(committed.head.heap, previous.heap);
    }
    let [left, right] = machines
        .each_ref()
        .map(|machine| machine.committed().unwrap());
    if common_predecessor {
        assert_eq!(
            left.last_proof.unwrap().transition_digest,
            right.last_proof.unwrap().transition_digest
        );
    }
    assert_eq!(without_pairing_tokens(left), without_pairing_tokens(right));
}

fn free_slots(store: &SqliteHeapStore) -> Vec<u32> {
    let manifest = store.manifest().unwrap();
    (0..free_seg_count(manifest.free_len))
        .flat_map(|segment| {
            store
                .read_free_seg(segment)
                .unwrap()
                .chunks_exact(4)
                .map(|chunk| u32::from_be_bytes(chunk.try_into().unwrap()))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn slot(store: &SqliteHeapStore, index: u32) -> Slot {
    let page = store.read_slot_page(index / SLOTS_PER_PAGE).unwrap();
    let start = (index % SLOTS_PER_PAGE) as usize * SLOT_RECORD_BYTES;
    decode_slot(&page[start..start + SLOT_RECORD_BYTES]).unwrap()
}

#[test]
fn prune_schedules_preserve_collection_and_notification_after_owner_slot_reuse() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["deferred.db", "pruned.db"].map(|name| dir.path().join(name));
    let profile = program().profile();
    let clear_head = prepare(&paths[0]);
    fork(&paths[0], &paths[1]);
    let original = physical_rows(&paths[0]);
    let owner: u32 = read_db(&paths[0])
        .query_row("SELECT owner FROM mutable_map_header", [], |row| row.get(0))
        .unwrap();
    let old_owner = slot(&open(&paths[0], profile), owner);
    let live_wal = prune(&paths[1], profile, clear_head, &[1, 1, 0, 0]);
    assert_eq!(physical_rows(&paths[0]), original);
    assert_eq!(physical_rows(&paths[1]), original[2..]);

    let mut machines = paths.each_ref().map(|path| resume(path));
    let before = machines[0].committed().unwrap();
    assert_eq!(machines[1].committed().unwrap(), before);
    for machine in &mut machines {
        machine.deliver(2, "replace", FUEL).unwrap();
        machine.abort().unwrap();
        assert_eq!(machine.committed().unwrap(), before);
    }
    drop(machines);
    let mut machines = paths.each_ref().map(|path| resume(path));
    publish_pair(&mut machines, 2, "replace", |m| {
        m.deliver(2, "replace", FUEL)
    });
    publish_pair(&mut machines, 3, "collect while live", |m| {
        m.collect(3, FUEL)
    });
    publish_pair(&mut machines, 4, "read live reference", |m| {
        m.deliver(4, "read", FUEL)
    });
    publish_pair(&mut machines, 5, "notify while live", |m| {
        m.notify_finalizations(5, FUEL)
    });
    publish_pair(&mut machines, 6, "drop map owner", |m| {
        m.deliver(6, "drop", FUEL)
    });
    publish_pair(&mut machines, 7, "retire owner", |m| m.collect(7, FUEL));
    let stores = machines.map(Machine::into_store);
    for store in &stores {
        assert!(store.mutable_map_directory().unwrap().0.is_empty());
        assert!(free_slots(store).contains(&owner));
    }
    drop(stores);

    let mut machines = paths.each_ref().map(|path| resume(path));
    publish_pair(&mut machines, 8, "reuse owner slot", |m| {
        m.deliver(8, "reuse", FUEL)
    });
    let reuse_head = machines[1].committed().unwrap().head;
    let stores = machines.map(Machine::into_store);
    for store in &stores {
        assert!(!free_slots(store).contains(&owner));
        let occupant = slot(store, owner);
        assert_eq!(occupant.kind, Kind::Instance);
        assert_ne!(occupant.value, old_owner.value);
    }
    drop(stores);
    assert_eq!(physical_rows(&paths[0]).len(), 3);
    let retained = physical_rows(&paths[1]);
    assert_eq!(retained.len(), 1);
    {
        let mut store = open(&paths[1], profile);
        let mut wrong_profile = profile;
        wrong_profile[0] ^= 1;
        assert!(store
            .prune_retired_map_rows(wrong_profile, reuse_head, 1)
            .is_err());
        assert!(store
            .prune_retired_map_rows(profile, clear_head, 1)
            .is_err());
        let wrong_heap = PublicationHead {
            heap: clear_head.heap,
            ..reuse_head
        };
        assert!(store
            .prune_retired_map_rows(profile, wrong_heap, 1)
            .is_err());
        assert!(store
            .prune_retired_map_rows(profile, reuse_head, 0)
            .is_err());
        assert!(store
            .prune_retired_map_rows(profile, reuse_head, 1_025)
            .is_err());
    }
    assert_eq!(physical_rows(&paths[1]), retained);
    let owner_wal = prune(&paths[1], profile, reuse_head, &[1, 0]);
    assert!(physical_rows(&paths[1]).is_empty());
    assert!(live_wal > 0 && owner_wal > 0);
    eprintln!(
        "Physical reclamation removed 2 old-generation rows ({live_wal} WAL bytes added) \
         and 1 retired-owner row ({owner_wal} WAL bytes added)."
    );

    let mut machines = paths.each_ref().map(|path| resume(path));
    publish_pair(&mut machines, 9, "collect reused slots", |m| {
        m.collect(9, FUEL)
    });
    publish_pair(&mut machines, 10, "read dead references", |m| {
        m.deliver(10, "read", FUEL)
    });
    publish_pair(&mut machines, 11, "read reused references", |m| {
        m.deliver(11, "read_reuse", FUEL)
    });
    publish_pair(&mut machines, 12, "notify after retirement", |m| {
        m.notify_finalizations(12, FUEL)
    });
    publish_pair(&mut machines, 13, "notify again", |m| {
        m.notify_finalizations(13, FUEL)
    });
    let committed = machines[0].committed().unwrap();
    let deferred_head = committed.head;
    let effects = committed
        .pending
        .into_iter()
        .flat_map(|batch| batch.effects)
        .map(|effect| {
            assert_eq!(effect.tag, TAG);
            effect.bytes
        })
        .collect::<Vec<_>>();
    assert_eq!(
        effects,
        [
            vec![0, 0, 1, 1],
            vec![11],
            vec![22],
            vec![111],
            vec![122],
            vec![0, 0, 0, 0],
            vec![1],
            vec![33],
            vec![133],
        ]
    );
    let [deferred, pruned] = machines.map(Machine::into_store);
    let mut deferred_manifest = deferred.manifest().unwrap();
    let mut pruned_manifest = pruned.manifest().unwrap();
    assert_eq!(deferred_manifest.token, deferred_head.heap);
    deferred_manifest.token = CommitToken::ZERO;
    pruned_manifest.token = CommitToken::ZERO;
    assert_eq!(deferred_manifest, pruned_manifest);
    assert_eq!(
        deferred.read_small_state().unwrap(),
        pruned.read_small_state().unwrap()
    );
    assert_eq!(deferred.page_edges().unwrap(), pruned.page_edges().unwrap());
    assert_eq!(free_slots(&deferred), free_slots(&pruned));
    for page in 0..slot_page_count(deferred_manifest.slot_count) {
        assert_eq!(
            deferred.read_slot_page(page).unwrap(),
            pruned.read_slot_page(page).unwrap()
        );
    }
    for extent in 0..chunk_extent_count(deferred_manifest.chunk_len) {
        assert_eq!(
            deferred.read_chunk_extent(extent).unwrap(),
            pruned.read_chunk_extent(extent).unwrap()
        );
    }
}

/// Substitute pre-existing quota debt only. This fixture uses the production cap
/// with three real published rows instead of materializing millions of rows.
fn set_fixture_debt(path: &Path, rows: u64) {
    let connection = Connection::open(path).unwrap();
    assert_eq!(
        connection
            .execute(
                "UPDATE mutable_map_control SET retained_rows = ?1, retained_bytes = ?2",
                (rows, rows * 65),
            )
            .unwrap(),
        1
    );
}

fn quota_receipt(machine: &mut Machine, fuel: u64) -> DeliveryReceipt {
    match machine.deliver(2, "append", fuel) {
        Err(Error::Quota {
            resource: DeliveryQuota::MutableMapHistoryRows,
            limit: 4_194_304,
            receipt,
        }) => receipt,
        result => panic!("expected retained history quota refusal, got {result:?}"),
    }
}

#[test]
fn production_history_quota_fixture_preserves_refusal_and_delete_credit() {
    const HISTORY_CAP: u64 = 4_194_304;
    let dir = tempfile::tempdir().unwrap();
    let paths = ["deferred.db", "pruned.db", "refund-control.db"].map(|name| dir.path().join(name));
    let head = prepare(&paths[0]);
    let profile = program().profile();
    set_fixture_debt(&paths[0], HISTORY_CAP);
    fork(&paths[0], &paths[1]);
    prune(&paths[1], profile, head, &[1, 1, 0]);

    // This intentionally wrong branch credits the physical deletion against the
    // logical inventory. The next insert should distinguish it from both schedules.
    fork(&paths[1], &paths[2]);
    set_fixture_debt(&paths[2], HISTORY_CAP - 2);

    let [mut deferred, mut pruned, mut refunded] = paths.each_ref().map(|path| resume(path));
    let predecessor = deferred.committed().unwrap();
    assert_eq!(pruned.committed().unwrap(), predecessor);
    let refusal = quota_receipt(&mut deferred, FUEL);
    assert_eq!(quota_receipt(&mut pruned, FUEL), refusal);
    assert!(refusal.whole > 0);
    let [before_deferred, before_pruned] = [&mut deferred, &mut pruned].map(|machine| {
        let exact = quota_receipt(machine, refusal.whole);
        assert_eq!(
            (exact.raw, exact.whole, exact.remaining),
            (refusal.raw, refusal.whole, 0)
        );
        // Dispatch and native charging reach the same attempted cost one fuel
        // unit before the refusal boundary.
        let boundary = match machine.deliver(2, "append", refusal.whole - 1) {
            Err(Error::Fuel {
                attempted_raw,
                attempted_whole,
                last_settled_raw,
                remaining,
            }) => (attempted_raw, attempted_whole, last_settled_raw, remaining),
            outcome => panic!("expected a fuel refusal at one unit short, got {outcome:?}"),
        };
        assert_eq!(machine.usage().inputs, 0);
        assert_eq!(machine.committed().unwrap(), predecessor);
        boundary
    });
    assert_eq!(before_deferred, before_pruned);
    refunded.deliver(2, "append", FUEL).unwrap();
    refunded
        .publish([2; 16], b"refund control admits append")
        .unwrap();
    assert_eq!(refunded.committed().unwrap().frontier, 2);
    drop(refunded);
    assert_eq!(physical_rows(&paths[2]).len(), 2);

    let mut machines = [deferred, pruned];
    publish_pair(
        &mut machines,
        2,
        "delete current and insert replacement",
        |m| m.deliver(2, "replace", FUEL),
    );
    drop(machines);
    let mut machines = [resume(&paths[0]), resume(&paths[1])];
    publish_pair(&mut machines, 3, "collect", |m| m.collect(3, FUEL));
    publish_pair(&mut machines, 4, "read", |m| m.deliver(4, "read", FUEL));
    publish_pair(&mut machines, 5, "notify", |m| {
        m.notify_finalizations(5, FUEL)
    });
    assert_eq!(machines[0].committed().unwrap().pending.len(), 2);
}
